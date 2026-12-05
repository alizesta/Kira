package ai.kira.mobile.application

import android.content.ContentValues
import ai.kira.mobile.data.local.KiraLocalDatabase
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import org.json.JSONArray
import org.json.JSONObject
import java.nio.charset.StandardCharsets
import java.util.UUID

/**
 * Additive, integrity-checked portability for Device-mode conversations and long-term local memory.
 * Provider credentials, outbox entries, Core caches/conflicts, transient session memory and device
 * identity are deliberately excluded. Export is plain JSON; callers must disclose this before consent.
 */
class LocalDataPortabilityService(
    private val database: KiraLocalDatabase,
    private val nowMillis: () -> Long = System::currentTimeMillis
) {
    data class Preview(
        val archiveId: String,
        val createdAtMillis: Long,
        val conversationCount: Int,
        val messageCount: Int,
        val longTermMemoryCount: Int,
        val byteCount: Int,
        val sha256: String
    )

    data class ImportResult(
        val preview: Preview,
        val imported: Boolean,
        val conversationsAdded: Int,
        val messagesAdded: Int,
        val memoriesAdded: Int
    )

    fun export(accountId: AccountId, deviceId: DeviceId, explicitConsent: Boolean): ByteArray {
        require(explicitConsent) { "Explicit user consent is required before exporting personal data." }
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val payload = JSONObject()
        val conversations = JSONArray()
        val memories = JSONArray()
        var messageCount = 0
        var estimatedArchiveBytes = 512L
        val db = database.readableDatabase
        // A single WAL snapshot prevents conversations, messages and memories coming from different moments.
        db.beginTransactionNonExclusive()
        try {
            db.rawQuery(
                """
                SELECT conversation_id, session_id, character_id, title, created_at, updated_at
                FROM conversations WHERE account_id = ? AND device_id = ?
                ORDER BY created_at ASC, conversation_id ASC
                """.trimIndent(),
                arrayOf(accountId.value, deviceId.value)
            ).use { cursor ->
                while (cursor.moveToNext()) {
                    val conversationId = cursor.getString(0)
                    val sourceSessionId = cursor.getString(1)
                    val characterId = cursor.getString(2)
                    val title = cursor.getString(3)
                    estimatedArchiveBytes += 192L + estimateJsonStrings(conversationId, sourceSessionId, characterId, title)
                    require(estimatedArchiveBytes <= MAX_ARCHIVE_BYTES) { "Export exceeds the archive size limit." }
                    val item = JSONObject()
                        .put("source_conversation_id", conversationId)
                        .put("source_session_id", sourceSessionId)
                        .put("character_id", characterId)
                        .put("title", title)
                        .put("created_at", cursor.getLong(4))
                        .put("updated_at", cursor.getLong(5))
                    val messages = JSONArray()
                    db.rawQuery(
                        """
                        SELECT turn_id, role, content, route, sequence, created_at
                        FROM messages
                        WHERE account_id = ? AND device_id = ? AND conversation_id = ?
                          AND role IN ('user', 'assistant')
                        ORDER BY sequence ASC
                        """.trimIndent(),
                        arrayOf(accountId.value, deviceId.value, conversationId)
                    ).use { rows ->
                        while (rows.moveToNext()) {
                            val turnId = rows.getString(0)
                            val role = rows.getString(1)
                            val content = rows.getString(2)
                            val route = rows.getString(3)
                            estimatedArchiveBytes += 96L + estimateJsonStrings(turnId, role, content, route)
                            require(estimatedArchiveBytes <= MAX_ARCHIVE_BYTES) { "Export exceeds the archive size limit." }
                            messages.put(JSONObject()
                                .put("turn_id", turnId)
                                .put("role", role)
                                .put("content", content)
                                .put("route", route)
                                .put("sequence", rows.getLong(4))
                                .put("created_at", rows.getLong(5)))
                            messageCount++
                            require(messageCount <= MAX_MESSAGES) { "Export exceeds the message limit." }
                        }
                    }
                    item.put("messages", messages)
                    conversations.put(item)
                    require(conversations.length() <= MAX_CONVERSATIONS) {
                        "Export exceeds the conversation limit."
                    }
                }
            }
            db.rawQuery(
                """
                SELECT character_id, content, created_at
                FROM local_memory
                WHERE account_id = ? AND device_id = ? AND kind = 'LONG_TERM'
                ORDER BY created_at ASC, memory_id ASC
                """.trimIndent(),
                arrayOf(accountId.value, deviceId.value)
            ).use { cursor ->
                while (cursor.moveToNext()) {
                    val characterId = cursor.getString(0)
                    val content = cursor.getString(1)
                    estimatedArchiveBytes += 64L + estimateJsonStrings(characterId, content)
                    require(estimatedArchiveBytes <= MAX_ARCHIVE_BYTES) { "Export exceeds the archive size limit." }
                    memories.put(JSONObject()
                        .put("character_id", characterId)
                        .put("content", content)
                        .put("created_at", cursor.getLong(2)))
                    require(memories.length() <= MAX_MEMORIES) { "Export exceeds the memory limit." }
                }
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        payload.put("conversations", conversations).put("long_term_memories", memories)
        return LocalDataArchiveCodec.encode(
            payload,
            UUID.randomUUID().toString(),
            nowMillis().coerceAtLeast(0L)
        )
    }

    /** Validates format, bounds, content and digest without changing local storage. */
    fun preview(bytes: ByteArray, explicitConsent: Boolean): Preview {
        require(explicitConsent) { "Explicit user consent is required before importing personal data." }
        return LocalDataArchiveCodec.parseAndValidate(bytes).preview.toServicePreview()
    }

    /** Imports additively under the current installation identity; existing records are never overwritten. */
    @Synchronized
    fun importArchive(
        bytes: ByteArray,
        accountId: AccountId,
        deviceId: DeviceId,
        explicitConsent: Boolean
    ): ImportResult {
        require(explicitConsent) { "Explicit user consent is required before importing personal data." }
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val parsed = LocalDataArchiveCodec.parseAndValidate(bytes)
        val preview = parsed.preview.toServicePreview()
        val db = database.writableDatabase
        // Content digest makes repeated imports idempotent even if archive metadata is rewritten.
        val marker = IMPORT_MARKER_PREFIX + parsed.preview.sha256
        db.beginTransaction()
        try {
            val alreadyImported = db.rawQuery(
                "SELECT 1 FROM app_metadata WHERE metadata_key = ? LIMIT 1", arrayOf(marker)
            ).use { it.moveToFirst() }
            if (alreadyImported) {
                db.setTransactionSuccessful()
                return ImportResult(preview, false, 0, 0, 0)
            }
            var conversationsAdded = 0
            var messagesAdded = 0
            var memoriesAdded = 0
            val conversations = parsed.payload.getJSONArray("conversations")
            for (index in 0 until conversations.length()) {
                val item = conversations.getJSONObject(index)
                val character = item.getString("character_id")
                val sessionId = UUID.randomUUID().toString()
                val conversationId = UUID.randomUUID().toString()
                val createdAt = item.getLong("created_at")
                val updatedAt = item.getLong("updated_at")
                db.insertOrThrow("sessions", null, ContentValues().apply {
                    put("account_id", accountId.value); put("device_id", deviceId.value)
                    put("character_id", character); put("session_id", sessionId)
                    put("started_at", createdAt); put("last_active_at", updatedAt)
                })
                db.insertOrThrow("conversations", null, ContentValues().apply {
                    put("account_id", accountId.value); put("device_id", deviceId.value)
                    put("character_id", character); put("conversation_id", conversationId)
                    put("session_id", sessionId); put("title", item.getString("title"))
                    put("created_at", createdAt); put("updated_at", updatedAt)
                })
                conversationsAdded++
                val messages = item.getJSONArray("messages")
                for (messageIndex in 0 until messages.length()) {
                    val message = messages.getJSONObject(messageIndex)
                    db.insertOrThrow("messages", null, ContentValues().apply {
                        put("account_id", accountId.value); put("device_id", deviceId.value)
                        put("character_id", character); put("conversation_id", conversationId)
                        put("session_id", sessionId); put("message_id", UUID.randomUUID().toString())
                        put("turn_id", "import:${UUID.randomUUID()}")
                        put("role", message.getString("role")); put("content", message.getString("content"))
                        put("route", message.getString("route")); put("sequence", messageIndex + 1L)
                        put("created_at", message.getLong("created_at"))
                    })
                    messagesAdded++
                }
            }
            val memories = parsed.payload.getJSONArray("long_term_memories")
            for (index in 0 until memories.length()) {
                val memory = memories.getJSONObject(index)
                db.insertOrThrow("local_memory", null, ContentValues().apply {
                    put("account_id", accountId.value); put("device_id", deviceId.value)
                    put("character_id", memory.getString("character_id"))
                    put("memory_id", UUID.randomUUID().toString()); put("kind", "LONG_TERM")
                    putNull("session_id"); put("content", memory.getString("content"))
                    put("created_at", memory.getLong("created_at")); putNull("expires_at")
                })
                memoriesAdded++
            }
            db.insertOrThrow("app_metadata", null, ContentValues().apply {
                put("metadata_key", marker); put("metadata_value", nowMillis().coerceAtLeast(0L).toString())
            })
            db.setTransactionSuccessful()
            return ImportResult(preview, true, conversationsAdded, messagesAdded, memoriesAdded)
        } finally {
            db.endTransaction()
        }
    }

    private fun estimateJsonStrings(vararg values: String): Long =
        values.sumOf { JSONObject.quote(it).toByteArray(StandardCharsets.UTF_8).size.toLong() }

    private fun LocalDataArchiveCodec.Preview.toServicePreview() = Preview(
        archiveId = archiveId,
        createdAtMillis = createdAtMillis,
        conversationCount = conversationCount,
        messageCount = messageCount,
        longTermMemoryCount = longTermMemoryCount,
        byteCount = byteCount,
        sha256 = sha256
    )

    private companion object {
        const val FORMAT = "kira.android.local-data"
        const val VERSION = 1
        const val MAX_CONVERSATIONS = 500
        const val MAX_MESSAGES = 20_000
        const val MAX_ARCHIVE_BYTES = 16 * 1024 * 1024
        const val MAX_MEMORIES = 5_000
        const val IMPORT_MARKER_PREFIX = "imported_archive:"
    }
}
