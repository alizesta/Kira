package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId

/** Stores non-secret device preferences only; credentials belong in Keystore-backed stores. */
interface LocalPreferencesRepository {
    fun get(accountId: AccountId, deviceId: DeviceId, key: String): String?
    fun put(accountId: AccountId, deviceId: DeviceId, key: String, value: String)
}
