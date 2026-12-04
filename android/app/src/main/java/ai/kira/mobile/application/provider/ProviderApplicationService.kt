package ai.kira.mobile.application.provider

import ai.kira.mobile.data.remote.ProviderDiscoveryRemoteDataSource
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.model.ProviderRoute
import ai.kira.mobile.domain.policy.FreeModelPolicy
import ai.kira.mobile.domain.repository.ProviderRepository
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class ProviderApplicationService(
    private val repository: ProviderRepository,
    private val discovery: ProviderDiscoveryRemoteDataSource
) {
    fun supportedProviders() = ProviderCatalog.all()

    suspend fun discoverModels(accountId: AccountId, deviceId: DeviceId, providerId: String, apiKey: String): List<String> {
        ProviderCatalog.get(providerId)
        val key = validateApiKey(apiKey)
        val models = discovery.discoverModels(providerId, key)
        val verified = FreeModelPolicy.verifiedModels(providerId, models)
        require(verified.isNotEmpty()) { "No verified free chat model is available for this provider." }
        withContext(Dispatchers.IO) { repository.cacheModels(accountId, deviceId, providerId, verified) }
        return verified
    }

    suspend fun connect(
        accountId: AccountId, deviceId: DeviceId, providerId: String, modelId: String, apiKey: String
    ): ProviderRoute {
        val key = validateApiKey(apiKey)
        val available = withContext(Dispatchers.IO) { repository.cachedModels(accountId, deviceId, providerId) }
        require(modelId in available && FreeModelPolicy.isVerifiedFreeChatModel(providerId, modelId))
        withContext(Dispatchers.IO) { repository.saveRoute(accountId, deviceId, providerId, modelId, key) }
        return withContext(Dispatchers.IO) {
            repository.routes(accountId, deviceId).first { it.providerId == providerId }
        }
    }

    suspend fun refresh(accountId: AccountId, deviceId: DeviceId, providerId: String): List<String> {
        val key = withContext(Dispatchers.IO) { repository.apiKey(accountId, deviceId, providerId) }
        val models = FreeModelPolicy.verifiedModels(providerId, discovery.discoverModels(providerId, key))
        require(models.isNotEmpty()) { "No verified free model found; previous route settings are preserved." }
        withContext(Dispatchers.IO) {
            repository.cacheModels(accountId, deviceId, providerId, models)
            val current = repository.routes(accountId, deviceId).firstOrNull { it.providerId == providerId }
            if (current != null && current.modelId !in models) repository.setEnabled(accountId, deviceId, providerId, false)
        }
        return models
    }

    suspend fun selectModel(accountId: AccountId, deviceId: DeviceId, providerId: String, modelId: String) {
        val available = withContext(Dispatchers.IO) { repository.cachedModels(accountId, deviceId, providerId) }
        require(modelId in available && FreeModelPolicy.isVerifiedFreeChatModel(providerId, modelId))
        withContext(Dispatchers.IO) { repository.saveRoute(accountId, deviceId, providerId, modelId, null) }
    }

    suspend fun setEnabled(accountId: AccountId, deviceId: DeviceId, providerId: String, enabled: Boolean) {
        withContext(Dispatchers.IO) { repository.setEnabled(accountId, deviceId, providerId, enabled) }
    }

    suspend fun move(accountId: AccountId, deviceId: DeviceId, providerId: String, delta: Int) {
        require(delta == -1 || delta == 1)
        withContext(Dispatchers.IO) { repository.move(accountId, deviceId, providerId, delta) }
    }

    private fun validateApiKey(value: String): String {
        val key = value.trim()
        require(key.isNotEmpty() && key.length <= MAX_KEY_LENGTH && key.none { it.code == 10 || it.code == 13 })
        return key
    }

    private companion object { const val MAX_KEY_LENGTH = 512 }
}
