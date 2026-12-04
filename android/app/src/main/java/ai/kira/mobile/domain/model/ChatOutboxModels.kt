package ai.kira.mobile.domain.model

import java.util.UUID

enum class ChatOutboxMode { DEVICE, CONNECTED }

enum class ChatOutboxStatus {
    PREPARED, IN_FLIGHT, COMPLETED, UNCERTAIN, ABANDONED, REJECTED
}

data class NewChatOutboxEntry(
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val requestId: String,
    val mode: ChatOutboxMode,
    val requestText: String,
    val createdAtMillis: Long
) {
    init {
        require(isValidRequestId(requestId))
        require(requestText.isNotBlank() && requestText.length <= MAX_REQUEST_TEXT_CHARS)
        require(createdAtMillis >= 0L)
    }
}

data class ChatOutboxEntry(
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val requestId: String,
    val mode: ChatOutboxMode,
    val status: ChatOutboxStatus,
    val requestFingerprint: String,
    val requestLength: Int,
    val conversationId: String?,
    val resultMetadata: String,
    val safeErrorCode: String,
    val createdAtMillis: Long,
    val updatedAtMillis: Long
)

data class ChatOutboxRecovery(
    val abandonedBeforeSend: Int,
    val uncertainAfterDispatch: Int,
    val unresolved: List<ChatOutboxEntry>
)

object ChatOutboxStateMachine {
    fun canTransition(from: ChatOutboxStatus, to: ChatOutboxStatus): Boolean = when (from) {
        ChatOutboxStatus.PREPARED -> to == ChatOutboxStatus.IN_FLIGHT ||
            to == ChatOutboxStatus.ABANDONED || to == ChatOutboxStatus.REJECTED
        ChatOutboxStatus.IN_FLIGHT -> to == ChatOutboxStatus.COMPLETED ||
            to == ChatOutboxStatus.UNCERTAIN || to == ChatOutboxStatus.REJECTED
        ChatOutboxStatus.COMPLETED,
        ChatOutboxStatus.UNCERTAIN,
        ChatOutboxStatus.ABANDONED,
        ChatOutboxStatus.REJECTED -> false
    }

    fun recoveredStatus(status: ChatOutboxStatus): ChatOutboxStatus? = when (status) {
        ChatOutboxStatus.PREPARED -> ChatOutboxStatus.ABANDONED
        ChatOutboxStatus.IN_FLIGHT -> ChatOutboxStatus.UNCERTAIN
        else -> null
    }
}

private fun isValidRequestId(value: String): Boolean =
    value.length == 36 && runCatching { UUID.fromString(value).toString() == value.lowercase() }.getOrDefault(false)

const val MAX_REQUEST_TEXT_CHARS = 120_000
