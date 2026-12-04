package ai.kira.mobile.domain.model

data class CoreAccountSession(
    val accountId: String?,
    val deviceId: DeviceId,
    val expiresAtEpochSeconds: Long?,
    val deviceRegistered: Boolean
)

data class CoreLogoutResult(
    val localSessionCleared: Boolean,
    val serverRevocationConfirmed: Boolean
)
