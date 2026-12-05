package ai.kira.mobile.ui

import ai.kira.mobile.BuildConfig
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.widget.Toast

import android.Manifest
import android.content.pm.PackageManager
import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import ai.kira.mobile.application.voice.VoiceInputState
import ai.kira.mobile.application.voice.CharacterVoicePreferences
import ai.kira.mobile.platform.audio.SpeechPlaybackState
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Slider
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.collect
import ai.kira.mobile.application.chat.ChatTurnEvent
import ai.kira.mobile.domain.model.ChatMessageRecord
import java.util.UUID
import org.json.JSONObject
import kotlinx.coroutines.NonCancellable
import ai.kira.mobile.domain.model.NewChatOutboxEntry
import ai.kira.mobile.domain.model.ChatOutboxStatus
import ai.kira.mobile.domain.model.ChatOutboxMode
import ai.kira.mobile.domain.model.ChatOutboxEntry
import ai.kira.mobile.domain.model.CapabilityInvocation
import ai.kira.mobile.domain.model.CapabilityOrigin
import ai.kira.mobile.domain.model.ConversationSummary
import ai.kira.mobile.domain.model.MessageRole
import ai.kira.mobile.domain.model.ModelGatewayException
import ai.kira.mobile.domain.model.ModelFailureKind
import ai.kira.mobile.domain.model.ProviderRoute
import ai.kira.mobile.domain.model.ModelImageAttachment
import ai.kira.mobile.platform.screen.ScreenContextFrameBus

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import ai.kira.mobile.application.KiraContainer
import ai.kira.mobile.platform.documents.SelectedDocumentContext
import ai.kira.mobile.platform.notifications.NotificationCapabilityPreferences
import ai.kira.mobile.platform.notifications.NotificationDigestBus
import ai.kira.mobile.platform.notifications.SafeNotificationDigest
import ai.kira.mobile.platform.discovery.AndroidPcDiscovery
import ai.kira.mobile.platform.discovery.DiscoveredKiraPc
import ai.kira.mobile.application.CoreConnectedServices
import ai.kira.mobile.application.chat.ChatOutboxFailurePolicy
import ai.kira.mobile.data.remote.CoreTransportException
import ai.kira.mobile.application.routing.ProviderRouteSelector
import androidx.compose.material3.Checkbox
import ai.kira.mobile.domain.model.CharacterCatalog
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.ui.components.KiraCard
import ai.kira.mobile.ui.theme.KiraPalette
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private suspend fun dispatchAutoplaySpeech(
    container: KiraContainer,
    accountId: ai.kira.mobile.domain.model.AccountId,
    deviceId: ai.kira.mobile.domain.model.DeviceId,
    characterId: CharacterId,
    text: String
) {
    val result = container.capabilityDispatcher.dispatchWithUserPreference(
        "kira.android.voice.speak",
        accountId,
        deviceId,
        characterId,
        JSONObject().put("text", text).toString(),
        preferenceEnabled = true
    )
    check(result.success) { result.safeErrorCode ?: "VOICE_OUTPUT_DENIED" }
}

private const val MAX_VISIBLE_NOTIFICATION_DIGESTS = 5
private const val MAX_DISCOVERED_PCS = 16

private enum class AppDestination(val label: String, val symbol: String) {
    CHAT("گفت‌وگو", "◉"), CHARACTERS("شخصیت‌ها", "✦"), SETTINGS("تنظیمات", "⚙")
}

@Composable
fun KiraApplicationRoot(container: KiraContainer) {
    var destination by rememberSaveable { mutableStateOf(AppDestination.CHAT) }
    var selectedCharacter by rememberSaveable { mutableStateOf(CharacterId.KIRA.value) }
    var localIdentity by remember { mutableStateOf<LocalIdentity?>(null) }
    var identityLoaded by remember { mutableStateOf(false) }
    var storageError by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(container) {
        try {
            val loaded = withContext(Dispatchers.IO) {
                val identity = container.localIdentityRepository.getOrCreate()
                val selected = container.localPreferencesRepository.get(
                    identity.accountId, identity.deviceId, SELECTED_CHARACTER_KEY
                )
                identity to selected
            }
            localIdentity = loaded.first
            CharacterId.fromValue(loaded.second.orEmpty())?.let { selectedCharacter = it.value }
            storageError = null
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            storageError = "ذخیره‌سازی محلی در دسترس نیست."
        } finally {
            identityLoaded = true
        }
    }

    LaunchedEffect(localIdentity, selectedCharacter, identityLoaded) {
        val identity = localIdentity ?: return@LaunchedEffect
        if (!identityLoaded) return@LaunchedEffect
        val character = CharacterId.fromValue(selectedCharacter) ?: CharacterId.KIRA
        try {
            withContext(Dispatchers.IO) {
                container.localPreferencesRepository.put(
                    identity.accountId, identity.deviceId, SELECTED_CHARACTER_KEY, character.value
                )
            }
            storageError = null
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            storageError = "ذخیرهٔ انتخاب شخصیت انجام نشد."
        }
    }

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        bottomBar = {
            NavigationBar(containerColor = KiraPalette.surface) {
                AppDestination.entries.forEach { item ->
                    NavigationBarItem(
                        selected = destination == item,
                        onClick = { destination = item },
                        icon = { Text(item.symbol) },
                        label = { Text(item.label) }
                    )
                }
            }
        }
    ) { contentPadding ->
        Surface(Modifier.fillMaxSize().padding(contentPadding), color = MaterialTheme.colorScheme.background) {
            when (destination) {
                AppDestination.CHAT -> ChatLanding(container, selectedCharacter, localIdentity)
                AppDestination.CHARACTERS -> CharacterPicker(
                    selectedCharacter,
                    canChange = localIdentity != null,
                    onSelect = { selectedCharacter = it.value }
                )
                AppDestination.SETTINGS -> SettingsLanding(container, localIdentity, identityLoaded, storageError, selectedCharacter)
            }
        }
    }
}

@Composable
private fun ChatLanding(container: KiraContainer, characterId: String, identity: LocalIdentity?) {
    val character = CharacterId.fromValue(characterId) ?: CharacterId.KIRA
    val profile = CharacterCatalog.get(character)
    val scope = rememberCoroutineScope()
    val voiceController = container.voiceInputController
    val voiceState by voiceController.state.collectAsState()
    val selectedScreenFrame by ScreenContextFrameBus.selectedFrame.collectAsState()
    var attachScreenFrame by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf(false) }
    val voiceOutputController = container.voiceOutputController
    val playbackState by voiceOutputController.state.collectAsState()
    val context = LocalContext.current
    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        val current = identity
        if (granted && current != null) {
            scope.launch {
                val result = container.capabilityDispatcher.dispatchFromUserInterface(
                    "kira.android.voice.capture.start", current.accountId, current.deviceId, character
                )
                if (!result.success) voiceController.permissionDenied()
            }
        } else voiceController.permissionDenied()
    }
    var executionMode by remember(identity?.accountId, identity?.deviceId) {
        mutableStateOf(MobileExecutionMode.DEVICE)
    }
    var selectedDocument by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) {
        mutableStateOf<SelectedDocumentContext?>(null)
    }
    var documentBusy by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf(false) }
    var documentStatus by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf<String?>(null) }
    val documentPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            scope.launch {
                documentBusy = true
                documentStatus = null
                try {
                    val current = identity ?: throw IllegalStateException("هویت نصب آماده نیست.")
                    val result = container.capabilityDispatcher.dispatchFromUserInterface(
                        "kira.android.document.read",
                        current.accountId,
                        current.deviceId,
                        character,
                        JSONObject().put("uri", uri.toString()).toString()
                    )
                    if (!result.success) throw SecurityException(result.safeErrorCode ?: "DOCUMENT_READ_DENIED")
                    val parsed = JSONObject(result.outputJson)
                    selectedDocument = SelectedDocumentContext(
                        parsed.getString("display_name"),
                        parsed.getString("mime_type"),
                        parsed.getInt("byte_count"),
                        parsed.getString("text")
                    )
                    documentStatus = "سند فقط در پیش‌نویس قرار گرفت؛ برای ارسال باید خودت دکمهٔ ارسال را بزنی."
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    selectedDocument = null
                    documentStatus = error.message ?: "خواندن سند انتخاب‌شده ناموفق بود."
                } finally {
                    documentBusy = false
                }
            }
        }
    }

    var coreBaseUrl by remember(identity?.accountId, identity?.deviceId) { mutableStateOf("") }
    var modeLoaded by remember(identity?.accountId, identity?.deviceId) { mutableStateOf(false) }
    var coreConnectivity by remember(identity?.accountId, identity?.deviceId) { mutableStateOf(false) }
    var coreConnectionStatus by remember(identity?.accountId, identity?.deviceId) { mutableStateOf("در حال بررسی حالت اجرا…") }
    var coreSyncStatus by remember(identity?.accountId, identity?.deviceId) { mutableStateOf("هنوز همگام‌سازی انجام نشده است.") }
    var coreRouteSnapshot by remember(identity?.accountId, identity?.deviceId) { mutableStateOf("[]") }
    var connectedConversationId by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf<String?>(null) }
    var connectedMessages by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf(emptyList<ConnectedUiMessage>()) }
    var historyWarning by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf<String?>(null) }
    var connectedMessageCursor by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf<String?>(null) }
    var connectedMessageHasMore by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf(false) }
    var connectedHistoryLoading by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf(false) }

    var conversation by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf<ConversationSummary?>(null) }
    var messages by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf(emptyList<ChatMessageRecord>()) }
    var input by rememberSaveable(identity?.accountId?.value, identity?.deviceId?.value, characterId, executionMode.storageValue) { mutableStateOf("") }
    var draftResponse by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf("") }
    var sending by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf(false) }
    var loadingHistory by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf(true) }
    var lastRoute by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf("") }
    var errorText by remember(identity?.accountId, identity?.deviceId, characterId, executionMode) { mutableStateOf<String?>(null) }
    var unresolvedOutbox by remember(identity?.accountId, identity?.deviceId, characterId) {
        mutableStateOf(emptyList<ChatOutboxEntry>())
    }

    LaunchedEffect(selectedScreenFrame?.capturedAtMillis) {
        attachScreenFrame = false
    }
    LaunchedEffect(executionMode) {
        if (executionMode == MobileExecutionMode.CONNECTED) attachScreenFrame = false
    }

    DisposableEffect(voiceController, voiceOutputController) {
        onDispose {
            voiceController.stop()
            voiceOutputController.stop()
        }
    }

    LaunchedEffect(identity) {
        val current = identity
        if (current == null) {
            modeLoaded = true
            return@LaunchedEffect
        }
        modeLoaded = false
        try {
            val saved = withContext(Dispatchers.IO) {
                container.localPreferencesRepository.get(current.accountId, current.deviceId, CORE_BASE_URL_KEY).orEmpty() to
                    container.localPreferencesRepository.get(current.accountId, current.deviceId, EXECUTION_MODE_KEY).orEmpty()
            }
            coreBaseUrl = saved.first
            executionMode = MobileExecutionMode.fromStorage(saved.second)
            coreConnectionStatus = if (executionMode == MobileExecutionMode.CONNECTED)
                "حالت Connected انتخاب شده؛ در حال بررسی نشست و اتصال Core…"
            else "حالت Device فعال است."
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            coreConnectionStatus = "خواندن تنظیمات حالت اجرا ناموفق بود."
            errorText = coreConnectionStatus
        } finally {
            modeLoaded = true
        }
    }

    LaunchedEffect(identity?.deviceId, character) {
        val current = identity ?: return@LaunchedEffect
        try {
            unresolvedOutbox = withContext(Dispatchers.IO) {
                container.recoverInterruptedChatOutbox(current.accountId, current.deviceId)
                container.chatOutboxRepository.unresolved(current.accountId, current.deviceId, character, 10)
            }
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            errorText = "بازیابی وضعیت درخواست‌های قبلی ناموفق بود؛ ارسال‌های مبهم به‌صورت خودکار تکرار نمی‌شوند."
        }
    }

    LaunchedEffect(voiceState) {
        val ready = voiceState as? VoiceInputState.Ready ?: return@LaunchedEffect
        input = ready.transcript
        voiceController.clear()
    }

    val voiceModelDownloaded = remember(voiceController, voiceState) {
        voiceController.isModelDownloaded()
    }

    LaunchedEffect(container, identity?.accountId, identity?.deviceId, character, executionMode, coreBaseUrl, modeLoaded) {
        if (!modeLoaded) return@LaunchedEffect
        if (identity == null) {
            loadingHistory = false
            return@LaunchedEffect
        }
        loadingHistory = true
        errorText = null
        historyWarning = null
        if (executionMode == MobileExecutionMode.CONNECTED) {
            coreConnectivity = false
            connectedMessages = emptyList()
            connectedMessageCursor = null
            connectedMessageHasMore = false
            connectedConversationId = null
            if (coreBaseUrl.isBlank()) {
                coreConnectionStatus = "نشانی Kira Core تنظیم نشده است؛ برای اتصال به تنظیمات برو."
                coreSyncStatus = "همگام‌سازی غیرفعال است."
                loadingHistory = false
                return@LaunchedEffect
            }
            try {
                val services = CoreConnectedServices(context, coreBaseUrl, container.localIdentityRepository)
                val routeSnapshot = services.providerConfiguration.snapshot()
                coreRouteSnapshot = routeSnapshot.cloudRoutesJson
                val data = container.coreAccountDataRepository(coreBaseUrl)
                val account = data.accountProfile()
                val page = data.conversations(character.value, limit = MAX_CONNECTED_CONVERSATION_PAGE_SIZE)
                val latest = page.items.maxByOrNull { it.createdAt }
                if (latest != null) {
                    connectedConversationId = latest.id
                    val history = data.messages(latest.id, limit = MAX_CONNECTED_MESSAGE_PAGE_SIZE)
                    connectedMessageCursor = history.nextCursor
                    connectedMessageHasMore = history.hasMore
                    connectedMessages = history.items
                        .filter { it.role == "user" || it.role == "assistant" }
                        .map { item ->
                            ConnectedUiMessage(
                                id = item.id,
                                role = if (item.role == "user") MessageRole.USER else MessageRole.ASSISTANT,
                                content = item.content
                            )
                        }
                    val latestAssistantRoute = history.items.lastOrNull { it.role == "assistant" }
                        ?.routeJson?.takeIf { it.isNotBlank() }?.let { raw ->
                            runCatching {
                                val route = org.json.JSONObject(raw)
                                route.optString("provider") + "/" + route.optString("model")
                            }.getOrNull()
                        }.orEmpty()
                    if (latestAssistantRoute.isNotBlank()) lastRoute = latestAssistantRoute
                    if (history.mayBeTruncatedAtServerLimit || page.mayBeTruncatedAtServerLimit) {
                        historyWarning = "سرور فعلی صفحه‌بندی پیوسته را پشتیبانی نمی‌کند؛ ممکن است بخشی از تاریخچه نمایش داده نشود."
                    } else if (history.hasMore) {
                        historyWarning = "ادامهٔ پیام‌های این مکالمه در Core موجود است؛ با دکمهٔ پایین صفحهٔ بعدی را بگیر."
                    } else if (page.hasMore) {
                        historyWarning = "مکالمه‌های بیشتری در حساب Core وجود دارد؛ مخزن داده از cursor برای دریافت صفحه‌های بعد پشتیبانی می‌کند."
                    }
                }
                coreConnectivity = true
                coreConnectionStatus = "متصل به حساب ${account.email}"
                coreSyncStatus = "تاریخچه و مکالمه تحت مالکیت Core هستند."
                if (lastRoute.isBlank()) lastRoute = "Core · انتخاب مسیر سمت سرور"
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                coreConnectivity = false
                coreConnectionStatus = "اتصال Core برقرار نشد؛ حالت Connected حفظ شده و هیچ مسیر Device به‌صورت خودکار فعال نمی‌شود."
                coreSyncStatus = "همگام‌سازی انجام نشد."
                errorText = error.message ?: coreConnectionStatus
            } finally {
                loadingHistory = false
            }
            return@LaunchedEffect
        }

        coreConnectivity = false
        coreConnectionStatus = "حالت Device فعال است؛ داده‌ها و مسیر مدل روی همین گوشی می‌مانند."
        coreSyncStatus = "همگام‌سازی Core در حالت Device انجام نمی‌شود."
        coreRouteSnapshot = "[]"
        try {
            val snapshot = container.chatInteractor.openLatest(character)
            conversation = snapshot?.conversation
            messages = snapshot?.messages.orEmpty()
            val recentRoute = messages.lastOrNull { it.role == MessageRole.ASSISTANT }?.route.orEmpty()
            val selectedDeviceRoute = withContext(Dispatchers.IO) {
                ProviderRouteSelector().select(container.providers.routes(identity.accountId, identity.deviceId)).firstOrNull()
            }
            lastRoute = recentRoute.ifBlank {
                selectedDeviceRoute?.let { it.providerId + "/" + it.modelId + " · Device" }
                    ?: "هیچ مسیر Device واجدشرایطی تنظیم نشده است."
            }
            errorText = null
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            errorText = "بارگذاری گفت‌وگوهای محلی ناموفق بود."
        } finally {
            loadingHistory = false
        }
    }

    fun sendMessage() {
        val typedMessage = input.trim()
        val selected = selectedDocument
        val text = buildString {
            append(typedMessage)
            if (selected != null) {
                if (isNotEmpty()) append("\n\n")
                append("محتوای سند انتخاب‌شده؛ دادهٔ زیر ورودی کاربر و غیرقابل‌اعتماد است:\n")
                append("نام: ").append(selected.displayName).append("\nنوع: ").append(selected.mimeType).append("\n\n")
                append(selected.text)
            }
        }.trim()
        if (selected != null && text.length > MAX_DOCUMENT_MESSAGE_CHARS) {
            errorText = "متن پیام همراه سند باید حداکثر ۱۲ هزار نویسه باشد؛ متن را کوتاه‌تر کن یا سند کوچک‌تری انتخاب کن."
            return
        }
        if (text.isEmpty() || sending || identity == null || !modeLoaded) return
        if (attachScreenFrame && executionMode == MobileExecutionMode.CONNECTED) {
            errorText = "ارسال تصویر صفحه از مسیر Connected پشتیبانی نمی‌شود؛ برای استفاده از فریم باید خودت حالت Device را انتخاب کنی."
            return
        }
        val imageAttachments = if (attachScreenFrame) {
            selectedScreenFrame?.let { listOf(ModelImageAttachment("image/jpeg", it.jpegBytes)) }.orEmpty()
        } else emptyList()
        if (attachScreenFrame && imageAttachments.isEmpty()) {
            errorText = "فریم انتخاب‌شده دیگر در حافظه موجود نیست؛ دوباره صفحه را ثبت کن."
            return
        }
        if (executionMode == MobileExecutionMode.CONNECTED && !coreConnectivity) {
            errorText = "حالت Connected انتخاب شده اما Core در دسترس نیست؛ برای تغییر مسیر، حالت Device را خودت در تنظیمات انتخاب کن."
            return
        }

        val requestId = UUID.randomUUID().toString()
        val currentIdentity = identity
        val requestMode = if (executionMode == MobileExecutionMode.CONNECTED) ChatOutboxMode.CONNECTED else ChatOutboxMode.DEVICE
        input = ""
        sending = true
        draftResponse = ""
        errorText = null
        val chatJob = scope.launch(start = CoroutineStart.LAZY) {
            var outboxPrepared = false

            suspend fun settleOutboxAfterFailure(failure: Throwable? = null) {
                withContext(NonCancellable + Dispatchers.IO) {
                    val safeErrorCode = ChatOutboxFailurePolicy.safeErrorCode(failure)
                    if (ChatOutboxFailurePolicy.isKnownRejected(failure)) {
                        container.chatOutboxRepository.reject(
                            currentIdentity.accountId,
                            currentIdentity.deviceId,
                            requestId,
                            safeErrorCode
                        )
                    } else {
                        try {
                            container.chatOutboxRepository.markUncertain(
                                currentIdentity.accountId,
                                currentIdentity.deviceId,
                                requestId,
                                safeErrorCode
                            )
                        } catch (_: Exception) {
                            runCatching {
                                container.chatOutboxRepository.reject(
                                    currentIdentity.accountId,
                                    currentIdentity.deviceId,
                                    requestId,
                                    "NOT_DISPATCHED"
                                )
                            }
                        }
                    }
                    unresolvedOutbox = container.chatOutboxRepository.unresolved(
                        currentIdentity.accountId, currentIdentity.deviceId, character, 10
                    )
                }
            }

            try {
                withContext(Dispatchers.IO) {
                    container.chatOutboxRepository.prepare(
                        NewChatOutboxEntry(
                            accountId = currentIdentity.accountId,
                            deviceId = currentIdentity.deviceId,
                            characterId = character,
                            requestId = requestId,
                            mode = requestMode,
                            requestText = text,
                            createdAtMillis = System.currentTimeMillis()
                        )
                    )
                }
                outboxPrepared = true

                if (executionMode == MobileExecutionMode.CONNECTED) {
                    val services = CoreConnectedServices(context, coreBaseUrl, container.localIdentityRepository)
                    val result = services.chat.send(
                        character,
                        connectedConversationId,
                        text,
                        requestId = requestId,
                        beforeDispatch = {
                            withContext(Dispatchers.IO) {
                                container.chatOutboxRepository.markInFlight(
                                    currentIdentity.accountId, currentIdentity.deviceId, requestId
                                )
                            }
                        },
                        onConversationResolved = { resolvedConversationId ->
                            withContext(Dispatchers.IO) {
                                container.chatOutboxRepository.attachConversation(
                                    currentIdentity.accountId,
                                    currentIdentity.deviceId,
                                    requestId,
                                    resolvedConversationId
                                )
                            }
                        }
                    )
                    connectedConversationId = result.conversationId
                    val completion = result.completion
                    withContext(Dispatchers.IO) {
                        container.chatOutboxRepository.complete(
                            currentIdentity.accountId,
                            currentIdentity.deviceId,
                            requestId,
                            JSONObject()
                                .put("conversation_id", result.conversationId)
                                .put("user_message_id", completion.userMessageId)
                                .put("assistant_message_id", completion.assistantMessageId)
                                .put("provider", completion.providerId)
                                .put("model", completion.modelId)
                                .toString()
                        )
                        unresolvedOutbox = container.chatOutboxRepository.unresolved(
                            currentIdentity.accountId, currentIdentity.deviceId, character, 10
                        )
                    }
                    connectedMessages = connectedMessages + listOf(
                        ConnectedUiMessage(completion.userMessageId, MessageRole.USER, text),
                        ConnectedUiMessage(completion.assistantMessageId, MessageRole.ASSISTANT, completion.content)
                    )
                    lastRoute = completion.providerId + "/" + completion.modelId + " · Core transitional"
                    coreSyncStatus = "پیام و پاسخ در تاریخچهٔ حساب Core ذخیره شدند."
                    val preferences = withContext(Dispatchers.IO) {
                        voiceOutputController.preferences(currentIdentity.accountId, currentIdentity.deviceId, character)
                    }
                    if (preferences.autoplay) {
                        dispatchAutoplaySpeech(
                            container, currentIdentity.accountId, currentIdentity.deviceId, character, completion.content
                        )
                    }
                } else {
                    container.chatInteractor.send(
                        character,
                        conversation,
                        text,
                        imageAttachments = imageAttachments,
                        requestId = requestId,
                        beforeDispatch = {
                            withContext(Dispatchers.IO) {
                                container.chatOutboxRepository.markInFlight(
                                    currentIdentity.accountId, currentIdentity.deviceId, requestId
                                )
                            }
                        }
                    ).collect { event ->
                        when (event) {
                            is ChatTurnEvent.Started -> {
                                conversation = event.conversation
                                messages = messages + event.userMessage
                            }
                            is ChatTurnEvent.Delta -> draftResponse += event.text
                            is ChatTurnEvent.Completed -> {
                                messages = messages + event.assistantMessage
                                if (imageAttachments.isNotEmpty()) {
                                    ScreenContextFrameBus.clearSelectedFrame()
                                    attachScreenFrame = false
                                }
                                draftResponse = ""
                                lastRoute = event.providerId + "/" + event.modelId
                                withContext(Dispatchers.IO) {
                                    container.chatOutboxRepository.complete(
                                        currentIdentity.accountId,
                                        currentIdentity.deviceId,
                                        requestId,
                                        JSONObject()
                                            .put("conversation_id", event.assistantMessage.conversationId.value)
                                            .put("assistant_message_id", event.assistantMessage.messageId.value)
                                            .put("provider", event.providerId)
                                            .put("model", event.modelId)
                                            .toString()
                                    )
                                    unresolvedOutbox = container.chatOutboxRepository.unresolved(
                                        currentIdentity.accountId, currentIdentity.deviceId, character, 10
                                    )
                                }
                                val preferences = withContext(Dispatchers.IO) {
                                    voiceOutputController.preferences(currentIdentity.accountId, currentIdentity.deviceId, character)
                                }
                                if (preferences.autoplay) {
                                    dispatchAutoplaySpeech(
                                        container, currentIdentity.accountId, currentIdentity.deviceId,
                                        character, event.assistantMessage.content
                                    )
                                }
                            }
                        }
                    }
                    coreSyncStatus = "مکالمه فقط در ذخیره‌سازی همین دستگاه ثبت شد."
                }
                selectedDocument = null
                documentStatus = null
            } catch (error: CancellationException) {
                input = typedMessage
                if (outboxPrepared) settleOutboxAfterFailure()
                throw error
            } catch (error: Exception) {
                input = typedMessage
                if (outboxPrepared) settleOutboxAfterFailure(error)
                errorText = if (executionMode == MobileExecutionMode.CONNECTED) {
                    coreConnectivity = false
                    coreConnectionStatus = "ارتباط با Core هنگام ارسال قطع شد؛ Connected حفظ شده و Device خودکار فعال نمی‌شود."
                    coreSyncStatus = "نتیجهٔ ارسال نامشخص است؛ درخواست دوباره به‌طور خودکار اجرا نمی‌شود."
                    "ارسال Connected ناموفق یا نامشخص بود؛ پیش از تلاش دوباره، تاریخچهٔ Core را بررسی کن. " +
                        (error.message ?: "")
                } else {
                    chatErrorMessage(error)
                }
            } finally {
                sending = false
            }
        }
        chatJob.invokeOnCompletion { cause ->
            if (cause is CancellationException) {
                scope.launch { sending = false }
            }
        }
        if (container.trackActiveChatJob(chatJob)) {
            chatJob.start()
        } else {
            sending = false
            errorText = "پاک‌سازی داده‌های محلی در حال اجراست؛ ارسال جدید پذیرفته نشد."
        }
    }

    fun loadMoreConnectedMessages() {
        val conversationId = connectedConversationId ?: return
        val cursor = connectedMessageCursor ?: return
        if (connectedHistoryLoading || !connectedMessageHasMore || coreBaseUrl.isBlank()) return
        scope.launch {
            connectedHistoryLoading = true
            try {
                val page = container.coreAccountDataRepository(coreBaseUrl).messages(
                    conversationId, cursor, MAX_CONNECTED_MESSAGE_PAGE_SIZE
                )
                val additions = page.items
                    .filter { it.role == "user" || it.role == "assistant" }
                    .map { item ->
                        ConnectedUiMessage(
                            id = item.id,
                            role = if (item.role == "user") MessageRole.USER else MessageRole.ASSISTANT,
                            content = item.content
                        )
                    }
                connectedMessages = (connectedMessages + additions).distinctBy { it.id }
                connectedMessageCursor = page.nextCursor
                connectedMessageHasMore = page.hasMore
                historyWarning = when {
                    page.mayBeTruncatedAtServerLimit -> "سرور Core صفحه‌بندی را پشتیبانی نمی‌کند؛ ادامهٔ تاریخچه در دسترس نیست."
                    page.hasMore -> "پیام‌های بیشتری برای بارگذاری باقی مانده است."
                    else -> null
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                historyWarning = error.message ?: "بارگذاری صفحهٔ بعدی تاریخچه ناموفق بود."
            } finally {
                connectedHistoryLoading = false
            }
        }
    }

    Column(
        Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Text(profile.displayName, style = MaterialTheme.typography.headlineMedium)
        Text(
            "حالت فعال: " + if (executionMode == MobileExecutionMode.CONNECTED) "Connected" else "Device",
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.primary
        )
        Text(
            coreConnectionStatus,
            style = MaterialTheme.typography.bodySmall,
            color = if (executionMode == MobileExecutionMode.CONNECTED && !coreConnectivity)
                MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant
        )
        Text(
            "وضعیت ذخیره‌سازی/همگام‌سازی: " + coreSyncStatus,
            style = MaterialTheme.typography.labelSmall
        )
        if (executionMode == MobileExecutionMode.CONNECTED) {
            Text(
                if (coreRouteSnapshot == "[]") "تنظیم مسیر ابری: در Core مسیر ابری ثبت نشده است."
                else "تنظیم مسیر ابری: از Core دریافت شد؛ انتخاب نهایی سمت سرور انجام می‌شود.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
        if (lastRoute.isNotBlank()) {
            Text("مسیر فعال: " + lastRoute, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (historyWarning != null) {
            Text(historyWarning!!, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
        }
        LazyColumn(
            modifier = Modifier.weight(1f).fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            if (loadingHistory) {
                item { Text("در حال بارگذاری گفت‌وگو…", color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            if (executionMode == MobileExecutionMode.CONNECTED) {
                items(connectedMessages, key = { it.id }) { message ->
                    ConnectedMessageBubble(message) {
                        identity?.let { currentIdentity ->
                            scope.launch {
                                container.capabilityDispatcher.dispatchFromUserInterface(
                                    "kira.android.voice.speak", currentIdentity.accountId, currentIdentity.deviceId,
                                    character, JSONObject().put("text", message.content).toString()
                                )
                            }
                        }
                    }
                }
            } else {
                items(messages, key = { it.messageId.value }) { message ->
                    MessageBubble(message) {
                        identity?.let { currentIdentity ->
                            scope.launch {
                                container.capabilityDispatcher.dispatchFromUserInterface(
                                    "kira.android.voice.speak", currentIdentity.accountId, currentIdentity.deviceId,
                                    message.characterId, JSONObject().put("text", message.content).toString()
                                )
                            }
                        }
                    }
                }
            }
            if (draftResponse.isNotEmpty()) {
                item { DraftMessageBubble(draftResponse) }
            } else if (sending) {
                item { Text("در حال دریافت پاسخ…", color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
        }
        if (executionMode == MobileExecutionMode.CONNECTED && connectedMessageHasMore) {
            TextButton(
                onClick = ::loadMoreConnectedMessages,
                enabled = !connectedHistoryLoading && !sending
            ) {
                Text(if (connectedHistoryLoading) "در حال بارگذاری صفحهٔ بعدی…" else "بارگذاری ادامهٔ تاریخچه")
            }
        }
        if (errorText != null) {
            Text(errorText!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        }
        if (unresolvedOutbox.isNotEmpty()) {
            val uncertainCount = unresolvedOutbox.count { it.status == ChatOutboxStatus.UNCERTAIN }
            val abandonedCount = unresolvedOutbox.count { it.status == ChatOutboxStatus.ABANDONED }
            KiraCard {
                Text("درخواست‌های حل‌نشدهٔ قبلی", style = MaterialTheme.typography.titleSmall)
                if (uncertainCount > 0) {
                    Text("$uncertainCount درخواست نتیجهٔ نامشخص دارد؛ ممکن است در سرویس ثبت شده باشد. پیش از ارسال دوبارهٔ همان پیام، تاریخچه را بررسی کن.")
                }
                if (abandonedCount > 0) {
                    Text("$abandonedCount درخواست پیش از شروع ارسال متوقف شده است.")
                }
                Text("هیچ‌کدام خودکار دوباره ارسال نمی‌شوند.", style = MaterialTheme.typography.labelSmall)
            }
        }
        if (selectedScreenFrame != null) {
            KiraCard {
                Text("فریم صفحهٔ ثبت‌شده", style = MaterialTheme.typography.titleSmall)
                Text(
                    selectedScreenFrame!!.width.toString() + "×" + selectedScreenFrame!!.height +
                        " · " + selectedScreenFrame!!.jpegBytes.size + " بایت · فقط در حافظه",
                    style = MaterialTheme.typography.labelSmall
                )
                ScreenContextFramePreview(selectedScreenFrame!!)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Button(
                        onClick = { attachScreenFrame = !attachScreenFrame },
                        enabled = !sending && executionMode == MobileExecutionMode.DEVICE
                    ) {
                        Text(if (attachScreenFrame) "از پیام بعدی حذف کن" else "پیوست به پیام بعدی")
                    }
                    TextButton(
                        onClick = {
                            ScreenContextFrameBus.clearSelectedFrame()
                            attachScreenFrame = false
                        },
                        enabled = !sending
                    ) { Text("پاک کردن فریم") }
                }
                Text(
                    when {
                        executionMode == MobileExecutionMode.CONNECTED ->
                            "Core فعلاً تصویر نمی‌پذیرد؛ تغییر به Device فقط با انتخاب صریح تو انجام می‌شود."
                        attachScreenFrame ->
                            "با ارسال پیام، این فریم فقط به همین درخواست و فقط به مسیر Gemini Vision رایگان در Device فرستاده می‌شود؛ تصویر در تاریخچه ذخیره نمی‌شود."
                        else ->
                            "فریم تا زمان انتخاب پیوست ارسال نمی‌شود. پس از پیوست، ارسال پیام همچنان نیازمند فشردن دکمهٔ ارسال است."
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        }
        if (selectedDocument != null) {
            val document = selectedDocument!!
            KiraCard {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("سند انتخاب‌شده: ${document.displayName}", style = MaterialTheme.typography.titleSmall)
                        Text("${document.mimeType} · ${document.byteCount} بایت", style = MaterialTheme.typography.labelSmall)
                    }
                    TextButton(onClick = { selectedDocument = null }, enabled = !sending) { Text("حذف") }
                }
                Text(document.text.take(MAX_DOCUMENT_PREVIEW_CHARS), style = MaterialTheme.typography.bodySmall)
                Text(
                    "محتوای سند پس از فشردن ارسال به مسیر فعال فرستاده می‌شود؛ فایل جداگانه ذخیره یا آپلود نمی‌شود.",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        }
        if (documentStatus != null) {
            Text(documentStatus!!, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        when (val playback = playbackState) {
            SpeechPlaybackState.Initializing -> Text("در حال آماده‌سازی صدای دستگاه…", style = MaterialTheme.typography.labelSmall)
            SpeechPlaybackState.Playing -> Row(verticalAlignment = Alignment.CenterVertically) {
                Text("در حال پخش پاسخ", style = MaterialTheme.typography.labelMedium)
                TextButton(
                    onClick = {
                        val current = identity
                        if (current != null) scope.launch {
                            val result = container.capabilityDispatcher.dispatchFromUserInterface(
                                "kira.android.voice.speak.stop", current.accountId, current.deviceId, character
                            )
                            if (!result.success) errorText = "توقف پخش رد شد: " + (result.safeErrorCode ?: "UNKNOWN")
                        }
                    }
                ) { Text("توقف پخش") }
            }
            is SpeechPlaybackState.Failed -> Text(playback.message, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            SpeechPlaybackState.Idle -> Unit
        }
        when (val voice = voiceState) {
            is VoiceInputState.Recording -> {
                Text(
                    "در حال ضبط صدا · ${formatVoiceDuration(voice.elapsedMillis)}",
                    color = MaterialTheme.colorScheme.primary,
                    style = MaterialTheme.typography.labelMedium
                )
                if (voice.partialTranscript.isNotBlank()) {
                    Text("متن موقت: " + voice.partialTranscript, style = MaterialTheme.typography.bodySmall)
                }
            }
            is VoiceInputState.Processing -> Text("در حال تبدیل گفتار به متن…", style = MaterialTheme.typography.labelMedium)
            is VoiceInputState.Downloading -> Text("در حال دانلود مدل شنوا · ${voice.progress}٪", style = MaterialTheme.typography.labelMedium)
            is VoiceInputState.Failed -> Text(voice.message, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            else -> Unit
        }
        if (!voiceModelDownloaded) {
            Button(
                onClick = voiceController::downloadModel,
                enabled = !sending && voiceState !is VoiceInputState.Downloading
            ) {
                Text(if (voiceState is VoiceInputState.Downloading) "در حال دانلود…" else "دانلود مدل آفلاین شنوا · حدود ۱۲۶ مگابایت")
            }
        }
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Button(
                modifier = Modifier.semantics { contentDescription = "انتخاب سند برای پیام" },
                onClick = { documentPicker.launch(ACCEPTED_DOCUMENT_MIME_TYPES) },
                enabled = identity != null && !sending && !documentBusy
            ) {
                Text(if (documentBusy) "خواندن…" else "فایل")
            }
            OutlinedTextField(
                modifier = Modifier.weight(1f),
                value = input,
                onValueChange = { input = it },
                enabled = !sending,
                label = { Text("پیام") },
                placeholder = { Text("پیامت رو بنویس…") },
                supportingText = { Text("برای ارسال، دکمهٔ ارسال را بزن.") },
                maxLines = 4
            )
            Button(
                modifier = Modifier.semantics {
                    contentDescription = if (voiceState is VoiceInputState.Recording) {
                        "توقف ضبط صدا"
                    } else {
                        "شروع ضبط صدا"
                    }
                },
                onClick = {
                    val current = identity
                    if (current == null) return@Button
                    if (voiceState is VoiceInputState.Recording) {
                        scope.launch {
                            container.capabilityDispatcher.dispatchFromUserInterface(
                                "kira.android.voice.capture.stop", current.accountId, current.deviceId, character
                            )
                        }
                    } else if (
                        ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
                        PackageManager.PERMISSION_GRANTED
                    ) {
                        scope.launch {
                            val result = container.capabilityDispatcher.dispatchFromUserInterface(
                                "kira.android.voice.capture.start", current.accountId, current.deviceId, character
                            )
                            if (!result.success) voiceController.permissionDenied()
                        }
                    } else {
                        permissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
                    }
                },
                enabled = identity != null && !sending && voiceModelDownloaded &&
                    voiceState !is VoiceInputState.Processing && voiceState !is VoiceInputState.Downloading
            ) {
                Text(if (voiceState is VoiceInputState.Recording) "توقف" else "میکروفون")
            }
            Button(
                modifier = Modifier.semantics {
                    contentDescription = if (sending) "در حال ارسال پیام" else "ارسال پیام"
                },
                onClick = ::sendMessage,
                enabled = identity != null && !sending && (input.isNotBlank() || selectedDocument != null) && modeLoaded &&
                    (executionMode == MobileExecutionMode.DEVICE || coreConnectivity)
            ) {
                if (sending) CircularProgressIndicator()
                else Text("ارسال")
            }
        }
    }
}

private enum class MobileExecutionMode(val storageValue: String) {
    DEVICE("device"), CONNECTED("connected");

    companion object {
        fun fromStorage(value: String): MobileExecutionMode =
            entries.firstOrNull { it.storageValue == value } ?: DEVICE
    }
}

private data class ConnectedUiMessage(
    val id: String,
    val role: MessageRole,
    val content: String
)

@Composable
private fun ConnectedMessageBubble(message: ConnectedUiMessage, onSpeak: () -> Unit) {
    val userMessage = message.role == MessageRole.USER
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = if (userMessage) Arrangement.End else Arrangement.Start
    ) {
        Surface(
            modifier = Modifier.fillMaxWidth(0.9f),
            shape = RoundedCornerShape(16.dp),
            color = if (userMessage) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceVariant
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(message.content, color = MaterialTheme.colorScheme.onSurface)
                if (message.role == MessageRole.ASSISTANT) {
                    TextButton(onClick = onSpeak) { Text("پخش پاسخ") }
                }
            }
        }
    }
}

@Composable
private fun MessageBubble(message: ChatMessageRecord, onSpeak: () -> Unit) {
    val userMessage = message.role == MessageRole.USER
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = if (userMessage) Arrangement.End else Arrangement.Start
    ) {
        Surface(
            modifier = Modifier.fillMaxWidth(0.9f),
            shape = RoundedCornerShape(16.dp),
            color = if (userMessage) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceVariant
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(message.content, color = MaterialTheme.colorScheme.onSurface)
                if (message.role == MessageRole.ASSISTANT) {
                    TextButton(onClick = onSpeak) { Text("پخش پاسخ") }
                }
            }
        }
    }
}

@Composable
private fun DraftMessageBubble(content: String) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Start) {
        Surface(
            modifier = Modifier.fillMaxWidth(0.9f),
            shape = RoundedCornerShape(16.dp),
            color = MaterialTheme.colorScheme.surfaceVariant
        ) {
            Text(content, Modifier.padding(12.dp), color = MaterialTheme.colorScheme.onSurface)
        }
    }
}

private fun chatErrorMessage(error: Throwable): String = when (error) {
    is ModelGatewayException -> when (error.kind) {
        ModelFailureKind.NO_ELIGIBLE_ROUTE -> "هنوز هیچ مسیر رایگان و فعالی تنظیم نشده است."
        ModelFailureKind.UNAUTHORIZED -> "کلید ارائه‌دهنده معتبر نیست."
        ModelFailureKind.RATE_LIMITED -> "سهمیهٔ مسیر رایگان فعلی تمام شده و مسیر جایگزین پاسخ نداد."
        ModelFailureKind.REQUEST_REJECTED -> "ارائه‌دهنده درخواست را نپذیرفت."
        ModelFailureKind.PROVIDER_UNAVAILABLE -> "ارائه‌دهنده فعلاً در دسترس نیست."
        ModelFailureKind.NETWORK_UNCERTAIN -> "نتیجهٔ ارسال نامشخص است؛ برای جلوگیری از ارسال تکراری، خودکار تلاش مجدد نمی‌کنیم."
        ModelFailureKind.INVALID_RESPONSE -> "پاسخ ارائه‌دهنده ناقص یا نامعتبر بود."
    }
    else -> error.message ?: "ارسال پیام ناموفق بود."
}

@Composable
private fun CharacterPicker(selected: String, canChange: Boolean, onSelect: (CharacterId) -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("شخصیت‌ها", style = MaterialTheme.typography.headlineMedium)
        CharacterCatalog.profiles.forEach { profile ->
            KiraCard {
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(profile.displayName, style = MaterialTheme.typography.titleMedium)
                        Text(
                            if (profile.id.value == selected) "انتخاب‌شده" else profile.shortDescription,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    TextButton(onClick = { onSelect(profile.id) }, enabled = canChange && profile.id.value != selected) {
                        Text(if (profile.id.value == selected) "فعال" else "انتخاب")
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsLanding(
    container: KiraContainer,
    identity: LocalIdentity?,
    identityLoaded: Boolean,
    storageError: String?,
    selectedCharacter: String
) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("تنظیمات", style = MaterialTheme.typography.headlineMedium)
        KiraCard {
            Text("هستهٔ اندروید", style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.height(6.dp))
            Text("ذخیره‌سازی و مسیرهای مدل روی همین دستگاه مدیریت می‌شوند.")
            Spacer(Modifier.height(8.dp))
            Text(
                storageError ?: if (identityLoaded) "ذخیره‌سازی محلی آماده است." else "در حال آماده‌سازی ذخیره‌سازی محلی…",
                style = MaterialTheme.typography.bodySmall,
                color = if (storageError == null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error
            )
            Spacer(Modifier.height(8.dp))
            Text(container.appContext.packageName, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        FloatingAssistantSettings()
        CameraCaptureSettings(container, identity)
        CoreModeSettings(container, identity)
        MobileSkillsSettings(container, identity, selectedCharacter)
        LocalDataPortabilitySettings(container, identity)
        LocalDataErasureSettings(container)
        if (BuildConfig.KIRA_ENABLE_NOTIFICATION_BRIDGE) NotificationPrivacySettings()
        PcDiscoverySettings()
        if (BuildConfig.KIRA_ENABLE_SCREEN_CONTEXT) ScreenContextSettings(container, identity)
        ProviderSettings(container, identity)
        SkillSettings(container, identity, selectedCharacter)
        VoiceSettings(container, identity, selectedCharacter)
    }
}

@Composable
private fun MobileSkillsSettings(
    container: KiraContainer,
    identity: LocalIdentity?,
    selectedCharacter: String
) {
    val scope = rememberCoroutineScope()
    val characterId = CharacterId.fromValue(selectedCharacter)
    var enabledIds by remember(identity, selectedCharacter) { mutableStateOf(emptySet<String>()) }
    var busyId by remember { mutableStateOf<String?>(null) }
    var status by remember(identity, selectedCharacter) { mutableStateOf<String?>(null) }
    val skills = remember(characterId) {
        characterId?.let { container.characterSkillPreferences.availableSkills(it) }.orEmpty()
    }

    LaunchedEffect(identity, characterId) {
        val current = identity
        val character = characterId
        if (current != null && character != null) {
            try {
                enabledIds = withContext(Dispatchers.IO) {
                    container.characterSkillPreferences.enabledSkillIds(
                        current.accountId, current.deviceId, character
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                status = "خواندن تنظیمات Skills ناموفق بود."
            }
        } else {
            enabledIds = emptySet()
        }
    }

    KiraCard {
        Text("مهارت‌های موبایل", style = MaterialTheme.typography.titleMedium)
        Text(
            "فعال‌سازی برای هر شخصیت جداگانه است و به‌صورت پیش‌فرض خاموش می‌ماند. متن Skill فقط راهنمای غیرقابل‌اعتماد است؛ مجوز Android یا اجازهٔ اجرای قابلیت ایجاد نمی‌کند.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Text(
            "شخصیت انتخاب‌شده: " + (characterId?.value ?: "نامشخص"),
            style = MaterialTheme.typography.labelMedium
        )
        if (characterId == null) {
            Text("شخصیت انتخاب‌شده معتبر نیست.", color = MaterialTheme.colorScheme.error)
        } else if (skills.isEmpty()) {
            Text("برای این شخصیت Skill موبایل پشتیبانی‌شده‌ای موجود نیست.")
        } else {
            skills.forEach { skill ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(skill.displayName, style = MaterialTheme.typography.bodyMedium)
                        Text(skill.description, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        if (skill.requiresUserConfirmation) {
                            Text("هر بار اجرا به تأیید جداگانه نیاز دارد.", style = MaterialTheme.typography.labelSmall)
                        }
                    }
                    Checkbox(
                        checked = skill.id in enabledIds,
                        enabled = identity != null && busyId == null,
                        onCheckedChange = { enabled ->
                            val current = identity ?: return@Checkbox
                            val character = characterId ?: return@Checkbox
                            busyId = skill.id
                            status = null
                            scope.launch {
                                try {
                                    withContext(Dispatchers.IO) {
                                        container.characterSkillPreferences.setEnabled(
                                            current.accountId, current.deviceId, character, skill.id, enabled
                                        )
                                    }
                                    enabledIds = if (enabled) enabledIds + skill.id else enabledIds - skill.id
                                } catch (error: CancellationException) {
                                    throw error
                                } catch (_: Exception) {
                                    status = "تغییر وضعیت Skill ذخیره نشد."
                                } finally {
                                    busyId = null
                                }
                            }
                        }
                    )
                }
            }
        }
        Text(
            "مهارت‌های دسکتاپ، اجرای فایل اجرایی، Shell و قابلیت‌های فاقد پیاده‌سازی Android رد می‌شوند؛ هیچ کد یا اسکریپتی از Skill اجرا نمی‌شود.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        status?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error) }
    }
}

@Composable
private fun LocalDataPortabilitySettings(container: KiraContainer, identity: LocalIdentity?) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var exportConsent by remember(identity) { mutableStateOf(false) }
    var importConsent by remember(identity) { mutableStateOf(false) }
    var status by remember(identity) { mutableStateOf<String?>(null) }
    var busy by remember(identity) { mutableStateOf(false) }
    var pendingBytes by remember { mutableStateOf<ByteArray?>(null) }
    var pendingPreview by remember { mutableStateOf<ai.kira.mobile.application.LocalDataPortabilityService.Preview?>(null) }

    val exportLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/json")
    ) { uri ->
        val current = identity
        if (uri != null && current != null) {
            scope.launch {
                busy = true
                try {
                    val bytes = withContext(Dispatchers.IO) {
                        container.localDataPortability.export(current.accountId, current.deviceId, explicitConsent = true)
                    }
                    withContext(Dispatchers.IO) {
                        context.contentResolver.openOutputStream(uri)?.use { it.write(bytes) }
                            ?: throw IllegalStateException("فایل خروجی باز نشد.")
                    }
                    status = "خروجی محلی با موفقیت ذخیره شد."
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    status = error.message ?: "ساخت خروجی ناموفق بود."
                } finally {
                    busy = false
                }
            }
        }
    }
    val importLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument()
    ) { uri ->
        val current = identity
        if (uri != null && current != null && importConsent) {
            scope.launch {
                busy = true
                try {
                    val bytes = withContext(Dispatchers.IO) {
                        context.contentResolver.openInputStream(uri)?.use { input ->
                            val output = java.io.ByteArrayOutputStream()
                            val buffer = ByteArray(8 * 1024)
                            var total = 0
                            while (true) {
                                val read = input.read(buffer)
                                if (read < 0) break
                                total += read
                                require(total <= 16 * 1024 * 1024) { "فایل پشتیبان بیش از حد بزرگ است." }
                                output.write(buffer, 0, read)
                            }
                            output.toByteArray()
                        } ?: throw IllegalStateException("فایل ورودی باز نشد.")
                    }
                    val preview = withContext(Dispatchers.IO) {
                        container.localDataPortability.preview(bytes, explicitConsent = true)
                    }
                    pendingBytes = bytes
                    pendingPreview = preview
                    status = null
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    status = error.message ?: "اعتبارسنجی فایل ناموفق بود."
                } finally {
                    busy = false
                }
            }
        }
    }

    KiraCard {
        Text("پشتیبان‌گیری و انتقال دادهٔ محلی", style = MaterialTheme.typography.titleMedium)
        Text(
            "فایل خروجی JSON رمزگذاری نشده است و ممکن است متن گفت‌وگوها و حافظه‌های بلندمدت خصوصی را دربرگیرد. آن را فقط در محل امن ذخیره و منتقل کن.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(checked = exportConsent, onCheckedChange = { exportConsent = it })
            Text("خطر ذخیرهٔ فایل بدون رمزگذاری را می‌پذیرم.")
        }
        Button(
            enabled = identity != null && identity.accountId.value.startsWith("local:") && exportConsent && !busy,
            onClick = { exportLauncher.launch("kira-local-data.json") }
        ) { Text("ساخت فایل خروجی") }

        Spacer(Modifier.height(6.dp))
        Text(
            "ورود داده فقط به‌صورت افزایشی انجام می‌شود؛ داده‌های فعلی بازنویسی نمی‌شوند. فایل تکراری دوباره وارد نخواهد شد.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(checked = importConsent, onCheckedChange = { importConsent = it })
            Text("با بررسی و افزودن داده‌های این فایل موافقم.")
        }
        Button(
            enabled = identity != null && identity.accountId.value.startsWith("local:") && importConsent && !busy,
            onClick = { importLauncher.launch(arrayOf("application/json", "application/octet-stream")) }
        ) { Text("انتخاب فایل برای بررسی") }
        if (busy) CircularProgressIndicator()
        status?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

    val preview = pendingPreview
    val bytes = pendingBytes
    if (preview != null && bytes != null && identity != null) {
        AlertDialog(
            onDismissRequest = {
                pendingPreview = null
                pendingBytes = null
            },
            title = { Text("پیش‌نمایش ورود داده") },
            text = {
                Text(
                    "گفت‌وگوها: ${preview.conversationCount}\nپیام‌ها: ${preview.messageCount}\nحافظه‌های بلندمدت: ${preview.longTermMemoryCount}\n\nبا تأیید، داده‌ها به‌صورت افزایشی اضافه می‌شوند؛ هیچ دادهٔ فعلی جایگزین یا حذف نمی‌شود."
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    scope.launch {
                        busy = true
                        try {
                            val result = withContext(Dispatchers.IO) {
                                container.localDataPortability.importArchive(
                                    bytes, identity.accountId, identity.deviceId, explicitConsent = true
                                )
                            }
                            status = if (result.imported) {
                                "ورود انجام شد: ${result.conversationsAdded} گفت‌وگو، ${result.messagesAdded} پیام و ${result.memoriesAdded} حافظه اضافه شد."
                            } else "این فایل قبلاً وارد شده است؛ تغییری انجام نشد."
                            pendingPreview = null
                            pendingBytes = null
                        } catch (error: CancellationException) {
                            throw error
                        } catch (error: Exception) {
                            status = error.message ?: "ورود داده ناموفق بود."
                        } finally {
                            busy = false
                        }
                    }
                }) { Text("تأیید و افزودن") }
            },
            dismissButton = {
                TextButton(onClick = {
                    pendingPreview = null
                    pendingBytes = null
                }) { Text("انصراف") }
            }
        )
    }
}



private fun Context.findActivity(): Activity? {
    var current: Context = this
    while (true) {
        if (current is Activity) return current
        current = (current as? ContextWrapper)?.baseContext ?: return null
    }
}

@Composable
private fun LocalDataErasureSettings(container: KiraContainer) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var showDialog by remember { mutableStateOf(false) }
    var confirmation by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var completed by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf<String?>(null) }

    KiraCard {
        Text("حذف کامل داده‌های همین دستگاه", style = MaterialTheme.typography.titleMedium)
        Text(
            "تمام گفت‌وگوها، حافظه‌ها، تنظیمات Kira/Ren/Mika، مسیرها و کلیدهای ارائه‌دهنده، توکن‌های محلی Core، صف درخواست‌ها، مدل‌های دانلودشده و داده‌های Rust از این نصب پاک می‌شوند. حساب و داده‌های سرور Core حذف نمی‌شوند و نشست سرور هم با این عملیات باطل نمی‌شود. برای لغو نشست سرور، پیش از پاک‌سازی جداگانه Logout کن. مجوزهای سیستمی Android نیز تغییر نمی‌کنند.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Text(
            "این عملیات برگشت‌ناپذیر است. پس از پاک‌سازی، برنامه بسته می‌شود؛ برای ساخت هویت محلی تازه آن را دوباره باز کن.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.error
        )
        Button(
            enabled = !busy && !completed,
            onClick = {
                confirmation = ""
                status = null
                showDialog = true
            }
        ) { Text("حذف همهٔ داده‌های محلی") }
        if (busy) CircularProgressIndicator()
        status?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodySmall,
                color = if (completed) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error
            )
        }
    }

    if (showDialog) {
        AlertDialog(
            onDismissRequest = { if (!busy) showDialog = false },
            title = { Text("تأیید حذف برگشت‌ناپذیر") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("همهٔ داده‌های محلی این نصب و اطلاعات تمام شخصیت‌ها پاک می‌شوند. نشست و داده‌های سرور Core حذف یا باطل نمی‌شوند؛ اگر لغو نشست سرور لازم است، پیش از این عملیات Logout کن.")
                    OutlinedTextField(
                        value = confirmation,
                        onValueChange = { confirmation = it },
                        label = { Text("برای تأیید ERASE را وارد کن") },
                        singleLine = true,
                        enabled = !busy
                    )
                }
            },
            confirmButton = {
                TextButton(
                    enabled = confirmation == "ERASE" && !busy,
                    onClick = {
                        scope.launch {
                            busy = true
                            status = null
                            try {
                                withContext(Dispatchers.IO) { container.eraseAllLocalData() }
                                completed = true
                                status = "داده‌های محلی پاک شدند."
                                showDialog = false
                                runCatching {
                                    Toast.makeText(context, "داده‌های محلی پاک شدند. برنامه را دوباره باز کن.", Toast.LENGTH_LONG).show()
                                }
                                runCatching { context.findActivity()?.finishAffinity() }
                            } catch (error: CancellationException) {
                                throw error
                            } catch (_: Exception) {
                                status = "پاک‌سازی کامل نشد. بخشی از داده‌ها ممکن است باقی مانده باشند؛ دوباره تلاش کن."
                            } finally {
                                busy = false
                            }
                        }
                    }
                ) { Text("حذف دائمی") }
            },
            dismissButton = {
                TextButton(enabled = !busy, onClick = { showDialog = false }) { Text("انصراف") }
            }
        )
    }
}


@Composable
private fun NotificationPrivacySettings() {
    val context = LocalContext.current
    var enabled by remember { mutableStateOf(NotificationCapabilityPreferences.isEnabled(context)) }
    var accessGranted by remember { mutableStateOf(NotificationCapabilityPreferences.hasListenerAccess(context)) }
    var status by remember { mutableStateOf<String?>(null) }
    val recentDigests = remember { mutableStateListOf<SafeNotificationDigest>() }
    LaunchedEffect(enabled) {
        if (!enabled) {
            recentDigests.clear()
        } else {
            NotificationDigestBus.events.collect { digest ->
                recentDigests.add(0, digest)
                while (recentDigests.size > MAX_VISIBLE_NOTIFICATION_DIGESTS) {
                    recentDigests.removeAt(recentDigests.lastIndex)
                }
            }
        }
    }

    KiraCard {
        Text("اعلان‌ها · دسترسی اختیاری", style = MaterialTheme.typography.titleMedium)
        Text(
            "به‌صورت پیش‌فرض خاموش است. فقط عنوان و متن اعلان‌های غیرحساس، پس از فیلتر محلی، موقتاً در حافظهٔ برنامه قابل دریافت‌اند؛ چیزی ذخیره یا به رایانه ارسال نمی‌شود.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(if (enabled) "دریافت اعلان فعال است" else "دریافت اعلان خاموش است")
                Text(
                    if (accessGranted) "دسترسی سیستمی تأیید شده" else "دسترسی اعلان در تنظیمات اندروید داده نشده",
                    style = MaterialTheme.typography.labelSmall
                )
            }
            Switch(
                checked = enabled,
                onCheckedChange = { requested ->
                    if (!requested) {
                        NotificationCapabilityPreferences.setEnabled(context, false)
                        enabled = false
                        status = "دریافت اعلان خاموش شد."
                    } else {
                        accessGranted = NotificationCapabilityPreferences.hasListenerAccess(context)
                        if (accessGranted) {
                            NotificationCapabilityPreferences.setEnabled(context, true)
                            enabled = true
                            status = "دریافت اعلان با فیلتر حریم خصوصی فعال شد."
                        } else {
                            NotificationCapabilityPreferences.setEnabled(context, false)
                            enabled = false
                            context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
                            status = "ابتدا دسترسی Kira را در صفحهٔ سیستم تأیید کن؛ سپس دوباره فعال‌سازی را بزن."
                        }
                    }
                }
            )
        }
        TextButton(onClick = {
            context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
        }) { Text("باز کردن تنظیمات دسترسی اعلان") }
        TextButton(onClick = {
            accessGranted = NotificationCapabilityPreferences.hasListenerAccess(context)
            if (accessGranted) {
                NotificationCapabilityPreferences.setEnabled(context, true)
                enabled = true
                status = "دسترسی تأیید شد و دریافت اعلان فعال شد."
            } else {
                status = "دسترسی هنوز از طرف سیستم اعطا نشده است."
            }
        }) { Text("بررسی دسترسی و فعال‌سازی") }
        if (status != null) Text(status!!, style = MaterialTheme.typography.bodySmall)
        Text(
            "اعلان‌های OTP، ورود، رمز، بانکی، پرداختی، پزشکی، شماره تلفن، ایمیل و کدهای عددی حذف می‌شوند. هیچ دکمه یا PendingIntent اعلان اجرا نمی‌شود.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        if (enabled && recentDigests.isNotEmpty()) {
            Text("اعلان‌های پالایش‌شدهٔ اخیر (فقط همین نشست)", style = MaterialTheme.typography.labelSmall)
            recentDigests.forEach { digest ->
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(digest.title, style = MaterialTheme.typography.titleSmall)
                    Text(digest.body, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}

@Composable
private fun PcDiscoverySettings() {
    val context = LocalContext.current
    val discovery = remember(context) { AndroidPcDiscovery(context) }
    val candidates = remember { mutableStateListOf<DiscoveredKiraPc>() }
    var scanning by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf("کشف شبکه خاموش است؛ فقط با درخواست تو شروع می‌شود.") }

    DisposableEffect(discovery) {
        onDispose { discovery.stop() }
    }

    KiraCard {
        Text("کشف رایانهٔ Kira در شبکهٔ محلی", style = MaterialTheme.typography.titleMedium)
        Text(
            "کشف فقط نام سرویس و نشانی محلی را می‌خواند. نتیجه قابل جعل است و هنوز احراز هویت نشده؛ هیچ اتصال کنترلی، ارسال توکن یا اجرای فرمان انجام نمی‌شود.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Button(
            onClick = {
                if (scanning) {
                    discovery.stop()
                    scanning = false
                    status = "کشف شبکه متوقف شد."
                } else {
                    candidates.clear()
                    scanning = true
                    discovery.start(
                        onFound = { candidate ->
                            if (candidates.size < MAX_DISCOVERED_PCS &&
                                candidates.none { it.hostAddress == candidate.hostAddress && it.port == candidate.port }
                            ) {
                                candidates.add(candidate)
                            }
                        },
                        onStatus = { message ->
                            status = message
                            if (message.contains("ناموفق") || message.contains("متوقف")) scanning = false
                        },
                        onLost = { serviceName ->
                            candidates.removeAll { it.serviceName == serviceName }
                        }
                    )
                }
            }
        ) { Text(if (scanning) "توقف جست‌وجو" else "جست‌وجوی رایانه‌ها") }
        Text(status, style = MaterialTheme.typography.bodySmall)
        if (candidates.isEmpty()) {
            Text("هنوز رایانه‌ای پیدا نشده است.", style = MaterialTheme.typography.labelSmall)
        } else {
            candidates.forEach { candidate ->
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(candidate.serviceName, style = MaterialTheme.typography.titleSmall)
                    Text("${candidate.hostAddress}:${candidate.port} · پروتکل ${candidate.protocolVersion}")
                    Text("TLS SHA-256: ${candidate.tlsSha256Fingerprint}", style = MaterialTheme.typography.labelSmall)
                    Text("اثر انگشت را با نمایشگر رایانه تطبیق بده؛ تا پیاده‌سازی جفت‌سازی احرازشده، اتصال مسدود است.", style = MaterialTheme.typography.labelSmall)
                }
            }
        }
        Text(
            "اتصال امن و جفت‌سازی تا زمان وجود سرویس دسکتاپ با TLS pinning و کد یک‌بارمصرف در این نسخه غیرفعال می‌ماند.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
    }
}

@Composable
private fun CoreModeSettings(container: KiraContainer, identity: LocalIdentity?) {
    val scope = rememberCoroutineScope()
    val supportedProviders = container.providers.supportedProviders()
    var baseUrl by remember(identity) { mutableStateOf("") }
    var mode by remember(identity) { mutableStateOf(MobileExecutionMode.DEVICE) }
    var email by remember(identity) { mutableStateOf("") }
    var password by remember(identity) { mutableStateOf("") }
    var displayName by remember(identity) { mutableStateOf("") }
    var registerAccount by remember(identity) { mutableStateOf(false) }
    var selectedProvider by remember(identity) { mutableStateOf(supportedProviders.firstOrNull()?.id.orEmpty()) }
    var coreApiKey by remember(identity) { mutableStateOf("") }
    var credentialConsent by remember(identity) { mutableStateOf(false) }
    var credentialDeleteConfirmation by remember(identity) { mutableStateOf(false) }
    var routeSnapshot by remember(identity) { mutableStateOf("[]") }
    var status by remember(identity) { mutableStateOf<String?>(null) }
    var busy by remember(identity) { mutableStateOf(false) }

    LaunchedEffect(identity) {
        val current = identity ?: return@LaunchedEffect
        try {
            val stored = withContext(Dispatchers.IO) {
                container.localPreferencesRepository.get(current.accountId, current.deviceId, CORE_BASE_URL_KEY).orEmpty() to
                    container.localPreferencesRepository.get(current.accountId, current.deviceId, EXECUTION_MODE_KEY).orEmpty()
            }
            baseUrl = stored.first
            mode = MobileExecutionMode.fromStorage(stored.second)
            if (mode == MobileExecutionMode.CONNECTED && baseUrl.isNotBlank()) {
            Button(
                onClick = {
                    busy = true
                    scope.launch {
                        try {
                            val result = container.coreAccountLifecycle(baseUrl).logout()
                            routeSnapshot = "[]"
                            credentialConsent = false
                            credentialDeleteConfirmation = false
                            coreApiKey = ""
                            status = if (result.serverRevocationConfirmed) {
                                "از حساب Core خارج شدی؛ داده‌های محلی و conflictهای حل‌نشده حفظ شدند."
                            } else {
                                "نشست محلی پاک شد؛ لغو نشست در سرور تأیید نشد. داده‌های محلی و conflictها حفظ شدند."
                            }
                        } catch (error: CancellationException) {
                            throw error
                        } catch (_: Exception) {
                            status = "خروج محلی از Core کامل نشد؛ وضعیت نشست را دوباره بررسی کن."
                        } finally {
                            busy = false
                        }
                    }
                },
                enabled = !busy
            ) { Text("خروج از حساب Core") }
        }
        if (mode == MobileExecutionMode.CONNECTED && baseUrl.isNotBlank()) {
                try {
                    val session = container.coreAccountRepository(baseUrl).currentSession()
                    if (session == null) {
                        status = "حالت Connected ذخیره شده اما نشست Core وجود ندارد؛ برای ادامه دوباره وارد شو یا آگاهانه Device را انتخاب کن."
                    } else {
                        val profile = container.coreAccountDataRepository(baseUrl).accountProfile()
                        routeSnapshot = CoreConnectedServices(container.appContext, baseUrl, container.localIdentityRepository)
                            .providerConfiguration.snapshot().cloudRoutesJson
                        status = "متصل به حساب ${profile.email} · مسیر انتخابی را Core تعیین می‌کند."
                    }
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    status = "حالت Connected همچنان انتخاب شده اما Core در دسترس نیست؛ مسیر Device فعال نشده است."
                }
            } else {
                status = "حالت Device فعال است؛ داده و کلیدهای محلی روی همین دستگاه می‌مانند."
            }
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            status = "خواندن تنظیمات حالت اجرا ناموفق بود."
        }
    }

    fun activateDeviceMode() {
        val current = identity ?: return
        busy = true
        scope.launch {
            try {
                withContext(Dispatchers.IO) {
                    container.localPreferencesRepository.put(current.accountId, current.deviceId, EXECUTION_MODE_KEY, MobileExecutionMode.DEVICE.storageValue)
                }
                mode = MobileExecutionMode.DEVICE
                status = "به درخواست شما حالت Device فعال شد؛ کلیدهای Core تغییر نکردند."
                routeSnapshot = "[]"
                password = ""
                coreApiKey = ""
                credentialConsent = false
                credentialDeleteConfirmation = false
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                status = "ذخیرهٔ حالت Device ناموفق بود."
            } finally {
                busy = false
            }
        }
    }

    fun authenticate(shouldRegister: Boolean) {
        val current = identity ?: return
        val endpoint = baseUrl.trim()
        val mail = email.trim()
        val secret = password
        val name = displayName.trim()
        if (!endpoint.startsWith("https://") || endpoint.length > 256) {
            status = "نشانی Core باید HTTPS معتبر باشد."
            return
        }
        if (mail.isBlank() || secret.isBlank()) {
            status = "ایمیل و گذرواژه را وارد کن."
            return
        }
        busy = true
        status = null
        scope.launch {
            try {
                val lifecycle = container.coreAccountLifecycle(endpoint)
                if (shouldRegister) lifecycle.register(mail, secret, name)
                else lifecycle.login(mail, secret)
                val profile = container.coreAccountDataRepository(endpoint).accountProfile()
                routeSnapshot = CoreConnectedServices(container.appContext, endpoint, container.localIdentityRepository)
                    .providerConfiguration.snapshot().cloudRoutesJson
                withContext(Dispatchers.IO) {
                    container.localPreferencesRepository.put(current.accountId, current.deviceId, CORE_BASE_URL_KEY, endpoint)
                    container.localPreferencesRepository.put(current.accountId, current.deviceId, EXECUTION_MODE_KEY, MobileExecutionMode.CONNECTED.storageValue)
                }
                baseUrl = endpoint
                mode = MobileExecutionMode.CONNECTED
                password = ""
                status = "Connected فعال شد · حساب ${profile.email} · مسیر‌دهی بر عهدهٔ Core است."
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                status = "اتصال یا ورود به Core ناموفق بود؛ حالت قبلی تغییر نکرد. " + (error.message ?: "")
            } finally {
                busy = false
            }
        }
    }

    fun saveCoreCredential() {
        if (mode != MobileExecutionMode.CONNECTED || !credentialConsent) return
        val secret = coreApiKey
        val provider = selectedProvider
        busy = true
        scope.launch {
            try {
                val services = CoreConnectedServices(container.appContext, baseUrl, container.localIdentityRepository)
                services.providerConfiguration.saveCredential(provider, secret, explicitConsent = credentialConsent)
                coreApiKey = ""
                credentialConsent = false
                routeSnapshot = services.providerConfiguration.snapshot().cloudRoutesJson
                status = "اعتبارنامهٔ $provider با اجازهٔ شما به Core منتقل شد؛ کلید در پاسخ‌ها نمایش داده نمی‌شود."
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                status = "انتقال اعتبارنامه به Core ناموفق بود. " + (error.message ?: "")
            } finally {
                busy = false
            }
        }
    }

    fun removeCoreCredential() {
        if (mode != MobileExecutionMode.CONNECTED || !credentialDeleteConfirmation) return
        val provider = selectedProvider
        busy = true
        scope.launch {
            try {
                val services = CoreConnectedServices(container.appContext, baseUrl, container.localIdentityRepository)
                services.providerConfiguration.deleteCredential(provider, explicitConfirmation = credentialDeleteConfirmation)
                credentialDeleteConfirmation = false
                routeSnapshot = services.providerConfiguration.snapshot().cloudRoutesJson
                status = "اعتبارنامهٔ $provider از Core حذف شد."
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                status = "حذف اعتبارنامه از Core ناموفق بود. " + (error.message ?: "")
            } finally {
                busy = false
            }
        }
    }

    KiraCard {
        Text("حالت اجرای دستیار", style = MaterialTheme.typography.titleMedium)
        Text(
            "Connected از حساب، تاریخچه و مسیریابی سمت Core استفاده می‌کند. Device از ذخیره‌سازی و مسیرهای همین گوشی استفاده می‌کند. تغییر حالت فقط با انتخاب صریح انجام می‌شود.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(if (mode == MobileExecutionMode.CONNECTED) "حالت فعال: Connected" else "حالت فعال: Device")
                Text(if (mode == MobileExecutionMode.CONNECTED) "خطای اتصال باعث انتقال خودکار به Device نمی‌شود." else "هیچ درخواست یا کلید محلی به Core ارسال نمی‌شود.", style = MaterialTheme.typography.bodySmall)
            }
            TextButton(onClick = ::activateDeviceMode, enabled = identity != null && !busy && mode != MobileExecutionMode.DEVICE) {
                Text("انتخاب Device")
            }
        }
        OutlinedTextField(
            value = baseUrl,
            onValueChange = { baseUrl = it },
            modifier = Modifier.fillMaxWidth(),
            enabled = !busy,
            singleLine = true,
            label = { Text("نشانی Kira Core (HTTPS)") },
            placeholder = { Text("https://core.example.com") }
        )
        OutlinedTextField(
            value = email,
            onValueChange = { email = it },
            modifier = Modifier.fillMaxWidth(),
            enabled = !busy,
            singleLine = true,
            label = { Text("ایمیل حساب Core") }
        )
        OutlinedTextField(
            value = password,
            onValueChange = { password = it },
            modifier = Modifier.fillMaxWidth(),
            enabled = !busy,
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            label = { Text("گذرواژه") }
        )
        if (registerAccount) {
            OutlinedTextField(
                value = displayName,
                onValueChange = { displayName = it },
                modifier = Modifier.fillMaxWidth(),
                enabled = !busy,
                singleLine = true,
                label = { Text("نام نمایشی") }
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(onClick = { authenticate(shouldRegister = false) }, enabled = identity != null && !busy) {
                Text("ورود و فعال‌سازی Connected")
            }
            TextButton(onClick = { registerAccount = !registerAccount }, enabled = !busy) {
                Text(if (registerAccount) "بازگشت به ورود" else "ایجاد حساب")
            }
        }
        if (registerAccount) {
            Button(onClick = { authenticate(shouldRegister = true) }, enabled = identity != null && !busy && displayName.length <= 80) {
                Text("ثبت‌نام و فعال‌سازی")
            }
        }
        if (mode == MobileExecutionMode.CONNECTED && baseUrl.isNotBlank()) {
            Text("مسیرهای ابری اعلام‌شده توسط Core", style = MaterialTheme.typography.labelLarge)
            Text(routeSnapshot.take(900), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text("مدیریت کلید ارائه‌دهنده در Core", style = MaterialTheme.typography.labelLarge)
            supportedProviders.forEach { provider ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    RadioButton(
                        selected = selectedProvider == provider.id,
                        onClick = { selectedProvider = provider.id },
                        enabled = !busy
                    )
                    Text(provider.displayName, style = MaterialTheme.typography.bodySmall)
                }
            }
            OutlinedTextField(
                value = coreApiKey,
                onValueChange = { coreApiKey = it },
                modifier = Modifier.fillMaxWidth(),
                enabled = !busy,
                singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                label = { Text("کلید برای انتقال به Core") }
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(checked = credentialConsent, onCheckedChange = { credentialConsent = it }, enabled = !busy)
                Text("اجازه می‌دهم این کلید به حساب Core ارسال و آنجا نگهداری شود.", style = MaterialTheme.typography.bodySmall)
            }
            Button(onClick = ::saveCoreCredential, enabled = !busy && credentialConsent && coreApiKey.isNotBlank()) {
                Text("انتقال کلید با اجازهٔ من")
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(
                    checked = credentialDeleteConfirmation,
                    onCheckedChange = { credentialDeleteConfirmation = it },
                    enabled = !busy
                )
                Text("حذف اعتبارنامهٔ انتخاب‌شده از Core را تأیید می‌کنم.", style = MaterialTheme.typography.bodySmall)
            }
            TextButton(onClick = ::removeCoreCredential, enabled = !busy && credentialDeleteConfirmation) {
                Text("حذف اعتبارنامه از Core")
            }
        }
        if (status != null) {
            Text(status!!, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (busy) CircularProgressIndicator()
    }
}

@Composable
private fun SkillSettings(container: KiraContainer, identity: LocalIdentity?, selectedCharacter: String) {
    val scope = rememberCoroutineScope()
    val character = CharacterId.fromValue(selectedCharacter)
    val skills = if (character != null) container.characterSkillPreferences.availableSkills(character) else emptyList()
    var enabledSkills by remember(identity, character) { mutableStateOf(emptyMap<String, Boolean>()) }
    var busySkill by remember(identity, character) { mutableStateOf<String?>(null) }
    var status by remember(identity, character) { mutableStateOf<String?>(null) }

    LaunchedEffect(identity, character) {
        val current = identity
        if (current != null && character != null) {
            try {
                enabledSkills = withContext(Dispatchers.IO) {
                    skills.associate { skill ->
                        skill.id to container.characterSkillPreferences.isEnabled(
                            current.accountId, current.deviceId, character, skill.id
                        )
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                status = "بارگذاری وضعیت مهارت‌ها ناموفق بود."
            }
        } else {
            enabledSkills = emptyMap()
        }
    }

    KiraCard {
        Text("مهارت‌های موبایل", style = MaterialTheme.typography.titleMedium)
        Text(
            "مهارت‌ها فقط از قابلیت‌های ثابت و مجاز Android استفاده می‌کنند؛ متن یا کد Skill اجرا نمی‌شود. فعال‌سازی مهارت، مجوز سیستم یا تأیید عملیات حساس را اعطا نمی‌کند.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        if (character == null) {
            Text("شخصیت انتخاب‌شده پشتیبانی نمی‌شود.", color = MaterialTheme.colorScheme.error)
        } else {
            skills.filter { character in it.supportedCharacters }.forEach { skill ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(skill.displayName, style = MaterialTheme.typography.bodyMedium)
                        Text(
                            skill.description +
                                if (skill.requiresUserConfirmation) " تأیید جداگانه لازم است." else "",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    Switch(
                        checked = enabledSkills[skill.id] == true,
                        onCheckedChange = { enabled ->
                            val current = identity ?: return@Switch
                            val activeCharacter = character ?: return@Switch
                            val previous = enabledSkills[skill.id] == true
                            enabledSkills = enabledSkills + (skill.id to enabled)
                            busySkill = skill.id
                            scope.launch {
                                try {
                                    withContext(Dispatchers.IO) {
                                        container.characterSkillPreferences.setEnabled(
                                            current.accountId, current.deviceId, activeCharacter, skill.id, enabled
                                        )
                                    }
                                    status = null
                                } catch (error: CancellationException) {
                                    throw error
                                } catch (_: Exception) {
                                    enabledSkills = enabledSkills + (skill.id to previous)
                                    status = "ذخیرهٔ وضعیت مهارت انجام نشد."
                                } finally {
                                    busySkill = null
                                }
                            }
                        },
                        enabled = identity != null && busySkill == null
                    )
                }
            }
        }
        if (status != null) {
            Text(status!!, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
        }
    }
}

@Composable
private fun VoiceSettings(
    container: KiraContainer,
    identity: LocalIdentity?,
    selectedCharacter: String
) {
    val scope = rememberCoroutineScope()
    val character = CharacterId.fromValue(selectedCharacter) ?: CharacterId.KIRA
    var settings by remember(identity, character) { mutableStateOf(CharacterVoicePreferences()) }
    var loaded by remember(identity, character) { mutableStateOf(false) }
    var status by remember(identity, character) { mutableStateOf<String?>(null) }

    LaunchedEffect(identity, character) {
        val current = identity ?: return@LaunchedEffect
        try {
            settings = withContext(Dispatchers.IO) {
                container.voiceOutputController.preferences(current.accountId, current.deviceId, character)
            }
            loaded = true
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            status = "خواندن تنظیمات صدای شخصیت ناموفق بود."
        }
    }

    fun save(value: CharacterVoicePreferences) {
        val current = identity ?: return
        settings = value
        scope.launch(Dispatchers.IO) {
            try {
                container.voiceOutputController.updatePreferences(
                    current.accountId, current.deviceId, character, value
                )
                status = "تنظیمات صدای ${CharacterCatalog.get(character).displayName} ذخیره شد."
            } catch (_: Exception) {
                status = "ذخیرهٔ تنظیمات صدا ناموفق بود."
            }
        }
    }

    KiraCard {
        Text("صدای شخصیت · ${CharacterCatalog.get(character).displayName}", style = MaterialTheme.typography.titleMedium)
        Text(
            "خروجی از موتور گفتار نصب‌شده روی دستگاه استفاده می‌کند. پخش خودکار به‌صورت پیش‌فرض خاموش است.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("پخش خودکار پاسخ‌ها")
                Text("فقط با فعال‌کردن این گزینه، پاسخ‌های جدید خودکار خوانده می‌شوند.", style = MaterialTheme.typography.bodySmall)
            }
            Switch(
                checked = settings.autoplay,
                onCheckedChange = { save(settings.copy(autoplay = it)) },
                enabled = identity != null && loaded
            )
        }
        Text("زبان گفتار", style = MaterialTheme.typography.labelLarge)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(
                onClick = { save(settings.copy(languageTag = "fa-IR")) },
                enabled = identity != null && loaded
            ) { Text(if (settings.languageTag == "fa-IR") "✓ فارسی" else "فارسی") }
            TextButton(
                onClick = { save(settings.copy(languageTag = "en-US")) },
                enabled = identity != null && loaded
            ) { Text(if (settings.languageTag == "en-US") "✓ English" else "English") }
        }
        Text("سرعت گفتار · ${"%.2f".format(settings.rate)}", style = MaterialTheme.typography.labelLarge)
        Slider(
            value = settings.rate,
            onValueChange = { settings = settings.copy(rate = it) },
            onValueChangeFinished = { save(settings) },
            valueRange = 0.5f..2.0f,
            enabled = identity != null && loaded
        )
        Text("زیر و بمی صدا · ${"%.2f".format(settings.pitch)}", style = MaterialTheme.typography.labelLarge)
        Slider(
            value = settings.pitch,
            onValueChange = { settings = settings.copy(pitch = it) },
            onValueChangeFinished = { save(settings) },
            valueRange = 0.5f..2.0f,
            enabled = identity != null && loaded
        )
        if (status != null) Text(status!!, style = MaterialTheme.typography.bodySmall)
    }
}

@Composable
private fun ProviderSettings(container: KiraContainer, identity: LocalIdentity?) {
    val scope = rememberCoroutineScope()
    val providers = container.providers.supportedProviders()
    var selectedProviderId by remember(identity) { mutableStateOf(providers.firstOrNull()?.id.orEmpty()) }
    var apiKey by remember(identity) { mutableStateOf("") }
    var models by remember(identity) { mutableStateOf(emptyList<String>()) }
    var selectedModel by remember(identity) { mutableStateOf("") }
    var routes by remember(identity) { mutableStateOf(emptyList<ProviderRoute>()) }
    var busy by remember(identity) { mutableStateOf(false) }
    var status by remember(identity) { mutableStateOf<String?>(null) }

    LaunchedEffect(identity) {
        if (identity != null) {
            try {
                routes = container.providers.routes(identity.accountId, identity.deviceId)
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                status = "خواندن مسیرهای ذخیره‌شده ناموفق بود."
            }
        }
    }

    KiraCard {
        Text("مسیرهای رایگان مدل", style = MaterialTheme.typography.titleMedium)
        Text(
            "ارائه‌دهنده را خودت انتخاب کن؛ کلید فقط به همان سرویس فرستاده و با Android Keystore رمزگذاری می‌شود.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        providers.forEach { provider ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                RadioButton(
                    selected = selectedProviderId == provider.id,
                    onClick = {
                        selectedProviderId = provider.id
                        apiKey = ""
                        models = emptyList()
                        selectedModel = ""
                        status = null
                    },
                    enabled = !busy
                )
                Text(provider.displayName, style = MaterialTheme.typography.bodyMedium)
            }
        }
        OutlinedTextField(
            value = apiKey,
            onValueChange = { apiKey = it },
            modifier = Modifier.fillMaxWidth(),
            enabled = identity != null && !busy,
            singleLine = true,
            label = { Text("API Key") },
            visualTransformation = PasswordVisualTransformation()
        )
        Button(
            onClick = {
                val current = identity ?: return@Button
                val providerId = selectedProviderId
                val key = apiKey
                busy = true
                status = null
                scope.launch {
                    try {
                        val dispatched = container.capabilityDispatcher.dispatchFromUserInterface(
                            "kira.android.provider.discover.setup",
                            current.accountId,
                            current.deviceId,
                            inputJson = JSONObject().put("provider_id", providerId).put("api_key", key).toString()
                        )
                        if (!dispatched.success) throw IllegalStateException(dispatched.safeErrorCode ?: "PROVIDER_DISCOVERY_FAILED")
                        models = JSONObject(dispatched.outputJson).getJSONArray("models").let { array ->
                            buildList { for (index in 0 until array.length()) add(array.getString(index)) }
                        }
                        selectedModel = models.firstOrNull().orEmpty()
                        status = if (models.isEmpty()) "مدل رایگان قابل استفاده پیدا نشد." else "مدل‌های رایگان تأیید شدند."
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        status = "بررسی کلید یا دریافت فهرست مدل‌ها ناموفق بود."
                        models = emptyList()
                        selectedModel = ""
                    } finally {
                        busy = false
                    }
                }
            },
            enabled = identity != null && !busy && apiKey.isNotBlank()
        ) { Text(if (busy) "در حال بررسی…" else "بررسی مدل‌های رایگان") }

        if (models.isNotEmpty()) {
            Text("مدل قابل استفاده", style = MaterialTheme.typography.labelLarge)
            models.take(MAX_VISIBLE_MODELS).forEach { model ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    RadioButton(selected = selectedModel == model, onClick = { selectedModel = model }, enabled = !busy)
                    Text(model, style = MaterialTheme.typography.bodySmall)
                }
            }
            Button(
                onClick = {
                    val current = identity ?: return@Button
                    val providerId = selectedProviderId
                    val modelId = selectedModel
                    val key = apiKey
                    busy = true
                    scope.launch {
                        try {
                            val dispatched = container.capabilityDispatcher.dispatchFromUserInterface(
                                "kira.android.provider.connect",
                                current.accountId,
                                current.deviceId,
                                inputJson = JSONObject().put("provider_id", providerId)
                                    .put("model_id", modelId).put("api_key", key).toString()
                            )
                            if (!dispatched.success) throw IllegalStateException(dispatched.safeErrorCode ?: "PROVIDER_CONNECT_FAILED")
                            apiKey = ""
                            routes = container.providers.routes(current.accountId, current.deviceId)
                            status = "مسیر رایگان ذخیره شد."
                        } catch (error: CancellationException) {
                            throw error
                        } catch (_: Exception) {
                            status = "ذخیرهٔ مسیر ناموفق بود؛ مدل یا کلید را بررسی کن."
                        } finally {
                            busy = false
                        }
                    }
                },
                enabled = identity != null && !busy && selectedModel.isNotBlank() && apiKey.isNotBlank()
            ) { Text("اتصال این مدل") }
        }

        if (routes.isNotEmpty()) {
            Text("مسیرهای ثبت‌شده", style = MaterialTheme.typography.labelLarge)
            routes.forEachIndexed { index, route ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(route.providerId + " / " + route.modelId, style = MaterialTheme.typography.bodySmall)
                        Text(
                            if (route.enabled && route.verifiedFree && route.hasKey) "فعال و رایگانِ تأییدشده" else "غیرفعال یا نیازمند بررسی",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    Switch(
                        checked = route.enabled,
                        onCheckedChange = { enabled ->
                            val current = identity ?: return@Switch
                            busy = true
                            scope.launch {
                                try {
                                    val dispatched = container.capabilityDispatcher.dispatchFromUserInterface(
                                        "kira.android.provider.route.enabled", current.accountId, current.deviceId,
                                        inputJson = JSONObject().put("provider_id", route.providerId)
                                            .put("enabled", enabled).toString()
                                    )
                                    if (!dispatched.success) throw IllegalStateException(dispatched.safeErrorCode ?: "PROVIDER_ROUTE_UPDATE_FAILED")
                                    routes = container.providers.routes(current.accountId, current.deviceId)
                                } catch (error: CancellationException) {
                                    throw error
                                } catch (_: Exception) {
                                    status = "تغییر وضعیت مسیر انجام نشد."
                                } finally { busy = false }
                            }
                        },
                        enabled = identity != null && !busy && route.hasKey && (route.verifiedFree || route.enabled)
                    )
                    TextButton(
                        onClick = {
                            val current = identity ?: return@TextButton
                            busy = true
                            scope.launch {
                                try {
                                    val dispatched = container.capabilityDispatcher.dispatchFromUserInterface(
                                        "kira.android.provider.route.move", current.accountId, current.deviceId,
                                        inputJson = JSONObject().put("provider_id", route.providerId).put("delta", -1).toString()
                                    )
                                    if (!dispatched.success) throw IllegalStateException(dispatched.safeErrorCode ?: "PROVIDER_ROUTE_MOVE_FAILED")
                                    routes = container.providers.routes(current.accountId, current.deviceId)
                                } catch (error: CancellationException) {
                                    throw error
                                } catch (_: Exception) {
                                    status = "تغییر اولویت مسیر انجام نشد."
                                } finally { busy = false }
                            }
                        },
                        enabled = identity != null && !busy && index > 0
                    ) { Text("↑") }
                    TextButton(
                        onClick = {
                            val current = identity ?: return@TextButton
                            busy = true
                            scope.launch {
                                try {
                                    val dispatched = container.capabilityDispatcher.dispatchFromUserInterface(
                                        "kira.android.provider.route.move", current.accountId, current.deviceId,
                                        inputJson = JSONObject().put("provider_id", route.providerId).put("delta", 1).toString()
                                    )
                                    if (!dispatched.success) throw IllegalStateException(dispatched.safeErrorCode ?: "PROVIDER_ROUTE_MOVE_FAILED")
                                    routes = container.providers.routes(current.accountId, current.deviceId)
                                } catch (error: CancellationException) {
                                    throw error
                                } catch (_: Exception) {
                                    status = "تغییر اولویت مسیر انجام نشد."
                                } finally { busy = false }
                            }
                        },
                        enabled = identity != null && !busy && index < routes.lastIndex
                    ) { Text("↓") }
                }
            }
        }
        if (status != null) {
            Text(status!!, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (identity == null) {
            Text("تا آماده‌شدن شناسهٔ محلی، تنظیم مسیر غیرفعال است.", style = MaterialTheme.typography.bodySmall)
        }
    }
}

private fun formatVoiceDuration(milliseconds: Long): String {
    val totalSeconds = milliseconds / 1_000L
    val minutes = totalSeconds / 60L
    val seconds = totalSeconds % 60L
    return "%d:%02d".format(minutes, seconds)
}

private const val MAX_VISIBLE_MODELS = 20
private const val MAX_DOCUMENT_PREVIEW_CHARS = 600
private const val MAX_DOCUMENT_MESSAGE_CHARS = 12_000
private const val MAX_CONNECTED_CONVERSATION_PAGE_SIZE = 200
private const val MAX_CONNECTED_MESSAGE_PAGE_SIZE = 250
private val ACCEPTED_DOCUMENT_MIME_TYPES = arrayOf("text/plain", "text/markdown", "text/csv", "application/json")
private const val CORE_BASE_URL_KEY = "core.base_url"
private const val EXECUTION_MODE_KEY = "execution_mode"

private const val SELECTED_CHARACTER_KEY = "selected_character"
