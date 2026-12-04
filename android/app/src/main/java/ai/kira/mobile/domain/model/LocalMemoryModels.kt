package ai.kira.mobile.domain.model

import java.util.UUID

enum class LocalMemoryKind { SESSION, LONG_TERM }

data class LocalMemoryEntry(
    val memoryId: String,
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val kind: LocalMemoryKind,
    val sessionId: SessionId?,
    val content: String,
    val createdAtMillis: Long,
    val expiresAtMillis: Long?
) {
    init {
        require(memoryId.isNotBlank() && memoryId.length <= 128)
        require(content.isNotBlank() && content.length <= MAX_CONTENT_CHARS)
        require(createdAtMillis >= 0L)
        when (kind) {
            LocalMemoryKind.SESSION -> {
                require(sessionId != null && expiresAtMillis != null && expiresAtMillis > createdAtMillis)
            }
            LocalMemoryKind.LONG_TERM -> {
                require(sessionId == null && expiresAtMillis == null)
            }
        }
    }

    companion object { const val MAX_CONTENT_CHARS = 8_000 }
}

data class NewLocalMemory(
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val kind: LocalMemoryKind,
    val sessionId: SessionId?,
    val content: String,
    val createdAtMillis: Long,
    val expiresAtMillis: Long?
) {
    init {
        require(content.isNotBlank() && content.length <= LocalMemoryEntry.MAX_CONTENT_CHARS)
        require(createdAtMillis >= 0L)
        when (kind) {
            LocalMemoryKind.SESSION -> require(sessionId != null && expiresAtMillis != null && expiresAtMillis > createdAtMillis)
            LocalMemoryKind.LONG_TERM -> require(sessionId == null && expiresAtMillis == null)
        }
    }
}
