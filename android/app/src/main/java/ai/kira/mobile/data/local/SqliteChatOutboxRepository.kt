package ai.kira.mobile.data.local

import android.content.ContentValues
import android.database.sqlite.SQLiteConstraintException
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.ChatOutboxEntry
import ai.kira.mobile.domain.model.ChatOutboxMode
import ai.kira.mobile.domain.model.ChatOutboxRecovery
import ai.kira.mobile.domain.model.ChatOutboxStateMachine
import ai.kira.mobile.domain.model.ChatOutboxStatus
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.NewChatOutboxEntry
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import ai.kira.mobile.domain.repository.ChatOutboxRepository
import java.security.MessageDigest

class SqliteChatOutboxRepository(
    private val database: KiraLocalDatabase,
    private val nowMillis: () -> Long = System::currentTimeMillis
) : ChatOutboxRepository {

    @Synchronized
    override fun prepare(entry: NewChatOutboxEntry): ChatOutboxEntry {
        DeviceModeCapabilityBoundary.requireLocalScope(entry.accountId, entry.deviceId)
        val fingerprint = sha256Fingerprint(entry.requestText)
        read(entry.accountId, entry.deviceId, entry.requestId)?.let { existing ->
            require(existing.characterId == entry.characterId &&
                existing.mode == entry.mode &&
                existing.requestFingerprint == fingerprint &&
                existing.requestLength == entry.requestText.length) {
                "A chat request ID cannot be reused for different content or scope."
            }
            return existing
        }
        val values = ContentValues().apply {
            put("account_id", entry.accountId.value)
            put("device_id", entry.deviceId.value)
            put("character_id", entry.characterId.value)
            put("request_id", entry.requestId)
            put("execution_mode", entry.mode.name)
            put("status", ChatOutboxStatus.PREPARED.name)
            put("request_fingerprint", fingerprint)
            put("request_length", entry.requestText.length)
            putNull("conversation_id")
            put("result_metadata", "")
            put("safe_error_code", "")
            put("created_at", entry.createdAtMillis)
            put("updated_at", entry.createdAtMillis)
        }
        try {
            database.writableDatabase.insertOrThrow("chat_outbox", null, values)
        } catch (_: SQLiteConstraintException) {
            val raced = read(entry.accountId, entry.deviceId, entry.requestId)
                ?: throw IllegalStateException("Concurrent outbox insert disappeared.")
            require(raced.characterId == entry.characterId &&
                raced.mode == entry.mode &&
                raced.requestFingerprint == fingerprint &&
                raced.requestLength == entry.requestText.length) {
                "A chat request ID was concurrently reused for a different request."
            }
            return raced
        }
        return required(entry.accountId, entry.deviceId, entry.requestId)
    }

    @Synchronized
    override fun markInFlight(accountId: AccountId, deviceId: DeviceId, requestId: String): ChatOutboxEntry =
        transition(accountId, deviceId, requestId, ChatOutboxStatus.IN_FLIGHT)

    @Synchronized
    override fun attachConversation(accountId: AccountId, deviceId: DeviceId, requestId: String, conversationId: String) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        require(conversationId.length in 1..128)
        val current = required(accountId, deviceId, requestId)
        require(current.status == ChatOutboxStatus.IN_FLIGHT) {
            "Conversation can only attach to an in-flight outbox request."
        }
        val values = ContentValues().apply {
            put("conversation_id", conversationId)
            put("updated_at", nowMillis().coerceAtLeast(0L))
        }
        val changed = database.writableDatabase.update(
            "chat_outbox", values,
            "account_id = ? AND device_id = ? AND request_id = ? AND status = ?",
            arrayOf(accountId.value, deviceId.value, requestId, ChatOutboxStatus.IN_FLIGHT.name)
        )
        check(changed == 1) { "Chat outbox request changed while attaching its conversation." }
    }

    @Synchronized
    override fun complete(accountId: AccountId, deviceId: DeviceId, requestId: String, resultMetadata: String): ChatOutboxEntry {
        require(resultMetadata.length <= MAX_RESULT_METADATA_CHARS)
        return transition(accountId, deviceId, requestId, ChatOutboxStatus.COMPLETED,
            ContentValues().apply { put("result_metadata", resultMetadata); put("safe_error_code", "") })
    }

    @Synchronized
    override fun markUncertain(accountId: AccountId, deviceId: DeviceId, requestId: String, safeErrorCode: String): ChatOutboxEntry {
        requireSafeCode(safeErrorCode)
        return transition(accountId, deviceId, requestId, ChatOutboxStatus.UNCERTAIN,
            ContentValues().apply { put("safe_error_code", safeErrorCode) })
    }

    @Synchronized
    override fun reject(accountId: AccountId, deviceId: DeviceId, requestId: String, safeErrorCode: String): ChatOutboxEntry {
        requireSafeCode(safeErrorCode)
        return transition(accountId, deviceId, requestId, ChatOutboxStatus.REJECTED,
            ContentValues().apply { put("safe_error_code", safeErrorCode) })
    }

    @Synchronized
    override fun recoverInterrupted(accountId: AccountId, deviceId: DeviceId): ChatOutboxRecovery {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val db = database.writableDatabase
        var abandoned = 0
        var uncertain = 0
        db.beginTransaction()
        try {
            val pending = db.rawQuery(
                "SELECT request_id, status FROM chat_outbox WHERE account_id = ? AND device_id = ? AND status IN (?, ?)",
                arrayOf(accountId.value, deviceId.value, ChatOutboxStatus.PREPARED.name, ChatOutboxStatus.IN_FLIGHT.name)
            ).use { cursor ->
                buildList {
                    while (cursor.moveToNext()) {
                        add(cursor.getString(0) to ChatOutboxStatus.valueOf(cursor.getString(1)))
                    }
                }
            }
            pending.forEach { (requestId, oldStatus) ->
                val target = ChatOutboxStateMachine.recoveredStatus(oldStatus) ?: return@forEach
                val values = ContentValues().apply {
                    put("status", target.name)
                    put("safe_error_code", if (target == ChatOutboxStatus.UNCERTAIN) "PROCESS_INTERRUPTED" else "NOT_DISPATCHED")
                    put("updated_at", nowMillis().coerceAtLeast(0L))
                }
                db.update(
                    "chat_outbox", values,
                    "account_id = ? AND device_id = ? AND request_id = ? AND status = ?",
                    arrayOf(accountId.value, deviceId.value, requestId, oldStatus.name)
                )
                if (target == ChatOutboxStatus.ABANDONED) abandoned++ else uncertain++
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        return ChatOutboxRecovery(abandoned, uncertain, queryUnresolved(accountId, deviceId, null, MAX_UNRESOLVED_ENTRIES))
    }

    @Synchronized
    override fun unresolved(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, limit: Int): List<ChatOutboxEntry> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        require(limit in 1..MAX_UNRESOLVED_ENTRIES)
        return queryUnresolved(accountId, deviceId, characterId, limit)
    }

    private fun queryUnresolved(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId?,
        limit: Int
    ): List<ChatOutboxEntry> {
        // Connected-mode outbox entries are keyed by a Core account, which is not
        // part of the local device scope. Never mix their unresolved counts across
        // Core account switches; Connected history is authoritative on the server.
        val selection = buildString {
            append("account_id = ? AND device_id = ? AND execution_mode = ? AND status IN (?, ?)")
            if (characterId != null) append(" AND character_id = ?")
        }
        val args = buildList {
            add(accountId.value)
            add(deviceId.value)
            add(ChatOutboxMode.DEVICE.name)
            add(ChatOutboxStatus.UNCERTAIN.name)
            add(ChatOutboxStatus.ABANDONED.name)
            characterId?.let { add(it.value) }
        }.toTypedArray()
        return database.readableDatabase.query(
            "chat_outbox", null, selection, args, null, null, "created_at DESC", limit.toString()
        ).use { cursor ->
            buildList {
                while (cursor.moveToNext()) add(cursor.toOutboxEntry())
            }
        }
    }

    private fun transition(
        accountId: AccountId,
        deviceId: DeviceId,
        requestId: String,
        target: ChatOutboxStatus,
        extra: ContentValues = ContentValues()
    ): ChatOutboxEntry {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val current = required(accountId, deviceId, requestId)
        require(ChatOutboxStateMachine.canTransition(current.status, target)) {
            "Invalid chat outbox transition: " + current.status.name + " -> " + target.name
        }
        extra.put("status", target.name)
        extra.put("updated_at", nowMillis().coerceAtLeast(0L))
        val changed = database.writableDatabase.update(
            "chat_outbox", extra,
            "account_id = ? AND device_id = ? AND request_id = ? AND status = ?",
            arrayOf(accountId.value, deviceId.value, requestId, current.status.name)
        )
        check(changed == 1) { "Chat outbox request changed concurrently." }
        return required(accountId, deviceId, requestId)
    }

    private fun required(accountId: AccountId, deviceId: DeviceId, requestId: String): ChatOutboxEntry =
        read(accountId, deviceId, requestId) ?: throw IllegalArgumentException("Chat outbox request does not exist.")

    private fun read(accountId: AccountId, deviceId: DeviceId, requestId: String): ChatOutboxEntry? =
        database.readableDatabase.query(
            "chat_outbox", null,
            "account_id = ? AND device_id = ? AND request_id = ?",
            arrayOf(accountId.value, deviceId.value, requestId), null, null, null, "1"
        ).use { cursor -> if (cursor.moveToFirst()) cursor.toOutboxEntry() else null }

    private fun android.database.Cursor.toOutboxEntry() = ChatOutboxEntry(
        accountId = AccountId(getString(getColumnIndexOrThrow("account_id"))),
        deviceId = DeviceId(getString(getColumnIndexOrThrow("device_id"))),
        characterId = CharacterId.fromValue(getString(getColumnIndexOrThrow("character_id")))
            ?: throw IllegalStateException("Unknown character in chat outbox."),
        requestId = getString(getColumnIndexOrThrow("request_id")),
        mode = ChatOutboxMode.valueOf(getString(getColumnIndexOrThrow("execution_mode"))),
        status = ChatOutboxStatus.valueOf(getString(getColumnIndexOrThrow("status"))),
        requestFingerprint = getString(getColumnIndexOrThrow("request_fingerprint")),
        requestLength = getInt(getColumnIndexOrThrow("request_length")),
        conversationId = getString(getColumnIndexOrThrow("conversation_id")),
        resultMetadata = getString(getColumnIndexOrThrow("result_metadata")),
        safeErrorCode = getString(getColumnIndexOrThrow("safe_error_code")),
        createdAtMillis = getLong(getColumnIndexOrThrow("created_at")),
        updatedAtMillis = getLong(getColumnIndexOrThrow("updated_at"))
    )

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

    private fun requireSafeCode(code: String) {
        require(code.matches(Regex("[A-Z0-9_]{1,80}")))
    }

    private companion object {
        const val MAX_RESULT_METADATA_CHARS = 8_000
        const val MAX_UNRESOLVED_ENTRIES = 20
    }
}
