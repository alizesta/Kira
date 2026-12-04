package ai.kira.mobile.application.sync

import ai.kira.mobile.domain.model.RevisionedPayload
import ai.kira.mobile.domain.model.SharedDocumentKey

/** Transport contract implemented by the authenticated Core adapter in the connected-mode layer. */
interface CoreRevisionedApi {
    fun authenticatedAccountId(): String
    fun getMemory(characterId: String): RevisionedPayload
    fun putMemory(characterId: String, expectedRevision: Long, payload: String): RevisionedPayload
    fun getCharacterProfile(characterId: String): RevisionedPayload
    fun putCharacterProfile(characterId: String, expectedRevision: Long, payload: String): RevisionedPayload
}

interface CoreRevisionedDataSource {
    fun authenticatedAccountId(): String
    fun fetch(key: SharedDocumentKey): RevisionedPayload
    fun update(key: SharedDocumentKey, expectedRevision: Long, payload: String): RevisionedPayload
}

class CoreRevisionConflictException(val currentRevision: Long) :
    IllegalStateException("The shared Core document has a newer revision.")

class CoreRevisionedDataSourceAdapter(private val api: CoreRevisionedApi) : CoreRevisionedDataSource {
    override fun authenticatedAccountId(): String = api.authenticatedAccountId()

    override fun fetch(key: SharedDocumentKey): RevisionedPayload = when (key.type) {
        ai.kira.mobile.domain.model.SharedDocumentType.MEMORY -> api.getMemory(key.characterId.value)
        ai.kira.mobile.domain.model.SharedDocumentType.CHARACTER_PROFILE -> api.getCharacterProfile(key.characterId.value)
    }

    override fun update(key: SharedDocumentKey, expectedRevision: Long, payload: String): RevisionedPayload =
        when (key.type) {
            ai.kira.mobile.domain.model.SharedDocumentType.MEMORY ->
                api.putMemory(key.characterId.value, expectedRevision, payload)
            ai.kira.mobile.domain.model.SharedDocumentType.CHARACTER_PROFILE ->
                api.putCharacterProfile(key.characterId.value, expectedRevision, payload)
        }
}
