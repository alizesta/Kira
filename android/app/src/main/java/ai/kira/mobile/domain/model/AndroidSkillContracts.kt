package ai.kira.mobile.domain.model

enum class AndroidSkillRisk { READ_ONLY, EXPLICIT_DEVICE_OUTPUT }

data class AndroidSkillDescriptor(
    val id: String,
    val version: Int,
    val displayName: String,
    val description: String,
    val instruction: String,
    val capabilityId: String,
    val supportedCharacters: Set<CharacterId>,
    val risk: AndroidSkillRisk,
    val requiresUserConfirmation: Boolean,
    val androidSupported: Boolean = true
) {
    init {
        require(id.matches(Regex("kira\\.skill\\.[a-z0-9_.-]{1,48}")))
        require(version > 0)
        require(displayName.isNotBlank() && displayName.length <= 64)
        require(description.isNotBlank() && description.length <= 240)
        require(instruction.isNotBlank() && instruction.length <= 2_000)
        require(capabilityId.matches(Regex("kira\\.android\\.[a-z0-9_.-]{1,96}")))
        require(supportedCharacters.isNotEmpty())
        require(risk != AndroidSkillRisk.EXPLICIT_DEVICE_OUTPUT || requiresUserConfirmation)
    }
}

data class SkillExecutionResult(
    val skillId: String,
    val success: Boolean,
    val outputJson: String = "{}",
    val safeErrorCode: String? = null
)