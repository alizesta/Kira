package ai.kira.mobile.data.local

import android.content.ContentValues
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedCoreAccountSettings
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
            db.insertWithOnConflict(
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
            db.setTransactionSuccessful()
            return true
        } finally {
            db.endTransaction()
        }
    }

    @Synchronized
    override fun invalidate(accountId: AccountId, deviceId: DeviceId) {
        database.writableDatabase.delete(
            "core_account_settings", "account_id = ? AND device_id = ?",
            arrayOf(accountId.value, deviceId.value)
        )
    }
}
