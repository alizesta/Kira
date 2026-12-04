package ai.kira.mobile.domain.model

data class CachedCoreAccountSettings(
    val revision: Long,
    val settingsJson: String,
    val updatedAtMillis: Long
) {
    init {
        require(revision >= 0L)
        require(settingsJson.length <= CoreAccountSettings.MAX_SETTINGS_CHARS)
        require(updatedAtMillis >= 0L)
    }
}
