package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ProviderRoute

interface ProviderRepository {
    fun routes(accountId: AccountId, deviceId: DeviceId): List<ProviderRoute>
    fun cachedModels(accountId: AccountId, deviceId: DeviceId, providerId: String): List<String>
    fun apiKey(accountId: AccountId, deviceId: DeviceId, providerId: String): String
    fun cacheModels(accountId: AccountId, deviceId: DeviceId, providerId: String, modelIds: List<String>)
    fun saveRoute(accountId: AccountId, deviceId: DeviceId, providerId: String, modelId: String, apiKey: String?)
    fun setEnabled(accountId: AccountId, deviceId: DeviceId, providerId: String, enabled: Boolean)
    fun move(accountId: AccountId, deviceId: DeviceId, providerId: String, delta: Int)
}
