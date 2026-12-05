package ai.kira.mobile.application.skills

import ai.kira.mobile.application.CapabilityOriginPolicy
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.AndroidSkillRisk
import ai.kira.mobile.domain.model.CapabilityEffect
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.SkillExecutionResult
import ai.kira.mobile.domain.policy.AndroidCapabilityCatalog
import ai.kira.mobile.domain.policy.AndroidSkillCatalog
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

fun interface SkillCapabilityGateway {
    suspend fun dispatch(
        capabilityId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        inputJson: String,
        userConfirmationToken: String?
    ): ai.kira.mobile.domain.model.CapabilityExecutionResult
}

/**
 * Executes only fixed, declarative Android Skills. Skill text is never interpreted as code and
 * cannot choose/register an arbitrary capability; each catalog entry maps to one fixed capability.
 */
class SkillExecutionService(
    private val preferences: CharacterSkillPreferencesService,
    private val capabilityGateway: SkillCapabilityGateway
) {
    suspend fun execute(
        skillId: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        inputJson: String,
        userConfirmationToken: String? = null
    ): SkillExecutionResult {
        val skill = AndroidSkillCatalog.get(skillId)
            ?: return failure(
                skillId,
                if (skillId.startsWith("kira.desktop.")) "UNSUPPORTED_DESKTOP_SKILL" else "UNKNOWN_SKILL"
            )
        if (!skill.androidSupported) return failure(skillId, "UNSUPPORTED_PLATFORM")
        if (characterId !in skill.supportedCharacters) return failure(skillId, "CHARACTER_NOT_SUPPORTED")
        val enabled = withContext(Dispatchers.IO) {
            preferences.isEnabled(accountId, deviceId, characterId, skillId)
        }
        if (!enabled) return failure(skillId, "SKILL_DISABLED")
        if (skill.requiresUserConfirmation && userConfirmationToken.isNullOrBlank()) {
            return failure(skillId, "USER_CONFIRMATION_REQUIRED")
        }

        val capability = AndroidCapabilityCatalog.get(skill.capabilityId)
            ?: return failure(skillId, "UNSUPPORTED_CAPABILITY")
        if (capability.availability != ai.kira.mobile.domain.model.CapabilityAvailability.IMPLEMENTED ||
            !CapabilityOriginPolicy.allows(capability.id, ai.kira.mobile.domain.model.CapabilityOrigin.SKILL)
        ) return failure(skillId, "UNSUPPORTED_CAPABILITY")

        when (skill.risk) {
            AndroidSkillRisk.READ_ONLY -> {
                if (capability.effect != CapabilityEffect.READ_ONLY || capability.requiresUserConfirmation) {
                    return failure(skillId, "UNSUPPORTED_CAPABILITY")
                }
            }
            AndroidSkillRisk.EXPLICIT_DEVICE_OUTPUT -> {
                if (capability.id != "kira.android.voice.speak" ||
                    capability.effect != CapabilityEffect.DEVICE_CAPTURE ||
                    !capability.requiresUserConfirmation
                ) return failure(skillId, "UNSUPPORTED_CAPABILITY")
            }
        }

        val result = capabilityGateway.dispatch(
            capability.id, accountId, deviceId, characterId, inputJson, userConfirmationToken
        )
        return SkillExecutionResult(
            skillId = skillId,
            success = result.success,
            outputJson = result.outputJson,
            safeErrorCode = result.safeErrorCode
        )
    }

    private fun failure(skillId: String, code: String) =
        SkillExecutionResult(skillId, false, safeErrorCode = code)
}