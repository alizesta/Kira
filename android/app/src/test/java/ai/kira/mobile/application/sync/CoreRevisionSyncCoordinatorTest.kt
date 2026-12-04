package ai.kira.mobile.application.sync

import ai.kira.mobile.domain.model.CachedSharedDocument
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.RevisionedPayload
import ai.kira.mobile.domain.model.SharedDocumentConflict
import ai.kira.mobile.domain.model.SharedDocumentKey
import ai.kira.mobile.domain.model.SharedDocumentType
import ai.kira.mobile.domain.repository.SharedDocumentCache
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreRevisionSyncCoordinatorTest {
    private val key = SharedDocumentKey(
        AccountId("account-1"), DeviceId("device-1"), CharacterId.MIKA, SharedDocumentType.MEMORY
    )

    @Test
    fun authenticatedAccountMismatchIsRejectedBeforeRemoteDocumentAccess() {
        val cache = FakeCache()
        val remote = FakeRemote(RevisionedPayload(1, "remote", 1))
        val coordinator = CoreRevisionSyncCoordinator(remote, cache)
        val wrongScope = key.copy(accountId = AccountId("account-2"))

        try {
            coordinator.refresh(wrongScope)
            throw AssertionError("Expected account scope mismatch to be rejected.")
        } catch (_: SecurityException) {
            assertEquals(0, remote.fetchCount)
            assertNull(cache.read(wrongScope))
        }
    }

    @Test
    fun characterDocumentsRemainIsolatedWithinTheSameAccountAndDevice() {
        val kiraKey = key.copy(characterId = CharacterId.KIRA)
        val renKey = key.copy(characterId = CharacterId.REN)
        val cache = FakeCache()
        cache.write(kiraKey, CachedSharedDocument(4, "kira-memory", false, 40))
        cache.write(renKey, CachedSharedDocument(2, "ren-memory", false, 20))

        assertEquals("kira-memory", cache.read(kiraKey)?.payload)
        assertEquals(4L, cache.read(kiraKey)?.serverRevision)
        assertEquals("ren-memory", cache.read(renKey)?.payload)
        assertEquals(2L, cache.read(renKey)?.serverRevision)
    }

    @Test
    fun refreshPreservesDirtyLocalPayloadAndRecordsRemoteConflict() {
        val cache = FakeCache().apply {
            write(key, CachedSharedDocument(2, "local-newer-edit", true, 20))
        }
        val remote = FakeRemote(RevisionedPayload(3, "remote-edit", 30))
        val coordinator = CoreRevisionSyncCoordinator(remote, cache) { 40 }

        val result = coordinator.refresh(key)

        assertEquals(SharedSyncState.CONFLICT, result.state)
        assertEquals("local-newer-edit", cache.read(key)?.payload)
        assertTrue(cache.read(key)?.dirty == true)
        assertEquals("remote-edit", cache.readConflict(key)?.remotePayload)
        assertEquals(2L, cache.readConflict(key)?.baseRevision)
    }

    @Test
    fun sameRevisionWithDifferentPayloadIsRejectedAsCoreProtocolViolation() {
        val cache = FakeCache().apply {
            write(key, CachedSharedDocument(5, "cached-value", false, 50))
        }
        val coordinator = CoreRevisionSyncCoordinator(
            FakeRemote(RevisionedPayload(5, "different-value", 50)), cache
        )

        try {
            coordinator.refresh(key)
            throw AssertionError("Expected unchanged revision payload mutation to be rejected.")
        } catch (error: IllegalStateException) {
            assertTrue(error.message.orEmpty().contains("without advancing"))
        }
        assertEquals("cached-value", cache.read(key)?.payload)
    }

    @Test
    fun staleRemoteSnapshotCannotReplaceNewerCleanCache() {
        val cache = FakeCache().apply {
            write(key, CachedSharedDocument(5, "newer-cache", false, 50))
        }
        val coordinator = CoreRevisionSyncCoordinator(
            FakeRemote(RevisionedPayload(4, "stale-server", 40)), cache
        )

        val result = coordinator.refresh(key)

        assertEquals(SharedSyncState.REMOTE_STALE, result.state)
        assertEquals("newer-cache", cache.read(key)?.payload)
        assertEquals(5L, cache.read(key)?.serverRevision)
    }

    @Test
    fun userCanExplicitlyAcceptRemoteConflictVersion() {
        val cache = FakeCache().apply {
            write(key, CachedSharedDocument(1, "local", true, 10))
            writeConflict(key, SharedDocumentConflict(1, "local", 2, "remote", 20))
        }
        val coordinator = CoreRevisionSyncCoordinator(FakeRemote(RevisionedPayload(2, "remote", 20)), cache)

        val result = coordinator.acceptRemote(key)

        assertEquals(SharedSyncState.UPDATED_FROM_CORE, result.state)
        assertEquals("remote", cache.read(key)?.payload)
        assertEquals(false, cache.read(key)?.dirty)
        assertNull(cache.readConflict(key))
    }

    @Test
    fun retryLocalUsesReviewedRemoteRevisionAsCompareAndSwapBase() {
        val cache = FakeCache().apply {
            write(key, CachedSharedDocument(1, "local", true, 10))
            writeConflict(key, SharedDocumentConflict(1, "local", 2, "remote", 20))
        }
        val remote = FakeRemote(RevisionedPayload(2, "remote", 20))
        val coordinator = CoreRevisionSyncCoordinator(remote, cache)

        val result = coordinator.retryLocalAfterReview(key)

        assertEquals(SharedSyncState.UPDATED_FROM_CORE, result.state)
        assertEquals(2L, remote.lastExpectedRevision)
        assertEquals("local", cache.read(key)?.payload)
        assertEquals(false, cache.read(key)?.dirty)
        assertNull(cache.readConflict(key))
    }

    @Test
    fun failedOptimisticWriteKeepsLocalDraftAndStoresAuthoritativeConflict() {
        val cache = FakeCache().apply {
            write(key, CachedSharedDocument(1, "old-local", false, 10))
        }
        val remote = FakeRemote(RevisionedPayload(2, "newer-remote", 20))
        val coordinator = CoreRevisionSyncCoordinator(remote, cache) { 30 }

        val result = coordinator.saveLocal(key, "edited-local")

        assertEquals(SharedSyncState.CONFLICT, result.state)
        assertEquals("edited-local", cache.read(key)?.payload)
        assertTrue(cache.read(key)?.dirty == true)
        assertEquals("newer-remote", cache.readConflict(key)?.remotePayload)
        assertEquals(1L, cache.readConflict(key)?.baseRevision)
    }

    private class FakeCache : SharedDocumentCache {
        private val documents = mutableMapOf<SharedDocumentKey, CachedSharedDocument>()
        private val conflicts = mutableMapOf<SharedDocumentKey, SharedDocumentConflict>()
        override fun read(key: SharedDocumentKey) = documents[key]
        override fun write(key: SharedDocumentKey, document: CachedSharedDocument): Boolean {
            val current = documents[key]
            if (current != null && document.serverRevision < current.serverRevision) return false
            documents[key] = document
            return true
        }
        override fun readConflict(key: SharedDocumentKey) = conflicts[key]
        override fun writeConflict(key: SharedDocumentKey, conflict: SharedDocumentConflict) { conflicts[key] = conflict }
        override fun clearConflict(key: SharedDocumentKey) { conflicts.remove(key) }
        override fun pruneExpired(nowMillis: Long, maxAgeMillis: Long): Int = 0
        override fun clearCleanScope(accountId: AccountId, deviceId: DeviceId): Int = 0
    }

    private class FakeRemote(var document: RevisionedPayload) : CoreRevisionedDataSource {
        override fun authenticatedAccountId() = "account-1"
        var fetchCount = 0
        var lastExpectedRevision: Long? = null
        override fun fetch(key: SharedDocumentKey): RevisionedPayload { fetchCount++; return document }
        override fun update(key: SharedDocumentKey, expectedRevision: Long, payload: String): RevisionedPayload {
            lastExpectedRevision = expectedRevision
            if (expectedRevision != document.revision) throw CoreRevisionConflictException(document.revision)
            document = RevisionedPayload(document.revision + 1, payload, document.updatedAtMillis + 1)
            return document
        }
    }
}
