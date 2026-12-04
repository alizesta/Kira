package ai.kira.mobile.application.sync

import ai.kira.mobile.domain.model.CachedSharedDocument
import ai.kira.mobile.domain.model.RevisionedPayload
import ai.kira.mobile.domain.model.SharedDocumentConflict
import ai.kira.mobile.domain.model.SharedDocumentKey
import ai.kira.mobile.domain.repository.SharedDocumentCache

enum class SharedSyncState { UP_TO_DATE, UPDATED_FROM_CORE, LOCAL_PENDING, CONFLICT, REMOTE_STALE }

data class SharedSyncResult(
    val state: SharedSyncState,
    val serverRevision: Long,
    val conflict: SharedDocumentConflict? = null
)

/**
 * Revision-aware shared document sync. Dirty local payloads and conflict snapshots
 * are never aged out or overwritten by a background refresh.
 */
class CoreRevisionSyncCoordinator(
    private val remote: CoreRevisionedDataSource,
    private val cache: SharedDocumentCache,
    private val nowMillis: () -> Long = System::currentTimeMillis
) {
    @Synchronized
    fun refresh(key: SharedDocumentKey): SharedSyncResult {
        verifyAccountScope(key)
        cache.pruneExpired(nowMillis(), CACHE_TTL_MILLIS)
        cache.readConflict(key)?.let { conflict ->
            return SharedSyncResult(SharedSyncState.CONFLICT, conflict.remoteRevision, conflict)
        }

        val remoteDocument = remote.fetch(key)
        val cached = cache.read(key)
        if (cached != null && remoteDocument.revision == cached.serverRevision &&
            remoteDocument.payload != cached.payload
        ) {
            throw IllegalStateException("Core changed a shared document without advancing its revision.")
        }
        if (cached == null) {
            if (!cache.write(key, remoteDocument.toCache(dirty = false))) {
                val latest = cache.read(key)
                return SharedSyncResult(SharedSyncState.REMOTE_STALE, latest?.serverRevision ?: remoteDocument.revision)
            }
            return SharedSyncResult(SharedSyncState.UPDATED_FROM_CORE, remoteDocument.revision)
        }
        if (cached.dirty) {
            if (remoteDocument.revision > cached.serverRevision) {
                val conflict = SharedDocumentConflict(
                    cached.serverRevision, cached.payload,
                    remoteDocument.revision, remoteDocument.payload, nowMillis()
                )
                cache.writeConflict(key, conflict)
                return SharedSyncResult(SharedSyncState.CONFLICT, remoteDocument.revision, conflict)
            }
            if (remoteDocument.revision < cached.serverRevision) {
                return SharedSyncResult(SharedSyncState.REMOTE_STALE, cached.serverRevision)
            }
            return SharedSyncResult(SharedSyncState.LOCAL_PENDING, cached.serverRevision)
        }
        if (remoteDocument.revision < cached.serverRevision) {
            return SharedSyncResult(SharedSyncState.REMOTE_STALE, cached.serverRevision)
        }
        if (!cache.write(key, remoteDocument.toCache(dirty = false))) {
            val latest = cache.read(key)
            return SharedSyncResult(SharedSyncState.REMOTE_STALE, latest?.serverRevision ?: cached.serverRevision)
        }
        return SharedSyncResult(
            if (remoteDocument.revision == cached.serverRevision) SharedSyncState.UP_TO_DATE
            else SharedSyncState.UPDATED_FROM_CORE,
            remoteDocument.revision
        )
    }

    @Synchronized
    fun saveLocal(key: SharedDocumentKey, payload: String): SharedSyncResult {
        verifyAccountScope(key)
        require(payload.length <= RevisionedPayload.MAX_PAYLOAD_CHARS)
        cache.pruneExpired(nowMillis(), CACHE_TTL_MILLIS)
        cache.readConflict(key)?.let { conflict ->
            return SharedSyncResult(SharedSyncState.CONFLICT, conflict.remoteRevision, conflict)
        }
        val current = cache.read(key)
        val baseRevision = current?.serverRevision ?: 0L
        if (!cache.write(key, CachedSharedDocument(baseRevision, payload, dirty = true, updatedAtMillis = nowMillis()))) {
            val latest = cache.read(key)
            return SharedSyncResult(SharedSyncState.REMOTE_STALE, latest?.serverRevision ?: baseRevision)
        }
        return try {
            val saved = remote.update(key, baseRevision, payload)
            require(saved.revision > baseRevision) { "Core did not advance the revision after a successful update." }
            if (!cache.write(key, saved.toCache(dirty = false))) {
                val latest = cache.read(key)
                return SharedSyncResult(SharedSyncState.REMOTE_STALE, latest?.serverRevision ?: saved.revision)
            }
            cache.clearConflict(key)
            SharedSyncResult(SharedSyncState.UPDATED_FROM_CORE, saved.revision)
        } catch (conflictError: CoreRevisionConflictException) {
            val latest = remote.fetch(key)
            if (latest.revision != conflictError.currentRevision) {
                throw IllegalStateException("Core conflict revision did not match the subsequent authoritative read.")
            }
            val conflict = SharedDocumentConflict(
                baseRevision, payload, latest.revision, latest.payload, nowMillis()
            )
            // Keep the dirty local row intact; the authoritative remote version is
            // already captured in the durable conflict snapshot and is accepted explicitly.
            cache.writeConflict(key, conflict)
            SharedSyncResult(SharedSyncState.CONFLICT, conflict.remoteRevision, conflict)
        }
    }

    @Synchronized
    fun acceptRemote(key: SharedDocumentKey): SharedSyncResult {
        verifyAccountScope(key)
        val conflict = cache.readConflict(key)
            ?: throw IllegalStateException("No shared document conflict is pending.")
        if (!cache.write(
            key,
            CachedSharedDocument(conflict.remoteRevision, conflict.remotePayload, dirty = false, updatedAtMillis = nowMillis())
        )) {
            val latest = cache.read(key)
            return SharedSyncResult(SharedSyncState.REMOTE_STALE, latest?.serverRevision ?: conflict.remoteRevision)
        }
        cache.clearConflict(key)
        return SharedSyncResult(SharedSyncState.UPDATED_FROM_CORE, conflict.remoteRevision)
    }

    @Synchronized
    fun retryLocalAfterReview(key: SharedDocumentKey): SharedSyncResult {
        verifyAccountScope(key)
        val conflict = cache.readConflict(key)
            ?: throw IllegalStateException("No shared document conflict is pending.")
        return try {
            val saved = remote.update(key, conflict.remoteRevision, conflict.localPayload)
            require(saved.revision > conflict.remoteRevision) { "Core did not advance the revision after a successful update." }
            if (!cache.write(key, saved.toCache(dirty = false))) {
                val latest = cache.read(key)
                return SharedSyncResult(SharedSyncState.REMOTE_STALE, latest?.serverRevision ?: saved.revision)
            }
            cache.clearConflict(key)
            SharedSyncResult(SharedSyncState.UPDATED_FROM_CORE, saved.revision)
        } catch (conflictError: CoreRevisionConflictException) {
            val latest = remote.fetch(key)
            if (latest.revision != conflictError.currentRevision) {
                throw IllegalStateException("Core conflict revision did not match the subsequent authoritative read.")
            }
            val next = conflict.copy(
                baseRevision = conflict.remoteRevision,
                remoteRevision = latest.revision,
                remotePayload = latest.payload,
                detectedAtMillis = nowMillis()
            )
            // Preserve the local draft while updating only the durable remote conflict side.
            cache.writeConflict(key, next)
            SharedSyncResult(SharedSyncState.CONFLICT, next.remoteRevision, next)
        }
    }

    private fun verifyAccountScope(key: SharedDocumentKey) {
        val authenticatedAccount = remote.authenticatedAccountId()
        if (authenticatedAccount != key.accountId.value) {
            throw SecurityException("Authenticated Core account does not match the requested shared-document cache scope.")
        }
    }

    private fun RevisionedPayload.toCache(dirty: Boolean) =
        CachedSharedDocument(revision, payload, dirty, updatedAtMillis)

    private companion object {
        const val CACHE_TTL_MILLIS = 30L * 24L * 60L * 60L * 1000L
    }
}
