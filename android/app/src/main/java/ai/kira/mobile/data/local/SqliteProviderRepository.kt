package ai.kira.mobile.data.local

import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.model.ProviderRoute
import ai.kira.mobile.domain.policy.FreeModelPolicy
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import ai.kira.mobile.domain.repository.ProviderRepository

class SqliteProviderRepository(private val database: KiraLocalDatabase) : ProviderRepository {
    private val vault = AndroidKeyStoreSecretVault()

    @Synchronized
    override fun routes(accountId: AccountId, deviceId: DeviceId): List<ProviderRoute> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val result = mutableListOf<ProviderRoute>()
        database.readableDatabase.rawQuery(
            """
            SELECT r.provider_id, r.model_id, r.base_url, r.enabled, r.priority, r.encrypted_api_key,
                   COALESCE(m.supports_chat, 0), COALESCE(m.verified_free, 0)
            FROM provider_routes r
            LEFT JOIN provider_models m
              ON m.account_id = r.account_id AND m.device_id = r.device_id
             AND m.provider_id = r.provider_id AND m.model_id = r.model_id
            WHERE r.account_id = ? AND r.device_id = ?
            ORDER BY r.priority ASC, r.provider_id ASC
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value)
        ).use { cursor ->
            while (cursor.moveToNext()) result += ProviderRoute(
                accountId, deviceId, cursor.getString(0), cursor.getString(1), cursor.getString(2),
                cursor.getInt(3) != 0, cursor.getInt(4), cursor.getString(5).isNotBlank(),
                cursor.getInt(6) != 0,
                cursor.getInt(7) != 0 && FreeModelPolicy.isVerifiedFreeChatModel(cursor.getString(0), cursor.getString(1))
            )
        }
        return result
    }

    @Synchronized
    override fun cachedModels(accountId: AccountId, deviceId: DeviceId, providerId: String): List<String> {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        ProviderCatalog.get(providerId)
        val result = mutableListOf<String>()
        database.readableDatabase.rawQuery(
            """
            SELECT model_id FROM provider_models
            WHERE account_id = ? AND device_id = ? AND provider_id = ? AND supports_chat = 1 AND verified_free = 1
            ORDER BY model_id
            """.trimIndent(),
            arrayOf(accountId.value, deviceId.value, ProviderCatalog.get(providerId).id)
        ).use { cursor -> while (cursor.moveToNext()) result += cursor.getString(0) }
        return FreeModelPolicy.verifiedModels(ProviderCatalog.get(providerId).id, result)
    }

    @Synchronized
    override fun apiKey(accountId: AccountId, deviceId: DeviceId, providerId: String): String {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val encrypted = database.readableDatabase.rawQuery(
            "SELECT encrypted_api_key FROM provider_routes WHERE account_id = ? AND device_id = ? AND provider_id = ? LIMIT 1",
            arrayOf(accountId.value, deviceId.value, ProviderCatalog.get(providerId).id)
        ).use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
            ?: throw IllegalStateException("Provider route is not configured.")
        return vault.decrypt(ProviderCatalog.get(providerId).id, encrypted)
    }

    @Synchronized
    override fun cacheModels(accountId: AccountId, deviceId: DeviceId, providerId: String, modelIds: List<String>) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val id = ProviderCatalog.get(providerId).id
        val models = FreeModelPolicy.verifiedModels(id, modelIds)
        val db = database.writableDatabase
        db.beginTransaction()
        try {
            db.delete("provider_models", "account_id = ? AND device_id = ? AND provider_id = ?", arrayOf(accountId.value, deviceId.value, id))
            models.forEach { model ->
                db.insertOrThrow("provider_models", null, ContentValues().apply {
                    put("account_id", accountId.value); put("device_id", deviceId.value)
                    put("provider_id", id); put("model_id", model)
                    put("supports_chat", 1); put("verified_free", 1); put("refreshed_at", System.currentTimeMillis())
                })
            }
            db.setTransactionSuccessful()
        } finally { db.endTransaction() }
    }

    @Synchronized
    override fun saveRoute(accountId: AccountId, deviceId: DeviceId, providerId: String, modelId: String, apiKey: String?) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val definition = ProviderCatalog.get(providerId)
        require(modelId in cachedModels(accountId, deviceId, definition.id))
        val db = database.writableDatabase
        val existing = db.rawQuery(
            "SELECT encrypted_api_key, priority, enabled FROM provider_routes WHERE account_id = ? AND device_id = ? AND provider_id = ? LIMIT 1",
            arrayOf(accountId.value, deviceId.value, definition.id)
        ).use { cursor -> if (cursor.moveToFirst()) Triple(cursor.getString(0), cursor.getInt(1), cursor.getInt(2)) else null }
        val encryptedKey = apiKey?.let { vault.encrypt(definition.id, it) } ?: existing?.first
            ?: throw IllegalArgumentException("Provider API key is required.")
        val priority = existing?.second ?: db.rawQuery(
            "SELECT COUNT(*) FROM provider_routes WHERE account_id = ? AND device_id = ?",
            arrayOf(accountId.value, deviceId.value)
        ).use { cursor -> if (cursor.moveToFirst()) cursor.getInt(0) else 0 }
        val inserted = db.insertWithOnConflict("provider_routes", null, ContentValues().apply {
            put("account_id", accountId.value); put("device_id", deviceId.value)
            put("provider_id", definition.id); put("model_id", modelId); put("base_url", definition.baseUrl)
            put("enabled", existing?.third ?: 1); put("priority", priority); put("encrypted_api_key", encryptedKey)
            put("updated_at", System.currentTimeMillis())
        }, SQLiteDatabase.CONFLICT_REPLACE)
        check(inserted != -1L) { "Provider route could not be persisted." }
    }

    @Synchronized
    override fun setEnabled(accountId: AccountId, deviceId: DeviceId, providerId: String, enabled: Boolean) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val changed = database.writableDatabase.update(
            "provider_routes", ContentValues().apply { put("enabled", if (enabled) 1 else 0) },
            "account_id = ? AND device_id = ? AND provider_id = ?",
            arrayOf(accountId.value, deviceId.value, ProviderCatalog.get(providerId).id)
        )
        require(changed > 0) { "Provider route is not configured." }
    }

    @Synchronized
    override fun move(accountId: AccountId, deviceId: DeviceId, providerId: String, delta: Int) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        require(delta == -1 || delta == 1)
        val ids = mutableListOf<String>()
        database.readableDatabase.rawQuery(
            "SELECT provider_id FROM provider_routes WHERE account_id = ? AND device_id = ? ORDER BY priority ASC, provider_id ASC",
            arrayOf(accountId.value, deviceId.value)
        ).use { cursor -> while (cursor.moveToNext()) ids += cursor.getString(0) }
        val canonicalProviderId = ProviderCatalog.get(providerId).id
        val index = ids.indexOf(canonicalProviderId)
        require(index >= 0) { "Provider route is not configured." }
        val target = (index + delta).coerceIn(0, ids.lastIndex)
        if (target == index) return
        ids.add(target, ids.removeAt(index))
        val db = database.writableDatabase
        db.beginTransaction()
        try {
            ids.forEachIndexed { priority, id ->
                db.execSQL(
                    "UPDATE provider_routes SET priority = ? WHERE account_id = ? AND device_id = ? AND provider_id = ?",
                    arrayOf<Any>(priority, accountId.value, deviceId.value, id)
                )
            }
            db.setTransactionSuccessful()
        } finally { db.endTransaction() }
    }
}
