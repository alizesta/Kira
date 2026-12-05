package ai.kira.mobile.data.local

import android.content.ContentValues
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedCoreAccountSettings
import ai.kira.mobile.domain.model.CoreAccountSettingsConflict
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CoreAccountSettingsCache

class SqliteCoreAccountSettingsCache(private val database: KiraLocalDatabase) : CoreAccountSettingsCache {
    @Synchronized
    override fun read(accountId: AccountId, deviceId: DeviceId): CachedCoreAccountSettings? =
        database.readableDatabase.rawQuery(
            """
            SELECT revision, settings_json, updated_at
            FROM core_account_settings WHERE account_id = ? AND device_id = ? LIMIT 1
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value)
        ).use { cursor ->
            if (!cursor.moveToFirst()) null else CachedCoreAccountSettings(
                cursor.getLong(0), cursor.getString(1), cursor.getLong(2)
            )
        }

    @Synchronized
    override fun write(
        accountId: AccountId,
        deviceId: DeviceId,
        settings: CachedCoreAccountSettings
    ): Boolean {
        val db = database.writableDatabase
        db.beginTransaction()
        try {
            val revision = db.rawQuery(
                "SELECT revision FROM core_account_settings WHERE account_id = ? AND device_id = ? LIMIT 1",
                arrayOf(accountId.value, deviceId.value)
            ).use { cursor -> if (cursor.moveToFirst()) cursor.getLong(0) else null }
            if (revision != null && settings.revision < revision) return false
            val inserted = db.insertWithOnConflict(
                "core_account_settings", null,
                ContentValues().apply {
                    put("account_id", accountId.value)
                    put("device_id", deviceId.value)
                    put("revision", settings.revision)
                    put("settings_json", settings.settingsJson)
                    put("updated_at", settings.updatedAtMillis)
                },
                android.database.sqlite.SQLiteDatabase.CONFLICT_REPLACE
            )
            if (inserted == -1L) return false
            db.setTransactionSuccessful()
            return true
        } finally {
            db.endTransaction()
        }
    }

    @Synchronized
    override fun invalidate(accountId: AccountId, deviceId: DeviceId) {
        // This deletes only the clean server snapshot. A pending conflict is durable and retained.
        database.writableDatabase.delete(
            "core_account_settings", "account_id = ? AND device_id = ?",
            arrayOf(accountId.value, deviceId.value)
        )
    }

    @Synchronized
    override fun readConflict(accountId: AccountId, deviceId: DeviceId): CoreAccountSettingsConflict? =
        database.readableDatabase.rawQuery(
            """
            SELECT base_revision, local_settings_json, remote_revision, remote_settings_json, detected_at
            FROM core_account_settings_conflicts
            WHERE account_id = ? AND device_id = ? LIMIT 1
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value)
        ).use { cursor ->
            if (!cursor.moveToFirst()) null else CoreAccountSettingsConflict(
                baseRevision = cursor.getLong(0),
                localSettingsJson = cursor.getString(1),
                remoteRevision = cursor.getLong(2),
                remoteSettingsJson = cursor.getString(3),
                detectedAtMillis = cursor.getLong(4)
            )
        }

    @Synchronized
    override fun writeConflict(
        accountId: AccountId,
        deviceId: DeviceId,
        conflict: CoreAccountSettingsConflict
    ) {
        val inserted = database.writableDatabase.insertWithOnConflict(
            "core_account_settings_conflicts", null,
            ContentValues().apply {
                put("account_id", accountId.value)
                put("device_id", deviceId.value)
                put("base_revision", conflict.baseRevision)
                put("local_settings_json", conflict.localSettingsJson)
                put("remote_revision", conflict.remoteRevision)
                put("remote_settings_json", conflict.remoteSettingsJson)
                put("detected_at", conflict.detectedAtMillis)
            },
            android.database.sqlite.SQLiteDatabase.CONFLICT_REPLACE
        )
        check(inserted != -1L) { "Core account settings conflict could not be persisted." }
    }

    @Synchronized
    override fun clearConflict(accountId: AccountId, deviceId: DeviceId) {
        database.writableDatabase.delete(
            "core_account_settings_conflicts",
            "account_id = ? AND device_id = ?",
            arrayOf(accountId.value, deviceId.value)
        )
    }

    @Synchronized
    override fun pruneExpired(nowMillis: Long, maxAgeMillis: Long): Int {
        require(nowMillis >= 0L && maxAgeMillis >= 0L)
        val cutoff = (nowMillis - maxAgeMillis).coerceAtLeast(0L)
        // Conflict snapshots are in a separate table and are deliberately not deleted by TTL.
        return database.writableDatabase.delete(
            "core_account_settings",
            "updated_at < ?",
            arrayOf(cutoff.toString())
        )
    }
}
