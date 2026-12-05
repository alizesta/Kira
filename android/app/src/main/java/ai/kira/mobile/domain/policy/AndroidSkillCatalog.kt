package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.AndroidSkillDescriptor
import ai.kira.mobile.domain.model.AndroidSkillRisk
import ai.kira.mobile.domain.model.CharacterId

/** Static, declarative Skills only; no downloaded code or executable Skill payloads are supported. */
object AndroidSkillCatalog {
    private val characters = setOf(CharacterId.KIRA, CharacterId.REN, CharacterId.MIKA)

    private val descriptors = listOf(
        AndroidSkillDescriptor(
            id = "kira.skill.conversation.review",
            version = 1,
            displayName = "Conversation review",
            description = "Summarizes a selected local conversation using bounded chat history.",
            capabilityId = "kira.android.chat.history",
            supportedCharacters = characters,
            risk = AndroidSkillRisk.READ_ONLY,
            requiresUserConfirmation = false
        ),
        AndroidSkillDescriptor(
            id = "kira.skill.memory.lookup",
            version = 1,
            displayName = "Memory lookup",
            description = "Reads bounded, unexpired local memory for the active character and session.",
            capabilityId = "kira.android.memory.read",
            supportedCharacters = characters,
            risk = AndroidSkillRisk.READ_ONLY,
            requiresUserConfirmation = false
        ),
        AndroidSkillDescriptor(
            id = "kira.skill.voice.read_aloud",
            version = 1,
            displayName = "Read aloud",
            description = "Speaks supplied text through Android TTS after explicit user approval.",
            capabilityId = "kira.android.voice.speak",
            supportedCharacters = characters,
            risk = AndroidSkillRisk.EXPLICIT_DEVICE_OUTPUT,
            requiresUserConfirmation = true
        ),
        AndroidSkillDescriptor(
            id = "kira.skill.document.inspect",
            version = 1,
            displayName = "Inspect selected document",
            description = "Reads only a user-selected SAF text document with an active URI grant.",
            capabilityId = "kira.android.document.read",
            supportedCharacters = characters,
            risk = AndroidSkillRisk.READ_ONLY,
            requiresUserConfirmation = false
        )
    ).associateBy { it.id }

    val all: List<AndroidSkillDescriptor> = descriptors.values.sortedBy { it.id }

    fun get(id: String): AndroidSkillDescriptor? = descriptors[id]
}