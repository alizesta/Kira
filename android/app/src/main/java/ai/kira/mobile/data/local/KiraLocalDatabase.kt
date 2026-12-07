package ai.kira.mobile.data.local

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteException
import android.database.sqlite.SQLiteOpenHelper
import java.security.MessageDigest

/** Device-local database; the legacy kira_local_core.db is never opened or modified here. */
class KiraLocalDatabase(context: Context) :
    SQLiteOpenHelper(context.applicationContext, DATABASE_NAME, null, DATABASE_VERSION) {

    init { setWriteAheadLoggingEnabled(true) }

    /**
     * Clears every app-owned local record while preserving the database schema.
     * SQLite cleanup reduces recoverable remnants but cannot promise forensic erasure on flash.
     */
    @Synchronized
    fun eraseAllLocalData() {
        val db = writableDatabase
        db.execSQL("PRAGMA secure_delete = ON")
        db.beginTransaction()
        try {
            listOf(
                "messages", "local_memory", "conversations", "sessions",
                "character_preferences", "device_preferences", "provider_models",
                "provider_routes", "core_shared_documents", "core_shared_conflicts",
                "core_account_settings", "core_account_settings_conflicts",
                "chat_outbox", "app_metadata"
            ).forEach { table -> db.delete(table, null, null) }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        db.rawQuery("PRAGMA wal_checkpoint(TRUNCATE)", null).use { cursor ->
            if (!cursor.moveToFirst() || cursor.getInt(0) != 0) {
                throw SQLiteException("Local database checkpoint did not complete; retry local data erasure.")
            }
        }
        db.execSQL("VACUUM")
    }

    override fun onConfigure(db: SQLiteDatabase) {
        super.onConfigure(db)
        db.setForeignKeyConstraintsEnabled(true)
    }

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL("CREATE TABLE app_metadata(metadata_key TEXT PRIMARY KEY NOT NULL, metadata_value TEXT NOT NULL)")
        db.execSQL(
            """
            CREATE TABLE sessions (
                account_id TEXT NOT NULL, device_id TEXT NOT NULL,
                character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
                session_id TEXT NOT NULL, started_at INTEGER NOT NULL, last_active_at INTEGER NOT NULL,
                PRIMARY KEY(account_id, device_id, session_id),
                UNIQUE(account_id, device_id, character_id, session_id)
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE conversations (
                account_id TEXT NOT NULL, device_id TEXT NOT NULL,
                character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
                conversation_id TEXT NOT NULL, session_id TEXT NOT NULL,
                title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                PRIMARY KEY(account_id, device_id, conversation_id),
                UNIQUE(account_id, device_id, character_id, conversation_id, session_id),
                FOREIGN KEY(account_id, device_id, character_id, session_id)
                    REFERENCES sessions(account_id, device_id, character_id, session_id)
                    ON DELETE RESTRICT
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE messages (
                account_id TEXT NOT NULL, device_id TEXT NOT NULL,
                character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
                conversation_id TEXT NOT NULL, session_id TEXT NOT NULL, message_id TEXT NOT NULL, turn_id TEXT NOT NULL,
                role TEXT NOT NULL CHECK(role IN ('user','assistant','system')),
                content TEXT NOT NULL CHECK(length(content) BETWEEN 1 AND 100000),
                route TEXT NOT NULL DEFAULT '', sequence INTEGER NOT NULL CHECK(sequence > 0),
                created_at INTEGER NOT NULL,
                PRIMARY KEY(account_id, device_id, message_id),
                UNIQUE(account_id, device_id, conversation_id, sequence),
                FOREIGN KEY(account_id, device_id, character_id, conversation_id, session_id)
                    REFERENCES conversations(account_id, device_id, character_id, conversation_id, session_id)
                    ON DELETE CASCADE,
                FOREIGN KEY(account_id, device_id, character_id, session_id)
                    REFERENCES sessions(account_id, device_id, character_id, session_id)
                    ON DELETE RESTRICT
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE character_preferences (
                account_id TEXT NOT NULL, device_id TEXT NOT NULL,
                character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
                preference_key TEXT NOT NULL CHECK(length(preference_key) BETWEEN 1 AND 64),
                preference_value TEXT NOT NULL CHECK(length(preference_value) <= 4096),
                updated_at INTEGER NOT NULL,
                PRIMARY KEY(account_id, device_id, character_id, preference_key)
            )
            """.trimIndent()
        )
        db.execSQL(
            """
            CREATE TABLE device_preferences (
                account_id TEXT NOT NULL,
                device_id TEXT NOT NULL,
                preference_key TEXT NOT NULL CHECK(length(preference_key) BETWEEN 1 AND 64),
                preference_value TEXT NOT NULL CHECK(length(preference_value) <= 4096),
                updated_at INTEGER NOT NULL,
                PRIMARY KEY(account_id, device_id, preference_key)
            )
            """.trimIndent()
        )
        db.execSQL("""
            CREATE TABLE provider_models (
                account_id TEXT NOT NULL, device_id TEXT NOT NULL, provider_id TEXT NOT NULL,
                model_id TEXT NOT NULL, supports_chat INTEGER NOT NULL CHECK(supports_chat IN (0,1)),
                verified_free INTEGER NOT NULL CHECK(verified_free IN (0,1)), refreshed_at INTEGER NOT NULL,
                PRIMARY KEY(account_id, device_id, provider_id, model_id)
            )
            """.trimIndent())
        db.execSQL("""
            CREATE TABLE provider_routes (
                account_id TEXT NOT NULL, device_id TEXT NOT NULL, provider_id TEXT NOT NULL,
                model_id TEXT NOT NULL, base_url TEXT NOT NULL, enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
                priority INTEGER NOT NULL CHECK(priority >= 0), encrypted_api_key TEXT NOT NULL,
                updated_at INTEGER NOT NULL, PRIMARY KEY(account_id, device_id, provider_id)
            )
            """.trimIndent())
        db.execSQL("CREATE UNIQUE INDEX idx_messages_turn_role ON messages(account_id, device_id, conversation_id, turn_id, role)")
        db.execSQL("CREATE INDEX idx_provider_routes_priority ON provider_routes(account_id, device_id, enabled, priority)")
        db.execSQL("CREATE INDEX idx_conversations_scope_updated ON conversations(account_id, device_id, character_id, updated_at DESC)")
        createLocalMemoryTable(db)
        createCoreSharedCacheTables(db)
        createCoreAccountSettingsCacheTable(db)
        createCoreAccountSettingsConflictTable(db)
        createChatOutboxTable(db)
        db.execSQL("CREATE INDEX idx_messages_conversation_sequence ON messages(account_id, device_id, conversation_id, sequence)")
        db.execSQL("CREATE INDEX idx_sessions_character_activity ON sessions(account_id, device_id, character_id, last_active_at DESC)")
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        if (newVersion < oldVersion) throw SQLiteException("Database downgrade is not supported.")
        for (targetVersion in (oldVersion + 1)..newVersion) {
            val migration = MIGRATIONS[targetVersion]
                ?: throw SQLiteException("Missing safe migration to database version $targetVersion.")
            migration(db)
        }
    }

    override fun onDowngrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        throw SQLiteException("Refusing destructive database downgrade from $oldVersion to $newVersion.")
    }

    private companion object {
        const val DATABASE_NAME = "kira_android.db"
        const val DATABASE_VERSION = 8
        val MIGRATIONS: Map<Int, (SQLiteDatabase) -> Unit> = mapOf(
            2 to ::migrateToVersion2,
            3 to ::migrateToVersion3,
            4 to ::migrateToVersion4,
            5 to ::migrateToVersion5,
            6 to ::migrateToVersion6,
            7 to ::migrateToVersion7,
            8 to ::migrateToVersion8
        )

        private fun migrateToVersion4(db: SQLiteDatabase) {
            createCoreSharedCacheTables(db)
        }

        private fun migrateToVersion5(db: SQLiteDatabase) {
            createCoreAccountSettingsCacheTable(db)
        }

        private fun migrateToVersion6(db: SQLiteDatabase) {
            createChatOutboxTable(db)
        }

        /** Removes retained message text from v6 outbox rows, keeping only a SHA-256 fingerprint. */
        private fun migrateToVersion7(db: SQLiteDatabase) {
            val alreadyHasFingerprint = db.rawQuery("PRAGMA table_info(chat_outbox)", null).use { cursor ->
                var found = false
                while (cursor.moveToNext()) {
                    if (cursor.getString(cursor.getColumnIndexOrThrow("name")) == "request_fingerprint") found = true
                }
                found
            }
            if (alreadyHasFingerprint) return

            data class LegacyRow(
                val accountId: String,
                val deviceId: String,
                val characterId: String,
                val requestId: String,
                val mode: String,
                val status: String,
                val requestText: String,
                val conversationId: String?,
                val resultMetadata: String,
                val safeErrorCode: String,
                val createdAt: Long,
                val updatedAt: Long
            )
            val legacyRows = db.rawQuery("SELECT * FROM chat_outbox", null).use { cursor ->
                buildList {
                    while (cursor.moveToNext()) {
                        add(LegacyRow(
                            cursor.getString(cursor.getColumnIndexOrThrow("account_id")),
                            cursor.getString(cursor.getColumnIndexOrThrow("device_id")),
                            cursor.getString(cursor.getColumnIndexOrThrow("character_id")),
                            cursor.getString(cursor.getColumnIndexOrThrow("request_id")),
                            cursor.getString(cursor.getColumnIndexOrThrow("execution_mode")),
                            cursor.getString(cursor.getColumnIndexOrThrow("status")),
                            cursor.getString(cursor.getColumnIndexOrThrow("request_text")),
                            cursor.getString(cursor.getColumnIndexOrThrow("conversation_id")),
                            cursor.getString(cursor.getColumnIndexOrThrow("result_metadata")),
                            cursor.getString(cursor.getColumnIndexOrThrow("safe_error_code")),
                            cursor.getLong(cursor.getColumnIndexOrThrow("created_at")),
                            cursor.getLong(cursor.getColumnIndexOrThrow("updated_at"))
                        ))
                    }
                }
            }
            db.execSQL("ALTER TABLE chat_outbox RENAME TO chat_outbox_legacy_v6")
            db.execSQL("DROP INDEX IF EXISTS idx_chat_outbox_scope_status")
            createChatOutboxTable(db)
            legacyRows.forEach { row ->
                val values = ContentValues().apply {
                    put("account_id", row.accountId)
                    put("device_id", row.deviceId)
                    put("character_id", row.characterId)
                    put("request_id", row.requestId)
                    put("execution_mode", row.mode)
                    put("status", row.status)
                    put("request_fingerprint", sha256Fingerprint(row.requestText))
                    put("request_length", row.requestText.length)
                    if (row.conversationId == null) putNull("conversation_id") else put("conversation_id", row.conversationId)
                    put("result_metadata", row.resultMetadata)
                    put("safe_error_code", row.safeErrorCode)
                    put("created_at", row.createdAt)
                    put("updated_at", row.updatedAt)
                }
                db.insertOrThrow("chat_outbox", null, values)
            }
            db.execSQL("DROP TABLE chat_outbox_legacy_v6")
        }

        private fun sha256Fingerprint(value: String): String {
            val digest = MessageDigest.getInstance("SHA-256").digest(value.toByteArray(Charsets.UTF_8))
            val hex = "0123456789abcdef"
            return buildString(digest.size * 2) {
                digest.forEach { byte ->
                    val unsigned = byte.toInt() and 0xff
                    append(hex[unsigned ushr 4])
                    append(hex[unsigned and 0x0f])
                }
            }
        }

        private fun createChatOutboxTable(db: SQLiteDatabase) {
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS chat_outbox (
                    account_id TEXT NOT NULL,
                    device_id TEXT NOT NULL,
                    character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
                    request_id TEXT NOT NULL,
                    execution_mode TEXT NOT NULL CHECK(execution_mode IN ('DEVICE','CONNECTED')),
                    status TEXT NOT NULL CHECK(status IN ('PREPARED','IN_FLIGHT','COMPLETED','UNCERTAIN','ABANDONED','REJECTED')),
                    request_fingerprint TEXT NOT NULL CHECK(length(request_fingerprint) = 64),
                    request_length INTEGER NOT NULL CHECK(request_length BETWEEN 1 AND 120000),
                    conversation_id TEXT,
                    result_metadata TEXT NOT NULL DEFAULT '' CHECK(length(result_metadata) <= 8000),
                    safe_error_code TEXT NOT NULL DEFAULT '' CHECK(length(safe_error_code) <= 80),
                    created_at INTEGER NOT NULL CHECK(created_at >= 0),
                    updated_at INTEGER NOT NULL CHECK(updated_at >= 0),
                    PRIMARY KEY(account_id, device_id, request_id)
                )
            """.trimIndent())
            db.execSQL("""
                CREATE INDEX IF NOT EXISTS idx_chat_outbox_scope_status
                ON chat_outbox(account_id, device_id, character_id, status, created_at DESC)
            """.trimIndent())
        }

        private fun createCoreAccountSettingsCacheTable(db: SQLiteDatabase) {
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS core_account_settings (
                    account_id TEXT NOT NULL,
                    device_id TEXT NOT NULL,
                    revision INTEGER NOT NULL CHECK(revision >= 0),
                    settings_json TEXT NOT NULL CHECK(length(settings_json) <= 256000),
                    updated_at INTEGER NOT NULL CHECK(updated_at >= 0),
                    PRIMARY KEY(account_id, device_id)
                )
            """.trimIndent())
        }

        private fun migrateToVersion8(db: SQLiteDatabase) {
            createCoreAccountSettingsConflictTable(db)
        }

        private fun createCoreAccountSettingsConflictTable(db: SQLiteDatabase) {
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS core_account_settings_conflicts (
                    account_id TEXT NOT NULL,
                    device_id TEXT NOT NULL,
                    base_revision INTEGER NOT NULL CHECK(base_revision >= 0),
                    local_settings_json TEXT NOT NULL CHECK(length(local_settings_json) <= 256000),
                    remote_revision INTEGER NOT NULL CHECK(remote_revision >= 0),
                    remote_settings_json TEXT NOT NULL CHECK(length(remote_settings_json) <= 256000),
                    detected_at INTEGER NOT NULL CHECK(detected_at >= 0),
                    PRIMARY KEY(account_id, device_id)
                )
            """.trimIndent())
        }

        private fun createCoreSharedCacheTables(db: SQLiteDatabase) {
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS core_shared_documents (
                    account_id TEXT NOT NULL,
                    device_id TEXT NOT NULL,
                    character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
                    document_type TEXT NOT NULL CHECK(document_type IN ('MEMORY','CHARACTER_PROFILE')),
                    server_revision INTEGER NOT NULL CHECK(server_revision >= 0),
                    payload TEXT NOT NULL CHECK(length(payload) <= 256000),
                    dirty INTEGER NOT NULL CHECK(dirty IN (0,1)),
                    updated_at INTEGER NOT NULL CHECK(updated_at >= 0),
                    PRIMARY KEY(account_id, device_id, character_id, document_type)
                )
            """.trimIndent())
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS core_shared_conflicts (
                    account_id TEXT NOT NULL,
                    device_id TEXT NOT NULL,
                    character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
                    document_type TEXT NOT NULL CHECK(document_type IN ('MEMORY','CHARACTER_PROFILE')),
                    base_revision INTEGER NOT NULL CHECK(base_revision >= 0),
                    local_payload TEXT NOT NULL CHECK(length(local_payload) <= 256000),
                    remote_revision INTEGER NOT NULL CHECK(remote_revision >= 0),
                    remote_payload TEXT NOT NULL CHECK(length(remote_payload) <= 256000),
                    detected_at INTEGER NOT NULL CHECK(detected_at >= 0),
                    PRIMARY KEY(account_id, device_id, character_id, document_type)
                )
            """.trimIndent())
        }

        private fun migrateToVersion3(db: SQLiteDatabase) {
            createLocalMemoryTable(db)
        }

        private fun createLocalMemoryTable(db: SQLiteDatabase) {
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS local_memory (
                    account_id TEXT NOT NULL,
                    device_id TEXT NOT NULL,
                    character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
                    memory_id TEXT NOT NULL,
                    kind TEXT NOT NULL CHECK(kind IN ('SESSION','LONG_TERM')),
                    session_id TEXT,
                    content TEXT NOT NULL CHECK(length(content) BETWEEN 1 AND 8000),
                    created_at INTEGER NOT NULL CHECK(created_at >= 0),
                    expires_at INTEGER,
                    PRIMARY KEY(account_id, device_id, memory_id),
                    CHECK(
                        (kind = 'SESSION' AND session_id IS NOT NULL AND expires_at IS NOT NULL AND expires_at > created_at)
                        OR
                        (kind = 'LONG_TERM' AND session_id IS NULL AND expires_at IS NULL)
                    ),
                    FOREIGN KEY(account_id, device_id, character_id, session_id)
                        REFERENCES sessions(account_id, device_id, character_id, session_id)
                        ON DELETE CASCADE
                )
            """.trimIndent())
            db.execSQL("CREATE INDEX IF NOT EXISTS idx_local_memory_scope ON local_memory(account_id, device_id, character_id, kind, created_at DESC)")
            db.execSQL("CREATE INDEX IF NOT EXISTS idx_local_memory_expiry ON local_memory(account_id, device_id, expires_at)")
        }

        private fun migrateToVersion2(db: SQLiteDatabase) {
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS device_preferences (
                    account_id TEXT NOT NULL, device_id TEXT NOT NULL,
                    preference_key TEXT NOT NULL CHECK(length(preference_key) BETWEEN 1 AND 64),
                    preference_value TEXT NOT NULL CHECK(length(preference_value) <= 4096),
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY(account_id, device_id, preference_key)
                )
            """.trimIndent())
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS provider_models (
                    account_id TEXT NOT NULL, device_id TEXT NOT NULL, provider_id TEXT NOT NULL,
                    model_id TEXT NOT NULL, supports_chat INTEGER NOT NULL CHECK(supports_chat IN (0,1)),
                    verified_free INTEGER NOT NULL CHECK(verified_free IN (0,1)), refreshed_at INTEGER NOT NULL,
                    PRIMARY KEY(account_id, device_id, provider_id, model_id)
                )
            """.trimIndent())
            db.execSQL("""
                CREATE TABLE IF NOT EXISTS provider_routes (
                    account_id TEXT NOT NULL, device_id TEXT NOT NULL, provider_id TEXT NOT NULL,
                    model_id TEXT NOT NULL, base_url TEXT NOT NULL, enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
                    priority INTEGER NOT NULL CHECK(priority >= 0), encrypted_api_key TEXT NOT NULL,
                    updated_at INTEGER NOT NULL, PRIMARY KEY(account_id, device_id, provider_id)
                )
            """.trimIndent())

            val messageColumns = mutableSetOf<String>()
            db.rawQuery("PRAGMA table_info(messages)", null).use { cursor ->
                while (cursor.moveToNext()) messageColumns += cursor.getString(1)
            }
            if ("turn_id" !in messageColumns) {
                db.execSQL("ALTER TABLE messages ADD COLUMN turn_id TEXT NOT NULL DEFAULT ''")
                db.execSQL("UPDATE messages SET turn_id = message_id WHERE turn_id = ''")
            }
            db.execSQL("CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_turn_role ON messages(account_id, device_id, conversation_id, turn_id, role)")
            db.execSQL("CREATE INDEX IF NOT EXISTS idx_provider_routes_priority ON provider_routes(account_id, device_id, enabled, priority)")
        }
    }
}
