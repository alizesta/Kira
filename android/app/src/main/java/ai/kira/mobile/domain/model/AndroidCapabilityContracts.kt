package ai.kira.mobile.domain.model

enum class CapabilityOrigin { USER_INTERFACE, USER_PREFERENCE, MODEL, SKILL }

enum class CapabilityPermission {
    NONE,
    RECORD_AUDIO,
    NOTIFICATION_LISTENER,
    USER_SELECTED_DOCUMENT,
    MEDIA_PROJECTION,
    CAMERA
}

enum class CapabilityEffect {
    READ_ONLY,
    LOCAL_WRITE,
    DEVICE_CAPTURE,
    EXTERNAL_COMMUNICATION,
    SYSTEM_CONFIGURATION
}

enum class CapabilityAvailability { IMPLEMENTED, REQUIRES_RUNTIME_CONSENT, UNSUPPORTED }

enum class CapabilityInputType { STRING, BOOLEAN, INTEGER }

data class CapabilityInputField(
    val name: String,
    val type: CapabilityInputType,
    val required: Boolean = true,
    val maxLength: Int = 0,
    val minimum: Long? = null,
    val maximum: Long? = null
) {
    init {
        require(name.matches(Regex("[a-z][a-z0-9_]{0,47}")))
        require(maxLength in 0..120_000)
        require(minimum == null || maximum == null || minimum <= maximum)
    }
}

/** Immutable metadata; this descriptor never grants permission or authorizes execution. */
data class AndroidCapabilityDescriptor(
    val id: String,
    val version: Int,
    val inputs: List<CapabilityInputField>,
    val permission: CapabilityPermission,
    val effect: CapabilityEffect,
    val availability: CapabilityAvailability,
    val requiresUserConfirmation: Boolean,
    val maxInputBytes: Int,
    val timeoutMillis: Long,
    val concurrencyLimit: Int,
    val minimumAndroidApi: Int
) {
    init {
        require(id.matches(Regex("kira\\.android\\.[a-z0-9_.-]{1,96}")))
        require(version > 0)
        require(inputs.map { it.name }.distinct().size == inputs.size)
        require(maxInputBytes in 1..1_048_576)
        require(timeoutMillis in 1..120_000)
        require(concurrencyLimit in 1..16)
        require(minimumAndroidApi in 26..100)
    }
}

data class CapabilityInvocation(
    val capabilityId: String,
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId?,
    val origin: CapabilityOrigin,
    val inputJson: String,
    val confirmationToken: String? = null
)

data class CapabilityExecutionResult(
    val capabilityId: String,
    val success: Boolean,
    val outputJson: String = "{}",
    val safeErrorCode: String? = null
)
