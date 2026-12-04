package ai.kira.mobile.data.local

import android.content.ContentValues
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.LocalMemoryEntry
import ai.kira.mobile.domain.model.LocalMemoryKind
import ai.kira.mobile.domain.model.NewLocalMemory
import ai.kira.mobile.domain.model.SessionId
import ai.kira.mobile.domain.repository.LocalMemoryRepository
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import java.util.UUID

class SqliteLocalMemoryRepository(private val database: KiraLocalDatabase) : LocalMemoryRepository {
    @Synchronized
    override fun put(memory: NewLocalMemory): LocalMemoryEntry {
        DeviceModeCapabilityBoundary.requireLocalScope(memory.accountId, memory.deviceId)
        val id = UUID.randomUUID().toString()
        database.writableDatabase.insertOrThrow("local_memory", null, ContentValues().apply {
            put("account_id", memory.accountId.value)
            put("device_id", memory.deviceId.value)
            put("character_id", memory.characterId.value)
            put("memory_id", id)
            put("kind", memory.kind.name)
            put("session_id", memory.sessionId?.value)
            put("content", memory.content)
            put("created_at", memory.createdAtMillis)
            put("expires_at", memory.expiresAtMillis)
        })
        return LocalMemoryEntry(
            id, memory.accountId, memory.deviceId, memory.characterId, memory.kind,
            memory.sessionId, memory.content, memory.createdAtMillis, memory.expiresAtMillis
        )
    }

    @Synchronized
    override fun active(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        sessionId: SessionId,
        nowMillis: Long,
        limit: Int
    ): List<LocalMemoryEntry> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        require(nowMillis >= 0L)
        val result = mutableListOf<LocalMemoryEntry>()
        database.readableDatabase.rawQuery(
            """
            SELECT memory_id, kind, session_id, content, created_at, expires_at
            FROM local_memory
            WHERE account_id = ? AND device_id = ? AND character_id = ?
              AND (kind = 'LONG_TERM' OR (kind = 'SESSION' AND session_id = ? AND expires_at > ?))
            ORDER BY CASE kind WHEN 'LONG_TERM' THEN 0 ELSE 1 END, created_at DESC, memory_id ASC
            LIMIT ?
            """.trimIndent(),
            arrayOf(
                accountId.value, deviceId.value, characterId.value, sessionId.value,
                nowMillis.toString(), limit.coerceIn(1, MAX_QUERY_LIMIT).toString()
            )
        ).use { cursor ->
            while (cursor.moveToNext()) {
                val kind = runCatching { LocalMemoryKind.valueOf(cursor.getString(1)) }.getOrElse {
                    throw IllegalStateException("Persisted local memory kind is invalid.")
                }
                result += LocalMemoryEntry(
                    cursor.getString(0), accountId, deviceId, characterId, kind,
                    cursor.getString(2)?.let(::SessionId), cursor.getString(3),
                    cursor.getLong(4), if (cursor.isNull(5)) null else cursor.getLong(5)
                )
            }
        }
        return result
    }

    @Synchronized
    override fun delete(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        memoryId: String
    ): Boolean {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        require(memoryId.isNotBlank() && memoryId.length <= 128)
        return database.writableDatabase.delete(
            "local_memory",
            "account_id = ? AND device_id = ? AND character_id = ? AND memory_id = ?",
            arrayOf(accountId.value, deviceId.value, characterId.value, memoryId)
        ) > 0
    }

    @Synchronized
    override fun clearSession(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        sessionId: SessionId
    ): Int {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        return database.writableDatabase.delete(
            "local_memory",
            "account_id = ? AND device_id = ? AND character_id = ? AND kind = 'SESSION' AND session_id = ?",
            arrayOf(accountId.value, deviceId.value, characterId.value, sessionId.value)
        )
    }

    @Synchronized
    override fun clearCharacter(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId): Int {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        return database.writableDatabase.delete(
            "local_memory",
            "account_id = ? AND device_id = ? AND character_id = ?",
            arrayOf(accountId.value, deviceId.value, characterId.value)
        )
    }

    @Synchronized
    override fun purgeExpired(accountId: AccountId, deviceId: DeviceId, nowMillis: Long): Int {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        require(nowMillis >= 0L)
        return database.writableDatabase.delete(
            "local_memory",
            "account_id = ? AND device_id = ? AND kind = 'SESSION' AND expires_at <= ?",
            arrayOf(accountId.value, deviceId.value, nowMillis.toString())
        )
    }

    @Synchronized
    override fun clearDevice(accountId: AccountId, deviceId: DeviceId): Int {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        return database.writableDatabase.delete(
            "local_memory",
            "account_id = ? AND device_id = ?",
            arrayOf(accountId.value, deviceId.value)
        )
    }

    private companion object { const val MAX_QUERY_LIMIT = 200 }
}
