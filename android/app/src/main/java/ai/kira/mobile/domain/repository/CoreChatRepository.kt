package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.CoreChatCompletion
import ai.kira.mobile.domain.model.CoreConversationRef
import ai.kira.mobile.domain.model.DeviceId
import java.util.UUID

interface CoreChatRepository {
    suspend fun createConversation(characterId: CharacterId, title: String): CoreConversationRef

    suspend fun sendMessage(
        conversation: CoreConversationRef,
        deviceId: DeviceId,
        content: String,
        requestId: String = UUID.randomUUID().toString()
    ): CoreChatCompletion
}
