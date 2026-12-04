package ai.kira.mobile.application.sync

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedCoreAccountSettings
import ai.kira.mobile.domain.model.CoreAccountSettings
import ai.kira.mobile.domain.model.CoreAccountSettingsConflict
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CoreAccountDataRepository
import ai.kira.mobile.domain.repository.CoreAccountSettingsCache
import ai.kira.mobile.domain.repository.CoreAccountRevisionConflictException
import kotlinx.coroutines.sync.Mutex

enum class AccountSettingsSyncState {
    UP_TO_DATE, UPDATED_FROM_CORE, LOCAL_SAVED, CONFLICT, REMOTE_STALE
}

data class AccountSettingsSyncResult(
    val state: AccountSettingsSyncState,
    val revision: Long,
    val localPayload: String? = null,
    val remotePayload: String? = null
)

class CoreAccountSettingsSyncCoordinator(
    private val remote: CoreAccountDataRepository,
    private val cache: CoreAccountSettingsCache,
    private val nowMillis: () -> Long = System::currentTimeMillis
) {
    private val mutex = Mutex()

    suspend fun refresh(accountId: AccountId, deviceId: DeviceId): AccountSettingsSyncResult {
        mutex.lock()
        try {
            verifyAccountScope(accountId)
            cache.pruneExpired(nowMillis(), CACHE_TTL_MILLIS)
            cache.readConflict(accountId, deviceId)?.let { conflict ->
                return conflictResult(conflict)
            }
            val latest = remote.getSettings()
            val cached = cache.read(accountId, deviceId)
            if (cached != null && latest.revision == cached.revision &&
                latest.settingsJson != cached.settingsJson
            ) {
                throw IllegalStateException("Core changed account settings without advancing its revision.")
            }
            if (cached != null && latest.revision < cached.revision) {
                return AccountSettingsSyncResult(AccountSettingsSyncState.REMOTE_STALE, cached.revision)
            }
            if (!cache.write(accountId, deviceId, latest.toCache())) {
                val current = cache.read(accountId, deviceId)
                return AccountSettingsSyncResult(
                    AccountSettingsSyncState.REMOTE_STALE, current?.revision ?: latest.revision
                )
            }
            return AccountSettingsSyncResult(
                if (cached?.revision == latest.revision && cached.settingsJson == latest.settingsJson)
                    AccountSettingsSyncState.UP_TO_DATE else AccountSettingsSyncState.UPDATED_FROM_CORE,
                latest.revision
            )
        } finally {
            mutex.unlock()
        }
    }

    suspend fun save(
        accountId: AccountId,
        deviceId: DeviceId,
        settingsJson: String
    ): AccountSettingsSyncResult {
        mutex.lock()
        try {
            verifyAccountScope(accountId)
            require(settingsJson.length <= CoreAccountSettings.MAX_SETTINGS_CHARS)
            cache.pruneExpired(nowMillis(), CACHE_TTL_MILLIS)
            cache.readConflict(accountId, deviceId)?.let { conflict ->
                // A prior conflict must be explicitly reviewed before another local write.
                return conflictResult(conflict)
            }
            val current = cache.read(accountId, deviceId) ?: run {
                val fetched = remote.getSettings()
                if (!cache.write(accountId, deviceId, fetched.toCache())) {
                    throw IllegalStateException("A newer Core settings snapshot replaced the initial fetch.")
                }
                cache.read(accountId, deviceId)
            } ?: throw IllegalStateException("Core account settings could not be cached.")
            return try {
                val saved = remote.putSettings(current.revision, settingsJson)
                if (!cache.write(accountId, deviceId, saved.toCache())) {
                    val newest = cache.read(accountId, deviceId)
                    return AccountSettingsSyncResult(
                        AccountSettingsSyncState.REMOTE_STALE, newest?.revision ?: saved.revision
                    )
                }
                cache.clearConflict(accountId, deviceId)
                AccountSettingsSyncResult(AccountSettingsSyncState.LOCAL_SAVED, saved.revision)
            } catch (error: CoreAccountRevisionConflictException) {
                val authoritative = remote.getSettings()
                if (error.currentRevision != null && authoritative.revision != error.currentRevision) {
                    throw IllegalStateException("Core settings conflict revision did not match the authoritative read.")
                }
                val conflict = CoreAccountSettingsConflict(
                    baseRevision = current.revision,
                    localSettingsJson = settingsJson,
                    remoteRevision = authoritative.revision,
                    remoteSettingsJson = authoritative.settingsJson,
                    detectedAtMillis = nowMillis()
                )
                cache.writeConflict(accountId, deviceId, conflict)
                cache.write(accountId, deviceId, authoritative.toCache())
                conflictResult(conflict)
            }
        } finally {
            mutex.unlock()
        }
    }

    /** Accepts the preserved server snapshot and clears only its matching conflict record. */
    suspend fun acceptRemote(accountId: AccountId, deviceId: DeviceId): AccountSettingsSyncResult {
        mutex.lock()
        try {
            verifyAccountScope(accountId)
            val conflict = cache.readConflict(accountId, deviceId)
                ?: throw IllegalStateException("No Core account settings conflict is pending.")
            if (!cache.write(
                accountId, deviceId,
                CachedCoreAccountSettings(conflict.remoteRevision, conflict.remoteSettingsJson, nowMillis())
            )) {
                val latest = cache.read(accountId, deviceId)
                return AccountSettingsSyncResult(
                    AccountSettingsSyncState.REMOTE_STALE, latest?.revision ?: conflict.remoteRevision
                )
            }
            cache.clearConflict(accountId, deviceId)
            return AccountSettingsSyncResult(AccountSettingsSyncState.UPDATED_FROM_CORE, conflict.remoteRevision)
        } finally {
            mutex.unlock()
        }
    }

    /** Retries a locally reviewed payload against the exact remote revision captured by the conflict. */
    suspend fun retryLocalAfterReview(
        accountId: AccountId,
        deviceId: DeviceId
    ): AccountSettingsSyncResult {
        mutex.lock()
        try {
            verifyAccountScope(accountId)
            val conflict = cache.readConflict(accountId, deviceId)
                ?: throw IllegalStateException("No Core account settings conflict is pending.")
            return try {
                val saved = remote.putSettings(conflict.remoteRevision, conflict.localSettingsJson)
                if (!cache.write(accountId, deviceId, saved.toCache())) {
                    val latest = cache.read(accountId, deviceId)
                    return AccountSettingsSyncResult(
                        AccountSettingsSyncState.REMOTE_STALE, latest?.revision ?: saved.revision
                    )
                }
                cache.clearConflict(accountId, deviceId)
                AccountSettingsSyncResult(AccountSettingsSyncState.LOCAL_SAVED, saved.revision)
            } catch (error: CoreAccountRevisionConflictException) {
                val authoritative = remote.getSettings()
                if (error.currentRevision != null && authoritative.revision != error.currentRevision) {
                    throw IllegalStateException("Core settings conflict revision did not match the authoritative read.")
                }
                val next = conflict.copy(
                    baseRevision = conflict.remoteRevision,
                    remoteRevision = authoritative.revision,
                    remoteSettingsJson = authoritative.settingsJson,
                    detectedAtMillis = nowMillis()
                )
                cache.writeConflict(accountId, deviceId, next)
                cache.write(accountId, deviceId, authoritative.toCache())
                conflictResult(next)
            }
        } finally {
            mutex.unlock()
        }
    }

    private suspend fun verifyAccountScope(accountId: AccountId) {
        val authenticatedAccount = remote.accountProfile().accountId
        if (authenticatedAccount != accountId.value) {
            throw SecurityException("Authenticated Core account does not match the requested cache scope.")
        }
    }

    private fun conflictResult(conflict: CoreAccountSettingsConflict) = AccountSettingsSyncResult(
        AccountSettingsSyncState.CONFLICT,
        conflict.remoteRevision,
        localPayload = conflict.localSettingsJson,
        remotePayload = conflict.remoteSettingsJson
    )

    private fun CoreAccountSettings.toCache() = CachedCoreAccountSettings(
        revision = revision,
        settingsJson = settingsJson,
        updatedAtMillis = nowMillis()
    )

    private companion object {
        const val CACHE_TTL_MILLIS = 30L * 24L * 60L * 60L * 1000L
    }
}
