package ai.kira.mobile.data.local

import android.content.ContentValues
import ai.kira.mobile.domain.model.CachedSharedDocument
import ai.kira.mobile.domain.model.SharedDocumentConflict
import ai.kira.mobile.domain.model.SharedDocumentKey
import ai.kira.mobile.domain.model.SharedDocumentType
import ai.kira.mobile.domain.repository.SharedDocumentCache

class SqliteSharedDocumentCache(private val database: KiraLocalDatabase) : SharedDocumentCache {
    @Synchronized
    override fun read(key: SharedDocumentKey): CachedSharedDocument? =
        database.readableDatabase.rawQuery(
            """
            SELECT server_revision, payload, dirty, updated_at
            FROM core_shared_documents
            WHERE account_id = ? AND device_id = ? AND character_id = ? AND document_type = ?
            LIMIT 1
            """.trimIndent(),
            key.arguments()
        ).use { cursor ->
            if (!cursor.moveToFirst()) null else CachedSharedDocument(
                cursor.getLong(0), cursor.getString(1), cursor.getInt(2) == 1, cursor.getLong(3)
            )
        }

    @Synchronized
    override fun write(key: SharedDocumentKey, document: CachedSharedDocument): Boolean {
        val db = database.writableDatabase
        db.beginTransaction()
        try {
            val currentRevision = db.rawQuery(
                """
                SELECT server_revision FROM core_shared_documents
                WHERE account_id = ? AND device_id = ? AND character_id = ? AND document_type = ?
                LIMIT 1
                """.trimIndent(),
                key.arguments()
            ).use { cursor -> if (cursor.moveToFirst()) cursor.getLong(0) else null }
            if (currentRevision != null && document.serverRevision < currentRevision) return false
            val inserted = db.insertWithOnConflict(
                "core_shared_documents", null,
                ContentValues().apply {
                    put("account_id", key.accountId.value)
                    put("device_id", key.deviceId.value)
                    put("character_id", key.characterId.value)
                    put("document_type", key.type.name)
                    put("server_revision", document.serverRevision)
                    put("payload", document.payload)
                    put("dirty", if (document.dirty) 1 else 0)
                    put("updated_at", document.updatedAtMillis)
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
    override fun readConflict(key: SharedDocumentKey): SharedDocumentConflict? =
        database.readableDatabase.rawQuery(
            """
            SELECT base_revision, local_payload, remote_revision, remote_payload, detected_at
            FROM core_shared_conflicts
            WHERE account_id = ? AND device_id = ? AND character_id = ? AND document_type = ?
            LIMIT 1
            """.trimIndent(),
            key.arguments()
        ).use { cursor ->
            if (!cursor.moveToFirst()) null else SharedDocumentConflict(
                cursor.getLong(0), cursor.getString(1), cursor.getLong(2),
                cursor.getString(3), cursor.getLong(4)
            )
        }

    @Synchronized
    override fun writeConflict(key: SharedDocumentKey, conflict: SharedDocumentConflict) {
        val inserted = database.writableDatabase.insertWithOnConflict(
            "core_shared_conflicts", null,
            ContentValues().apply {
                put("account_id", key.accountId.value)
                put("device_id", key.deviceId.value)
                put("character_id", key.characterId.value)
                put("document_type", key.type.name)
                put("base_revision", conflict.baseRevision)
                put("local_payload", conflict.localPayload)
                put("remote_revision", conflict.remoteRevision)
                put("remote_payload", conflict.remotePayload)
                put("detected_at", conflict.detectedAtMillis)
            },
            android.database.sqlite.SQLiteDatabase.CONFLICT_REPLACE
        )
        check(inserted != -1L) { "Shared document conflict could not be persisted." }
    }

    @Synchronized
    override fun clearConflict(key: SharedDocumentKey) {
        database.writableDatabase.delete(
            "core_shared_conflicts",
            "account_id = ? AND device_id = ? AND character_id = ? AND document_type = ?",
            key.arguments()
        )
    }

    @Synchronized
    override fun pruneExpired(nowMillis: Long, maxAgeMillis: Long): Int {
        require(nowMillis >= 0L && maxAgeMillis >= 0L)
        val cutoff = (nowMillis - maxAgeMillis).coerceAtLeast(0L)
        // Dirty local writes and durable conflict snapshots are never removed by TTL.
        return database.writableDatabase.delete(
            "core_shared_documents",
            "dirty = 0 AND updated_at < ?",
            arrayOf(cutoff.toString())
        )
    }

    @Synchronized
    override fun clearCleanScope(
        accountId: ai.kira.mobile.domain.model.AccountId,
        deviceId: ai.kira.mobile.domain.model.DeviceId
    ): Int = database.writableDatabase.delete(
        "core_shared_documents",
        "account_id = ? AND device_id = ? AND dirty = 0",
        arrayOf(accountId.value, deviceId.value)
    )

    private fun SharedDocumentKey.arguments() = arrayOf(
        accountId.value, deviceId.value, characterId.value, type.name
    )
}
