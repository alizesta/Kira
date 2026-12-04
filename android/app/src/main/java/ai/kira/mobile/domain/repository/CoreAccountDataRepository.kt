package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.CoreAccountProfile
import ai.kira.mobile.domain.model.CoreAccountSettings
import ai.kira.mobile.domain.model.CoreCharacterProfileDocument
import ai.kira.mobile.domain.model.CoreConversationPage
import ai.kira.mobile.domain.model.CoreMessagePage

class CoreAccountRevisionConflictException(val currentRevision: Long?) :
    IllegalStateException("Core account settings changed on another client.")

interface CoreAccountDataRepository {
    suspend fun accountProfile(): CoreAccountProfile
    suspend fun getSettings(): CoreAccountSettings
    suspend fun putSettings(expectedRevision: Long, settingsJson: String): CoreAccountSettings
    suspend fun characterProfiles(): List<CoreCharacterProfileDocument>
    suspend fun conversations(
        characterId: String? = null,
        cursor: String? = null,
        limit: Int = 100
    ): CoreConversationPage
    suspend fun messages(
        conversationId: String,
        cursor: String? = null,
        limit: Int = 250
    ): CoreMessagePage
}
