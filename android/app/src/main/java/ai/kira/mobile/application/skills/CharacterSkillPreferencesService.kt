package ai.kira.mobile.application.skills

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.AndroidSkillDescriptor
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.policy.AndroidSkillCatalog
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository

/** Per-install, per-character enablement. Missing preferences always mean disabled. */
class CharacterSkillPreferencesService(
    private val preferences: CharacterPreferencesRepository
) {
    fun isEnabled(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        skillId: String
    ): Boolean {
        val descriptor = requireKnownSkill(skillId)
        if (characterId !in descriptor.supportedCharacters) return false
        return preferences.get(accountId, deviceId, characterId, preferenceKey(descriptor)) == ENABLED
    }

    fun setEnabled(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        skillId: String,
        enabled: Boolean
    ) {
        val descriptor = requireKnownSkill(skillId)
        require(characterId in descriptor.supportedCharacters) { "Skill is not supported for this character." }
        preferences.put(
            accountId, deviceId, characterId, preferenceKey(descriptor),
            if (enabled) ENABLED else DISABLED
        )
    }

    fun enabledSkillIds(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId
    ): Set<String> = AndroidSkillCatalog.all
        .filter { characterId in it.supportedCharacters && isEnabled(accountId, deviceId, characterId, it.id) }
        .map { it.id }
        .toSet()

    private fun requireKnownSkill(skillId: String): AndroidSkillDescriptor =
        AndroidSkillCatalog.get(skillId) ?: throw IllegalArgumentException("Unknown Android Skill.")

    private fun preferenceKey(descriptor: AndroidSkillDescriptor): String {
        val suffix = descriptor.id.removePrefix(SKILL_PREFIX)
        require(suffix.matches(Regex("[a-z0-9_.-]{1,48}")))
        return PREFERENCE_PREFIX + suffix
    }

    private companion object {
        const val SKILL_PREFIX = "kira.skill."
        const val PREFERENCE_PREFIX = "skill.enabled."
        const val ENABLED = "1"
        const val DISABLED = "0"
    }
}