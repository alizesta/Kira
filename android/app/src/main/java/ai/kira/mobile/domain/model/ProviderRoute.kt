package ai.kira.mobile.domain.model

data class ProviderRoute(
    val accountId: AccountId,
    val deviceId: DeviceId,
    val providerId: String,
    val modelId: String,
    val baseUrl: String,
    val enabled: Boolean,
    val priority: Int,
    val hasKey: Boolean,
    val supportsChat: Boolean,
    val verifiedFree: Boolean
)
