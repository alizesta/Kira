package ai.kira.mobile.domain.model

data class CoreProviderConfigurationSnapshot(
    val revision: Long,
    /** Sanitized, non-secret cloud route metadata from Core settings. */
    val cloudRoutesJson: String,
    /** Sanitized account settings; never contains credential material. */
    val settingsJson: String
)

data class CoreProviderCredentialResult(
    val providerId: String,
    val stored: Boolean
)
