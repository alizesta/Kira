package ai.kira.mobile.data.remote

import ai.kira.mobile.domain.model.ModelEvent
import ai.kira.mobile.domain.model.ModelFailureKind
import ai.kira.mobile.domain.model.ModelGatewayException
import ai.kira.mobile.domain.model.ModelMessageRole
import ai.kira.mobile.domain.model.ModelRequest
import ai.kira.mobile.domain.model.ProviderApiStyle
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.model.ProviderRoute
import ai.kira.mobile.domain.repository.ProviderTransport
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import android.util.Base64
import org.json.JSONObject
import java.io.EOFException
import java.net.ConnectException
import java.net.UnknownHostException
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.util.concurrent.TimeUnit

class OkHttpProviderTransport(
    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(90, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .callTimeout(3, TimeUnit.MINUTES)
        .retryOnConnectionFailure(false)
        .followRedirects(false)
        .followSslRedirects(false)
        .build()
) : ProviderTransport {

    override fun stream(route: ProviderRoute, apiKey: String, request: ModelRequest): Flow<ModelEvent> = flow {
        require(apiKey.isNotBlank())
        val definition = ProviderCatalog.get(route.providerId)
        if (route.baseUrl != definition.baseUrl) {
            throw ModelGatewayException(ModelFailureKind.REQUEST_REJECTED, false, "Provider endpoint does not match the trusted catalog.")
        }
        val endpoint = if (definition.apiStyle == ProviderApiStyle.GEMINI) {
            definition.baseUrl.trimEnd('/') + "/models/" +
                URLEncoder.encode(route.modelId, StandardCharsets.UTF_8.name()) + ":streamGenerateContent?alt=sse"
        } else definition.baseUrl.trimEnd('/') + "/chat/completions"

        val body = if (definition.apiStyle == ProviderApiStyle.GEMINI) geminiBody(request) else openAiBody(route, request)
        val builder = Request.Builder()
            .url(endpoint)
            .post(body.toString().toRequestBody(JSON_MEDIA_TYPE))
            .header("Accept", "text/event-stream")
            .header("Content-Type", "application/json; charset=utf-8")
        if (definition.apiStyle == ProviderApiStyle.GEMINI) {
            builder.header("x-goog-api-key", apiKey)
        } else {
            builder.header("Authorization", "Bearer $apiKey")
            if (route.providerId == "openrouter") {
                builder.header("HTTP-Referer", "https://github.com/alizesta/Kira")
                builder.header("X-Title", "Kira")
            }
        }

        val call = client.newCall(builder.build())
        val cancellation = currentCoroutineContext()[Job]?.invokeOnCompletion { cause ->
            if (cause is CancellationException) call.cancel()
        }
        try {
            val response = call.execute()
            response.use {
                if (!it.isSuccessful) {
                    val status = it.code
                    val kind = when (status) {
                        401, 403 -> ModelFailureKind.UNAUTHORIZED
                        429 -> ModelFailureKind.RATE_LIMITED
                        in 400..499 -> ModelFailureKind.REQUEST_REJECTED
                        else -> ModelFailureKind.PROVIDER_UNAVAILABLE
                    }
                    throw ModelGatewayException(
                        kind, safeToFailover = status == 429 || status == 401 || status == 403,
                        message = "Provider returned HTTP " + status + "."
                    )
                }
                val source = it.body?.source()
                    ?: throw ModelGatewayException(ModelFailureKind.INVALID_RESPONSE, false, "Provider response body is empty.")
                var totalChars = 0
                var completed = false
                var receivedEvent = false
                while (true) {
                    currentCoroutineContext().ensureActive()
                    val line = try {
                        source.readUtf8LineStrict(MAX_LINE_BYTES.toLong())
                    } catch (error: EOFException) {
                        if (source.exhausted()) null
                        else throw ModelGatewayException(
                            ModelFailureKind.INVALID_RESPONSE, false,
                            "Provider stream line exceeded the response limit.", error
                        )
                    } ?: break
                    totalChars += line.length
                    if (totalChars > MAX_STREAM_CHARS) {
                        throw ModelGatewayException(ModelFailureKind.INVALID_RESPONSE, false, "Provider stream exceeded the response limit.")
                    }
                    if (!line.startsWith("data:")) continue
                    val data = line.removePrefix("data:").trim()
                    if (data.isEmpty()) continue
                    if (data == "[DONE]") {
                        emit(ModelEvent.Completed(route.providerId, route.modelId))
                        completed = true
                        break
                    }
                    val json = try {
                        JSONObject(data)
                    } catch (error: Exception) {
                        throw ModelGatewayException(ModelFailureKind.INVALID_RESPONSE, false, "Provider sent malformed stream data.", error)
                    }
                    val delta = extractDelta(route.providerId, json)
                    if (delta.isNotEmpty()) {
                        receivedEvent = true
                        emit(ModelEvent.TextDelta(delta))
                    }
                }
                if (!completed && route.providerId == "gemini" && receivedEvent) {
                    emit(ModelEvent.Completed(route.providerId, route.modelId))
                    completed = true
                }
                if (!completed) throw ModelGatewayException(
                    ModelFailureKind.INVALID_RESPONSE, false, "Provider stream ended before completion."
                )
            }
        } catch (error: CancellationException) {
            throw error
        } catch (error: ModelGatewayException) {
            throw error
        } catch (error: UnknownHostException) {
            throw ModelGatewayException(ModelFailureKind.PROVIDER_UNAVAILABLE, true, "Provider host could not be resolved.", error)
        } catch (error: ConnectException) {
            throw ModelGatewayException(ModelFailureKind.PROVIDER_UNAVAILABLE, true, "Provider connection could not be established.", error)
        } catch (error: Exception) {
            throw ModelGatewayException(ModelFailureKind.NETWORK_UNCERTAIN, false, "Provider request outcome is uncertain.", error)
        } finally {
            cancellation?.dispose()
            call.cancel()
        }
    }.flowOn(Dispatchers.IO)

    private fun openAiBody(route: ProviderRoute, request: ModelRequest): JSONObject {
        if (request.imageAttachments.isNotEmpty()) {
            throw ModelGatewayException(
                ModelFailureKind.REQUEST_REJECTED,
                false,
                "This provider transport does not accept image context."
            )
        }
        val messages = JSONArray().put(JSONObject().put("role", "system").put("content", request.systemInstruction))
        request.history.forEach { message ->
            messages.put(JSONObject()
                .put("role", if (message.role == ModelMessageRole.ASSISTANT) "assistant" else "user")
                .put("content", message.content))
        }
        return JSONObject()
            .put("model", route.modelId)
            .put("messages", messages)
            .put("temperature", request.temperature)
            .put("max_tokens", request.maxOutputTokens)
            .put("stream", true)
    }

    internal fun geminiBody(request: ModelRequest): JSONObject {
        val contents = JSONArray()
        request.history.forEachIndexed { index, message ->
            val parts = JSONArray().put(JSONObject().put("text", message.content))
            if (index == request.history.lastIndex && message.role == ModelMessageRole.USER) {
                request.imageAttachments.forEach { attachment ->
                    parts.put(
                        JSONObject().put(
                            "inline_data",
                            JSONObject()
                                .put("mime_type", attachment.mimeType)
                                .put("data", Base64.encodeToString(attachment.bytes, Base64.NO_WRAP))
                        )
                    )
                }
            }
            contents.put(JSONObject()
                .put("role", if (message.role == ModelMessageRole.ASSISTANT) "model" else "user")
                .put("parts", parts))
        }
        return JSONObject()
            .put("systemInstruction", JSONObject().put("parts", JSONArray().put(JSONObject().put("text", request.systemInstruction))))
            .put("contents", contents)
            .put("generationConfig", JSONObject().put("temperature", request.temperature).put("maxOutputTokens", request.maxOutputTokens))
    }

    private fun extractDelta(providerId: String, json: JSONObject): String {
        if (providerId == "gemini") {
            val parts = json.optJSONArray("candidates")?.optJSONObject(0)
                ?.optJSONObject("content")?.optJSONArray("parts") ?: JSONArray()
            return (0 until parts.length()).mapNotNull { parts.optJSONObject(it)?.optString("text") }.joinToString("")
        }
        val content = json.optJSONArray("choices")?.optJSONObject(0)?.optJSONObject("delta")?.opt("content")
        return when (content) {
            is String -> content
            is JSONArray -> (0 until content.length()).mapNotNull { content.optJSONObject(it)?.optString("text") }.joinToString("")
            else -> ""
        }
    }

    private companion object {
        val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()
        const val MAX_STREAM_CHARS = 4 * 1024 * 1024
        const val MAX_LINE_BYTES = 64 * 1024
    }
}
