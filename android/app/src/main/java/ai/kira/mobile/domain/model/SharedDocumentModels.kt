package ai.kira.mobile.domain.model

enum class SharedDocumentType { MEMORY, CHARACTER_PROFILE }

data class SharedDocumentKey(
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val type: SharedDocumentType
)

data class RevisionedPayload(
    val revision: Long,
    val payload: String,
    val updatedAtMillis: Long
) {
    init {
        require(revision >= 0L)
        require(payload.length <= MAX_PAYLOAD_CHARS)
        require(updatedAtMillis >= 0L)
    }

    companion object { const val MAX_PAYLOAD_CHARS = 256_000 }
}

data class CachedSharedDocument(
    val serverRevision: Long,
    val payload: String,
    val dirty: Boolean,
    val updatedAtMillis: Long
) {
    init {
        require(serverRevision >= 0L)
        require(payload.length <= RevisionedPayload.MAX_PAYLOAD_CHARS)
        require(updatedAtMillis >= 0L)
    }
}

data class SharedDocumentConflict(
    val baseRevision: Long,
    val localPayload: String,
    val remoteRevision: Long,
    val remotePayload: String,
    val detectedAtMillis: Long
) {
    init {
        require(baseRevision >= 0L && remoteRevision >= 0L)
        require(localPayload.length <= RevisionedPayload.MAX_PAYLOAD_CHARS)
        require(remotePayload.length <= RevisionedPayload.MAX_PAYLOAD_CHARS)
        require(detectedAtMillis >= 0L)
    }
}
