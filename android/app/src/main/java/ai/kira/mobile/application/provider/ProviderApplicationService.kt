package ai.kira.mobile.application.provider

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.model.ProviderRoute
import ai.kira.mobile.domain.policy.FreeModelPolicy
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import ai.kira.mobile.domain.repository.ProviderDiscoveryRepository
import ai.kira.mobile.domain.repository.ProviderRepository
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class ProviderApplicationService(
    private val repository: ProviderRepository,
    private val discovery: ProviderDiscoveryRepository
) {
    fun supportedProviders() = ProviderCatalog.all()

    suspend fun routes(accountId: AccountId, deviceId: DeviceId): List<ProviderRoute> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        return withContext(Dispatchers.IO) {
            repository.routes(accountId, deviceId).also { routes ->
                routes.forEach { DeviceModeCapabilityBoundary.requireLocalRoute(it, accountId, deviceId) }
            }
        }
    }

    suspend fun discoverModels(accountId: AccountId, deviceId: DeviceId, providerId: String, apiKey: String): List<String> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val id = ProviderCatalog.get(providerId).id
        val models = FreeModelPolicy.verifiedModels(id, discovery.discoverModels(id, validateApiKey(apiKey)))
        require(models.isNotEmpty()) { "No verified free chat model is available for this provider." }
        withContext(Dispatchers.IO) { repository.cacheModels(accountId, deviceId, id, models) }
        return models
    }

    suspend fun connect(accountId: AccountId, deviceId: DeviceId, providerId: String, modelId: String, apiKey: String): ProviderRoute {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val id = ProviderCatalog.get(providerId).id
        val available = withContext(Dispatchers.IO) { repository.cachedModels(accountId, deviceId, id) }
        require(modelId in available && FreeModelPolicy.isVerifiedFreeChatModel(id, modelId))
        withContext(Dispatchers.IO) { repository.saveRoute(accountId, deviceId, id, modelId, validateApiKey(apiKey)) }
        return withContext(Dispatchers.IO) { repository.routes(accountId, deviceId).first { it.providerId == id } }
    }

    suspend fun refresh(accountId: AccountId, deviceId: DeviceId, providerId: String): List<String> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val id = ProviderCatalog.get(providerId).id
        val key = withContext(Dispatchers.IO) { repository.apiKey(accountId, deviceId, id) }
        val models = FreeModelPolicy.verifiedModels(id, discovery.discoverModels(id, key))
        require(models.isNotEmpty()) { "No verified free model found; previous route settings are preserved." }
        withContext(Dispatchers.IO) {
            repository.cacheModels(accountId, deviceId, id, models)
            val current = repository.routes(accountId, deviceId).firstOrNull { it.providerId == id }
            if (current != null && current.modelId !in models) repository.setEnabled(accountId, deviceId, id, false)
        }
        return models
    }

    suspend fun selectModel(accountId: AccountId, deviceId: DeviceId, providerId: String, modelId: String) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val id = ProviderCatalog.get(providerId).id
        val available = withContext(Dispatchers.IO) { repository.cachedModels(accountId, deviceId, id) }
        require(modelId in available && FreeModelPolicy.isVerifiedFreeChatModel(id, modelId))
        withContext(Dispatchers.IO) { repository.saveRoute(accountId, deviceId, id, modelId, null) }
    }

    suspend fun setEnabled(accountId: AccountId, deviceId: DeviceId, providerId: String, enabled: Boolean) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val id = ProviderCatalog.get(providerId).id
        withContext(Dispatchers.IO) { repository.setEnabled(accountId, deviceId, id, enabled) }
    }

    suspend fun move(accountId: AccountId, deviceId: DeviceId, providerId: String, delta: Int) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        require(delta == -1 || delta == 1)
        val id = ProviderCatalog.get(providerId).id
        withContext(Dispatchers.IO) { repository.move(accountId, deviceId, id, delta) }
    }

    private fun validateApiKey(value: String): String {
        val key = value.trim()
        require(key.isNotEmpty() && key.length <= MAX_KEY_LENGTH && key.none { it.code == 10 || it.code == 13 })
        return key
    }

    private companion object { const val MAX_KEY_LENGTH = 512 }
}
