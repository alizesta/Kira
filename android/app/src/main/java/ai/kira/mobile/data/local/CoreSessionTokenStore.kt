package ai.kira.mobile.data.local

internal data class StoredCoreSessionTokens(
    val accessToken: String,
    val refreshToken: String,
    val accountId: String?,
    val expiresAtEpochSeconds: Long?,
    val deviceRegistered: Boolean = false
)

internal interface CoreSessionTokenStore {
    fun read(): StoredCoreSessionTokens?
    fun save(tokens: StoredCoreSessionTokens)
    fun accessToken(): String?
    fun clear()
}
