package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.model.ProviderRoute

enum class DeviceModeCapabilityAvailability {
    AVAILABLE_LOCAL,
    AVAILABLE_WITH_NETWORK,
    NOT_AVAILABLE
}

data class DeviceModeCapabilityDescriptor(
    val id: String,
    val availability: DeviceModeCapabilityAvailability,
    val boundary: String
)

/** Explicit contract and guard for the install-local Android execution path. */
object DeviceModeCapabilityBoundary {
    private const val LOCAL_ACCOUNT_PREFIX = "local:"

    val capabilities: List<DeviceModeCapabilityDescriptor> = listOf(
        DeviceModeCapabilityDescriptor("text_chat", DeviceModeCapabilityAvailability.AVAILABLE_WITH_NETWORK,
            "Direct network to a provider route configured for this Android install."),
        DeviceModeCapabilityDescriptor("provider_discovery", DeviceModeCapabilityAvailability.AVAILABLE_WITH_NETWORK,
            "Queries the selected supported provider catalog directly from this device."),
        DeviceModeCapabilityDescriptor("device_provider_credentials", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "AES-GCM encrypted by Android Keystore and scoped to this install; never uploaded to Core."),
        DeviceModeCapabilityDescriptor("conversation_history", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "Transcript lives in this install's SQLite database and is not cross-device synchronized."),
        DeviceModeCapabilityDescriptor("bounded_local_memory", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "Uses the bounded, expiring, account/device/character/session-scoped local memory store."),
        DeviceModeCapabilityDescriptor("character_preferences", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "Kira, Ren and Mika preferences remain scoped to the local installation."),
        DeviceModeCapabilityDescriptor("persian_offline_speech_input", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "Shenava runs locally after explicit model download; raw microphone samples remain in memory."),
        DeviceModeCapabilityDescriptor("on_device_speech_output", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "Installed Android TTS engine; explicit read-aloud or per-character opt-in autoplay."),
        DeviceModeCapabilityDescriptor("core_account_and_shared_sync", DeviceModeCapabilityAvailability.NOT_AVAILABLE,
            "Shared account/profile/settings and cross-device sync require Connected mode."),
        DeviceModeCapabilityDescriptor("core_chat_and_core_credentials", DeviceModeCapabilityAvailability.NOT_AVAILABLE,
            "Core chat and Core-owned provider credentials are Connected-mode operations only."),
        DeviceModeCapabilityDescriptor("skills_execution", DeviceModeCapabilityAvailability.NOT_AVAILABLE,
            "Android Skills execution and a guarded dispatcher are not implemented yet."),
        DeviceModeCapabilityDescriptor("android_system_actions", DeviceModeCapabilityAvailability.NOT_AVAILABLE,
            "No arbitrary shell, accessibility automation or unrestricted system-action authority."),
        DeviceModeCapabilityDescriptor("user_selected_document_read", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "A document is read only after an explicit Android SAF selection; content is bounded and remains a draft until the user sends it."),
        DeviceModeCapabilityDescriptor("screen_context_capture", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "MediaProjection requires Android system consent; frames are ephemeral and only sent after explicit attachment and message send."),
        DeviceModeCapabilityDescriptor("notification_digest_read", DeviceModeCapabilityAvailability.AVAILABLE_LOCAL,
            "Optional notification-listener access is default-off and exposes only filtered ephemeral metadata."),
        DeviceModeCapabilityDescriptor("camera_capture", DeviceModeCapabilityAvailability.NOT_AVAILABLE,
            "Camera capture is not implemented; no camera permission or capture path is exposed.")
    )

    fun isAvailable(capabilityId: String): Boolean =
        capabilities.firstOrNull { it.id == capabilityId }?.availability
            ?.let { it != DeviceModeCapabilityAvailability.NOT_AVAILABLE }
            ?: false

    fun requireAvailable(capabilityId: String) {
        if (!isAvailable(capabilityId)) {
            throw UnsupportedOperationException("Device-mode capability is unavailable: $capabilityId")
        }
    }

    /** Only AccountId("local:<device_id>") can access data owned by this installation. */
    fun requireLocalScope(accountId: AccountId, deviceId: DeviceId) {
        if (accountId.value != LOCAL_ACCOUNT_PREFIX + deviceId.value) {
            throw SecurityException("Device-mode data requires the account identity derived from the active Android installation.")
        }
    }

    /** Prevent route records from crossing install boundaries or targeting untrusted endpoints. */
    fun requireLocalRoute(route: ProviderRoute, accountId: AccountId, deviceId: DeviceId) {
        requireLocalScope(accountId, deviceId)
        if (route.accountId != accountId || route.deviceId != deviceId) {
            throw SecurityException("Provider route is outside the active Android installation scope.")
        }
        val trusted = try {
            ProviderCatalog.get(route.providerId)
        } catch (error: IllegalArgumentException) {
            throw SecurityException("Provider route is not present in the supported device catalog.", error)
        }
        if (route.baseUrl != trusted.baseUrl) {
            throw SecurityException("Provider route endpoint does not match the trusted device catalog.")
        }
    }
}
