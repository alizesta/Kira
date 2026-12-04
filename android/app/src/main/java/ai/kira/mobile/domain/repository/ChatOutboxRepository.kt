package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.ChatOutboxEntry
import ai.kira.mobile.domain.model.ChatOutboxRecovery
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.NewChatOutboxEntry

interface ChatOutboxRepository {
    fun prepare(entry: NewChatOutboxEntry): ChatOutboxEntry
    fun markInFlight(accountId: AccountId, deviceId: DeviceId, requestId: String): ChatOutboxEntry
    fun attachConversation(accountId: AccountId, deviceId: DeviceId, requestId: String, conversationId: String)
    fun complete(accountId: AccountId, deviceId: DeviceId, requestId: String, resultMetadata: String): ChatOutboxEntry
    fun markUncertain(accountId: AccountId, deviceId: DeviceId, requestId: String, safeErrorCode: String): ChatOutboxEntry
    fun reject(accountId: AccountId, deviceId: DeviceId, requestId: String, safeErrorCode: String): ChatOutboxEntry
    fun recoverInterrupted(accountId: AccountId, deviceId: DeviceId): ChatOutboxRecovery
    fun unresolved(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, limit: Int = 20): List<ChatOutboxEntry>
}
