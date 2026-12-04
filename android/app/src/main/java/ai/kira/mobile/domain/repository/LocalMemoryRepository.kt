package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.LocalMemoryEntry
import ai.kira.mobile.domain.model.NewLocalMemory
import ai.kira.mobile.domain.model.SessionId

interface LocalMemoryRepository {
    fun put(memory: NewLocalMemory): LocalMemoryEntry
    fun active(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        sessionId: SessionId,
        nowMillis: Long,
        limit: Int = 40
    ): List<LocalMemoryEntry>
    fun delete(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, memoryId: String): Boolean
    fun clearSession(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, sessionId: SessionId): Int
    fun clearCharacter(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId): Int
    fun purgeExpired(accountId: AccountId, deviceId: DeviceId, nowMillis: Long): Int
    fun clearDevice(accountId: AccountId, deviceId: DeviceId): Int
}
