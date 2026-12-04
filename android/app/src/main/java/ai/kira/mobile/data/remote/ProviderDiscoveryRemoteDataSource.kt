package ai.kira.mobile.data.remote

import ai.kira.mobile.domain.model.ProviderApiStyle
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.policy.FreeModelPolicy
import ai.kira.mobile.domain.repository.ProviderDiscoveryRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.nio.charset.StandardCharsets
import java.util.concurrent.TimeUnit

class ProviderDiscoveryRemoteDataSource(
    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS).readTimeout(30, TimeUnit.SECONDS)
        .callTimeout(45, TimeUnit.SECONDS).retryOnConnectionFailure(false)
        .followRedirects(false).followSslRedirects(false).build()
) : ProviderDiscoveryRepository {

    override suspend fun discoverModels(providerId: String, apiKey: String): List<String> {
        val definition = ProviderCatalog.get(providerId)
        val id = definition.id
        require(apiKey.isNotBlank() && apiKey.length <= 512 && apiKey.none { it.code == 10 || it.code == 13 })
        val endpoint = when (id) {
            "gemini" -> "https://generativelanguage.googleapis.com/v1beta/models"
            "openrouter" -> "https://openrouter.ai/api/v1/models?sort=most-popular"
            "mistral" -> "https://api.mistral.ai/v1/models"
            else -> throw IllegalArgumentException("Unsupported provider.")
        }
        val request = Request.Builder().url(endpoint).get().header("Accept", "application/json")
            .apply {
                if (definition.apiStyle == ProviderApiStyle.GEMINI) header("x-goog-api-key", apiKey)
                else header("Authorization", "Bearer " + apiKey)
            }.build()
        val call = client.newCall(request)
        val cancellation = currentCoroutineContext()[Job]?.invokeOnCompletion { cause ->
            if (cause is CancellationException) call.cancel()
        }
        try {
            return withContext(Dispatchers.IO) {
                val response = call.execute()
                response.use {
                    if (!it.isSuccessful) throw IOException("Provider model discovery returned HTTP " + it.code + ".")
                    val body = it.body ?: throw IOException("Provider returned an empty response.")
                    if (body.contentLength() > MAX_RESPONSE_BYTES) throw IOException("Provider model catalog is too large.")
                    val raw = body.byteStream().use { input ->
                        val output = ByteArrayOutputStream()
                        val buffer = ByteArray(8192)
                        while (true) {
                            val count = input.read(buffer)
                            if (count < 0) break
                            if (output.size() + count > MAX_RESPONSE_BYTES) throw IOException("Provider model catalog is too large.")
                            output.write(buffer, 0, count)
                        }
                        String(output.toByteArray(), StandardCharsets.UTF_8)
                    }
                    val root = JSONObject(raw)
                    val items = root.optJSONArray(if (id == "gemini") "models" else "data") ?: JSONArray()
                    val found = mutableListOf<String>()
                    for (index in 0 until items.length()) {
                        val item = items.optJSONObject(index) ?: continue
                        val modelId = if (id == "gemini") item.optString("name").removePrefix("models/") else item.optString("id")
                        if (modelId.isBlank() || !supportsChat(id, item)) continue
                        val free = when (id) {
                            "gemini", "mistral" -> FreeModelPolicy.isVerifiedFreeChatModel(id, modelId)
                            "openrouter" -> {
                                val pricing = item.optJSONObject("pricing")
                                modelId.endsWith(":free") && pricing != null &&
                                    pricing.optString("prompt").toDoubleOrNull() == 0.0 &&
                                    pricing.optString("completion").toDoubleOrNull() == 0.0
                            }
                            else -> false
                        }
                        if (free) found += modelId
                    }
                    val verified = FreeModelPolicy.verifiedModels(id, found)
                    if (verified.isEmpty()) throw IOException("No verified free chat models were found for this provider.")
                    verified
                }
            }
        } finally {
            cancellation?.dispose()
            call.cancel()
        }
    }

    private fun supportsChat(providerId: String, item: JSONObject): Boolean = when (providerId) {
        "gemini" -> {
            val methods = item.optJSONArray("supportedGenerationMethods") ?: JSONArray()
            (0 until methods.length()).any { methods.optString(it) == "generateContent" }
        }
        "mistral" -> item.optJSONObject("capabilities")?.optBoolean("completion_chat", false) == true
        "openrouter" -> {
            val modalities = item.optJSONObject("architecture")?.optJSONArray("output_modalities")
            modalities != null && (0 until modalities.length()).any { modalities.optString(it) == "text" }
        }
        else -> false
    }

    private companion object { const val MAX_RESPONSE_BYTES = 2 * 1024 * 1024 }
}
