package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId

interface CharacterPreferencesRepository {
    fun get(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, key: String): String?
    fun put(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, key: String, value: String)
}
