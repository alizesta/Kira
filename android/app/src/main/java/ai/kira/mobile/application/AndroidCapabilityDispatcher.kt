package ai.kira.mobile.application

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Process
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CapabilityEffect
import ai.kira.mobile.domain.model.CapabilityExecutionResult
import ai.kira.mobile.domain.model.CapabilityInputType
import ai.kira.mobile.domain.model.CapabilityInvocation
import ai.kira.mobile.domain.model.CapabilityOrigin
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.policy.AndroidCapabilityCatalog
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * Single fail-closed execution boundary for Android capabilities. Catalogue metadata is not
 * authorization: this class independently checks scope, schema, OS grants, user confirmation,
 * implementation availability, concurrency and execution time.
 */
class AndroidCapabilityDispatcher(
    context: Context,
    private val identity: LocalIdentityRepository,
    private val nowMillis: () -> Long = System::currentTimeMillis
) {
    private val appContext = context.applicationContext
    private val handlers = ConcurrentHashMap<String, suspend (JSONObject, CapabilityInvocation) -> JSONObject>()
    private val semaphores = ConcurrentHashMap<String, Semaphore>()
    private val confirmations = ConcurrentHashMap<String, ConfirmationGrant>()

    private data class ConfirmationGrant(
        val capabilityId: String,
        val accountId: String,
        val deviceId: String,
        val expiresAtMillis: Long
    )

    /** Called only from a trusted UI confirmation callback; the returned grant is one-use and scope-bound. */
    fun issueUserConfirmation(
        capabilityId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        explicitlyConfirmed: Boolean
    ): String {
        require(explicitlyConfirmed) { "Explicit user confirmation is required." }
        val descriptor = AndroidCapabilityCatalog.get(capabilityId)
            ?: throw UnsupportedOperationException("Unknown Android capability.")
        require(descriptor.requiresUserConfirmation || descriptor.effect != CapabilityEffect.READ_ONLY) { "This capability does not accept confirmation grants." }
        requireActiveLocalScope(accountId, deviceId)
        val token = UUID.randomUUID().toString()
        confirmations[token] = ConfirmationGrant(
            capabilityId, accountId.value, deviceId.value, nowMillis().coerceAtLeast(0L) + CONFIRMATION_TTL_MILLIS
        )
        return token
    }

    /** Application composition only; handlers are never registered from model or Skill content. */
    internal fun registerHandler(
        capabilityId: String,
        handler: suspend (JSONObject, CapabilityInvocation) -> JSONObject
    ) {
        val descriptor = AndroidCapabilityCatalog.get(capabilityId)
            ?: throw IllegalArgumentException("Cannot register an unknown capability.")
        require(descriptor.availability == ai.kira.mobile.domain.model.CapabilityAvailability.IMPLEMENTED)
        check(handlers.putIfAbsent(capabilityId, handler) == null) {
            "A capability handler is already registered."
        }
    }

    /** Use only from an actual user-initiated UI callback; the callback itself is the confirmation gesture. */
    suspend fun dispatchFromUserInterface(
        capabilityId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: ai.kira.mobile.domain.model.CharacterId? = null,
        inputJson: String = "{}"
    ): CapabilityExecutionResult {
        val descriptor = AndroidCapabilityCatalog.get(capabilityId)
            ?: return failure(capabilityId, "UNKNOWN_CAPABILITY")
        val token = if (descriptor.requiresUserConfirmation || descriptor.effect != CapabilityEffect.READ_ONLY) {
            issueUserConfirmation(capabilityId, accountId, deviceId, explicitlyConfirmed = true)
        } else null
        return dispatch(CapabilityInvocation(
            capabilityId, accountId, deviceId, characterId,
            CapabilityOrigin.USER_INTERFACE, inputJson, token
        ))
    }

    suspend fun dispatch(invocation: CapabilityInvocation): CapabilityExecutionResult {
        val descriptor = AndroidCapabilityCatalog.get(invocation.capabilityId)
            ?: return failure(invocation.capabilityId, "UNKNOWN_CAPABILITY")
        if (descriptor.availability != ai.kira.mobile.domain.model.CapabilityAvailability.IMPLEMENTED) {
            return failure(invocation.capabilityId, "CAPABILITY_UNAVAILABLE")
        }
        if (Build.VERSION.SDK_INT < descriptor.minimumAndroidApi) {
            return failure(invocation.capabilityId, "ANDROID_VERSION_UNSUPPORTED")
        }
        try {
            requireActiveLocalScope(invocation.accountId, invocation.deviceId)
            if (invocation.origin != CapabilityOrigin.USER_INTERFACE &&
                descriptor.effect != CapabilityEffect.READ_ONLY &&
                invocation.confirmationToken.isNullOrBlank()
            ) return failure(invocation.capabilityId, "USER_CONFIRMATION_REQUIRED")

            val input = validateInput(descriptor, invocation.inputJson)
                ?: return failure(invocation.capabilityId, "INVALID_INPUT")
            if (!hasRequiredPermission(descriptor.permission, input)) {
                return failure(invocation.capabilityId, "OS_PERMISSION_REQUIRED")
            }
            if ((descriptor.requiresUserConfirmation ||\n                    (invocation.origin != CapabilityOrigin.USER_INTERFACE && descriptor.effect != CapabilityEffect.READ_ONLY)) &&\n                !consumeConfirmation(invocation)) {
                return failure(invocation.capabilityId, "USER_CONFIRMATION_REQUIRED")
            }
            val handler = handlers[descriptor.id]
                ?: return failure(invocation.capabilityId, "CAPABILITY_NOT_WIRED")
            val semaphore = semaphores.getOrPut(descriptor.id) { Semaphore(descriptor.concurrencyLimit) }
            val output = semaphore.withPermit {
                withTimeout(descriptor.timeoutMillis) { handler(input, invocation) }
            }
            val encoded = output.toString()
            if (encoded.toByteArray(Charsets.UTF_8).size > MAX_OUTPUT_BYTES) {
                return failure(invocation.capabilityId, "OUTPUT_LIMIT_EXCEEDED")
            }
            return CapabilityExecutionResult(descriptor.id, true, encoded)
        } catch (_: kotlinx.coroutines.TimeoutCancellationException) {
            return failure(invocation.capabilityId, "EXECUTION_TIMEOUT")
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (_: SecurityException) {
            return failure(invocation.capabilityId, "SCOPE_OR_PERMISSION_DENIED")
        } catch (_: Exception) {
            return failure(invocation.capabilityId, "EXECUTION_FAILED")
        }
    }

    private fun requireActiveLocalScope(accountId: AccountId, deviceId: DeviceId) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val active = identity.getOrCreate()
        if (active.accountId != accountId || active.deviceId != deviceId) {
            throw SecurityException("Capability invocation is outside the active installation identity.")
        }
    }

    private fun validateInput(
        descriptor: ai.kira.mobile.domain.model.AndroidCapabilityDescriptor,
        raw: String
    ): JSONObject? {
        if (raw.toByteArray(Charsets.UTF_8).size > descriptor.maxInputBytes) return null
        val input = runCatching { JSONObject(raw) }.getOrNull() ?: return null
        val allowed = descriptor.inputs.associateBy { it.name }
        val keys = input.keys().asSequence().toSet()
        if (keys.any { it !in allowed }) return null
        for (field in descriptor.inputs) {
            if (!input.has(field.name)) {
                if (field.required) return null
                continue
            }
            val value = input.opt(field.name)
            when (field.type) {
                CapabilityInputType.STRING -> {
                    if (value !is String || (field.maxLength > 0 && value.length > field.maxLength)) return null
                }
                CapabilityInputType.BOOLEAN -> if (value !is Boolean) return null
                CapabilityInputType.INTEGER -> {
                    if (value !is Number) return null
                    val number = value.toLong()
                    if (number.toDouble() != value.toDouble()) return null
                    if (field.minimum != null && number < field.minimum) return null
                    if (field.maximum != null && number > field.maximum) return null
                }
            }
        }
        return input
    }

    private fun hasRequiredPermission(
        permission: ai.kira.mobile.domain.model.CapabilityPermission,
        input: JSONObject
    ): Boolean = when (permission) {
        ai.kira.mobile.domain.model.CapabilityPermission.NONE -> true
        ai.kira.mobile.domain.model.CapabilityPermission.RECORD_AUDIO ->
            appContext.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
        ai.kira.mobile.domain.model.CapabilityPermission.NOTIFICATION_LISTENER ->
            ai.kira.mobile.platform.notifications.NotificationCapabilityPreferences.isEnabled(appContext) &&
                ai.kira.mobile.platform.notifications.NotificationCapabilityPreferences.hasListenerAccess(appContext)
        ai.kira.mobile.domain.model.CapabilityPermission.USER_SELECTED_DOCUMENT -> {
            val uri = runCatching { Uri.parse(input.getString("uri")) }.getOrNull()
            uri != null && uri.scheme == ContentResolverScheme &&
                appContext.checkUriPermission(uri, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION) ==
                    PackageManager.PERMISSION_GRANTED
        }
        ai.kira.mobile.domain.model.CapabilityPermission.MEDIA_PROJECTION,
        ai.kira.mobile.domain.model.CapabilityPermission.CAMERA -> false
    }

    private fun consumeConfirmation(invocation: CapabilityInvocation): Boolean {
        val token = invocation.confirmationToken ?: return false
        val grant = confirmations.remove(token) ?: return false
        return grant.capabilityId == invocation.capabilityId &&
            grant.accountId == invocation.accountId.value &&
            grant.deviceId == invocation.deviceId.value &&
            grant.expiresAtMillis >= nowMillis()
    }

    private fun failure(capabilityId: String, code: String) =
        CapabilityExecutionResult(capabilityId, false, safeErrorCode = code)

    private companion object {
        const val MAX_OUTPUT_BYTES = 1_048_576
        const val CONFIRMATION_TTL_MILLIS = 60_000L
        const val ContentResolverScheme = "content"
    }
}
