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
 * Reconciles account-shared documents without ever writing device-only preferences.
 * A 409 is surfaced as a durable conflict; no last-write-wins merge is attempted.
 */
class CoreRevisionSyncCoordinator(
    private val remote: CoreRevisionedDataSource,
    private val cache: SharedDocumentCache,
    private val nowMillis: () -> Long = System::currentTimeMillis
) {
    @Synchronized
    fun refresh(key: SharedDocumentKey): SharedSyncResult {
        val remoteDocument = remote.fetch(key)
        val cached = cache.read(key)
        if (cached == null) {
            cache.write(key, remoteDocument.toCache(dirty = false))
            cache.clearConflict(key)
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
        cache.write(key, remoteDocument.toCache(dirty = false))
        cache.clearConflict(key)
        return SharedSyncResult(
            if (remoteDocument.revision == cached.serverRevision) SharedSyncState.UP_TO_DATE
            else SharedSyncState.UPDATED_FROM_CORE,
            remoteDocument.revision
        )
    }

    @Synchronized
    fun saveLocal(key: SharedDocumentKey, payload: String): SharedSyncResult {
        require(payload.length <= RevisionedPayload.MAX_PAYLOAD_CHARS)
        val current = cache.read(key)
        val baseRevision = current?.serverRevision ?: 0L
        cache.write(key, CachedSharedDocument(baseRevision, payload, dirty = true, updatedAtMillis = nowMillis()))
        return try {
            val saved = remote.update(key, baseRevision, payload)
            cache.write(key, saved.toCache(dirty = false))
            cache.clearConflict(key)
            SharedSyncResult(SharedSyncState.UPDATED_FROM_CORE, saved.revision)
        } catch (conflictError: CoreRevisionConflictException) {
            val latest = remote.fetch(key)
            val conflict = SharedDocumentConflict(
                baseRevision, payload, maxOf(conflictError.currentRevision, latest.revision),
                latest.payload, nowMillis()
            )
            cache.writeConflict(key, conflict)
            SharedSyncResult(SharedSyncState.CONFLICT, conflict.remoteRevision, conflict)
        }
    }

    @Synchronized
    fun acceptRemote(key: SharedDocumentKey): SharedSyncResult {
        val conflict = cache.readConflict(key)
            ?: throw IllegalStateException("No shared document conflict is pending.")
        cache.write(
            key,
            CachedSharedDocument(conflict.remoteRevision, conflict.remotePayload, dirty = false, updatedAtMillis = nowMillis())
        )
        cache.clearConflict(key)
        return SharedSyncResult(SharedSyncState.UPDATED_FROM_CORE, conflict.remoteRevision)
    }

    @Synchronized
    fun retryLocalAfterReview(key: SharedDocumentKey): SharedSyncResult {
        val conflict = cache.readConflict(key)
            ?: throw IllegalStateException("No shared document conflict is pending.")
        return try {
            val saved = remote.update(key, conflict.remoteRevision, conflict.localPayload)
            cache.write(key, saved.toCache(dirty = false))
            cache.clearConflict(key)
            SharedSyncResult(SharedSyncState.UPDATED_FROM_CORE, saved.revision)
        } catch (conflictError: CoreRevisionConflictException) {
            val latest = remote.fetch(key)
            val next = conflict.copy(
                baseRevision = conflict.remoteRevision,
                remoteRevision = maxOf(conflictError.currentRevision, latest.revision),
                remotePayload = latest.payload,
                detectedAtMillis = nowMillis()
            )
            cache.writeConflict(key, next)
            SharedSyncResult(SharedSyncState.CONFLICT, next.remoteRevision, next)
        }
    }

    private fun RevisionedPayload.toCache(dirty: Boolean) =
        CachedSharedDocument(revision, payload, dirty, updatedAtMillis)
}
