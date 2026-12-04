package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedCoreAccountSettings
import ai.kira.mobile.domain.model.DeviceId

interface CoreAccountSettingsCache {
    fun read(accountId: AccountId, deviceId: DeviceId): CachedCoreAccountSettings?
    fun write(accountId: AccountId, deviceId: DeviceId, settings: CachedCoreAccountSettings): Boolean
    fun invalidate(accountId: AccountId, deviceId: DeviceId)
}
