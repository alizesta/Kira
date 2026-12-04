package ai.kira.mobile.data.remote

import ai.kira.mobile.domain.model.CoreProviderConfigurationSnapshot
import ai.kira.mobile.domain.model.CoreProviderCredentialResult
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.repository.CoreProviderConfigurationRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** Exposes only sanitized Core route metadata; provider secrets are write-only from Android. */
internal class HttpCoreProviderConfigurationRepository(
    private val transport: CoreJsonTransport
) : CoreProviderConfigurationRepository {
    override suspend fun snapshot(): CoreProviderConfigurationSnapshot = io {
        val response = transport.request("GET", "/v1/settings")
        val revision = response.optLong("revision", -1L)
        require(revision >= 0L) { "Core settings response has no valid revision." }
        val settings = response.optJSONObject("settings") ?: JSONObject()
        val routes = response.optJSONArray("cloud_routes") ?: JSONArray()
        CoreProviderConfigurationSnapshot(
            revision = revision,
            cloudRoutesJson = sanitize(routes).toString(),
            settingsJson = sanitize(settings).toString()
        )
    }

    override suspend fun saveCredential(
        providerId: String,
        apiKey: String,
        explicitConsent: Boolean
    ): CoreProviderCredentialResult = io {
        require(explicitConsent) { "Explicit approval is required before sending a provider credential to Core." }
        val provider = ProviderCatalog.get(providerId).id
        val key = apiKey.trim()
        require(key.isNotEmpty() && key.length <= MAX_API_KEY_CHARS && key.none { it.isISOControl() }) {
            "Provider credential is empty or invalid."
        }
        transport.request(
            "PUT",
            "/v1/settings/providers/$provider/credential",
            JSONObject().put("api_key", key)
        )
        CoreProviderCredentialResult(providerId = provider, stored = true)
    }

    override suspend fun deleteCredential(
        providerId: String,
        explicitConfirmation: Boolean
    ): CoreProviderCredentialResult = io {
        require(explicitConfirmation) { "Explicit confirmation is required before removing a Core provider credential." }
        val provider = ProviderCatalog.get(providerId).id
        transport.request("DELETE", "/v1/settings/providers/$provider/credential")
        CoreProviderCredentialResult(providerId = provider, stored = false)
    }

    private suspend fun <T> io(block: () -> T): T = withContext(Dispatchers.IO) {
        try {
            block()
        } catch (cancelled: CancellationException) {
            throw cancelled
        }
    }

    /** Redacts known credential fields recursively even if a future server response regresses. */
    private fun sanitize(value: JSONObject): JSONObject {
        val clean = JSONObject()
        val keys = value.keys()
        while (keys.hasNext()) {
            val key = keys.next()
            val normalized = key.lowercase().replace("_", "").replace("-", "")
            if (SENSITIVE_KEYS.any { normalized == it }) continue
            clean.put(key, sanitizeValue(value.opt(key)))
        }
        return clean
    }

    private fun sanitize(value: JSONArray): JSONArray {
        val clean = JSONArray()
        for (index in 0 until value.length()) {
            clean.put(sanitizeValue(value.opt(index)))
        }
        return clean
    }

    private fun sanitizeValue(value: Any?): Any? = when (value) {
        is JSONObject -> sanitize(value)
        is JSONArray -> sanitize(value)
        else -> value
    }

    private companion object {
        const val MAX_API_KEY_CHARS = 512
        val SENSITIVE_KEYS = setOf(
            "apikey", "key", "secret", "token", "accesstoken",
            "refreshtoken", "credential", "credentials", "password"
        )
    }
}
