package ai.kira.mobile.data.remote

import ai.kira.mobile.application.sync.CoreRevisionConflictException
import ai.kira.mobile.application.sync.CoreRevisionedApi
import ai.kira.mobile.domain.model.RevisionedPayload
import org.json.JSONArray
import org.json.JSONObject

/** Authenticated JSON transport supplied by the connected-mode transport layer. */
interface CoreJsonTransport {
    fun request(method: String, path: String, body: JSONObject? = null, authenticated: Boolean = true): JSONObject

    /**
     * Stable idempotency key for endpoints that atomically persist request results.
     * Default preserves legacy fakes/transports; only the HTTP implementation adds the header.
     */
    fun requestWithIdempotency(
        method: String,
        path: String,
        body: JSONObject?,
        idempotencyKey: String,
        authenticated: Boolean = true
    ): JSONObject = request(method, path, body, authenticated)

    /** Query-aware extension; legacy test doubles remain source-compatible. */
    fun requestWithQuery(
        method: String,
        path: String,
        queryParameters: Map<String, String>,
        body: JSONObject? = null,
        authenticated: Boolean = true
    ): JSONObject = request(method, path, body, authenticated)
}

/** Maps the existing Core memory/profile endpoints into revisioned domain payloads. */
class HttpCoreRevisionedApi(
    private val transport: CoreJsonTransport,
    private val nowMillis: () -> Long = System::currentTimeMillis
) : CoreRevisionedApi {
    override fun authenticatedAccountId(): String {
        val response = coreRequest("GET", "/v1/account")
        val accountId = response.optString("account_id").trim()
        require(accountId.isNotEmpty() && accountId.length <= 128) {
            "Core account response contains an invalid account identifier."
        }
        return accountId
    }

    override fun getMemory(characterId: String): RevisionedPayload {
        val response = coreRequest("GET", "/v1/memory/${pathSegment(characterId)}")
        val items = response.optJSONArray("items")
            ?: throw IllegalStateException("Core memory response is missing its items array.")
        return RevisionedPayload(
            response.optLong("revision", -1L).also { require(it >= 0L) },
            items.toString(),
            nowMillis()
        )
    }

    override fun putMemory(characterId: String, expectedRevision: Long, payload: String): RevisionedPayload {
        require(expectedRevision >= 0L)
        require(payload.length <= RevisionedPayload.MAX_PAYLOAD_CHARS)
        val items = JSONArray(payload)
        val response = coreRequest(
            "PUT",
            "/v1/memory/${pathSegment(characterId)}",
            JSONObject().put("revision", expectedRevision).put("items", items)
        )
        val revision = response.optLong("revision", -1L)
        require(revision > expectedRevision) { "Core did not advance the memory revision after update." }
        return RevisionedPayload(revision, items.toString(), nowMillis())
    }

    override fun getCharacterProfile(characterId: String): RevisionedPayload {
        val response = coreRequest("GET", "/v1/characters")
        val items = response.optJSONArray("items")
            ?: throw IllegalStateException("Core character response is missing its items array.")
        for (index in 0 until items.length()) {
            val item = items.optJSONObject(index) ?: continue
            if (item.optString("id") != characterId) continue
            val profile = JSONObject(item.toString()).apply { remove("revision") }
            val revision = item.optLong("revision", -1L)
            require(revision >= 0L)
            return RevisionedPayload(revision, profile.toString(), nowMillis())
        }
        throw IllegalArgumentException("Core does not expose the requested character profile.")
    }

    override fun putCharacterProfile(
        characterId: String,
        expectedRevision: Long,
        payload: String
    ): RevisionedPayload {
        require(expectedRevision >= 0L)
        require(payload.length <= RevisionedPayload.MAX_PAYLOAD_CHARS)
        val profile = JSONObject(payload)
        val response = coreRequest(
            "PUT",
            "/v1/characters/${pathSegment(characterId)}",
            JSONObject().put("revision", expectedRevision).put("profile", profile)
        )
        val revision = response.optLong("revision", -1L)
        require(revision > expectedRevision) { "Core did not advance the character profile revision after update." }
        val savedProfile = response.optJSONObject("profile") ?: profile
        return RevisionedPayload(revision, savedProfile.toString(), nowMillis())
    }

    private fun coreRequest(method: String, path: String, body: JSONObject? = null): JSONObject =
        try {
            transport.request(method, path, body)
        } catch (error: CoreTransportException) {
            if (error.kind == CoreFailureKind.CONFLICT && error.currentRevision != null) {
                throw CoreRevisionConflictException(error.currentRevision)
            }
            throw error
        }

    private fun pathSegment(value: String): String {
        require(value.matches(Regex("[A-Za-z0-9_-]{1,80}"))) { "Invalid Core character identifier." }
        return value
    }
}
