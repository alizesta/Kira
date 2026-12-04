package ai.kira.mobile.application

import android.content.ContentValues
import ai.kira.mobile.data.local.KiraLocalDatabase
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import org.json.JSONArray
import org.json.JSONObject
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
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
        val byteCount: Int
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
        var messageCount = 0
        database.readableDatabase.rawQuery(
            """
            SELECT conversation_id, session_id, character_id, title, created_at, updated_at
            FROM conversations WHERE account_id = ? AND device_id = ?
            ORDER BY created_at ASC, conversation_id ASC
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value)
        ).use { cursor ->
            while (cursor.moveToNext()) {
                val conversationId = cursor.getString(0)
                val sessionId = cursor.getString(1)
                val item = JSONObject()
                    .put("source_conversation_id", conversationId)
                    .put("source_session_id", sessionId)
                    .put("character_id", cursor.getString(2))
                    .put("title", cursor.getString(3))
                    .put("created_at", cursor.getLong(4))
                    .put("updated_at", cursor.getLong(5))
                val messages = JSONArray()
                database.readableDatabase.rawQuery(
                    """
                    SELECT turn_id, role, content, route, sequence, created_at
                    FROM messages WHERE account_id = ? AND device_id = ? AND conversation_id = ?
                    ORDER BY sequence ASC
                    """.trimIndent(),
                    arrayOf(accountId.value, deviceId.value, conversationId)
                ).use { rows ->
                    while (rows.moveToNext()) {
                        messages.put(JSONObject()
                            .put("turn_id", rows.getString(0))
                            .put("role", rows.getString(1))
                            .put("content", rows.getString(2))
                            .put("route", rows.getString(3))
                            .put("sequence", rows.getLong(4))
                            .put("created_at", rows.getLong(5)))
                        messageCount++
                        require(messageCount <= MAX_MESSAGES) { "Export exceeds the message limit." }
                    }
                }
                item.put("messages", messages)
                conversations.put(item)
                require(conversations.length() <= MAX_CONVERSATIONS) { "Export exceeds the conversation limit." }
            }
        }
        val memories = JSONArray()
        database.readableDatabase.rawQuery(
            """
            SELECT character_id, content, created_at
            FROM local_memory
            WHERE account_id = ? AND device_id = ? AND kind = 'LONG_TERM'
            ORDER BY created_at ASC, memory_id ASC
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value)
        ).use { cursor ->
            while (cursor.moveToNext()) {
                memories.put(JSONObject()
                    .put("character_id", cursor.getString(0))
                    .put("content", cursor.getString(1))
                    .put("created_at", cursor.getLong(2)))
                require(memories.length() <= MAX_MEMORIES) { "Export exceeds the memory limit." }
            }
        }
        payload.put("conversations", conversations).put("long_term_memories", memories)
        val archiveId = UUID.randomUUID().toString()
        val createdAt = nowMillis().coerceAtLeast(0L)
        val envelope = JSONObject()
            .put("format", FORMAT)
            .put("version", VERSION)
            .put("archive_id", archiveId)
            .put("created_at", createdAt)
            .put("payload", payload)
            .put("sha256", sha256(canonical(payload)))
        val bytes = envelope.toString().toByteArray(StandardCharsets.UTF_8)
        require(bytes.size <= MAX_ARCHIVE_BYTES) { "Export exceeds the archive size limit." }
        return bytes
    }

    /** Validates format, bounds, content and digest without changing local storage. */
    fun preview(bytes: ByteArray, explicitConsent: Boolean): Preview {
        require(explicitConsent) { "Explicit user consent is required before importing personal data." }
        val parsed = parseAndValidate(bytes)
        return parsed.preview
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
        val parsed = parseAndValidate(bytes)
        val db = database.writableDatabase
        val marker = IMPORT_MARKER_PREFIX + parsed.preview.archiveId
        db.beginTransaction()
        try {
            val alreadyImported = db.rawQuery(
                "SELECT 1 FROM app_metadata WHERE metadata_key = ? LIMIT 1", arrayOf(marker)
            ).use { it.moveToFirst() }
            if (alreadyImported) {
                db.setTransactionSuccessful()
                return ImportResult(parsed.preview, false, 0, 0, 0)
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
            return ImportResult(parsed.preview, true, conversationsAdded, messagesAdded, memoriesAdded)
        } finally {
            db.endTransaction()
        }
    }

    private data class Parsed(val payload: JSONObject, val preview: Preview)

    private fun parseAndValidate(bytes: ByteArray): Parsed {
        require(bytes.isNotEmpty() && bytes.size <= MAX_ARCHIVE_BYTES) { "Archive size is invalid." }
        val envelope = JSONObject(bytes.toString(StandardCharsets.UTF_8))
        require(envelope.getString("format") == FORMAT) { "Unsupported archive format." }
        require(envelope.getInt("version") == VERSION) { "Unsupported archive version." }
        val archiveId = envelope.getString("archive_id")
        require(runCatching { UUID.fromString(archiveId).toString() == archiveId }.getOrDefault(false))
        val createdAt = envelope.getLong("created_at")
        require(createdAt >= 0L)
        val payload = envelope.getJSONObject("payload")
        val expectedDigest = envelope.getString("sha256")
        require(expectedDigest.matches(Regex("[a-f0-9]{64}")))
        require(constantTimeEquals(expectedDigest, sha256(canonical(payload)))) {
            "Archive integrity verification failed."
        }
        val conversations = payload.getJSONArray("conversations")
        val memories = payload.getJSONArray("long_term_memories")
        require(conversations.length() <= MAX_CONVERSATIONS && memories.length() <= MAX_MEMORIES)
        var messageCount = 0
        for (i in 0 until conversations.length()) {
            val item = conversations.getJSONObject(i)
            require(item.getString("character_id") in ALLOWED_CHARACTERS)
            require(item.getString("title").isNotBlank() && item.getString("title").length <= 120)
            require(item.getLong("created_at") >= 0L && item.getLong("updated_at") >= item.getLong("created_at"))
            val messages = item.getJSONArray("messages")
            messageCount += messages.length()
            require(messageCount <= MAX_MESSAGES)
            for (j in 0 until messages.length()) {
                val message = messages.getJSONObject(j)
                require(message.getString("role") in ALLOWED_ROLES)
                require(message.getString("content").isNotBlank() && message.getString("content").length <= 100_000)
                require(message.getString("route").length <= 128)
                require(message.getLong("created_at") >= 0L)
            }
        }
        for (i in 0 until memories.length()) {
            val memory = memories.getJSONObject(i)
            require(memory.getString("character_id") in ALLOWED_CHARACTERS)
            require(memory.getString("content").isNotBlank() && memory.getString("content").length <= 8_000)
            require(memory.getLong("created_at") >= 0L)
        }
        return Parsed(payload, Preview(
            archiveId, createdAt, conversations.length(), messageCount, memories.length(), bytes.size
        ))
    }

    private fun canonical(value: JSONObject): String {
        val keys = value.keys().asSequence().toList().sorted()
        return keys.joinToString(prefix = "{", postfix = "}") { key ->
            JSONObject.quote(key) + ":" + canonicalValue(value.get(key))
        }
    }

    private fun canonicalValue(value: Any?): String = when (value) {
        is JSONObject -> canonical(value)
        is JSONArray -> (0 until value.length()).joinToString(prefix = "[", postfix = "]") {
            canonicalValue(value.get(it))
        }
        is String -> JSONObject.quote(value)
        JSONObject.NULL -> "null"
        is Number, is Boolean -> value.toString()
        else -> throw IllegalArgumentException("Unsupported archive JSON value.")
    }

    private fun sha256(value: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(value.toByteArray(StandardCharsets.UTF_8))
        val hex = "0123456789abcdef"
        return buildString(digest.size * 2) {
            digest.forEach { byte ->
                val unsigned = byte.toInt() and 0xff
                append(hex[unsigned ushr 4]); append(hex[unsigned and 0x0f])
            }
        }
    }

    private fun constantTimeEquals(left: String, right: String): Boolean {
        if (left.length != right.length) return false
        var diff = 0
        for (i in left.indices) diff = diff or (left[i].code xor right[i].code)
        return diff == 0
    }

    private companion object {
        const val FORMAT = "kira.android.local-data"
        const val VERSION = 1
        const val MAX_ARCHIVE_BYTES = 16 * 1024 * 1024
        const val MAX_CONVERSATIONS = 500
        const val MAX_MESSAGES = 20_000
        const val MAX_MEMORIES = 5_000
        const val IMPORT_MARKER_PREFIX = "imported_archive:"
        val ALLOWED_CHARACTERS = setOf("kira", "ren", "mika")
        val ALLOWED_ROLES = setOf("user", "assistant", "system")
    }
}
