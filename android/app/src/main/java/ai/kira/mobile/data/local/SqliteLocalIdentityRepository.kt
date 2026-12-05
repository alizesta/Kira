package ai.kira.mobile.data.local

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import java.util.UUID

class SqliteLocalIdentityRepository(private val database: KiraLocalDatabase) : LocalIdentityRepository {
    @Synchronized
    override fun getOrCreate(): LocalIdentity {
        val db = database.writableDatabase
        db.beginTransaction()
        try {
            val stored = db.rawQuery(
                "SELECT metadata_value FROM app_metadata WHERE metadata_key = ? LIMIT 1",
                arrayOf(DEVICE_ID_KEY)
            ).use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }

            if (stored != null) {
                val deviceId = runCatching { DeviceId(stored) }.getOrElse { error ->
                    throw IllegalStateException(
                        "Stored local device identity is invalid; refusing to rotate the local data scope.",
                        error
                    )
                }
                db.setTransactionSuccessful()
                return LocalIdentity(AccountId("local:${deviceId.value}"), deviceId)
            }

            val deviceId = DeviceId(UUID.randomUUID().toString())
            val inserted = db.insertWithOnConflict(
                "app_metadata", null,
                ContentValues().apply {
                    put("metadata_key", DEVICE_ID_KEY)
                    put("metadata_value", deviceId.value)
                },
                SQLiteDatabase.CONFLICT_REPLACE
            )
            check(inserted != -1L) { "Local device identity could not be persisted." }
            db.setTransactionSuccessful()
            return LocalIdentity(AccountId("local:${deviceId.value}"), deviceId)
        } finally {
            db.endTransaction()
        }
    }

    private companion object { const val DEVICE_ID_KEY = "device_id" }
}
