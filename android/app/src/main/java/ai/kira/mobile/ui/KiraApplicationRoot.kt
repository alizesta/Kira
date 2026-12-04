package ai.kira.mobile.ui

import android.Manifest
import android.content.pm.PackageManager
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
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Slider
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import ai.kira.mobile.application.chat.ChatTurnEvent
import ai.kira.mobile.domain.model.ChatMessageRecord
import ai.kira.mobile.domain.model.ConversationSummary
import ai.kira.mobile.domain.model.MessageRole
import ai.kira.mobile.domain.model.ModelGatewayException
import ai.kira.mobile.domain.model.ModelFailureKind
import ai.kira.mobile.domain.model.ProviderRoute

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
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import ai.kira.mobile.application.KiraContainer
import ai.kira.mobile.domain.model.CharacterCatalog
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.ui.components.KiraCard
import ai.kira.mobile.ui.theme.KiraPalette
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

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
    val voiceOutputController = container.voiceOutputController
    val playbackState by voiceOutputController.state.collectAsState()
    val context = LocalContext.current
    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) voiceController.start() else voiceController.permissionDenied()
    }
    var conversation by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf<ConversationSummary?>(null) }
    var messages by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf(emptyList<ChatMessageRecord>()) }
    var input by rememberSaveable(identity?.accountId?.value, identity?.deviceId?.value, characterId) { mutableStateOf("") }
    var draftResponse by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf("") }
    var sending by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf(false) }
    var loadingHistory by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf(true) }
    var lastRoute by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf("") }
    var errorText by remember(identity?.accountId, identity?.deviceId, characterId) { mutableStateOf<String?>(null) }

    DisposableEffect(voiceController, voiceOutputController) {
        onDispose {
            voiceController.stop()
            voiceOutputController.stop()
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

    LaunchedEffect(container, identity?.accountId, identity?.deviceId, character) {
        if (identity == null) {
            loadingHistory = false
            return@LaunchedEffect
        }
        loadingHistory = true
        try {
            val snapshot = container.chatInteractor.openLatest(character)
            conversation = snapshot?.conversation
            messages = snapshot?.messages.orEmpty()
            lastRoute = messages.lastOrNull { it.role == MessageRole.ASSISTANT }?.route.orEmpty()
            errorText = null
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            errorText = "بارگذاری گفت‌وگوهای ذخیره‌شده ناموفق بود."
        } finally {
            loadingHistory = false
        }
    }

    fun sendMessage() {
        val text = input.trim()
        if (text.isEmpty() || sending || identity == null) return
        input = ""
        sending = true
        draftResponse = ""
        errorText = null
        scope.launch {
            try {
                container.chatInteractor.send(character, conversation, text).collect { event ->
                    when (event) {
                        is ChatTurnEvent.Started -> {
                            conversation = event.conversation
                            messages = messages + event.userMessage
                        }
                        is ChatTurnEvent.Delta -> draftResponse += event.text
                        is ChatTurnEvent.Completed -> {
                            messages = messages + event.assistantMessage
                            draftResponse = ""
                            lastRoute = event.providerId + "/" + event.modelId
                            val currentIdentity = identity
                            val shouldAutoplay = withContext(Dispatchers.IO) {
                                currentIdentity != null && voiceOutputController.preferences(
                                    currentIdentity.accountId, currentIdentity.deviceId, character
                                ).autoplay
                            }
                            if (shouldAutoplay && currentIdentity != null) {
                                withContext(Dispatchers.IO) {
                                    voiceOutputController.speak(
                                        currentIdentity.accountId, currentIdentity.deviceId,
                                        character, event.assistantMessage.content
                                    )
                                }
                            }
                        }
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                errorText = chatErrorMessage(error)
            } finally {
                sending = false
            }
        }
    }

    Column(
        Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Text(profile.displayName, style = MaterialTheme.typography.headlineMedium)
        if (lastRoute.isNotBlank()) {
            Text("مسیر فعال: " + lastRoute, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        LazyColumn(
            modifier = Modifier.weight(1f).fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            if (loadingHistory) {
                item { Text("در حال بارگذاری گفت‌وگو…", color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            items(messages, key = { it.messageId.value }) { message ->
                MessageBubble(message) {
                    identity?.let { currentIdentity ->
                        scope.launch(Dispatchers.IO) {
                            voiceOutputController.speak(
                                currentIdentity.accountId, currentIdentity.deviceId,
                                message.characterId, message.content
                            )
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
        if (errorText != null) {
            Text(errorText!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        }
        when (val playback = playbackState) {
            SpeechPlaybackState.Initializing -> Text("در حال آماده‌سازی صدای دستگاه…", style = MaterialTheme.typography.labelSmall)
            SpeechPlaybackState.Playing -> Row(verticalAlignment = Alignment.CenterVertically) {
                Text("در حال پخش پاسخ", style = MaterialTheme.typography.labelMedium)
                TextButton(onClick = voiceOutputController::stop) { Text("توقف پخش") }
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
            OutlinedTextField(
                modifier = Modifier.weight(1f),
                value = input,
                onValueChange = { input = it },
                enabled = !sending,
                placeholder = { Text("پیامت رو بنویس…") },
                maxLines = 4
            )
            Button(
                onClick = {
                    if (voiceState is VoiceInputState.Recording) {
                        voiceController.stop()
                    } else if (
                        ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
                        PackageManager.PERMISSION_GRANTED
                    ) {
                        voiceController.start()
                    } else {
                        permissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
                    }
                },
                enabled = identity != null && !sending && voiceModelDownloaded &&
                    voiceState !is VoiceInputState.Processing && voiceState !is VoiceInputState.Downloading
            ) {
                Text(if (voiceState is VoiceInputState.Recording) "توقف" else "میکروفون")
            }
            Button(onClick = ::sendMessage, enabled = identity != null && !sending && input.isNotBlank()) {
                if (sending) CircularProgressIndicator()
                else Text("ارسال")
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
        ProviderSettings(container, identity)
        VoiceSettings(container, identity, selectedCharacter)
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
                        models = container.providers.discoverModels(current.accountId, current.deviceId, providerId, key)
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
                            container.providers.connect(current.accountId, current.deviceId, providerId, modelId, key)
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
                                    container.providers.setEnabled(current.accountId, current.deviceId, route.providerId, enabled)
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
                                    container.providers.move(current.accountId, current.deviceId, route.providerId, -1)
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
                                    container.providers.move(current.accountId, current.deviceId, route.providerId, 1)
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

private const val SELECTED_CHARACTER_KEY = "selected_character"
