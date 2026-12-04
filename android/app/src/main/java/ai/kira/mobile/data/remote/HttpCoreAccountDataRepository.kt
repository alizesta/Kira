package ai.kira.mobile.data.remote

import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.CoreAccountProfile
import ai.kira.mobile.domain.model.CoreAccountSettings
import ai.kira.mobile.domain.model.CoreCharacterProfileDocument
import ai.kira.mobile.domain.model.CoreConversationDocument
import ai.kira.mobile.domain.model.CoreConversationPage
import ai.kira.mobile.domain.model.CoreMessageDocument
import ai.kira.mobile.domain.model.CoreMessagePage
import ai.kira.mobile.domain.repository.CoreAccountDataRepository
import ai.kira.mobile.domain.repository.CoreAccountRevisionConflictException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** Reads account-owned Core data without mixing it into device-local transcript storage. */
internal class HttpCoreAccountDataRepository(
    baseUrl: String,
    accessToken: () -> String?,
    private val transport: CoreJsonTransport = OkHttpCoreJsonTransport(baseUrl, accessToken)
) : CoreAccountDataRepository {

    override suspend fun accountProfile(): CoreAccountProfile = io {
        val response = transport.request("GET", "/v1/account")
        CoreAccountProfile(
            accountId = requiredString(response, "account_id", MAX_ID_CHARS),
            email = requiredString(response, "email", MAX_EMAIL_CHARS),
            displayName = response.optString("display_name").take(MAX_DISPLAY_NAME_CHARS),
            linkedIdentities = response.optJSONArray("linked_identities").toStringList(MAX_IDENTITIES),
            createdAt = requiredString(response, "created_at", MAX_TIMESTAMP_CHARS)
        )
    }

    override suspend fun getSettings(): CoreAccountSettings = io {
        val response = transport.request("GET", "/v1/settings")
        val settings = response.optJSONObject("settings")
            ?: invalidResponse("Core settings response is missing settings.")
        CoreAccountSettings(
            revision = response.optLong("revision", -1L).also { require(it >= 0L) },
            settingsJson = settings.toString(),
            updatedAt = requiredString(response, "updated_at", MAX_TIMESTAMP_CHARS)
        )
    }

    override suspend fun putSettings(expectedRevision: Long, settingsJson: String): CoreAccountSettings = io {
        require(expectedRevision >= 0L)
        require(settingsJson.length <= CoreAccountSettings.MAX_SETTINGS_CHARS)
        val settings = JSONObject(settingsJson)
        val response = try {
            transport.request(
                "PUT", "/v1/settings",
                JSONObject().put("revision", expectedRevision).put("settings", settings)
            )
        } catch (error: CoreTransportException) {
            if (error.kind == CoreFailureKind.CONFLICT) {
                throw CoreAccountRevisionConflictException(error.currentRevision)
            }
            throw error
        }
        val revision = response.optLong("revision", -1L)
        require(revision > expectedRevision) { "Core did not advance the settings revision." }
        CoreAccountSettings(revision, settings.toString(), requiredString(response, "updated_at", MAX_TIMESTAMP_CHARS))
    }

    override suspend fun characterProfiles(): List<CoreCharacterProfileDocument> = io {
        val items = transport.request("GET", "/v1/characters").optJSONArray("items")
            ?: invalidResponse("Core character response is missing its items array.")
        require(items.length() <= MAX_CHARACTERS) { "Core returned too many character profiles." }
        buildList {
            for (index in 0 until items.length()) {
                val item = items.optJSONObject(index) ?: invalidResponse("Core returned an invalid character profile.")
                val id = requiredString(item, "id", MAX_ID_CHARS)
                val character = CharacterId.fromValue(id)
                    ?: continue // Ignore custom/unknown IDs; only Kira/Ren/Mika are in this Android release.
                val revision = item.optLong("revision", -1L)
                require(revision >= 0L)
                add(CoreCharacterProfileDocument(character, revision, item.toString()))
            }
        }
    }

    override suspend fun conversations(characterId: String?, cursor: String?, limit: Int): CoreConversationPage = io {
        if (characterId != null) require(CharacterId.fromValue(characterId) != null) { "Unsupported Core character identifier." }
        require(limit in 1..MAX_CONVERSATION_PAGE_SIZE) { "Conversation page size is outside the supported range." }
        require(cursor == null || (cursor.isNotBlank() && cursor.length <= MAX_CURSOR_CHARS)) { "Invalid Core conversation cursor." }
        val query = buildMap {
            put("limit", limit.toString())
            characterId?.let { put("character_id", it) }
            cursor?.let { put("cursor", it) }
        }
        val response = transport.requestWithQuery("GET", "/v1/conversations", query)
        val items = response.optJSONArray("items")
            ?: invalidResponse("Core conversation response is missing its items array.")
        require(items.length() <= MAX_CONVERSATIONS) { "Core returned more conversations than the supported server limit." }
        val conversations = buildList {
            for (index in 0 until items.length()) {
                val item = items.optJSONObject(index) ?: invalidResponse("Core returned an invalid conversation.")
                val character = CharacterId.fromValue(requiredString(item, "character_id", MAX_ID_CHARS))
                    ?: continue
                if (characterId != null && character.value != characterId) continue
                add(
                    CoreConversationDocument(
                        id = requiredString(item, "id", MAX_ID_CHARS),
                        characterId = character,
                        title = requiredString(item, "title", MAX_TITLE_CHARS),
                        createdAt = requiredString(item, "created_at", MAX_TIMESTAMP_CHARS),
                        updatedAt = requiredString(item, "updated_at", MAX_TIMESTAMP_CHARS)
                    )
                )
            }
        }
        val paginationAvailable = response.optString("pagination_version") == PAGINATION_VERSION &&
            response.has("has_more") && response.has("next_cursor")
        val hasMore = paginationAvailable && response.optBoolean("has_more", false)
        val nextCursor = if (paginationAvailable) response.optString("next_cursor").takeIf { it.isNotBlank() && it != "null" } else null
        if (paginationAvailable && hasMore != (nextCursor != null)) invalidResponse("Core returned an inconsistent conversation cursor.")
        CoreConversationPage(
            conversations,
            mayBeTruncatedAtServerLimit = !paginationAvailable && items.length() == MAX_CONVERSATIONS,
            cursorPaginationAvailable = paginationAvailable,
            nextCursor = nextCursor,
            hasMore = hasMore
        )
    }

    override suspend fun messages(conversationId: String, cursor: String?, limit: Int): CoreMessagePage = io {
        require(UUID_PATTERN.matches(conversationId)) { "Invalid Core conversation identifier." }
        require(limit in 1..MAX_MESSAGE_PAGE_SIZE) { "Message page size is outside the supported range." }
        require(cursor == null || (cursor.isNotBlank() && cursor.length <= MAX_CURSOR_CHARS)) { "Invalid Core message cursor." }
        val query = buildMap {
            put("limit", limit.toString())
            cursor?.let { put("cursor", it) }
        }
        val response = transport.requestWithQuery("GET", "/v1/conversations/$conversationId/messages", query)
        val items = response.optJSONArray("items")
            ?: invalidResponse("Core message response is missing its items array.")
        require(items.length() <= MAX_MESSAGES) { "Core returned more messages than the supported server limit." }
        val messages = buildList {
            for (index in 0 until items.length()) {
                val item = items.optJSONObject(index) ?: invalidResponse("Core returned an invalid message.")
                val role = requiredString(item, "role", MAX_ROLE_CHARS)
                require(role in ALLOWED_ROLES) { "Core returned an unsupported message role." }
                val route = item.opt("route")?.let { value ->
                    when (value) {
                        is JSONObject -> value.toString()
                        is JSONArray -> value.toString()
                        JSONObject.NULL, null -> ""
                        else -> value.toString().take(MAX_ROUTE_CHARS)
                    }
                }.orEmpty()
                add(
                    CoreMessageDocument(
                        id = requiredString(item, "id", MAX_ID_CHARS),
                        role = role,
                        content = requiredString(item, "content", MAX_MESSAGE_CHARS),
                        routeJson = route.take(MAX_ROUTE_CHARS),
                        createdAt = requiredString(item, "created_at", MAX_TIMESTAMP_CHARS)
                    )
                )
            }
        }
        val paginationAvailable = response.optString("pagination_version") == PAGINATION_VERSION &&
            response.has("has_more") && response.has("next_cursor")
        val hasMore = paginationAvailable && response.optBoolean("has_more", false)
        val nextCursor = if (paginationAvailable) response.optString("next_cursor").takeIf { it.isNotBlank() && it != "null" } else null
        if (paginationAvailable && hasMore != (nextCursor != null)) invalidResponse("Core returned an inconsistent message cursor.")
        CoreMessagePage(
            messages,
            mayBeTruncatedAtServerLimit = !paginationAvailable && items.length() == MAX_MESSAGES,
            cursorPaginationAvailable = paginationAvailable,
            nextCursor = nextCursor,
            hasMore = hasMore
        )
    }

    private suspend fun <T> io(block: () -> T): T = withContext(Dispatchers.IO) {
        try {
            block()
        } catch (cancelled: CancellationException) {
            throw cancelled
        }
    }

    private fun requiredString(json: JSONObject, key: String, maxChars: Int): String {
        val value = json.optString(key).trim()
        if (value.isEmpty() || value.length > maxChars) invalidResponse("Core returned an invalid $key field.")
        return value
    }

    private fun JSONArray?.toStringList(maxItems: Int): List<String> {
        val array = this ?: return emptyList()
        require(array.length() <= maxItems) { "Core returned too many linked identities." }
        return buildList {
            for (index in 0 until array.length()) {
                val value = array.optString(index).trim()
                if (value.isNotEmpty() && value.length <= MAX_IDENTITY_CHARS) add(value)
            }
        }
    }

    private fun invalidResponse(message: String): Nothing =
        throw CoreTransportException(CoreFailureKind.INVALID_RESPONSE, message = message)

    private companion object {
        val UUID_PATTERN = Regex("[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}")
        val ALLOWED_ROLES = setOf("user", "assistant", "system")
        const val MAX_ID_CHARS = 128
        const val MAX_EMAIL_CHARS = 320
        const val MAX_DISPLAY_NAME_CHARS = 120
        const val MAX_TIMESTAMP_CHARS = 64
        const val MAX_IDENTITIES = 16
        const val MAX_IDENTITY_CHARS = 80
        const val MAX_CHARACTERS = 32
        const val MAX_CONVERSATIONS = 200
        const val MAX_MESSAGES = 5_000
        const val MAX_CONVERSATION_PAGE_SIZE = 200
        const val MAX_MESSAGE_PAGE_SIZE = 500
        const val MAX_CURSOR_CHARS = 1024
        const val PAGINATION_VERSION = "keyset-v1"
        const val MAX_TITLE_CHARS = 200
        const val MAX_ROLE_CHARS = 20
        const val MAX_MESSAGE_CHARS = 100_000
        const val MAX_ROUTE_CHARS = 2_000
    }
}
