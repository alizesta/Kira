package ai.kira.mobile.data.remote

import ai.kira.mobile.data.local.CoreSessionTokenStore
import ai.kira.mobile.data.local.StoredCoreSessionTokens
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HttpCoreAccountRepositoryTest {
    @Test
    fun loginPersistsRotatedTokensAndRegistersStableDevice() = runBlocking {
        val store = FakeTokenStore()
        val transport = FakeTransport()
        transport.responses["/v1/auth/login"] = JSONObject()
            .put("access_token", "access-1")
            .put("refresh_token", "refresh-1")
            .put("account_id", "550e8400-e29b-41d4-a716-446655440000")
            .put("token_type", "Bearer")
            .put("expires_in", 3600)
        transport.responses["/v1/devices"] = JSONObject()
        val session = repository(store, transport).login("owner@example.com", "correct-horse-battery")

        assertEquals("550e8400-e29b-41d4-a716-446655440000", session.accountId)
        assertEquals(DeviceId("device-1"), session.deviceId)
        assertTrue(session.deviceRegistered)
        assertEquals("access-1", store.tokens?.accessToken)
        assertEquals("refresh-1", store.tokens?.refreshToken)
        assertEquals(listOf("/v1/auth/login", "/v1/devices"), transport.paths)
        assertFalse(transport.authenticated.first())
        assertTrue(transport.authenticated.last())
    }

    @Test
    fun normalizesCanonicalUuidAndAcceptsCaseInsensitiveBearerTokenType() = runBlocking {
        val store = FakeTokenStore()
        val transport = FakeTransport()
        transport.responses["/v1/auth/login"] = JSONObject()
            .put("access_token", "access-1")
            .put("refresh_token", "refresh-1")
            .put("account_id", "550E8400-E29B-41D4-A716-446655440000")
            .put("token_type", "bearer")
            .put("expires_in", 3600)
        transport.responses["/v1/devices"] = JSONObject()

        val session = repository(store, transport).login("owner@example.com", "correct-horse-battery")

        assertEquals("550e8400-e29b-41d4-a716-446655440000", session.accountId)
        assertEquals("550e8400-e29b-41d4-a716-446655440000", store.tokens?.accountId)
    }

    @Test
    fun rejectsNonCanonicalAccountIdentifiersBeforePersistingTokens() = runBlocking {
        val store = FakeTokenStore()
        val transport = FakeTransport()
        transport.responses["/v1/auth/login"] = JSONObject()
            .put("access_token", "access-1")
            .put("refresh_token", "refresh-1")
            .put("account_id", "1-1-1-1-1")
            .put("token_type", "Bearer")
            .put("expires_in", 3600)

        val error = runCatching {
            repository(store, transport).login("owner@example.com", "correct-horse-battery")
        }.exceptionOrNull()

        assertTrue(error is CoreTransportException)
        assertTrue(store.tokens == null)
        assertEquals(listOf("/v1/auth/login"), transport.paths)
    }

    @Test
    fun currentSessionNormalizesLegacyUppercaseAccountScope() = runBlocking {
        val store = FakeTokenStore().apply {
            tokens = StoredCoreSessionTokens(
                "access", "refresh", "550E8400-E29B-41D4-A716-446655440000", 100L, true
            )
        }
        val transport = FakeTransport()

        val session = repository(store, transport).currentSession()

        assertEquals("550e8400-e29b-41d4-a716-446655440000", session?.accountId)
        assertEquals("550e8400-e29b-41d4-a716-446655440000", store.tokens?.accountId)
        assertEquals(emptyList<String>(), transport.paths)
    }

    @Test
    fun refreshReplacesBothTokensBeforeRegisteringDevice() = runBlocking {
        val store = FakeTokenStore().apply {
            tokens = StoredCoreSessionTokens("old-access", "old-refresh", "550e8400-e29b-41d4-a716-446655440000", 100L, true)
        }
        val transport = FakeTransport()
        transport.responses["/v1/auth/refresh"] = JSONObject()
            .put("access_token", "new-access")
            .put("refresh_token", "new-refresh")
            .put("account_id", "550e8400-e29b-41d4-a716-446655440000")
            .put("token_type", "Bearer")
            .put("expires_in", 7200)
        transport.responses["/v1/devices"] = JSONObject()
        val session = repository(store, transport).refresh()

        assertEquals("new-access", store.tokens?.accessToken)
        assertEquals("new-refresh", store.tokens?.refreshToken)
        assertEquals("550e8400-e29b-41d4-a716-446655440000", session.accountId)
        assertTrue(session.deviceRegistered)
        assertEquals("/v1/auth/refresh", transport.paths.first())
        assertFalse(transport.authenticated.first())
    }

    @Test
    fun refreshCannotSwitchTheAuthenticatedAccount() {
        val store = FakeTokenStore().apply {
            tokens = StoredCoreSessionTokens(
                "old-access", "old-refresh", "550e8400-e29b-41d4-a716-446655440000", 100L, true
            )
        }
        val transport = FakeTransport()
        transport.responses["/v1/auth/refresh"] = JSONObject()
            .put("access_token", "new-access")
            .put("refresh_token", "new-refresh")
            .put("account_id", "550e8400-e29b-41d4-a716-446655440001")
            .put("token_type", "Bearer")
            .put("expires_in", 7200)

        val error = org.junit.Assert.assertThrows(CoreTransportException::class.java) {
            runBlocking { repository(store, transport).refresh() }
        }

        assertEquals(CoreFailureKind.INVALID_RESPONSE, error.kind)
        assertEquals(null, store.tokens)
        assertEquals(listOf("/v1/auth/refresh"), transport.paths)
    }

    @Test
    fun logoutClearsLocalTokensEvenWhenServerRevocationFails() = runBlocking {
        val store = FakeTokenStore().apply {
            tokens = StoredCoreSessionTokens("access", "refresh", "550e8400-e29b-41d4-a716-446655440000", null)
        }
        val transport = FakeTransport().apply { failPaths += "/v1/auth/logout" }

        val result = repository(store, transport).logout()

        assertTrue(result.localSessionCleared)
        assertFalse(result.serverRevocationConfirmed)
        assertTrue(store.clearCount > 0)
        assertEquals(null, store.tokens)
    }

    private fun repository(store: FakeTokenStore, transport: FakeTransport) =
        HttpCoreAccountRepository(
            baseUrl = "https://core.example.com/",
            tokenStore = store,
            identity = object : LocalIdentityRepository {
                override fun getOrCreate() = LocalIdentity(AccountId("local-device-1"), DeviceId("device-1"))
            },
            deviceName = { "Test Android" },
            appVersion = { "0.1.0" },
            transport = transport,
            nowSeconds = { 1_800_000_000L }
        )

    private class FakeTokenStore : CoreSessionTokenStore {
        var tokens: StoredCoreSessionTokens? = null
        var clearCount = 0
        override fun read() = tokens
        override fun save(tokens: StoredCoreSessionTokens) { this.tokens = tokens }
        override fun accessToken() = tokens?.accessToken
        override fun clear() { tokens = null; clearCount++ }
    }

    private class FakeTransport : CoreJsonTransport {
        val responses = mutableMapOf<String, JSONObject>()
        val paths = mutableListOf<String>()
        val authenticated = mutableListOf<Boolean>()
        val failPaths = mutableSetOf<String>()

        override fun request(
            method: String,
            path: String,
            body: JSONObject?,
            authenticated: Boolean
        ): JSONObject {
            paths += path
            this.authenticated += authenticated
            if (path in failPaths) throw CoreTransportException(
                CoreFailureKind.SERVER_UNAVAILABLE, 503, message = "offline"
            )
            return responses[path] ?: JSONObject()
        }
    }
}
