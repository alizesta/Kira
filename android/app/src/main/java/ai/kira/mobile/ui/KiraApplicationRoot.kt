package ai.kira.mobile.ui

import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import ai.kira.mobile.application.chat.ChatTurnEvent
import ai.kira.mobile.domain.model.ChatMessageRecord
import ai.kira.mobile.domain.model.ConversationSummary
import ai.kira.mobile.domain.model.MessageRole
import ai.kira.mobile.domain.model.ModelGatewayException
import ai.kira.mobile.domain.model.ModelFailureKind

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
                AppDestination.CHAT -> ChatLanding(container, selectedCharacter)
                AppDestination.CHARACTERS -> CharacterPicker(
                    selectedCharacter,
                    canChange = localIdentity != null,
                    onSelect = { selectedCharacter = it.value }
                )
                AppDestination.SETTINGS -> SettingsLanding(
                    container.appContext.packageName,
                    identityLoaded,
                    storageError
                )
            }
        }
    }
}

@Composable
private fun ChatLanding(container: KiraContainer, characterId: String) {
    val character = CharacterId.fromValue(characterId) ?: CharacterId.KIRA
    val profile = CharacterCatalog.get(character)
    val scope = rememberCoroutineScope()
    var conversation by remember(characterId) { mutableStateOf<ConversationSummary?>(null) }
    var messages by remember(characterId) { mutableStateOf(emptyList<ChatMessageRecord>()) }
    var input by rememberSaveable(characterId) { mutableStateOf("") }
    var draftResponse by remember(characterId) { mutableStateOf("") }
    var sending by remember(characterId) { mutableStateOf(false) }
    var loadingHistory by remember(characterId) { mutableStateOf(true) }
    var lastRoute by remember(characterId) { mutableStateOf("") }
    var errorText by remember(characterId) { mutableStateOf<String?>(null) }

    LaunchedEffect(container, character) {
        loadingHistory = true
        try {
            val snapshot = container.chatInteractor.openLatest(character)
            conversation = snapshot?.conversation
            messages = snapshot?.messages.orEmpty()
            lastRoute = messages.lastOrNull { it.role == MessageRole.ASSISTANT }?.route.orEmpty()
            errorText = null
        } catch (_: Exception) {
            errorText = "بارگذاری گفت‌وگوهای ذخیره‌شده ناموفق بود."
        } finally {
            loadingHistory = false
        }
    }

    fun sendMessage() {
        val text = input.trim()
        if (text.isEmpty() || sending) return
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
                        }
                    }
                }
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
                MessageBubble(message)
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
            Button(onClick = ::sendMessage, enabled = !sending && input.isNotBlank()) {
                if (sending) CircularProgressIndicator()
                else Text("ارسال")
            }
        }
    }
}

@Composable
private fun MessageBubble(message: ChatMessageRecord) {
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
            Text(message.content, Modifier.padding(12.dp), color = MaterialTheme.colorScheme.onSurface)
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
        ModelFailureKind.RATE_LIMITED -> "سهمیهٔ مسیر فعلی تمام شده؛ مسیر رایگان بعدی بررسی شد."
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
private fun SettingsLanding(packageName: String, identityLoaded: Boolean, storageError: String?) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("تنظیمات", style = MaterialTheme.typography.headlineMedium)
        KiraCard {
            Text("هستهٔ اندروید", style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.height(6.dp))
            Text("پوسته و Composition Root راه‌اندازی شده‌اند؛ اتصال Core و Provider هنوز پیکربندی نشده است.")
            Spacer(Modifier.height(8.dp))
            Text(
                storageError ?: if (identityLoaded) "ذخیره‌سازی محلی آماده است." else "در حال آماده‌سازی ذخیره‌سازی محلی…",
                style = MaterialTheme.typography.bodySmall,
                color = if (storageError == null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error
            )
            Spacer(Modifier.height(8.dp))
            Text(packageName, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

private const val SELECTED_CHARACTER_KEY = "selected_character"
