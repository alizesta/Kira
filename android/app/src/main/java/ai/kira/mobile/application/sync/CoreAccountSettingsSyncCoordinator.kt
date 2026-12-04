package ai.kira.mobile.application.sync

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedCoreAccountSettings
import ai.kira.mobile.domain.model.CoreAccountSettings
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CoreAccountDataRepository
import ai.kira.mobile.domain.repository.CoreAccountSettingsCache
import ai.kira.mobile.domain.repository.CoreAccountRevisionConflictException
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.lock
import kotlinx.coroutines.sync.unlock

enum class AccountSettingsSyncState { UP_TO_DATE, UPDATED_FROM_CORE, LOCAL_SAVED, CONFLICT, REMOTE_STALE }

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
            val latest = remote.getSettings()
            val cached = cache.read(accountId, deviceId)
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
            val current = cache.read(accountId, deviceId) ?: run {
                val fetched = remote.getSettings()
                cache.write(accountId, deviceId, fetched.toCache())
                cache.read(accountId, deviceId)
            } ?: throw IllegalStateException("Core account settings could not be cached.")
            try {
                val saved = remote.putSettings(current.revision, settingsJson)
                if (!cache.write(accountId, deviceId, saved.toCache())) {
                    val newest = cache.read(accountId, deviceId)
                    return AccountSettingsSyncResult(
                        AccountSettingsSyncState.REMOTE_STALE, newest?.revision ?: saved.revision
                    )
                }
                return AccountSettingsSyncResult(AccountSettingsSyncState.LOCAL_SAVED, saved.revision)
            } catch (error: CoreAccountRevisionConflictException) {
                val authoritative = remote.getSettings()
                if (error.currentRevision != null && authoritative.revision != error.currentRevision) {
                    throw IllegalStateException("Core settings conflict revision did not match the authoritative read.")
                }
                cache.write(accountId, deviceId, authoritative.toCache())
                return AccountSettingsSyncResult(
                    AccountSettingsSyncState.CONFLICT,
                    authoritative.revision,
                    localPayload = settingsJson,
                    remotePayload = authoritative.settingsJson
                )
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

    private fun CoreAccountSettings.toCache() = CachedCoreAccountSettings(
        revision = revision,
        settingsJson = settingsJson,
        updatedAtMillis = nowMillis()
    )
}
