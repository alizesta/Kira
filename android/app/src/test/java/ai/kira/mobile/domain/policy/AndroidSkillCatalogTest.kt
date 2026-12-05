package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.AndroidSkillRisk
import ai.kira.mobile.domain.model.CapabilityAvailability
import ai.kira.mobile.domain.model.CapabilityEffect
import ai.kira.mobile.domain.model.CharacterId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidSkillCatalogTest {
    @Test
    fun skillsAreUniqueCharacterScopedAndReferenceImplementedCapabilities() {
        val skills = AndroidSkillCatalog.all
        assertEquals(skills.size, skills.map { it.id }.distinct().size)
        assertEquals(4, skills.size)
        skills.forEach { skill ->
            assertTrue(skill.id.startsWith("kira.skill."))
            assertEquals(1, skill.version)
            assertTrue(skill.instruction.isNotBlank())
            assertTrue(skill.instruction.length <= 2_000)
            assertEquals(setOf(CharacterId.KIRA, CharacterId.REN, CharacterId.MIKA), skill.supportedCharacters)
            val capability = AndroidCapabilityCatalog.get(skill.capabilityId)!!
            assertEquals(CapabilityAvailability.IMPLEMENTED, capability.availability)
            when (skill.risk) {
                AndroidSkillRisk.READ_ONLY -> assertEquals(CapabilityEffect.READ_ONLY, capability.effect)
                AndroidSkillRisk.EXPLICIT_DEVICE_OUTPUT -> {
                    assertEquals(CapabilityEffect.DEVICE_CAPTURE, capability.effect)
                    assertTrue(skill.requiresUserConfirmation)
                }
            }
        }
    }

    @Test
    fun desktopSkillIdsAreNotInstalled() {
        assertTrue(AndroidSkillCatalog.get("kira.desktop.shell") == null)
        assertTrue(AndroidSkillCatalog.get("kira.desktop.file_manager") == null)
    }
}