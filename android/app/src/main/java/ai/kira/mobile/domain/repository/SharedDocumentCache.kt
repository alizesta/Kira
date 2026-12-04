package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.CachedSharedDocument
import ai.kira.mobile.domain.model.SharedDocumentConflict
import ai.kira.mobile.domain.model.SharedDocumentKey

interface SharedDocumentCache {
    fun read(key: SharedDocumentKey): CachedSharedDocument?
    fun write(key: SharedDocumentKey, document: CachedSharedDocument): Boolean
    fun readConflict(key: SharedDocumentKey): SharedDocumentConflict?
    fun writeConflict(key: SharedDocumentKey, conflict: SharedDocumentConflict)
    fun clearConflict(key: SharedDocumentKey)
    fun pruneExpired(nowMillis: Long, maxAgeMillis: Long): Int
    fun clearCleanScope(accountId: AccountId, deviceId: DeviceId): Int
}
