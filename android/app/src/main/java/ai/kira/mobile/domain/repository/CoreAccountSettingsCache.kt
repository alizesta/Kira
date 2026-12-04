package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedCoreAccountSettings
import ai.kira.mobile.domain.model.CoreAccountSettingsConflict
import ai.kira.mobile.domain.model.DeviceId

interface CoreAccountSettingsCache {
    fun read(accountId: AccountId, deviceId: DeviceId): CachedCoreAccountSettings?
    fun write(accountId: AccountId, deviceId: DeviceId, settings: CachedCoreAccountSettings): Boolean
    fun invalidate(accountId: AccountId, deviceId: DeviceId)
    fun readConflict(accountId: AccountId, deviceId: DeviceId): CoreAccountSettingsConflict? = null
    fun writeConflict(accountId: AccountId, deviceId: DeviceId, conflict: CoreAccountSettingsConflict) = Unit
    fun clearConflict(accountId: AccountId, deviceId: DeviceId) = Unit

    /** Removes only clean remote cache rows. Durable conflicts are never pruned here. */
    fun pruneExpired(nowMillis: Long, maxAgeMillis: Long): Int = 0
}
