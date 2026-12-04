package ai.kira.mobile.application

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CoreAccountSession
import ai.kira.mobile.domain.model.CoreLogoutResult
import ai.kira.mobile.domain.repository.CoreAccountRepository
import ai.kira.mobile.domain.repository.CoreAccountSettingsCache
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import ai.kira.mobile.domain.repository.SharedDocumentCache
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Owns account-switch/logout cache lifecycle. Only clean remote snapshots are
 * invalidated; dirty local documents and durable conflict records are preserved.
 * Local transcripts, local memory, device preferences and provider credentials
 * are outside this lifecycle and are never deleted here.
 */
class CoreAccountLifecycleCoordinator(
    private val accounts: CoreAccountRepository,
    private val identity: LocalIdentityRepository,
    private val settingsCache: CoreAccountSettingsCache,
    private val sharedDocuments: SharedDocumentCache
) {
    suspend fun login(email: String, password: String): CoreAccountSession = withContext(Dispatchers.IO) {
        val deviceId = identity.getOrCreate().deviceId
        val previous = accounts.currentSession()
        val current = accounts.login(email, password)
        invalidatePreviousAccountIfChanged(previous?.accountId, current.accountId, deviceId.value)
        current
    }

    suspend fun register(
        email: String,
        password: String,
        displayName: String = ""
    ): CoreAccountSession = withContext(Dispatchers.IO) {
        val deviceId = identity.getOrCreate().deviceId
        val previous = accounts.currentSession()
        val current = accounts.register(email, password, displayName)
        invalidatePreviousAccountIfChanged(previous?.accountId, current.accountId, deviceId.value)
        current
    }

    suspend fun refresh(): CoreAccountSession = withContext(Dispatchers.IO) {
        accounts.refresh()
    }

    suspend fun logout(): CoreLogoutResult = withContext(Dispatchers.IO) {
        val deviceId = identity.getOrCreate().deviceId
        val previous = try {
            accounts.currentSession()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        }
        // Repository logout still clears local ciphertext even when reading it failed.
        val result = accounts.logout()
        previous?.accountId?.let { accountId ->
            cleanRemoteSnapshots(accountId, deviceId.value)
        }
        result
    }

    suspend fun currentSession(): CoreAccountSession? = withContext(Dispatchers.IO) {
        accounts.currentSession()
    }

    private fun invalidatePreviousAccountIfChanged(
        previousAccountId: String?,
        currentAccountId: String?,
        deviceId: String
    ) {
        if (previousAccountId.isNullOrBlank() || previousAccountId == currentAccountId) return
        cleanRemoteSnapshots(previousAccountId, deviceId)
    }

    private fun cleanRemoteSnapshots(accountValue: String, deviceValue: String) {
        val accountId = runCatching { AccountId(accountValue) }.getOrNull() ?: return
        val deviceId = runCatching { ai.kira.mobile.domain.model.DeviceId(deviceValue) }.getOrNull() ?: return
        // Settings conflict rows and shared-document conflicts are separate durable
        // records; these methods remove only the clean remote snapshot rows.
        settingsCache.invalidate(accountId, deviceId)
        sharedDocuments.clearCleanScope(accountId, deviceId)
    }
}
