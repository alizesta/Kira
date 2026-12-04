package ai.kira.mobile.platform.rust

import androidx.annotation.Keep
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.util.UUID
import java.util.concurrent.atomic.AtomicLong

internal enum class NativeBridgeErrorCode(val wireValue: String) {
    OK("ok"),
    ABI_MISMATCH("abi_mismatch"),
    INVALID_ARGUMENT("invalid_argument"),
    NOT_FOUND("not_found"),
    CANCELLED("cancelled"),
    RESOURCE_EXHAUSTED("resource_exhausted"),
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
    val operation: Operation = Operation.HEALTH_CHECK
) {
    enum class Operation(val wireValue: String) { HEALTH_CHECK("health_check") }

    fun toJson(): String {
        require(requestId.length in 1..80 && requestId.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '-' || it == '_' }) {
            "Invalid native request identifier."
        }
        return JSONObject()
            .put("contract_version", CONTRACT_VERSION)
            .put("request_id", requestId)
            .put("operation", operation.wireValue)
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
    @JvmStatic private external fun nativeCreateSession(characterId: String): String
    @Keep
    @JvmStatic private external fun nativeInvoke(handle: Long, requestJson: String): String
    @Keep
    @JvmStatic private external fun nativeCancelSession(handle: Long): String
    @Keep
    @JvmStatic private external fun nativeDestroySession(handle: Long): String

    suspend fun openSession(characterId: String): RustEngineSession = withContext(Dispatchers.IO) {
        val response = parse(nativeCreateSession(characterId)).requireSuccess()
        val handle = response.payload?.optLong("handle", 0L)?.takeIf { it > 0L }
            ?: throw NativeBridgeException(NativeBridgeErrorCode.INTERNAL, "Native session handle is missing.")
        RustEngineSession(handle)
    }

    internal fun invoke(handle: Long, requestJson: String): NativeBridgeResponse =
        parse(nativeInvoke(handle, requestJson))

    internal fun cancel(handle: Long): NativeBridgeResponse =
        parse(nativeCancelSession(handle))

    internal fun destroy(handle: Long): NativeBridgeResponse =
        parse(nativeDestroySession(handle))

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
}

internal class RustEngineSession internal constructor(handle: Long) {
    private val handle = AtomicLong(handle)

    suspend fun healthCheck(request: NativeBridgeRequest = NativeBridgeRequest()): NativeBridgeResponse =
        withContext(Dispatchers.IO) {
            val activeHandle = requireOpenHandle()
            RustEngineBridge.invoke(activeHandle, request.toJson()).requireSuccess()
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
