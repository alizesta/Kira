package ai.kira.mobile.data.local

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary

class SqliteCharacterPreferencesRepository(private val database: KiraLocalDatabase) : CharacterPreferencesRepository {
    @Synchronized
    override fun get(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, key: String): String? {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        validateKey(key)
        return database.readableDatabase.rawQuery(
            """
            SELECT preference_value FROM character_preferences
            WHERE account_id = ? AND device_id = ? AND character_id = ? AND preference_key = ?
            LIMIT 1
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value, characterId.value, key)
        ).use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
    }

    @Synchronized
    override fun put(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, key: String, value: String) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        validateKey(key)
        require(value.length <= MAX_VALUE_LENGTH) { "Preference value is too long." }
        val values = ContentValues().apply {
            put("account_id", accountId.value)
            put("device_id", deviceId.value)
            put("character_id", characterId.value)
            put("preference_key", key)
            put("preference_value", value)
            put("updated_at", System.currentTimeMillis())
        }
        val inserted = database.writableDatabase.insertWithOnConflict(
            "character_preferences", null, values, SQLiteDatabase.CONFLICT_REPLACE
        )
        check(inserted != -1L) { "Character preference could not be persisted." }
    }

    private fun validateKey(key: String) {
        require(key.matches(Regex("[a-z][a-z0-9_.-]{0,63}")))
    }

    private companion object { const val MAX_VALUE_LENGTH = 4096 }
}
