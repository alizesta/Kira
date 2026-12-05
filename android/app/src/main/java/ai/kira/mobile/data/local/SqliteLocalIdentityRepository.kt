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
        val readable = database.readableDatabase
        readStoredDeviceId(readable)?.let { return identityFor(validateStoredDeviceId(it)) }

        val db = database.writableDatabase
        db.beginTransaction()
        try {
            // Re-read after acquiring the write transaction in case another process created it.
            readStoredDeviceId(db)?.let { stored ->
                val existing = validateStoredDeviceId(stored)
                db.setTransactionSuccessful()
                return identityFor(existing)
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
            return identityFor(deviceId)
        } finally {
            db.endTransaction()
        }
    }

    private fun readStoredDeviceId(db: SQLiteDatabase): String? =
        db.rawQuery(
            "SELECT metadata_value FROM app_metadata WHERE metadata_key = ? LIMIT 1",
            arrayOf(DEVICE_ID_KEY)
        ).use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }

    private fun validateStoredDeviceId(value: String): DeviceId =
        runCatching { DeviceId(value) }.getOrElse { error ->
            throw IllegalStateException(
                "Stored local device identity is invalid; refusing to rotate the local data scope.",
                error
            )
        }

    private fun identityFor(deviceId: DeviceId) =
        LocalIdentity(AccountId("local:${deviceId.value}"), deviceId)

    private companion object { const val DEVICE_ID_KEY = "device_id" }
}
