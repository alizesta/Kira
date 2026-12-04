package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.CachedSharedDocument
import ai.kira.mobile.domain.model.SharedDocumentConflict
import ai.kira.mobile.domain.model.SharedDocumentKey

interface SharedDocumentCache {
    fun read(key: SharedDocumentKey): CachedSharedDocument?
    fun write(key: SharedDocumentKey, document: CachedSharedDocument): Boolean
    fun readConflict(key: SharedDocumentKey): SharedDocumentConflict?
    fun writeConflict(key: SharedDocumentKey, conflict: SharedDocumentConflict)
    fun clearConflict(key: SharedDocumentKey)
}
