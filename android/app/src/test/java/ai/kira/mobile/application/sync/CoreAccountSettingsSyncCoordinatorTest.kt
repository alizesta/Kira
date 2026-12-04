package ai.kira.mobile.application.sync

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedCoreAccountSettings
import ai.kira.mobile.domain.model.CoreAccountProfile
import ai.kira.mobile.domain.model.CoreAccountSettings
import ai.kira.mobile.domain.model.CoreAccountSettingsConflict
import ai.kira.mobile.domain.model.CoreConversationPage
import ai.kira.mobile.domain.model.CoreMessagePage
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CoreAccountDataRepository
import ai.kira.mobile.domain.repository.CoreAccountRevisionConflictException
import ai.kira.mobile.domain.repository.CoreAccountSettingsCache
import ai.kira.mobile.domain.model.CoreCharacterProfileDocument
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class CoreAccountSettingsSyncCoordinatorTest {
    private val accountId = AccountId("550e8400-e29b-41d4-a716-446655440001")
    private val deviceId = DeviceId("550e8400-e29b-41d4-a716-446655440000")

    @Test
    fun revisionConflictIsPersistedAndLocalDraftIsNotSilentlyDiscarded() = runBlocking {
        val cache = FakeCache()
        cache.write(accountId, deviceId, CachedCoreAccountSettings(1, """{"theme":"dark"}""", 10))
        val remote = FakeRemote(CoreAccountSettings(2, """{"theme":"light"}""", "2026-12-05"))
        val coordinator = CoreAccountSettingsSyncCoordinator(remote, cache) { 30 }

        val result = coordinator.save(accountId, deviceId, """{"theme":"blue"}""")

        assertEquals(AccountSettingsSyncState.CONFLICT, result.state)
        assertEquals("""{"theme":"blue"}""", cache.readConflict(accountId, deviceId)?.localSettingsJson)
        assertEquals("""{"theme":"light"}""", cache.readConflict(accountId, deviceId)?.remoteSettingsJson)
        assertEquals(1L, cache.read(accountId, deviceId)?.revision)
    }

    @Test
    fun unresolvedConflictBlocksBackgroundRefreshUntilExplicitResolution() = runBlocking {
        val cache = FakeCache()
        val conflict = CoreAccountSettingsConflict(
            1, """{"theme":"blue"}""", 2, """{"theme":"light"}""", 20
        )
        cache.writeConflict(accountId, deviceId, conflict)
        val remote = FakeRemote(CoreAccountSettings(3, """{"theme":"green"}""", "2026-12-05"))
        val coordinator = CoreAccountSettingsSyncCoordinator(remote, cache)

        val result = coordinator.refresh(accountId, deviceId)

        assertEquals(AccountSettingsSyncState.CONFLICT, result.state)
        assertEquals(0, remote.settingsReads)
        assertEquals(conflict, cache.readConflict(accountId, deviceId))
    }

    @Test
    fun reviewedLocalDraftUsesCapturedRemoteRevisionAndClearsConflictAfterSave() = runBlocking {
        val cache = FakeCache()
        cache.write(accountId, deviceId, CachedCoreAccountSettings(1, """{"theme":"dark"}""", 10))
        val remote = FakeRemote(CoreAccountSettings(2, """{"theme":"light"}""", "2026-12-05"))
        val coordinator = CoreAccountSettingsSyncCoordinator(remote, cache)

        val conflict = coordinator.save(accountId, deviceId, """{"theme":"blue"}""")
        assertEquals(AccountSettingsSyncState.CONFLICT, conflict.state)
        val resolved = coordinator.retryLocalAfterReview(accountId, deviceId)

        assertEquals(AccountSettingsSyncState.LOCAL_SAVED, resolved.state)
        assertEquals(2L, remote.lastExpectedRevision)
        assertEquals("""{"theme":"blue"}""", cache.read(accountId, deviceId)?.settingsJson)
        assertNull(cache.readConflict(accountId, deviceId))
    }

    @Test
    fun acceptingRemoteSnapshotIsExplicitAndClearsOnlyResolvedConflict() = runBlocking {
        val cache = FakeCache()
        val conflict = CoreAccountSettingsConflict(
            1, """{"theme":"blue"}""", 2, """{"theme":"light"}""", 20
        )
        cache.writeConflict(accountId, deviceId, conflict)
        val coordinator = CoreAccountSettingsSyncCoordinator(
            FakeRemote(CoreAccountSettings(2, conflict.remoteSettingsJson, "2026-12-05")), cache
        )

        val result = coordinator.acceptRemote(accountId, deviceId)

        assertEquals(AccountSettingsSyncState.UPDATED_FROM_CORE, result.state)
        assertEquals(conflict.remoteSettingsJson, cache.read(accountId, deviceId)?.settingsJson)
        assertNull(cache.readConflict(accountId, deviceId))
    }

    private class FakeCache : CoreAccountSettingsCache {
        private val rows = mutableMapOf<Pair<AccountId, DeviceId>, CachedCoreAccountSettings>()
        private val conflicts = mutableMapOf<Pair<AccountId, DeviceId>, CoreAccountSettingsConflict>()
        override fun read(accountId: AccountId, deviceId: DeviceId) = rows[accountId to deviceId]
        override fun write(accountId: AccountId, deviceId: DeviceId, settings: CachedCoreAccountSettings): Boolean {
            val key = accountId to deviceId
            val current = rows[key]
            if (current != null && settings.revision < current.revision) return false
            rows[key] = settings
            return true
        }
        override fun invalidate(accountId: AccountId, deviceId: DeviceId) { rows.remove(accountId to deviceId) }
        override fun readConflict(accountId: AccountId, deviceId: DeviceId) = conflicts[accountId to deviceId]
        override fun writeConflict(accountId: AccountId, deviceId: DeviceId, conflict: CoreAccountSettingsConflict) {
            conflicts[accountId to deviceId] = conflict
        }
        override fun clearConflict(accountId: AccountId, deviceId: DeviceId) { conflicts.remove(accountId to deviceId) }
        override fun pruneExpired(nowMillis: Long, maxAgeMillis: Long): Int = 0
    }

    private class FakeRemote(var current: CoreAccountSettings) : CoreAccountDataRepository {
        var settingsReads = 0
        var lastExpectedRevision: Long? = null
        override suspend fun accountProfile() = CoreAccountProfile(
            ACCOUNT_VALUE, "owner@example.com", "Owner", emptyList(), "2026-01-01"
        )
        override suspend fun getSettings(): CoreAccountSettings {
            settingsReads++
            return current
        }
        override suspend fun putSettings(expectedRevision: Long, settingsJson: String): CoreAccountSettings {
            lastExpectedRevision = expectedRevision
            if (expectedRevision != current.revision) throw CoreAccountRevisionConflictException(current.revision)
            current = CoreAccountSettings(current.revision + 1, settingsJson, "2026-12-05")
            return current
        }
        override suspend fun characterProfiles(): List<CoreCharacterProfileDocument> = emptyList()
        override suspend fun conversations(characterId: String?, cursor: String?, limit: Int) =
            CoreConversationPage(emptyList(), false, true, null, false)
        override suspend fun messages(conversationId: String, cursor: String?, limit: Int) =
            CoreMessagePage(emptyList(), false, true, null, false)
    }

    private companion object {
        const val ACCOUNT_VALUE = "550e8400-e29b-41d4-a716-446655440001"
    }
}
