package ai.kira.mobile.application

import android.content.Context
import android.content.Intent
import ai.kira.mobile.BuildConfig
import android.os.Build
import android.net.Uri
import java.io.File
import ai.kira.mobile.data.local.AndroidKeyStoreSecretVault
import ai.kira.mobile.platform.notifications.NotificationCapabilityPreferences
import org.json.JSONObject
import org.json.JSONArray
import ai.kira.mobile.data.local.KiraLocalDatabase
import ai.kira.mobile.data.remote.OkHttpCoreJsonTransport
import ai.kira.mobile.data.local.SqliteChatOutboxRepository
import ai.kira.mobile.data.local.AndroidKeyStoreCoreSessionStore
import ai.kira.mobile.data.local.SqliteCharacterPreferencesRepository
import ai.kira.mobile.data.local.SqliteConversationRepository
import ai.kira.mobile.data.local.SqliteLocalIdentityRepository
import ai.kira.mobile.data.local.SqliteLocalMemoryRepository
import ai.kira.mobile.data.local.SqliteLocalPreferencesRepository
import ai.kira.mobile.data.local.SqliteSharedDocumentCache
import ai.kira.mobile.data.local.SqliteCoreAccountSettingsCache
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import ai.kira.mobile.domain.repository.ConversationRepository
import ai.kira.mobile.domain.repository.ChatOutboxRepository
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.ConversationId
import ai.kira.mobile.domain.model.SessionId
import ai.kira.mobile.domain.model.LocalMemoryKind
import ai.kira.mobile.domain.model.NewLocalMemory
import ai.kira.mobile.domain.model.ChatOutboxRecovery
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import ai.kira.mobile.domain.repository.LocalMemoryRepository
import ai.kira.mobile.domain.repository.LocalPreferencesRepository
import ai.kira.mobile.domain.repository.SharedDocumentCache
import ai.kira.mobile.domain.repository.CoreAccountRepository
import ai.kira.mobile.domain.repository.CoreAccountDataRepository
import ai.kira.mobile.domain.repository.CoreAccountSettingsCache
import ai.kira.mobile.application.CoreAccountLifecycleCoordinator
import ai.kira.mobile.application.sync.CoreRevisionSyncCoordinator
import ai.kira.mobile.application.sync.CoreAccountSettingsSyncCoordinator
import ai.kira.mobile.application.sync.CoreRevisionedApi
import ai.kira.mobile.application.sync.CoreRevisionedDataSourceAdapter
import ai.kira.mobile.data.local.SqliteProviderRepository
import ai.kira.mobile.data.remote.ProviderDiscoveryRemoteDataSource
import ai.kira.mobile.data.remote.HttpCoreAccountRepository
import ai.kira.mobile.data.remote.HttpCoreAccountDataRepository
import ai.kira.mobile.data.remote.HttpCoreRevisionedApi
import ai.kira.mobile.application.provider.ProviderApplicationService
import ai.kira.mobile.application.skills.CharacterSkillPreferencesService
import ai.kira.mobile.application.skills.SkillExecutionService
import ai.kira.mobile.application.skills.SkillCapabilityGateway
import ai.kira.mobile.application.chat.ChatInteractor
import ai.kira.mobile.application.chat.ChatContextComposer
import ai.kira.mobile.application.chat.CharacterContextResolver
import ai.kira.mobile.application.voice.ShenavaOfflineSpeechInteractor
import ai.kira.mobile.application.voice.AndroidVoiceInputController
import ai.kira.mobile.application.voice.AndroidVoiceOutputController
import ai.kira.mobile.application.voice.VoiceInputState
import ai.kira.mobile.data.voice.SherpaShenavaOfflineSpeechRepository
import ai.kira.mobile.domain.repository.ProviderRepository
import ai.kira.mobile.domain.repository.ModelGateway
import ai.kira.mobile.data.remote.OkHttpProviderTransport
import ai.kira.mobile.application.routing.RoutedModelGateway
import ai.kira.mobile.platform.documents.AndroidDocumentReader
import ai.kira.mobile.platform.screen.KiraScreenCaptureService
import ai.kira.mobile.platform.overlay.KiraFloatingAssistantService
import ai.kira.mobile.platform.camera.CameraCaptureActivity
import ai.kira.mobile.platform.screen.ScreenContextFrameBus
import ai.kira.mobile.platform.rust.RustDomainRepository
import kotlinx.coroutines.Job

/** Single process-level dependency composition root. Database opening remains lazy. */
class KiraContainer(context: Context) {
    val appContext: Context = context.applicationContext
    private val activeChatJobs = ActiveJobRegistry()
    val documentReader: AndroidDocumentReader by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        AndroidDocumentReader(appContext.contentResolver)
    }
    private val localDatabase: KiraLocalDatabase by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        KiraLocalDatabase(appContext)
    }
    val localIdentityRepository: LocalIdentityRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteLocalIdentityRepository(localDatabase)
    }
    val characterPreferencesRepository: CharacterPreferencesRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteCharacterPreferencesRepository(localDatabase)
    }
    val localPreferencesRepository: LocalPreferencesRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteLocalPreferencesRepository(localDatabase)
    }
    val localMemoryRepository: LocalMemoryRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteLocalMemoryRepository(localDatabase)
    }
    val rustDomainRepository: RustDomainRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        RustDomainRepository(appContext.filesDir)
    }
    val sharedDocumentCache: SharedDocumentCache by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteSharedDocumentCache(localDatabase)
    }
    val coreAccountSettingsCache: CoreAccountSettingsCache by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteCoreAccountSettingsCache(localDatabase)
    }
    fun coreAccountDataRepository(baseUrl: String): CoreAccountDataRepository {
        val tokenStore = AndroidKeyStoreCoreSessionStore(appContext)
        return HttpCoreAccountDataRepository(baseUrl = baseUrl, accessToken = tokenStore::accessToken)
    }
    fun coreAccountSettingsSync(baseUrl: String): CoreAccountSettingsSyncCoordinator =
        CoreAccountSettingsSyncCoordinator(coreAccountDataRepository(baseUrl), coreAccountSettingsCache)
    fun coreRevisionSync(api: CoreRevisionedApi): CoreRevisionSyncCoordinator =
        CoreRevisionSyncCoordinator(CoreRevisionedDataSourceAdapter(api), sharedDocumentCache)
    fun coreRevisionSync(baseUrl: String): CoreRevisionSyncCoordinator {
        val tokenStore = AndroidKeyStoreCoreSessionStore(appContext)
        val transport = OkHttpCoreJsonTransport(baseUrl, tokenStore::accessToken)
        return CoreRevisionSyncCoordinator(
            CoreRevisionedDataSourceAdapter(HttpCoreRevisionedApi(transport)),
            sharedDocumentCache
        )
    }
    fun coreAccountLifecycle(baseUrl: String): CoreAccountLifecycleCoordinator =
        CoreAccountLifecycleCoordinator(
            accounts = coreAccountRepository(baseUrl),
            identity = localIdentityRepository,
            settingsCache = coreAccountSettingsCache,
            sharedDocuments = sharedDocumentCache
        )

    fun coreAccountRepository(baseUrl: String): CoreAccountRepository =
        HttpCoreAccountRepository(
            baseUrl = baseUrl,
            tokenStore = AndroidKeyStoreCoreSessionStore(appContext),
            identity = localIdentityRepository,
            deviceName = { Build.MODEL?.takeIf { it.isNotBlank() } ?: "Android device" },
            appVersion = {
                runCatching {
                    appContext.packageManager.getPackageInfo(appContext.packageName, 0).versionName
                }.getOrNull()?.takeIf { it.isNotBlank() } ?: "unknown"
            }
        )
    val conversationRepository: ConversationRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteConversationRepository(localDatabase)
    }
    val chatOutboxRepository: ChatOutboxRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteChatOutboxRepository(localDatabase)
    }
    val localDataPortability: LocalDataPortabilityService by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        LocalDataPortabilityService(localDatabase)
    }

    /** Installation-local erasure; remote Core account data is never touched. */
    fun trackActiveChatJob(job: Job): Boolean = activeChatJobs.track(job)

    suspend fun cancelActiveChatJobs() = activeChatJobs.cancelAndJoinAll()

    suspend fun eraseAllLocalData() {
        OkHttpCoreJsonTransport.beginLocalDataErasure()
        cancelActiveChatJobs()
        discardVoiceInputIfInitialized()
        stopVoiceOutputIfInitialized()
        ScreenContextFrameBus.clearForErasure()
        KiraScreenCaptureService.erase(appContext)
        KiraFloatingAssistantService.stop(appContext)
        NotificationCapabilityPreferences.clear(appContext)
        rustDomainRepository.closeAll()

        listOfNotNull(
            appContext.filesDir,
            appContext.cacheDir,
            appContext.codeCacheDir,
            appContext.noBackupFilesDir,
            appContext.externalCacheDir
        ).distinctBy { it.canonicalPath }.forEach(::erasePrivateDirectoryContents)

        AndroidKeyStoreSecretVault().deleteAllKeys()
        AndroidKeyStoreCoreSessionStore(appContext).erase()
        localDatabase.eraseAllLocalData()
    }

    private fun erasePrivateDirectoryContents(directory: File) {
        if (!directory.exists()) return
        val root = directory.canonicalFile
        check(root.isDirectory) { "App-private storage directory is unavailable." }
        val children = root.listFiles()
            ?: throw IllegalStateException("App-private storage contents could not be listed.")
        children.forEach { child -> erasePrivateEntry(child, root) }
    }

    private fun erasePrivateEntry(entry: File, root: File) {
        check(!java.nio.file.Files.isSymbolicLink(entry.toPath())) {
            "Refusing to follow a symbolic link during local data erasure."
        }
        val canonicalEntry = entry.canonicalFile.toPath()
        check(canonicalEntry.startsWith(root.toPath()) && canonicalEntry != root.toPath()) {
            "App-private file escaped its storage directory."
        }
        if (entry.isDirectory) {
            val nested = entry.listFiles()
                ?: throw IllegalStateException("App-private directory contents could not be listed.")
            nested.forEach { child -> erasePrivateEntry(child, root) }
        }
        if (!entry.delete()) {
            throw IllegalStateException("App-private files could not be completely deleted; retry erasure.")
        }
    }
    val characterSkillPreferences: CharacterSkillPreferencesService by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        CharacterSkillPreferencesService(characterPreferencesRepository)
    }
    val skillExecutionService: SkillExecutionService by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SkillExecutionService(characterSkillPreferences, SkillCapabilityGateway { capabilityId, accountId, deviceId, characterId, inputJson, token ->
            capabilityDispatcher.dispatchFromSkill(
                capabilityId, accountId, deviceId, characterId, inputJson, token
            )
        })
    }
    val capabilityDispatcher: AndroidCapabilityDispatcher by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        AndroidCapabilityDispatcher(appContext, localIdentityRepository, characterPreferencesRepository).apply {
            registerHandler("kira.android.chat.history") { input, invocation ->
                val character = invocation.characterId
                    ?: throw IllegalArgumentException("Character scope is required for chat history.")
                val records = conversationRepository.messages(
                    invocation.accountId, invocation.deviceId, character,
                    ConversationId(input.getString("conversation_id")), input.getInt("limit")
                )
                val items = JSONArray()
                records.forEach { record ->
                    items.put(JSONObject()
                        .put("message_id", record.messageId.value)
                        .put("turn_id", record.turnId)
                        .put("role", record.role.storageValue)
                        .put("content", record.content)
                        .put("route", record.route)
                        .put("sequence", record.sequence)
                        .put("created_at", record.createdAtMillis))
                }
                JSONObject().put("messages", items)
            }
            registerHandler("kira.android.memory.read") { input, invocation ->
                val character = invocation.characterId
                    ?: throw IllegalArgumentException("Character scope is required for memory access.")
                val entries = localMemoryRepository.active(
                    invocation.accountId, invocation.deviceId, character,
                    SessionId(input.getString("session_id")), System.currentTimeMillis(),
                    input.getInt("limit")
                )
                val items = JSONArray()
                entries.forEach { memory ->
                    items.put(JSONObject()
                        .put("memory_id", memory.memoryId)
                        .put("kind", memory.kind.name)
                        .put("content", memory.content)
                        .put("created_at", memory.createdAtMillis)
                        .put("expires_at", memory.expiresAtMillis ?: JSONObject.NULL))
                }
                JSONObject().put("memories", items)
            }
            registerHandler("kira.android.memory.write") { input, invocation ->
                val character = invocation.characterId
                    ?: throw IllegalArgumentException("Character scope is required for memory writes.")
                val kind = runCatching { LocalMemoryKind.valueOf(input.getString("kind")) }
                    .getOrElse { throw IllegalArgumentException("Unsupported local memory kind.") }
                val sessionId = input.optString("session_id").takeIf { it.isNotBlank() }?.let(::SessionId)
                val now = System.currentTimeMillis().coerceAtLeast(0L)
                val expiresAt = when (kind) {
                    LocalMemoryKind.LONG_TERM -> {
                        require(sessionId == null && !input.has("ttl_millis")) {
                            "Long-term memory cannot be session-scoped or expire."
                        }
                        null
                    }
                    LocalMemoryKind.SESSION -> {
                        require(sessionId != null) { "Session memory requires an active session ID." }
                        val ttl = if (input.has("ttl_millis")) input.getLong("ttl_millis") else DEFAULT_SESSION_MEMORY_TTL
                        require(ttl in MIN_SESSION_MEMORY_TTL..MAX_SESSION_MEMORY_TTL)
                        Math.addExact(now, ttl)
                    }
                }
                val stored = localMemoryRepository.put(NewLocalMemory(
                    invocation.accountId, invocation.deviceId, character, kind,
                    sessionId, input.getString("content"), now, expiresAt
                ))
                var semanticIndexed = false
                if (kind == LocalMemoryKind.LONG_TERM) {
                    val content = stored.content
                    var excerptEnd = minOf(content.length, 200)
                    if (excerptEnd > 0 && excerptEnd < content.length &&
                        Character.isHighSurrogate(content[excerptEnd - 1]) &&
                        Character.isLowSurrogate(content[excerptEnd])
                    ) {
                        excerptEnd--
                    }
                    val excerpt = content.substring(0, excerptEnd).trim()
                    if (excerpt.isNotEmpty()) {
                        semanticIndexed = try {
                            kotlinx.coroutines.withTimeoutOrNull(5_000L) {
                                rustDomainRepository.remember(
                                    invocation.accountId,
                                    invocation.deviceId,
                                    character,
                                    "memory-" + stored.memoryId,
                                    excerpt
                                )
                                true
                            } ?: false
                        } catch (cancelled: kotlinx.coroutines.CancellationException) {
                            throw cancelled
                        } catch (_: Exception) {
                            false
                        } catch (_: LinkageError) {
                            false
                        }
                    }
                }
                JSONObject()
                    .put("memory_id", stored.memoryId)
                    .put("kind", stored.kind.name)
                    .put("created_at", stored.createdAtMillis)
                    .put("semantic_indexed", semanticIndexed)
            }
            registerHandler("kira.android.provider.discover") { input, invocation ->
                val models = providers.refresh(
                    invocation.accountId, invocation.deviceId, input.getString("provider_id")
                )
                JSONObject().put("models", JSONArray(models))
            }
            registerHandler("kira.android.provider.discover.setup") { input, invocation ->
                val models = providers.discoverModels(
                    invocation.accountId, invocation.deviceId,
                    input.getString("provider_id"), input.getString("api_key")
                )
                JSONObject().put("models", JSONArray(models))
            }
            registerHandler("kira.android.provider.connect") { input, invocation ->
                val route = providers.connect(
                    invocation.accountId, invocation.deviceId,
                    input.getString("provider_id"), input.getString("model_id"), input.getString("api_key")
                )
                JSONObject()
                    .put("provider_id", route.providerId)
                    .put("model_id", route.modelId)
                    .put("enabled", route.enabled)
                    .put("priority", route.priority)
                    .put("has_key", route.hasKey)
            }
            registerHandler("kira.android.provider.route.enabled") { input, invocation ->
                providers.setEnabled(
                    invocation.accountId, invocation.deviceId,
                    input.getString("provider_id"), input.getBoolean("enabled")
                )
                JSONObject().put("accepted", true)
            }
            registerHandler("kira.android.provider.route.move") { input, invocation ->
                providers.move(
                    invocation.accountId, invocation.deviceId,
                    input.getString("provider_id"), input.getInt("delta")
                )
                JSONObject().put("accepted", true)
            }
            registerHandler("kira.android.voice.capture.start") { _, _ ->
                voiceInputController.start()
                if (voiceInputController.state.value !is VoiceInputState.Recording) {
                    throw IllegalStateException("Voice capture did not enter the recording state.")
                }
                JSONObject().put("accepted", true)
            }
            registerHandler("kira.android.voice.capture.stop") { _, _ ->
                voiceInputController.stop()
                JSONObject().put("accepted", true)
            }
            registerHandler("kira.android.voice.speak.stop") { _, _ ->
                voiceOutputController.stop()
                JSONObject().put("accepted", true)
            }
            registerHandler("kira.android.voice.speak") { input, invocation ->
                val character = invocation.characterId
                    ?: throw IllegalArgumentException("Character scope is required for speech output.")
                voiceOutputController.speak(
                    invocation.accountId, invocation.deviceId, character, input.getString("text")
                )
                JSONObject().put("accepted", true)
            }
            registerHandler("kira.android.document.read") { input, _ ->
                val document = documentReader.read(Uri.parse(input.getString("uri")))
                JSONObject()
                    .put("display_name", document.displayName)
                    .put("mime_type", document.mimeType)
                    .put("byte_count", document.byteCount)
                    .put("text", document.text)
            }
            registerHandler("kira.android.screen.capture.start") { input, invocation ->
                if (!BuildConfig.KIRA_ENABLE_SCREEN_CONTEXT) {
                    throw SecurityException("Screen context is disabled by this build.")
                }
                val consent = capabilityDispatcher.consumeScreenCaptureConsent(input, invocation)
                    ?: throw SecurityException("Screen capture consent is missing, expired or already used.")
                KiraScreenCaptureService.start(appContext, consent.resultCode, consent.resultData)
                JSONObject().put("accepted", true)
            }
            registerHandler("kira.android.screen.capture.stop") { _, _ ->
                KiraScreenCaptureService.stop(appContext)
                JSONObject().put("accepted", true)
            }
            registerHandler("kira.android.camera.capture") { _, _ ->
                val intent = Intent(appContext, CameraCaptureActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                appContext.startActivity(intent)
                JSONObject().put("launched", true).put("capture_mode", "system_thumbnail")
            }
            requireCompleteHandlerRegistry()
        }
    }

    private val recoveredOutboxScopes = mutableSetOf<String>()

    /** Recovery runs once per install for this process; later screens only read unresolved entries. */
    @Synchronized
    fun recoverInterruptedChatOutbox(accountId: AccountId, deviceId: DeviceId): ChatOutboxRecovery {
        val scope = accountId.value + ":" + deviceId.value
        if (scope in recoveredOutboxScopes) {
            return ChatOutboxRecovery(0, 0, emptyList())
        }
        // Mark complete only after SQLite recovery commits; a failed attempt remains retryable.
        val recovered = chatOutboxRepository.recoverInterrupted(accountId, deviceId)
        recoveredOutboxScopes += scope
        return recovered
    }
    private val providerRepository: ProviderRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SqliteProviderRepository(localDatabase)
    }
    private val providerDiscovery: ProviderDiscoveryRemoteDataSource by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        ProviderDiscoveryRemoteDataSource()
    }
    val providers: ProviderApplicationService by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        ProviderApplicationService(providerRepository, providerDiscovery)
    }
    val modelGateway: ModelGateway by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        RoutedModelGateway(providerRepository, OkHttpProviderTransport())
    }
    val chatContextComposer: ChatContextComposer by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        ChatContextComposer(
            conversationRepository,
            localMemory = localMemoryRepository,
            skillPreferences = characterSkillPreferences
        )
    }
    val characterContextResolver: CharacterContextResolver by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        CharacterContextResolver(characterPreferencesRepository, sharedDocumentCache)
    }
    private val shenavaOfflineSpeechRepository by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        SherpaShenavaOfflineSpeechRepository(appContext)
    }
    val shenavaOfflineSpeechInteractor: ShenavaOfflineSpeechInteractor by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        ShenavaOfflineSpeechInteractor(shenavaOfflineSpeechRepository)
    }
    private val voiceInputControllerDelegate = lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        AndroidVoiceInputController(appContext, shenavaOfflineSpeechRepository)
    }
    val voiceInputController: AndroidVoiceInputController get() = voiceInputControllerDelegate.value
    suspend fun discardVoiceInputIfInitialized() {
        if (voiceInputControllerDelegate.isInitialized()) {
            voiceInputControllerDelegate.value.cancelAndDiscard()
        }
    }

    fun stopVoiceInputIfInitialized() {
        if (voiceInputControllerDelegate.isInitialized()) voiceInputControllerDelegate.value.stop()
    }
    fun shutdownVoiceInputIfInitialized() {
        if (voiceInputControllerDelegate.isInitialized()) voiceInputControllerDelegate.value.dispose()
    }
    private val voiceOutputControllerDelegate = lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        AndroidVoiceOutputController(appContext, characterPreferencesRepository)
    }
    val voiceOutputController: AndroidVoiceOutputController get() = voiceOutputControllerDelegate.value
    fun stopVoiceOutputIfInitialized() {
        if (voiceOutputControllerDelegate.isInitialized()) voiceOutputControllerDelegate.value.stop()
    }
    fun shutdownVoiceOutputIfInitialized() {
        if (voiceOutputControllerDelegate.isInitialized()) voiceOutputControllerDelegate.value.shutdown()
    }
    private companion object {
        const val MIN_SESSION_MEMORY_TTL = 60_000L
        const val DEFAULT_SESSION_MEMORY_TTL = 86_400_000L
        const val MAX_SESSION_MEMORY_TTL = 604_800_000L
    }

    val chatInteractor: ChatInteractor by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        ChatInteractor(
            localIdentityRepository,
            conversationRepository,
            chatContextComposer,
            modelGateway,
            characterContextResolver,
            rustDomainRepository
        )
    }
}
