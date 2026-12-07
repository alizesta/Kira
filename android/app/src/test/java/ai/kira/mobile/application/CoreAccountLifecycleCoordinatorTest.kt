package ai.kira.mobile.application

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedCoreAccountSettings
import ai.kira.mobile.domain.model.CachedSharedDocument
import ai.kira.mobile.domain.model.CoreAccountSession
import ai.kira.mobile.domain.model.CoreAccountSettingsConflict
import ai.kira.mobile.domain.model.CoreLogoutResult
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.domain.model.SharedDocumentConflict
import ai.kira.mobile.domain.model.SharedDocumentKey
import ai.kira.mobile.domain.repository.CoreAccountRepository
import ai.kira.mobile.domain.repository.CoreAccountSettingsCache
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import ai.kira.mobile.domain.repository.SharedDocumentCache
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreAccountLifecycleCoordinatorTest {
    @Test
    fun switchingAccountsClearsOnlyPreviousAccountCleanRemoteSnapshots() = runBlocking {
        val deviceId = DeviceId(DEVICE_ID)
        val oldAccount = ACCOUNT_A
        val newAccount = ACCOUNT_B
        val settings = FakeSettingsCache()
        val documents = FakeSharedDocumentCache()
        val accounts = FakeAccounts(
            current = CoreAccountSession(oldAccount, deviceId, 100L, true),
            next = CoreAccountSession(newAccount, deviceId, 200L, true)
        )
        val coordinator = coordinator(accounts, settings, documents)

        val result = coordinator.login("owner@example.com", "correct-password")

        assertEquals(newAccount, result.accountId)
        assertEquals(listOf(oldAccount), settings.invalidatedAccounts)
        assertEquals(listOf(oldAccount to deviceId), documents.cleanScopes)
        assertTrue(settings.conflicts.isNotEmpty())
        assertTrue(documents.conflicts.isNotEmpty())
    }

    @Test
    fun logoutClearsCleanRemoteSnapshotsButKeepsConflictSnapshots() = runBlocking {
        val deviceId = DeviceId(DEVICE_ID)
        val settings = FakeSettingsCache()
        val documents = FakeSharedDocumentCache()
        val accounts = FakeAccounts(
            current = CoreAccountSession(ACCOUNT_A, deviceId, 100L, true),
            next = null
        )
        val coordinator = coordinator(accounts, settings, documents)

        val result = coordinator.logout()

        assertTrue(result.localSessionCleared)
        assertFalse(result.serverRevocationConfirmed)
        assertEquals(listOf(ACCOUNT_A), settings.invalidatedAccounts)
        assertEquals(listOf(ACCOUNT_A to deviceId), documents.cleanScopes)
        assertTrue(settings.conflicts.isNotEmpty())
        assertTrue(documents.conflicts.isNotEmpty())
    }

    @Test
    fun explicitRemoteCacheClearPreservesPendingConflictSnapshots() = runBlocking {
        val deviceId = DeviceId(DEVICE_ID)
        val settings = FakeSettingsCache()
        val documents = FakeSharedDocumentCache()
        val accounts = FakeAccounts(
            current = CoreAccountSession(ACCOUNT_A, deviceId, 100L, true),
            next = CoreAccountSession(ACCOUNT_A, deviceId, 200L, true)
        )
        val coordinator = coordinator(accounts, settings, documents)

        coordinator.clearRemoteSnapshots(AccountId(ACCOUNT_A), deviceId)

        assertEquals(listOf(ACCOUNT_A), settings.invalidatedAccounts)
        assertEquals(listOf(ACCOUNT_A to deviceId), documents.cleanScopes)
        assertTrue(settings.conflicts.isNotEmpty())
        assertTrue(documents.conflicts.isNotEmpty())
    }

    @Test
    fun registrationCanRecoverWhenReadingThePreviousLocalSessionFails() = runBlocking {
        val deviceId = DeviceId(DEVICE_ID)
        val settings = FakeSettingsCache()
        val documents = FakeSharedDocumentCache()
        val next = CoreAccountSession(ACCOUNT_B, deviceId, 300L, true)
        val accounts = FakeAccounts(
            current = null,
            next = next,
            currentSessionFailure = IllegalStateException("Stored Keystore session is invalid.")
        )

        val result = coordinator(accounts, settings, documents)
            .register("owner@example.com", "correct-password", "Owner")

        assertEquals(ACCOUNT_B, result.accountId)
        assertTrue(accounts.currentSession() == next)
    }

    @Test
    fun loginCanRecoverWhenReadingThePreviousLocalSessionFails() = runBlocking {
        val deviceId = DeviceId(DEVICE_ID)
        val settings = FakeSettingsCache()
        val documents = FakeSharedDocumentCache()
        val next = CoreAccountSession(ACCOUNT_B, deviceId, 300L, true)
        val accounts = FakeAccounts(
            current = null,
            next = next,
            currentSessionFailure = IllegalStateException("Stored Keystore session is invalid.")
        )

        val result = coordinator(accounts, settings, documents)
            .login("owner@example.com", "correct-password")

        assertEquals(ACCOUNT_B, result.accountId)
        assertEquals(1, accounts.loginCalls)
        assertTrue(accounts.currentSession() == next)
    }

    @Test
    fun loggingBackIntoSameAccountDoesNotInvalidateItsCache() = runBlocking {
        val deviceId = DeviceId(DEVICE_ID)
        val settings = FakeSettingsCache()
        val documents = FakeSharedDocumentCache()
        val accounts = FakeAccounts(
            current = CoreAccountSession(ACCOUNT_A, deviceId, 100L, true),
            next = CoreAccountSession(ACCOUNT_A, deviceId, 300L, true)
        )
        coordinator(accounts, settings, documents).login("owner@example.com", "correct-password")

        assertTrue(settings.invalidatedAccounts.isEmpty())
        assertTrue(documents.cleanScopes.isEmpty())
    }

    private fun coordinator(
        accounts: FakeAccounts,
        settings: FakeSettingsCache,
        documents: FakeSharedDocumentCache
    ) = CoreAccountLifecycleCoordinator(accounts, FakeIdentity, settings, documents)

    private class FakeAccounts(
        private var current: CoreAccountSession?,
        private val next: CoreAccountSession?,
        currentSessionFailure: Exception? = null
    ) : CoreAccountRepository {
        private var pendingCurrentSessionFailure = currentSessionFailure
        var loginCalls = 0
            private set

        override suspend fun register(email: String, password: String, displayName: String) =
            (next ?: error("No next session configured.")).also { current = it }

        override suspend fun login(email: String, password: String) =
            (next ?: error("No next session configured.")).also { current = it; loginCalls++ }

        override suspend fun refresh() = current ?: error("No active session.")

        override suspend fun logout(): CoreLogoutResult {
            current = null
            return CoreLogoutResult(localSessionCleared = true, serverRevocationConfirmed = false)
        }

        override suspend fun currentSession(): CoreAccountSession? {
            pendingCurrentSessionFailure?.let {
                pendingCurrentSessionFailure = null
                throw it
            }
            return current
        }
    }

    private object FakeIdentity : LocalIdentityRepository {
        override fun getOrCreate() = LocalIdentity(AccountId("local:$DEVICE_ID"), DeviceId(DEVICE_ID))
    }

    private class FakeSettingsCache : CoreAccountSettingsCache {
        val invalidatedAccounts = mutableListOf<String>()
        val conflicts = mutableMapOf(
            "pending" to CoreAccountSettingsConflict(1L, "{}", 2L, """{"remote":true}""", 10L)
        )

        override fun read(accountId: AccountId, deviceId: DeviceId): CachedCoreAccountSettings? = null
        override fun write(accountId: AccountId, deviceId: DeviceId, settings: CachedCoreAccountSettings) = true
        override fun invalidate(accountId: AccountId, deviceId: DeviceId) { invalidatedAccounts += accountId.value }
        override fun readConflict(accountId: AccountId, deviceId: DeviceId) = conflicts[accountId.value]
        override fun writeConflict(accountId: AccountId, deviceId: DeviceId, conflict: CoreAccountSettingsConflict) {
            conflicts[accountId.value] = conflict
        }
        override fun clearConflict(accountId: AccountId, deviceId: DeviceId) { conflicts.remove(accountId.value) }
        override fun pruneExpired(nowMillis: Long, maxAgeMillis: Long) = 0
    }

    private class FakeSharedDocumentCache : SharedDocumentCache {
        val cleanScopes = mutableListOf<Pair<String, DeviceId>>()
        val conflicts = mutableMapOf(
            SharedDocumentKey(
                AccountId(ACCOUNT_A), DeviceId(DEVICE_ID),
                ai.kira.mobile.domain.model.CharacterId.KIRA,
                ai.kira.mobile.domain.model.SharedDocumentType.MEMORY
            ) to SharedDocumentConflict(1L, "local", 2L, "remote", 10L)
        )

        override fun read(key: SharedDocumentKey): CachedSharedDocument? = null
        override fun write(key: SharedDocumentKey, document: CachedSharedDocument) = true
        override fun readConflict(key: SharedDocumentKey) = conflicts[key]
        override fun writeConflict(key: SharedDocumentKey, conflict: SharedDocumentConflict) { conflicts[key] = conflict }
        override fun clearConflict(key: SharedDocumentKey) { conflicts.remove(key) }
        override fun pruneExpired(nowMillis: Long, maxAgeMillis: Long) = 0
        override fun clearCleanScope(accountId: AccountId, deviceId: DeviceId): Int {
            cleanScopes += accountId.value to deviceId
            return 2
        }
    }

    private companion object {
        const val DEVICE_ID = "550e8400-e29b-41d4-a716-446655440000"
        const val ACCOUNT_A = "550e8400-e29b-41d4-a716-446655440001"
        const val ACCOUNT_B = "550e8400-e29b-41d4-a716-446655440002"
    }
}
