package ai.kira.mobile.platform.rust

import android.content.Context
import androidx.annotation.Keep
import androidx.annotation.WorkerThread
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID
import java.util.concurrent.atomic.AtomicLong

private const val SHENAVA_SAMPLE_RATE = 16_000
private const val MAX_UTTERANCE_SAMPLES = 400_000

internal enum class NativeBridgeErrorCode(val wireValue: String) {
    OK("ok"),
    ABI_MISMATCH("abi_mismatch"),
    INVALID_ARGUMENT("invalid_argument"),
    NOT_FOUND("not_found"),
    CANCELLED("cancelled"),
    INTERNAL("internal");

    companion object {
        fun fromWire(value: String?): NativeBridgeErrorCode =
            entries.firstOrNull { it.wireValue == value } ?: INTERNAL
    }
}

internal data class NativeBridgeResponse(
    val contractVersion: Int,
    val requestId: String?,
    val ok: Boolean,
    val code: NativeBridgeErrorCode,
    val message: String?,
    val payload: JSONObject?
) {
    fun requireSuccess(): NativeBridgeResponse {
        if (!ok || code != NativeBridgeErrorCode.OK) {
            throw NativeBridgeException(code, message ?: "Native Rust operation failed.")
        }
        return this
    }
}

internal class NativeBridgeException(
    val code: NativeBridgeErrorCode,
    message: String
) : IllegalStateException(message)

internal data class NativeBridgeRequest(
    val requestId: String = UUID.randomUUID().toString(),
    val operation: Operation = Operation.HEALTH_CHECK,
    val payload: JSONObject = JSONObject()
) {
    enum class Operation(val wireValue: String) {
        HEALTH_CHECK("health_check"),
        EMOTION_SNAPSHOT("emotion_snapshot"),
        EMOTION_APPLY_EVENT("emotion_apply_event"),
        MEMORY_RETRIEVE("memory_retrieve"),
        MEMORY_ADD_NOTE("memory_add_note"),
        VOICE_PROSODY("voice_resolve_prosody")
    }

    fun toJson(): String {
        require(requestId.length in 1..80 && requestId.all {
            it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '-' || it == '_'
        }) {
            "Invalid native request identifier."
        }
        return JSONObject()
            .put("contract_version", CONTRACT_VERSION)
            .put("request_id", requestId)
            .put("operation", operation.wireValue)
            .put("payload", JSONObject(payload.toString()))
            .toString()
    }

    companion object { const val CONTRACT_VERSION = 1 }
}

/**
 * JNI is called only from Dispatchers.IO. JNIEnv and local references never escape a call.
 * Handles are opaque, character-scoped and explicitly cancelled/destroyed by the owner.
 */
@Keep
internal object RustEngineBridge {
    private const val EXPECTED_ABI_VERSION = 1
    private const val MAX_TTS_CHARS = 20_000

    init {
        System.loadLibrary("kira_android_native")
        val actual = nativeAbiVersion()
        if (actual != EXPECTED_ABI_VERSION) {
            throw UnsatisfiedLinkError("Kira Rust ABI mismatch: expected $EXPECTED_ABI_VERSION, found $actual.")
        }
    }

    @Keep
    @JvmStatic private external fun nativeAbiVersion(): Int
    @Keep
    @JvmStatic private external fun nativeCreateSession(characterId: String, dataDirectory: String): String
    @Keep
    @JvmStatic private external fun nativeInvoke(handle: Long, requestJson: String): String
    @Keep
    @JvmStatic private external fun nativeNormalizeTtsText(text: String): String
    @Keep
    @JvmStatic private external fun nativeValidateAudio(handle: Long, sampleRate: Int, samples: FloatArray): String
    @Keep
    @JvmStatic private external fun nativeCancelSession(handle: Long): String
    @Keep
    @JvmStatic private external fun nativeDestroySession(handle: Long): String

    suspend fun openSession(context: Context, characterId: String): RustEngineSession =
        withContext(Dispatchers.IO) {
            require(characterId in SUPPORTED_CHARACTERS)
            val privateDirectory = context.applicationContext.filesDir.canonicalFile
            require(privateDirectory.isDirectory && privateDirectory.parentFile != null)
            val dataDirectory = privateDirectory.absolutePath
            require(dataDirectory.length <= 4096)
            val response = parse(nativeCreateSession(characterId, dataDirectory)).requireSuccess()
            val handle = response.payload?.optLong("handle", 0L)?.takeIf { it > 0L }
                ?: throw NativeBridgeException(NativeBridgeErrorCode.INTERNAL, "Native session handle is missing.")
            RustEngineSession(handle, characterId)
        }

    internal fun invoke(handle: Long, requestJson: String): NativeBridgeResponse =
        parse(nativeInvoke(handle, requestJson))

    internal fun cancel(handle: Long): NativeBridgeResponse =
        parse(nativeCancelSession(handle))

    internal fun validateAudio(handle: Long, sampleRate: Int, samples: FloatArray): NativeBridgeResponse =
        parse(nativeValidateAudio(handle, sampleRate, samples))

    internal fun destroy(handle: Long): NativeBridgeResponse =
        parse(nativeDestroySession(handle))

    /** Caller must invoke from a worker thread; Android continues to own the TTS device lifecycle. */
    @WorkerThread
    internal fun normalizeTtsText(text: String): String {
        require(text.isNotBlank() && text.length <= MAX_TTS_CHARS)
        val response = parse(nativeNormalizeTtsText(text)).requireSuccess()
        return response.payload?.optString("text")
            ?.takeIf { it.isNotBlank() }
            ?: throw NativeBridgeException(NativeBridgeErrorCode.INTERNAL, "Rust voice text result is missing.")
    }

    private fun parse(raw: String): NativeBridgeResponse {
        val json = try {
            JSONObject(raw)
        } catch (_: Exception) {
            throw NativeBridgeException(NativeBridgeErrorCode.INTERNAL, "Native Rust bridge returned malformed JSON.")
        }
        val version = json.optInt("contract_version", -1)
        if (version != NativeBridgeRequest.CONTRACT_VERSION) {
            throw NativeBridgeException(NativeBridgeErrorCode.ABI_MISMATCH, "Native Rust response contract version is unsupported.")
        }
        val code = NativeBridgeErrorCode.fromWire(json.optString("code").takeIf { it.isNotBlank() })
        return NativeBridgeResponse(
            contractVersion = version,
            requestId = json.optString("request_id").takeIf { it.isNotBlank() && it != "null" },
            ok = json.optBoolean("ok", false),
            code = code,
            message = json.optString("message").takeIf { it.isNotBlank() && it != "null" },
            payload = json.optJSONObject("payload")
        )
    }

    private val SUPPORTED_CHARACTERS = setOf("kira", "ren", "mika")
}

internal class RustEngineSession internal constructor(
    handle: Long,
    val characterId: String
) {
    private val handle = AtomicLong(handle)

    suspend fun healthCheck(request: NativeBridgeRequest = NativeBridgeRequest()): NativeBridgeResponse =
        withContext(Dispatchers.IO) {
            RustEngineBridge.invoke(requireOpenHandle(), request.toJson()).requireSuccess()
        }

    suspend fun retrieveMemories(query: String, limit: Int = 6): List<JSONObject> =
        withContext(Dispatchers.IO) {
            require(query.isNotBlank() && query.length <= 500 && limit in 1..6)
            val request = NativeBridgeRequest(
                operation = NativeBridgeRequest.Operation.MEMORY_RETRIEVE,
                payload = JSONObject().put("query", query).put("limit", limit)
            )
            val response = RustEngineBridge.invoke(requireOpenHandle(), request.toJson()).requireSuccess()
            val facts = response.payload?.optJSONArray("facts") ?: return@withContext emptyList()
            buildList {
                for (index in 0 until facts.length()) {
                    facts.optJSONObject(index)?.let { add(JSONObject(it.toString())) }
                }
            }
        }

    suspend fun addMemoryNote(
        text: String,
        requestId: String = UUID.randomUUID().toString()
    ): JSONObject = withContext(Dispatchers.IO) {
        require(text.isNotBlank() && text.length <= 200)
        val request = NativeBridgeRequest(
            requestId = requestId,
            operation = NativeBridgeRequest.Operation.MEMORY_ADD_NOTE,
            payload = JSONObject().put("text", text)
        )
        RustEngineBridge.invoke(requireOpenHandle(), request.toJson()).requireSuccess().payload
            ?: throw NativeBridgeException(NativeBridgeErrorCode.INTERNAL, "Rust memory result is missing.")
    }

    suspend fun applyEmotionEvent(event: JSONObject): JSONObject = withContext(Dispatchers.IO) {
        val request = NativeBridgeRequest(
            operation = NativeBridgeRequest.Operation.EMOTION_APPLY_EVENT,
            payload = JSONObject().put("event", JSONObject(event.toString()))
        )
        RustEngineBridge.invoke(requireOpenHandle(), request.toJson()).requireSuccess().payload
            ?: throw NativeBridgeException(NativeBridgeErrorCode.INTERNAL, "Rust emotion result is missing.")
    }

    suspend fun emotionSnapshot(): JSONObject = withContext(Dispatchers.IO) {
        val request = NativeBridgeRequest(operation = NativeBridgeRequest.Operation.EMOTION_SNAPSHOT)
        RustEngineBridge.invoke(requireOpenHandle(), request.toJson()).requireSuccess().payload
            ?.optJSONObject("snapshot")
            ?: throw NativeBridgeException(NativeBridgeErrorCode.INTERNAL, "Rust emotion snapshot is missing.")
    }

    suspend fun normalizeTtsText(text: String): String = withContext(Dispatchers.IO) {
        RustEngineBridge.normalizeTtsText(text)
    }

    suspend fun resolveVoiceProsody(
        emotions: List<String>,
        intensity: Float? = null
    ): JSONObject = withContext(Dispatchers.IO) {
        require(emotions.size <= 2 && emotions.all { it.isNotBlank() && it.length <= 32 })
        require(intensity == null || intensity.isFinite())
        val payload = JSONObject().put("emotions", JSONArray(emotions))
        intensity?.let { payload.put("intensity", it.toDouble()) }
        val request = NativeBridgeRequest(
            operation = NativeBridgeRequest.Operation.VOICE_PROSODY,
            payload = payload
        )
        RustEngineBridge.invoke(requireOpenHandle(), request.toJson()).requireSuccess().payload
            ?: throw NativeBridgeException(NativeBridgeErrorCode.INTERNAL, "Rust voice prosody result is missing.")
    }

    suspend fun validateAudio(samples: FloatArray, sampleRate: Int = SHENAVA_SAMPLE_RATE): NativeBridgeResponse =
        withContext(Dispatchers.IO) {
            require(sampleRate == SHENAVA_SAMPLE_RATE)
            require(samples.size in 1..MAX_UTTERANCE_SAMPLES)
            RustEngineBridge.validateAudio(requireOpenHandle(), sampleRate, samples).requireSuccess()
        }

    suspend fun cancel(): NativeBridgeResponse = withContext(Dispatchers.IO) {
        RustEngineBridge.cancel(requireOpenHandle()).requireSuccess()
    }

    suspend fun close() = withContext(Dispatchers.IO) {
        val activeHandle = handle.getAndSet(0L)
        if (activeHandle > 0L) RustEngineBridge.destroy(activeHandle).requireSuccess()
    }

    private fun requireOpenHandle(): Long =
        handle.get().takeIf { it > 0L }
            ?: throw NativeBridgeException(NativeBridgeErrorCode.NOT_FOUND, "Native Rust session is already closed.")
}
