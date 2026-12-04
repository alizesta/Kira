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

/** Durable, account/device-scoped optimistic-concurrency conflict. */
data class CoreAccountSettingsConflict(
    val baseRevision: Long,
    val localSettingsJson: String,
    val remoteRevision: Long,
    val remoteSettingsJson: String,
    val detectedAtMillis: Long
) {
    init {
        require(baseRevision >= 0L && remoteRevision >= 0L)
        require(localSettingsJson.length <= CoreAccountSettings.MAX_SETTINGS_CHARS)
        require(remoteSettingsJson.length <= CoreAccountSettings.MAX_SETTINGS_CHARS)
        require(detectedAtMillis >= 0L)
    }
}
