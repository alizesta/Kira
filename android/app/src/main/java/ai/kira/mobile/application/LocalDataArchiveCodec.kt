package ai.kira.mobile.application

import org.json.JSONArray
import org.json.JSONObject
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.nio.charset.CharacterCodingException
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.util.UUID

/** Pure, versioned archive codec. Archive checksums detect corruption; they do not authenticate authorship. */
internal object LocalDataArchiveCodec {
    data class Preview(
        val archiveId: String,
        val createdAtMillis: Long,
        val conversationCount: Int,
        val messageCount: Int,
        val longTermMemoryCount: Int,
        val byteCount: Int,
        val sha256: String
    )

    data class Parsed(val payload: JSONObject, val preview: Preview)

    fun encode(payload: JSONObject, archiveId: String, createdAtMillis: Long): ByteArray {
        require(isCanonicalUuid(archiveId)) { "Archive ID is invalid." }
        require(createdAtMillis >= 0L) { "Archive timestamp is invalid." }
        val envelope = JSONObject()
            .put("format", FORMAT)
            .put("version", VERSION)
            .put("archive_id", archiveId)
            .put("created_at", createdAtMillis)
            .put("payload", payload)
            .put("sha256", sha256(canonical(payload)))
        val bytes = envelope.toString().toByteArray(StandardCharsets.UTF_8)
        require(bytes.isNotEmpty() && bytes.size <= MAX_ARCHIVE_BYTES) {
            "Archive exceeds the size limit."
        }
        return bytes
    }

    fun parseAndValidate(bytes: ByteArray): Parsed {
        require(bytes.isNotEmpty() && bytes.size <= MAX_ARCHIVE_BYTES) { "Archive size is invalid." }
        val text = try {
            StandardCharsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(bytes))
                .toString()
        } catch (error: CharacterCodingException) {
            throw IllegalArgumentException("Archive encoding is invalid.", error)
        }
        val envelope = JSONObject(text)
        requireKeys(envelope, setOf("format", "version", "archive_id", "created_at", "payload", "sha256"))
        require(envelope.getString("format") == FORMAT) { "Unsupported archive format." }
        require(envelope.getInt("version") == VERSION) { "Unsupported archive version." }
        val archiveId = envelope.getString("archive_id")
        require(isCanonicalUuid(archiveId)) { "Archive ID is invalid." }
        val createdAt = envelope.getLong("created_at")
        require(createdAt >= 0L) { "Archive timestamp is invalid." }
        val payload = envelope.getJSONObject("payload")
        requireKeys(payload, setOf("conversations", "long_term_memories"))
        val expectedDigest = envelope.getString("sha256")
        require(expectedDigest.matches(Regex("[a-f0-9]{64}"))) { "Archive checksum is invalid." }
        require(constantTimeEquals(expectedDigest, sha256(canonical(payload)))) {
            "Archive integrity verification failed."
        }

        val conversations = payload.getJSONArray("conversations")
        val memories = payload.getJSONArray("long_term_memories")
        require(conversations.length() <= MAX_CONVERSATIONS && memories.length() <= MAX_MEMORIES) {
            "Archive record count exceeds the limit."
        }
        val sourceConversationIds = HashSet<String>()
        var messageCount = 0
        for (i in 0 until conversations.length()) {
            val item = conversations.getJSONObject(i)
            requireKeys(item, setOf(
                "source_conversation_id", "source_session_id", "character_id", "title",
                "created_at", "updated_at", "messages"
            ))
            val sourceConversationId = item.getString("source_conversation_id")
            val sourceSessionId = item.getString("source_session_id")
            require(sourceConversationId.length in 1..128 && sourceSessionId.length in 1..128)
            require(sourceConversationIds.add(sourceConversationId)) { "Archive contains duplicate conversations." }
            require(item.getString("character_id") in ALLOWED_CHARACTERS)
            val title = item.getString("title")
            require(title.isNotBlank() && title.length <= 120)
            val conversationCreatedAt = item.getLong("created_at")
            val conversationUpdatedAt = item.getLong("updated_at")
            require(conversationCreatedAt >= 0L && conversationUpdatedAt >= conversationCreatedAt)
            val messages = item.getJSONArray("messages")
            messageCount += messages.length()
            require(messageCount <= MAX_MESSAGES) { "Archive message count exceeds the limit." }
            var previousSequence = 0L
            for (j in 0 until messages.length()) {
                val message = messages.getJSONObject(j)
                requireKeys(message, setOf("turn_id", "role", "content", "route", "sequence", "created_at"))
                require(message.getString("turn_id").length in 1..128)
                require(message.getString("role") in ALLOWED_ROLES)
                val messageContent = message.getString("content")
                require(messageContent.isNotBlank() && messageContent.length <= 100_000)
                require(message.getString("route").length <= 128)
                val sequence = message.getLong("sequence")
                require(sequence > previousSequence) { "Message sequence is invalid." }
                previousSequence = sequence
                require(message.getLong("created_at") >= 0L)
            }
        }
        for (i in 0 until memories.length()) {
            val memory = memories.getJSONObject(i)
            requireKeys(memory, setOf("character_id", "content", "created_at"))
            require(memory.getString("character_id") in ALLOWED_CHARACTERS)
            val content = memory.getString("content")
            require(content.isNotBlank() && content.length <= 8_000)
            require(memory.getLong("created_at") >= 0L)
        }
        return Parsed(payload, Preview(
            archiveId, createdAt, conversations.length(), messageCount, memories.length(), bytes.size, expectedDigest
        ))
    }

    private fun requireKeys(value: JSONObject, expected: Set<String>) {
        val actual = value.keys().asSequence().toSet()
        require(actual == expected) { "Archive contains missing or unsupported fields." }
    }

    private fun isCanonicalUuid(value: String): Boolean =
        runCatching { UUID.fromString(value).toString() == value }.getOrDefault(false)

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
                append(hex[unsigned ushr 4])
                append(hex[unsigned and 0x0f])
            }
        }
    }

    private fun constantTimeEquals(left: String, right: String): Boolean {
        if (left.length != right.length) return false
        var diff = 0
        for (i in left.indices) diff = diff or (left[i].code xor right[i].code)
        return diff == 0
    }

    private const val FORMAT = "kira.android.local-data"
    private const val VERSION = 1
    private const val MAX_ARCHIVE_BYTES = 16 * 1024 * 1024
    private const val MAX_CONVERSATIONS = 500
    private const val MAX_MESSAGES = 20_000
    private const val MAX_MEMORIES = 5_000
    private val ALLOWED_CHARACTERS = setOf("kira", "ren", "mika")
    private val ALLOWED_ROLES = setOf("user", "assistant")
}