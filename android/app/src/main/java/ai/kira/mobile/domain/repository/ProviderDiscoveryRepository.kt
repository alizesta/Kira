package ai.kira.mobile.domain.repository

interface ProviderDiscoveryRepository {
    suspend fun discoverModels(providerId: String, apiKey: String): List<String>
}
