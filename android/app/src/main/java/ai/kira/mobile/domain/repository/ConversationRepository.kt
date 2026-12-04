package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.ChatMessageRecord
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.ConversationId
import ai.kira.mobile.domain.model.ConversationSummary
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.NewChatMessage
import ai.kira.mobile.domain.model.SessionId

interface ConversationRepository {
    fun create(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, title: String, nowMillis: Long): ConversationSummary
    fun append(message: NewChatMessage): ChatMessageRecord
    fun list(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, limit: Int = 50): List<ConversationSummary>
    fun messages(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, conversationId: ConversationId, limit: Int = 100): List<ChatMessageRecord>
    fun messagesPage(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        conversationId: ConversationId,
        sessionId: SessionId,
        beforeSequenceExclusive: Long? = null,
        limit: Int = 50
    ): List<ChatMessageRecord>
}
