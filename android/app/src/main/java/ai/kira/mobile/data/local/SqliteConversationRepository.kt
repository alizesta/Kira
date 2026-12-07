package ai.kira.mobile.data.local

import android.content.ContentValues
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.ChatMessageRecord
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.ConversationId
import ai.kira.mobile.domain.model.ConversationSummary
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.MessageId
import ai.kira.mobile.domain.model.MessageRole
import ai.kira.mobile.domain.model.NewChatMessage
import ai.kira.mobile.domain.model.SessionId
import ai.kira.mobile.domain.repository.ConversationRepository
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import java.util.UUID

class SqliteConversationRepository(private val database: KiraLocalDatabase) : ConversationRepository {
    @Synchronized
    override fun create(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, title: String, nowMillis: Long): ConversationSummary {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val safeTitle = title.trim()
        require(safeTitle.isNotEmpty() && safeTitle.length <= MAX_TITLE_LENGTH)
        val conversationId = ConversationId(UUID.randomUUID().toString())
        val sessionId = SessionId(UUID.randomUUID().toString())
        val db = database.writableDatabase
        db.beginTransaction()
        try {
            db.insertOrThrow("sessions", null, ContentValues().apply {
                put("account_id", accountId.value); put("device_id", deviceId.value)
                put("character_id", characterId.value); put("session_id", sessionId.value)
                put("started_at", nowMillis); put("last_active_at", nowMillis)
            })
            db.insertOrThrow("conversations", null, ContentValues().apply {
                put("account_id", accountId.value); put("device_id", deviceId.value)
                put("character_id", characterId.value); put("conversation_id", conversationId.value)
                put("session_id", sessionId.value); put("title", safeTitle)
                put("created_at", nowMillis); put("updated_at", nowMillis)
            })
            db.setTransactionSuccessful()
        } finally { db.endTransaction() }
        return ConversationSummary(accountId, deviceId, characterId, conversationId, sessionId, safeTitle, nowMillis, nowMillis)
    }

    @Synchronized
    override fun append(message: NewChatMessage): ChatMessageRecord {
        DeviceModeCapabilityBoundary.requireLocalScope(message.accountId, message.deviceId)
        require(message.content.isNotBlank() && message.content.length <= MAX_MESSAGE_LENGTH)
        require(message.route.length <= MAX_ROUTE_LENGTH)
        val db = database.writableDatabase
        db.beginTransaction()
        try {
            val storedSession = db.rawQuery(
                """
                SELECT session_id FROM conversations
                WHERE account_id = ? AND device_id = ? AND character_id = ? AND conversation_id = ?
                LIMIT 1
                """.trimIndent(),
                arrayOf(message.accountId.value, message.deviceId.value, message.characterId.value, message.conversationId.value)
            ).use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
                ?: throw IllegalArgumentException("Conversation does not exist in this account/device scope.")
            if (storedSession != message.sessionId.value) throw SecurityException("Message session does not match its conversation.")

            val existingMessage = db.rawQuery(
                """
                SELECT character_id, session_id, message_id, content, route, sequence, created_at
                FROM messages
                WHERE account_id = ? AND device_id = ? AND conversation_id = ? AND turn_id = ? AND role = ?
                LIMIT 1
                """.trimIndent(),
                arrayOf(
                    message.accountId.value, message.deviceId.value, message.conversationId.value,
                    message.turnId, message.role.storageValue
                )
            ).use { cursor ->
                if (!cursor.moveToFirst()) null
                else {
                    val storedCharacter = CharacterId.fromValue(cursor.getString(0))
                        ?: throw IllegalStateException("Persisted character ID is invalid.")
                    if (storedCharacter != message.characterId || cursor.getString(1) != message.sessionId.value ||
                        cursor.getString(3) != message.content
                    ) throw IllegalStateException("Turn ID was reused with conflicting message data.")
                    ChatMessageRecord(
                        message.accountId, message.deviceId, storedCharacter, message.conversationId,
                        message.sessionId, MessageId(cursor.getString(2)), message.turnId, message.role,
                        cursor.getString(3), cursor.getString(4), cursor.getLong(5), cursor.getLong(6)
                    )
                }
            }
            if (existingMessage != null) {
                db.setTransactionSuccessful()
                return existingMessage
            }

            val sequence = db.rawQuery(
                """
                SELECT COALESCE(MAX(sequence), 0) + 1 FROM messages
                WHERE account_id = ? AND device_id = ? AND conversation_id = ?
                """.trimIndent(),
                arrayOf(message.accountId.value, message.deviceId.value, message.conversationId.value)
            ).use { cursor -> if (cursor.moveToFirst()) cursor.getLong(0) else 1L }

            val messageId = MessageId(UUID.randomUUID().toString())
            db.insertOrThrow("messages", null, ContentValues().apply {
                put("account_id", message.accountId.value); put("device_id", message.deviceId.value)
                put("character_id", message.characterId.value); put("conversation_id", message.conversationId.value)
                put("session_id", message.sessionId.value); put("message_id", messageId.value)
                put("turn_id", message.turnId); put("role", message.role.storageValue); put("content", message.content)
                put("route", message.route); put("sequence", sequence); put("created_at", message.createdAtMillis)
            })
            db.execSQL(
                "UPDATE conversations SET updated_at = ? WHERE account_id = ? AND device_id = ? AND conversation_id = ?",
                arrayOf<Any>(message.createdAtMillis, message.accountId.value, message.deviceId.value, message.conversationId.value)
            )
            db.execSQL(
                "UPDATE sessions SET last_active_at = ? WHERE account_id = ? AND device_id = ? AND session_id = ?",
                arrayOf<Any>(message.createdAtMillis, message.accountId.value, message.deviceId.value, message.sessionId.value)
            )
            db.setTransactionSuccessful()
            return ChatMessageRecord(
                message.accountId, message.deviceId, message.characterId, message.conversationId,
                message.sessionId, messageId, message.turnId, message.role, message.content, message.route, sequence, message.createdAtMillis
            )
        } finally { db.endTransaction() }
    }

    @Synchronized
    override fun list(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, limit: Int): List<ConversationSummary> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val result = mutableListOf<ConversationSummary>()
        database.readableDatabase.rawQuery(
            """
            SELECT conversation_id, session_id, title, created_at, updated_at
            FROM conversations WHERE account_id = ? AND device_id = ? AND character_id = ?
            ORDER BY updated_at DESC, conversation_id ASC LIMIT ?
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value, characterId.value, limit.coerceIn(1, MAX_QUERY_LIMIT).toString())
        ).use { cursor ->
            while (cursor.moveToNext()) result += ConversationSummary(
                accountId, deviceId, characterId, ConversationId(cursor.getString(0)),
                SessionId(cursor.getString(1)), cursor.getString(2), cursor.getLong(3), cursor.getLong(4)
            )
        }
        return result
    }

    @Synchronized
    override fun messagesPage(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        conversationId: ConversationId,
        sessionId: SessionId,
        beforeSequenceExclusive: Long?,
        limit: Int
    ): List<ChatMessageRecord> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        require(beforeSequenceExclusive == null || beforeSequenceExclusive > 0L)
        val db = database.readableDatabase
        val conversationExists = db.rawQuery(
            """
            SELECT 1 FROM conversations
            WHERE account_id = ? AND device_id = ? AND character_id = ?
              AND conversation_id = ? AND session_id = ?
            LIMIT 1
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value, characterId.value, conversationId.value, sessionId.value)
        ).use { cursor -> cursor.moveToFirst() }
        if (!conversationExists) {
            throw SecurityException("Conversation context scope does not match the stored conversation.")
        }

        val cursorClause = if (beforeSequenceExclusive == null) "" else " AND sequence < ?"
        val arguments = mutableListOf(
            accountId.value, deviceId.value, characterId.value, conversationId.value, sessionId.value
        )
        if (beforeSequenceExclusive != null) arguments += beforeSequenceExclusive.toString()
        arguments += limit.coerceIn(1, MAX_QUERY_LIMIT).toString()

        val result = mutableListOf<ChatMessageRecord>()
        db.rawQuery(
            """
            SELECT message_id, turn_id, role, content, route, sequence, created_at
            FROM messages
            WHERE account_id = ? AND device_id = ? AND character_id = ?
              AND conversation_id = ? AND session_id = ?$cursorClause
            ORDER BY sequence DESC LIMIT ?
            """.trimIndent(),
            arguments.toTypedArray()
        ).use { cursor ->
            while (cursor.moveToNext()) result += ChatMessageRecord(
                accountId, deviceId, characterId, conversationId, sessionId,
                MessageId(cursor.getString(0)), cursor.getString(1),
                MessageRole.fromStorage(cursor.getString(2)), cursor.getString(3),
                cursor.getString(4), cursor.getLong(5), cursor.getLong(6)
            )
        }
        return result.asReversed()
    }

    @Synchronized
    override fun messages(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        conversationId: ConversationId,
        limit: Int
    ): List<ChatMessageRecord> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val db = database.readableDatabase
        val conversationExists = db.rawQuery(
            """
            SELECT 1 FROM conversations
            WHERE account_id = ? AND device_id = ? AND character_id = ? AND conversation_id = ?
            LIMIT 1
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value, characterId.value, conversationId.value)
        ).use { cursor -> cursor.moveToFirst() }
        if (!conversationExists) {
            throw SecurityException("Conversation history scope does not match the requested account/device/character.")
        }

        val result = mutableListOf<ChatMessageRecord>()
        db.rawQuery(
            """
            SELECT session_id, message_id, turn_id, role, content, route, sequence, created_at
            FROM messages
            WHERE account_id = ? AND device_id = ? AND character_id = ? AND conversation_id = ?
            ORDER BY sequence DESC LIMIT ?
            """.trimIndent(),
            arrayOf(
                accountId.value, deviceId.value, characterId.value, conversationId.value,
                limit.coerceIn(1, MAX_QUERY_LIMIT).toString()
            )
        ).use { cursor ->
            while (cursor.moveToNext()) result += ChatMessageRecord(
                accountId, deviceId, characterId, conversationId, SessionId(cursor.getString(0)),
                MessageId(cursor.getString(1)), cursor.getString(2),
                MessageRole.fromStorage(cursor.getString(3)), cursor.getString(4), cursor.getString(5),
                cursor.getLong(6), cursor.getLong(7)
            )
        }
        return result.asReversed()
    }

    private companion object {
        const val MAX_TITLE_LENGTH = 120
        const val MAX_MESSAGE_LENGTH = 100_000
        const val MAX_ROUTE_LENGTH = 128
        const val MAX_QUERY_LIMIT = 500
    }
}
