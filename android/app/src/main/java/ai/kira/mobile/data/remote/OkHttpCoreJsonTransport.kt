package ai.kira.mobile.data.remote

import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Call
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.TimeUnit

enum class CoreFailureKind {
    UNAUTHORIZED, FORBIDDEN, NOT_FOUND, CONFLICT, RATE_LIMITED,
    REQUEST_REJECTED, SERVER_UNAVAILABLE, INVALID_RESPONSE, NETWORK_UNCERTAIN
}

class CoreTransportException(
    val kind: CoreFailureKind,
    val statusCode: Int? = null,
    val currentRevision: Long? = null,
    message: String,
    cause: Throwable? = null
) : IOException(message, cause)

/**
 * HTTPS-only, bounded JSON transport for the connected Kira Core API.
 * OkHttp's default certificate-chain and hostname verification are retained.
 */
class OkHttpCoreJsonTransport(
    baseUrl: String,
    private val accessToken: () -> String?,
    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(CONNECT_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        .readTimeout(READ_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        .writeTimeout(WRITE_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        .callTimeout(CALL_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        .retryOnConnectionFailure(false)
        .followRedirects(false)
        .followSslRedirects(false)
        .build()
) : CoreJsonTransport {
    private val base: HttpUrl = validateBaseUrl(baseUrl)

    override fun request(
        method: String,
        path: String,
        body: JSONObject?,
        authenticated: Boolean
    ): JSONObject = requestInternal(method, path, body, authenticated, emptyMap(), null)

    override fun requestWithQuery(
        method: String,
        path: String,
        queryParameters: Map<String, String>,
        body: JSONObject?,
        authenticated: Boolean
    ): JSONObject = requestInternal(method, path, body, authenticated, queryParameters, null)

    override fun requestWithIdempotency(
        method: String,
        path: String,
        body: JSONObject?,
        idempotencyKey: String,
        authenticated: Boolean
    ): JSONObject {
        require(idempotencyKey.length == 36 &&
            runCatching { java.util.UUID.fromString(idempotencyKey).toString() == idempotencyKey.lowercase() }.getOrDefault(false)
        ) { "Idempotency key must be a canonical UUID." }
        return requestInternal(method, path, body, authenticated, emptyMap(), idempotencyKey)
    }

    private fun requestInternal(
        method: String,
        path: String,
        body: JSONObject?,
        authenticated: Boolean,
        queryParameters: Map<String, String>,
        idempotencyKey: String?
    ): JSONObject {
        val normalizedMethod = method.uppercase()
        require(normalizedMethod in ALLOWED_METHODS) { "Unsupported Core HTTP method." }
        val endpoint = buildEndpoint(path, queryParameters)
        val token = if (authenticated) {
            accessToken()?.trim()?.takeIf { it.isNotEmpty() && it.length <= MAX_TOKEN_CHARS }
                ?: throw CoreTransportException(CoreFailureKind.UNAUTHORIZED, statusCode = 401, message = "A valid Core session is required.")
        } else null
        val bodyText = body?.toString()
        if (bodyText != null && bodyText.toByteArray(Charsets.UTF_8).size > MAX_REQUEST_BYTES) {
            throw CoreTransportException(CoreFailureKind.REQUEST_REJECTED, statusCode = 413, message = "Core request body exceeds the configured limit.")
        }

        val builder = Request.Builder()
            .url(endpoint)
            .header("Accept", "application/json")
            .header("X-Kira-API-Version", API_VERSION)
            .header("User-Agent", "Kira-Android")
        if (token != null) builder.header("Authorization", "Bearer $token")
        if (idempotencyKey != null) builder.header("Idempotency-Key", idempotencyKey)
        if (bodyText != null) {
            builder.header("Content-Type", "application/json; charset=utf-8")
                .method(normalizedMethod, bodyText.toRequestBody(JSON_MEDIA_TYPE))
        } else {
            builder.method(normalizedMethod, null)
        }

        val call = client.newCall(builder.build())
        if (!registerActiveCall(call)) {
            throw CoreTransportException(
                CoreFailureKind.REQUEST_REJECTED,
                message = "Core requests are disabled while local data erasure is in progress."
            )
        }
        try {
            call.execute().use { response ->
                if (!response.isSuccessful) {
                    val kind = when (response.code) {
                        401 -> CoreFailureKind.UNAUTHORIZED
                        403 -> CoreFailureKind.FORBIDDEN
                        404 -> CoreFailureKind.NOT_FOUND
                        409 -> CoreFailureKind.CONFLICT
                        429 -> CoreFailureKind.RATE_LIMITED
                        in 400..499 -> CoreFailureKind.REQUEST_REJECTED
                        else -> CoreFailureKind.SERVER_UNAVAILABLE
                    }
                    val errorText = readBounded(response.body?.byteStream(), MAX_ERROR_BYTES)
                    val revision = runCatching {
                        JSONObject(errorText).let { body ->
                            body.optLong("current_revision", body.optLong("revision", -1L))
                        }.takeIf { it >= 0L }
                    }.getOrNull()
                    throw CoreTransportException(
                        kind = kind,
                        statusCode = response.code,
                        currentRevision = revision,
                        message = "Kira Core returned HTTP ${response.code}."
                    )
                }
                if (response.code == 204) return JSONObject()
                val responseBody = response.body ?: return JSONObject()
                val raw = readBounded(responseBody.byteStream(), MAX_RESPONSE_BYTES)
                if (raw.isBlank()) return JSONObject()
                return try {
                    JSONObject(raw)
                } catch (error: Exception) {
                    throw CoreTransportException(
                        CoreFailureKind.INVALID_RESPONSE, response.code,
                        message = "Kira Core returned malformed JSON.", cause = error
                    )
                }
            }
        } catch (error: CoreTransportException) {
            throw error
        } catch (error: IOException) {
            throw CoreTransportException(
                CoreFailureKind.NETWORK_UNCERTAIN,
                message = "The Kira Core request outcome is uncertain.", cause = error
            )
        } finally {
            unregisterActiveCall(call)
        }
    }

    private fun buildEndpoint(path: String, queryParameters: Map<String, String>): HttpUrl {
        require(path.startsWith("/v1/") && path.length <= MAX_PATH_CHARS) { "Core paths must be versioned /v1/ endpoints." }
        require(path.none { it == '?' || it == '#' || it == '\\' || it.code < 0x20 }) { "Invalid Core endpoint path." }
        val segments = path.removePrefix("/").split("/")
        require(segments.all { it.isNotEmpty() && it != "." && it != ".." && it.matches(Regex("[A-Za-z0-9_.{}-]{1,100}")) }) {
            "Invalid Core endpoint path segment."
        }
        require(queryParameters.size <= 3 && queryParameters.keys.all { it in ALLOWED_QUERY_KEYS }) {
            "Unsupported Core query parameter."
        }
        queryParameters.forEach { (key, value) ->
            require(value.length <= MAX_QUERY_VALUE_CHARS && value.none { it.isISOControl() }) {
                "Invalid Core query parameter value."
            }
            if (key == "limit") require(value.matches(Regex("[1-9][0-9]{0,2}"))) {
                "Invalid Core page limit."
            }
            if (key == "character_id") require(value.matches(Regex("[A-Za-z0-9_-]{1,80}"))) {
                "Invalid Core character filter."
            }
        }
        return base.newBuilder().addPathSegments(path.removePrefix("/")).apply {
            queryParameters.toSortedMap().forEach { (key, value) -> addQueryParameter(key, value) }
        }.build()
    }

    private fun readBounded(input: java.io.InputStream?, maxBytes: Int): String {
        if (input == null) return ""
        input.use {
            val output = java.io.ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (true) {
                val count = it.read(buffer)
                if (count < 0) break
                if (output.size() + count > maxBytes) {
                    throw CoreTransportException(CoreFailureKind.INVALID_RESPONSE, message = "Kira Core response exceeds the configured size limit.")
                }
                output.write(buffer, 0, count)
            }
            return output.toString(Charsets.UTF_8.name())
        }
    }

    companion object {
        private val activeCallLock = Any()
        private val activeCalls = linkedSetOf<Call>()
        private var localErasureInProgress = false

        /** Stops in-flight Core requests and prevents new ones for the rest of this process. */
        fun beginLocalDataErasure() {
            val calls = synchronized(activeCallLock) {
                localErasureInProgress = true
                activeCalls.toList()
            }
            calls.forEach(Call::cancel)
        }

        private fun registerActiveCall(call: Call): Boolean = synchronized(activeCallLock) {
            if (localErasureInProgress) false else activeCalls.add(call)
        }

        private fun unregisterActiveCall(call: Call) {
            synchronized(activeCallLock) { activeCalls.remove(call) }
        }

        private const val API_VERSION = "1"
        private const val MAX_TOKEN_CHARS = 8192
        private const val MAX_PATH_CHARS = 512
        private const val MAX_QUERY_VALUE_CHARS = 1024
        private val ALLOWED_QUERY_KEYS = setOf("character_id", "cursor", "limit")
        private const val MAX_REQUEST_BYTES = 1 * 1024 * 1024
        private const val MAX_RESPONSE_BYTES = 2 * 1024 * 1024
        private const val MAX_ERROR_BYTES = 16 * 1024
        private const val CONNECT_TIMEOUT_SECONDS = 10L
        private const val READ_TIMEOUT_SECONDS = 30L
        private const val WRITE_TIMEOUT_SECONDS = 15L
        private const val CALL_TIMEOUT_SECONDS = 45L
        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()
        private val ALLOWED_METHODS = setOf("GET", "POST", "PUT", "PATCH", "DELETE")

        private fun validateBaseUrl(value: String): HttpUrl {
            val parsed = value.trim().toHttpUrlOrNull()
                ?: throw IllegalArgumentException("Core base URL must be a valid HTTPS URL.")
            require(parsed.isHttps) { "Kira Core requires HTTPS; cleartext HTTP is not supported." }
            require(parsed.username.isEmpty() && parsed.password.isEmpty()) { "Credentials must not be embedded in the Core URL." }
            require(parsed.query == null && parsed.fragment == null) { "Core base URL must not contain a query or fragment." }
            require(parsed.encodedPath == "/" || parsed.encodedPath.endsWith("/")) { "Core base URL path must end with '/'." }
            return parsed
        }
    }
}
