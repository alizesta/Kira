package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.CoreProviderConfigurationSnapshot
import ai.kira.mobile.domain.model.CoreProviderCredentialResult

interface CoreProviderConfigurationRepository {
    suspend fun snapshot(): CoreProviderConfigurationSnapshot

    /** Must only be invoked after an explicit user approval to transfer this provider key to Core. */
    suspend fun saveCredential(
        providerId: String,
        apiKey: String,
        explicitConsent: Boolean
    ): CoreProviderCredentialResult

    /** Must only be invoked after an explicit user confirmation to revoke this provider credential. */
    suspend fun deleteCredential(
        providerId: String,
        explicitConfirmation: Boolean
    ): CoreProviderCredentialResult
}
