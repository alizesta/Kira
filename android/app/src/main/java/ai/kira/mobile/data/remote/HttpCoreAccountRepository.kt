package ai.kira.mobile.data.remote

import ai.kira.mobile.data.local.CoreSessionTokenStore
import ai.kira.mobile.data.local.StoredCoreSessionTokens
import ai.kira.mobile.domain.model.CoreAccountSession
import ai.kira.mobile.domain.model.CoreLogoutResult
import ai.kira.mobile.domain.repository.CoreAccountRepository
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** Implements the established Core auth and device endpoints without exposing tokens to UI/domain. */
internal class HttpCoreAccountRepository(
    baseUrl: String,
    private val tokenStore: CoreSessionTokenStore,
    private val identity: LocalIdentityRepository,
    private val deviceName: () -> String,
    private val appVersion: () -> String,
    private val transport: CoreJsonTransport = OkHttpCoreJsonTransport(baseUrl, tokenStore::accessToken),
    private val nowSeconds: () -> Long = { System.currentTimeMillis() / 1000L }
) : CoreAccountRepository {

    override suspend fun register(email: String, password: String, displayName: String): CoreAccountSession =
        withContext(Dispatchers.IO) {
            validateCredentials(email, password, displayName)
            authenticate(
                "/v1/auth/register",
                JSONObject().put("email", email.trim()).put("password", password).put("display_name", displayName.trim())
            )
        }

    override suspend fun login(email: String, password: String): CoreAccountSession =
        withContext(Dispatchers.IO) {
            validateCredentials(email, password, "")
            authenticate(
                "/v1/auth/login",
                JSONObject().put("email", email.trim()).put("password", password)
            )
        }

    override suspend fun refresh(): CoreAccountSession = withContext(Dispatchers.IO) {
        val current = tokenStore.read()
            ?: throw CoreTransportException(CoreFailureKind.UNAUTHORIZED, 401, message = "Sign in to Kira Core first.")
        val expectedAccountId = current.accountId ?: run {
            tokenStore.clear()
            throw CoreTransportException(CoreFailureKind.INVALID_RESPONSE, message = "Stored Core session has no account binding.")
        }
        val response = try {
            transport.request(
                "POST", "/v1/auth/refresh",
                JSONObject().put("refresh_token", current.refreshToken),
                authenticated = false
            )
        } catch (error: CoreTransportException) {
            if (error.kind == CoreFailureKind.UNAUTHORIZED || error.kind == CoreFailureKind.FORBIDDEN) {
                tokenStore.clear()
            }
            throw error
        }
        try {
            persistRotatedTokens(response, expectedAccountId)
        } catch (error: Exception) {
            tokenStore.clear()
            throw error
        }
        registerDeviceAndReturnSession()
    }

    override suspend fun logout(): CoreLogoutResult = withContext(Dispatchers.IO) {
        val current = runCatching { tokenStore.read() }.getOrNull()
        val revoked = try {
            if (current == null) false else {
                transport.request(
                    "POST", "/v1/auth/logout",
                    JSONObject().put("refresh_token", current.refreshToken),
                    authenticated = true
                )
                true
            }
        } catch (cancelled: CancellationException) {
            tokenStore.clear()
            throw cancelled
        } catch (_: Exception) {
            false
        }
        tokenStore.clear()
        CoreLogoutResult(localSessionCleared = true, serverRevocationConfirmed = revoked)
    }

    override suspend fun currentSession(): CoreAccountSession? = withContext(Dispatchers.IO) {
        val current = tokenStore.read() ?: return@withContext null
        val canonicalAccountId = runCatching {
            java.util.UUID.fromString(current.accountId).toString()
        }.getOrElse {
            tokenStore.clear()
            throw CoreTransportException(
                CoreFailureKind.INVALID_RESPONSE,
                message = "Stored Kira Core session has an invalid account binding."
            )
        }
        if (canonicalAccountId != current.accountId) {
            tokenStore.save(current.copy(accountId = canonicalAccountId))
        }
        CoreAccountSession(
            accountId = canonicalAccountId,
            deviceId = identity.getOrCreate().deviceId,
            expiresAtEpochSeconds = current.expiresAtEpochSeconds,
            deviceRegistered = current.deviceRegistered
        )
    }

    private fun authenticate(path: String, body: JSONObject): CoreAccountSession {
        val response = transport.request("POST", path, body, authenticated = false)
        persistRotatedTokens(response)
        return registerDeviceAndReturnSession()
    }

    private fun persistRotatedTokens(response: JSONObject, expectedAccountId: String? = null) {
        val access = response.optString("access_token").trim()
        val refresh = response.optString("refresh_token").trim()
        val rawAccountId = response.optString("account_id").takeIf { it.isNotBlank() }
        val canonicalAccountId = rawAccountId?.let {
            runCatching { java.util.UUID.fromString(it).toString() }.getOrNull()
        }
        val expectedCanonicalAccountId = expectedAccountId?.let {
            runCatching { java.util.UUID.fromString(it).toString() }.getOrNull()
        }
        val tokenType = response.optString("token_type")
        val expiresIn = response.optLong("expires_in", -1L)
        val validAccountId = canonicalAccountId != null &&
            rawAccountId?.lowercase() == canonicalAccountId
        val accountMatches = expectedAccountId == null ||
            (expectedCanonicalAccountId != null && canonicalAccountId == expectedCanonicalAccountId)
        if (access.isEmpty() || refresh.isEmpty() ||
            access.length > MAX_TOKEN_CHARS || refresh.length > MAX_TOKEN_CHARS ||
            access.any { it.isISOControl() } || refresh.any { it.isISOControl() } ||
            !validAccountId || !accountMatches || !tokenType.equals("Bearer", ignoreCase = true) ||
            expiresIn !in 1..MAX_TOKEN_LIFETIME_SECONDS
        ) {
            throw CoreTransportException(
                CoreFailureKind.INVALID_RESPONSE,
                message = "Kira Core returned an invalid or incomplete session."
            )
        }
        tokenStore.save(
            StoredCoreSessionTokens(
                accessToken = access,
                refreshToken = refresh,
                accountId = canonicalAccountId!!,
                expiresAtEpochSeconds = nowSeconds() + expiresIn
            )
        )
    }

    private fun registerDeviceAndReturnSession(): CoreAccountSession {
        val local = identity.getOrCreate()
        val registered = try {
            transport.request(
                "POST",
                "/v1/devices",
                JSONObject()
                    .put("device_id", local.deviceId.value)
                    .put("platform", "android")
                    .put("device_name", deviceName().take(MAX_DEVICE_NAME_CHARS))
                    .put("app_version", appVersion().take(MAX_APP_VERSION_CHARS))
                    .put("local_capabilities", JSONArray()),
                authenticated = true
            )
            true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            false
        }
        val session = tokenStore.read()
            ?: throw CoreTransportException(CoreFailureKind.UNAUTHORIZED, 401, message = "Kira Core session could not be persisted.")
        val updated = session.copy(deviceRegistered = registered)
        tokenStore.save(updated)
        return CoreAccountSession(updated.accountId, local.deviceId, updated.expiresAtEpochSeconds, registered)
    }

    private fun validateCredentials(email: String, password: String, displayName: String) {
        require(email.length <= MAX_EMAIL_CHARS && EMAIL_PATTERN.matches(email.trim())) {
            "Enter a valid email address."
        }
        require(password.length in MIN_PASSWORD_CHARS..MAX_PASSWORD_CHARS) {
            "Password length is outside the supported range."
        }
        require(displayName.length <= MAX_DISPLAY_NAME_CHARS && displayName.none { it == '\n' || it == '\r' }) {
            "Display name is too long or invalid."
        }
    }

    private companion object {
        val EMAIL_PATTERN = Regex("[^\\s@]+@[^\\s@]+\\.[^\\s@]+")
        const val MIN_PASSWORD_CHARS = 12
        const val MAX_PASSWORD_CHARS = 256
        const val MAX_EMAIL_CHARS = 320
        const val MAX_DISPLAY_NAME_CHARS = 80
        const val MAX_DEVICE_NAME_CHARS = 100
        const val MAX_APP_VERSION_CHARS = 40
        const val MAX_TOKEN_CHARS = 8192
        const val MAX_TOKEN_LIFETIME_SECONDS = 31_536_000L
    }
}
