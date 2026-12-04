package ai.kira.mobile.domain.model

data class CoreAccountProfile(
    val accountId: String,
    val email: String,
    val displayName: String,
    val linkedIdentities: List<String>,
    val createdAt: String
)

data class CoreAccountSettings(
    val revision: Long,
    val settingsJson: String,
    val updatedAt: String
) {
    init {
        require(revision >= 0L)
        require(settingsJson.length <= MAX_SETTINGS_CHARS)
    }

    companion object { const val MAX_SETTINGS_CHARS = 256_000 }
}

data class CoreCharacterProfileDocument(
    val characterId: CharacterId,
    val revision: Long,
    val payloadJson: String
) {
    init {
        require(revision >= 0L)
        require(payloadJson.length <= CoreAccountSettings.MAX_SETTINGS_CHARS)
    }
}

data class CoreConversationDocument(
    val id: String,
    val characterId: CharacterId,
    val title: String,
    val createdAt: String,
    val updatedAt: String
)

data class CoreMessageDocument(
    val id: String,
    val role: String,
    val content: String,
    val routeJson: String,
    val createdAt: String
)

data class CoreConversationPage(
    val items: List<CoreConversationDocument>,
    val mayBeTruncatedAtServerLimit: Boolean,
    val cursorPaginationAvailable: Boolean,
    val nextCursor: String?,
    val hasMore: Boolean
)

data class CoreMessagePage(
    val items: List<CoreMessageDocument>,
    val mayBeTruncatedAtServerLimit: Boolean,
    val cursorPaginationAvailable: Boolean,
    val nextCursor: String?,
    val hasMore: Boolean
)
