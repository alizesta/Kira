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
import ai.kira.mobile.domain.model.CapabilityInvocation
import ai.kira.mobile.domain.model.CapabilityOrigin
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.policy.AndroidCapabilityCatalog
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import java.util.concurrent.ConcurrentHashMap

/**
 * Single fail-closed execution boundary for Android capabilities. Catalogue metadata is not
 * authorization: this class independently checks scope, schema, OS grants, user confirmation,
 * implementation availability, concurrency and execution time.
 */
class AndroidCapabilityDispatcher(
    context: Context,
    private val identity: LocalIdentityRepository,
    private val characterPreferences: CharacterPreferencesRepository,
    private val nowMillis: () -> Long = System::currentTimeMillis
) {
    private val appContext = context.applicationContext
    private val handlers = ConcurrentHashMap<String, suspend (JSONObject, CapabilityInvocation) -> JSONObject>()
    private val semaphores = ConcurrentHashMap<String, Semaphore>()
    private val confirmationLedger = CapabilityConfirmationLedger(nowMillis)
    private val auditTrail = CapabilityAuditTrail(nowMillis)
    private val screenProjectionConsents = ScreenProjectionConsentLedger(nowMillis)

    /** Called only after an explicit user approval; grant is bound to exact scope, character and input. */
    internal suspend fun issueUserConfirmation(
        capabilityId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: ai.kira.mobile.domain.model.CharacterId?,
        inputJson: String,
        explicitlyConfirmed: Boolean
    ): String {
        require(explicitlyConfirmed) { "Explicit user confirmation is required." }
        val descriptor = AndroidCapabilityCatalog.get(capabilityId)
            ?: throw UnsupportedOperationException("Unknown Android capability.")
        require(descriptor.availability == ai.kira.mobile.domain.model.CapabilityAvailability.IMPLEMENTED)
        require(descriptor.requiresUserConfirmation || descriptor.effect != CapabilityEffect.READ_ONLY) {
            "This capability does not accept confirmation grants."
        }
        require(CapabilityInputValidator.validate(descriptor, inputJson) != null) {
            "Capability input is invalid."
        }
        withContext(Dispatchers.IO) { requireActiveLocalScope(accountId, deviceId) }
        return confirmationLedger.issue(
            capabilityId,
            accountId.value,
            deviceId.value,
            characterId?.value,
            CapabilityInputValidator.digest(inputJson)
        )
    }

    /** Accepts only the result of Android's system MediaProjection consent activity. */
    internal suspend fun dispatchScreenCaptureStart(
        accountId: AccountId,
        deviceId: DeviceId,
        resultCode: Int,
        resultData: Intent
    ): CapabilityExecutionResult {
        val consentToken = try {
            withContext(Dispatchers.IO) {
                requireActiveLocalScope(accountId, deviceId)
                screenProjectionConsents.issue(accountId.value, deviceId.value, resultCode, resultData)
            }
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            return auditedFailure(
                CapabilityInvocation(
                    "kira.android.screen.capture.start", accountId, deviceId, null,
                    CapabilityOrigin.USER_INTERFACE, "{}", null
                ),
                "SYSTEM_CONSENT_INVALID"
            )
        }
        val input = JSONObject().put("consent_token", consentToken).toString()
        return dispatchFromUserInterface(
            "kira.android.screen.capture.start", accountId, deviceId, null, input
        )
    }

    /** Composition-root handler consumes the exact one-use OS consent payload. */
    internal fun consumeScreenCaptureConsent(
        input: JSONObject,
        invocation: CapabilityInvocation
    ): ScreenProjectionConsentLedger.Consent? = screenProjectionConsents.consume(
        input.optString("consent_token"),
        invocation.accountId.value,
        invocation.deviceId.value
    )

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

    /** Fails composition if any catalog entry claims implementation without a fixed handler. */
    internal fun requireCompleteHandlerRegistry() {
        val expected = AndroidCapabilityCatalog.all
            .filter { it.availability == ai.kira.mobile.domain.model.CapabilityAvailability.IMPLEMENTED }
            .map { it.id }
            .toSet()
        val actual = handlers.keys.toSet()
        check(actual == expected) {
            "Capability handler registry mismatch; missing=" + (expected - actual).sorted() +
                ", unexpected=" + (actual - expected).sorted()
        }
    }

    /** Use only from an actual user-initiated UI callback; the callback is the approval gesture. */
    internal suspend fun dispatchFromUserInterface(
        capabilityId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: ai.kira.mobile.domain.model.CharacterId? = null,
        inputJson: String = "{}"
    ): CapabilityExecutionResult {
        val baseInvocation = CapabilityInvocation(
            capabilityId, accountId, deviceId, characterId,
            CapabilityOrigin.USER_INTERFACE, inputJson, null
        )
        val descriptor = AndroidCapabilityCatalog.get(capabilityId)
            ?: return dispatch(baseInvocation)
        val needsGrant = descriptor.requiresUserConfirmation || descriptor.effect != CapabilityEffect.READ_ONLY
        val token = if (needsGrant) {
            try {
                issueUserConfirmation(
                    capabilityId, accountId, deviceId, characterId, inputJson, explicitlyConfirmed = true
                )
            } catch (cancelled: kotlinx.coroutines.CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                return auditedFailure(baseInvocation, "USER_CONFIRMATION_UNAVAILABLE")
            }
        } else null
        return dispatch(baseInvocation.copy(confirmationToken = token))
    }

    /** Persistent autoplay is accepted only for TTS after the active character opted in. */
    suspend fun dispatchWithUserPreference(
        capabilityId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: ai.kira.mobile.domain.model.CharacterId,
        inputJson: String,
        preferenceEnabled: Boolean
    ): CapabilityExecutionResult {
        val invocation = CapabilityInvocation(
            capabilityId, accountId, deviceId, characterId,
            CapabilityOrigin.USER_PREFERENCE, inputJson, null
        )
        if (capabilityId != "kira.android.voice.speak" || !preferenceEnabled) {
            return auditedFailure(invocation, "USER_PREFERENCE_NOT_GRANTED")
        }
        return dispatch(invocation)
    }

    /** Model adapters call this API; origin is fixed here and cannot be supplied by model JSON. */
    suspend fun dispatchFromModel(
        capabilityId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: ai.kira.mobile.domain.model.CharacterId?,
        inputJson: String,
        userConfirmationToken: String? = null
    ): CapabilityExecutionResult = dispatch(CapabilityInvocation(
        capabilityId, accountId, deviceId, characterId,
        CapabilityOrigin.MODEL, inputJson, userConfirmationToken
    ))

    /** Skill adapters call this API; origin is fixed here and cannot be supplied by Skill content. */
    suspend fun dispatchFromSkill(
        capabilityId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: ai.kira.mobile.domain.model.CharacterId?,
        inputJson: String,
        userConfirmationToken: String? = null
    ): CapabilityExecutionResult = dispatch(CapabilityInvocation(
        capabilityId, accountId, deviceId, characterId,
        CapabilityOrigin.SKILL, inputJson, userConfirmationToken
    ))

    internal suspend fun dispatch(invocation: CapabilityInvocation): CapabilityExecutionResult {
        return try {
            execute(invocation).also { result -> auditTrail.record(invocation, result) }
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            auditTrail.record(
                invocation,
                CapabilityExecutionResult(invocation.capabilityId, false, safeErrorCode = "CANCELLED")
            )
            throw cancelled
        }
    }

    internal fun recentAuditEvents(): List<CapabilityAuditTrail.Event> = auditTrail.snapshot()

    private suspend fun execute(invocation: CapabilityInvocation): CapabilityExecutionResult {
        val descriptor = AndroidCapabilityCatalog.get(invocation.capabilityId)
            ?: return failure(invocation.capabilityId, "UNKNOWN_CAPABILITY")
        if (descriptor.availability != ai.kira.mobile.domain.model.CapabilityAvailability.IMPLEMENTED) {
            return failure(invocation.capabilityId, "CAPABILITY_UNAVAILABLE")
        }
        if (Build.VERSION.SDK_INT < descriptor.minimumAndroidApi) {
            return failure(invocation.capabilityId, "ANDROID_VERSION_UNSUPPORTED")
        }
        if (!CapabilityOriginPolicy.allows(invocation.capabilityId, invocation.origin)) {
            return failure(invocation.capabilityId, "UI_ONLY_CAPABILITY")
        }
        if (invocation.origin == CapabilityOrigin.USER_PREFERENCE &&
            invocation.capabilityId != "kira.android.voice.speak"
        ) return failure(invocation.capabilityId, "INVALID_CAPABILITY_ORIGIN")
        if (invocation.capabilityId in USER_INTERFACE_ONLY_CAPABILITIES &&
            invocation.origin != CapabilityOrigin.USER_INTERFACE
        ) return failure(invocation.capabilityId, "USER_INTERFACE_ONLY")
        try {
            withContext(Dispatchers.IO) {
                requireActiveLocalScope(invocation.accountId, invocation.deviceId)
            }
            if (invocation.origin == CapabilityOrigin.USER_PREFERENCE &&
                !withContext(Dispatchers.IO) { hasPersistedAutoplayConsent(invocation) }
            ) return failure(invocation.capabilityId, "USER_PREFERENCE_NOT_GRANTED")
            val input = CapabilityInputValidator.validate(descriptor, invocation.inputJson)
                ?: return failure(invocation.capabilityId, "INVALID_INPUT")
            if (!hasRequiredPermission(descriptor.permission, input, invocation)) {
                return failure(invocation.capabilityId, "OS_PERMISSION_REQUIRED")
            }
            val needsGrant = descriptor.requiresUserConfirmation ||
                descriptor.effect != CapabilityEffect.READ_ONLY
            if (needsGrant && invocation.origin != CapabilityOrigin.USER_PREFERENCE &&
                !confirmationLedger.consume(
                    invocation.confirmationToken,
                    invocation.capabilityId,
                    invocation.accountId.value,
                    invocation.deviceId.value,
                    invocation.characterId?.value,
                    CapabilityInputValidator.digest(invocation.inputJson)
                )
            ) return failure(invocation.capabilityId, "USER_CONFIRMATION_REQUIRED")

            val handler = handlers[descriptor.id]
                ?: return failure(invocation.capabilityId, "CAPABILITY_NOT_WIRED")
            val semaphore = semaphores.getOrPut(descriptor.id) { Semaphore(descriptor.concurrencyLimit) }
            val output = withContext(Dispatchers.IO) {
                semaphore.withPermit {
                    withTimeout(descriptor.timeoutMillis) { handler(input, invocation) }
                }
            }
            val encoded = output.toString()
            if (encoded.toByteArray(Charsets.UTF_8).size > MAX_OUTPUT_BYTES) {
                return failure(invocation.capabilityId, "OUTPUT_LIMIT_EXCEEDED")
            }
            return CapabilityExecutionResult(descriptor.id, true, encoded)
        } catch (_: kotlinx.coroutines.TimeoutCancellationException) {
            currentCoroutineContext().ensureActive()
            return failure(invocation.capabilityId, "EXECUTION_TIMEOUT")
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (_: SecurityException) {
            return failure(invocation.capabilityId, "SCOPE_OR_PERMISSION_DENIED")
        } catch (_: Exception) {
            return failure(invocation.capabilityId, "EXECUTION_FAILED")
        }
    }

    private fun hasPersistedAutoplayConsent(invocation: CapabilityInvocation): Boolean {
        if (invocation.capabilityId != "kira.android.voice.speak") return false
        val character = invocation.characterId ?: return false
        val values = characterPreferences.get(
            invocation.accountId, invocation.deviceId, character, "voice.settings"
        )?.split('|') ?: return false
        if (values.size != 4 || values[0] != "1") return false
        val rate = values[1].toFloatOrNull() ?: return false
        val pitch = values[2].toFloatOrNull() ?: return false
        return rate in 0.5f..2.0f && pitch in 0.5f..2.0f && values[3] in setOf("fa-IR", "en-US")
    }

    private fun requireActiveLocalScope(accountId: AccountId, deviceId: DeviceId) {
        DeviceModeCapabilityBoundary.requireLocalScope(accountId, deviceId)
        val active = identity.getOrCreate()
        if (active.accountId != accountId || active.deviceId != deviceId) {
            throw SecurityException("Capability invocation is outside the active installation identity.")
        }
    }

    private fun hasRequiredPermission(
        permission: ai.kira.mobile.domain.model.CapabilityPermission,
        input: JSONObject,
        invocation: CapabilityInvocation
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
        ai.kira.mobile.domain.model.CapabilityPermission.MEDIA_PROJECTION -> {
            val notificationGrant = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
                appContext.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
            notificationGrant && screenProjectionConsents.isValid(
                input.optString("consent_token"), invocation.accountId.value, invocation.deviceId.value
            )
        }
        ai.kira.mobile.domain.model.CapabilityPermission.CAMERA -> false
    }

    private fun auditedFailure(
        invocation: CapabilityInvocation,
        code: String
    ): CapabilityExecutionResult = failure(invocation.capabilityId, code).also {
        auditTrail.record(invocation, it)
    }

    private fun failure(capabilityId: String, code: String) =
        CapabilityExecutionResult(capabilityId, false, safeErrorCode = code)

    private companion object {
        const val MAX_OUTPUT_BYTES = 1_048_576
        const val ContentResolverScheme = "content"
        val USER_INTERFACE_ONLY_CAPABILITIES = setOf(
            "kira.android.provider.discover.setup",
            "kira.android.provider.connect",
            "kira.android.camera.capture"
        )
    }
}
