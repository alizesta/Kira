package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.CapabilityAvailability
import ai.kira.mobile.domain.model.CapabilityEffect
import ai.kira.mobile.domain.model.CapabilityPermission
import ai.kira.mobile.application.CapabilityInputValidator
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidCapabilityCatalogTest {
    @Test
    fun memoryWriteAcceptsTheDeclaredMaximumPersianContent() {
        val descriptor = AndroidCapabilityCatalog.get("kira.android.memory.write")!!
        val input = JSONObject()
            .put("content", "آ".repeat(8_000))
            .put("kind", "LONG_TERM")
            .toString()

        assertTrue(input.toByteArray(Charsets.UTF_8).size <= descriptor.maxInputBytes)
        assertTrue(CapabilityInputValidator.validate(descriptor, input) != null)
    }

    @Test
    fun capabilityIdsAreStableUniqueAndVersioned() {
        val descriptors = AndroidCapabilityCatalog.all
        assertTrue(descriptors.isNotEmpty())
        assertEquals(descriptors.size, descriptors.map { it.id }.distinct().size)
        descriptors.forEach {
            assertTrue(it.id.startsWith("kira.android."))
            assertEquals(1, it.version)
            assertTrue(it.maxInputBytes in 1..1_048_576)
            assertTrue(it.timeoutMillis in 1..120_000)
            assertTrue(it.concurrencyLimit in 1..16)
        }
    }

    @Test
    fun implementedAndUnsupportedSystemCapabilitiesAreExplicit() {
        assertEquals(
            CapabilityAvailability.IMPLEMENTED,
            AndroidCapabilityCatalog.get("kira.android.screen.capture.start")?.availability
        )
        val camera = AndroidCapabilityCatalog.get("kira.android.camera.capture")!!
        assertEquals(CapabilityAvailability.IMPLEMENTED, camera.availability)
        assertEquals(CapabilityPermission.NONE, camera.permission)
        assertTrue(camera.requiresUserConfirmation)
        val systemConfiguration = AndroidCapabilityCatalog.all.filter {
            it.availability == CapabilityAvailability.IMPLEMENTED &&
                it.effect == CapabilityEffect.SYSTEM_CONFIGURATION
        }
        assertTrue(systemConfiguration.isNotEmpty())
        assertTrue(systemConfiguration.all { it.requiresUserConfirmation })
    }

    @Test
    fun providerMutationsRequireConfirmationAndUseBoundedInputs() {
        listOf(
            "kira.android.provider.connect",
            "kira.android.provider.route.enabled",
            "kira.android.provider.route.move"
        ).forEach { id ->
            val descriptor = AndroidCapabilityCatalog.get(id)!!
            assertTrue(descriptor.requiresUserConfirmation)
            assertTrue(descriptor.maxInputBytes <= 2_048)
        }
        assertTrue(AndroidCapabilityCatalog.get("kira.android.provider.discover.setup")!!.requiresUserConfirmation)
    }

    @Test
    fun everyImplementedCaptureActionHasAnExplicitDispatcherContract() {
        val screenStart = AndroidCapabilityCatalog.get("kira.android.screen.capture.start")!!
        assertEquals(CapabilityAvailability.IMPLEMENTED, screenStart.availability)
        assertEquals("consent_token", screenStart.inputs.single().name)
        assertEquals(36, screenStart.inputs.single().maxLength)

        val screenStop = AndroidCapabilityCatalog.get("kira.android.screen.capture.stop")!!
        assertEquals(CapabilityAvailability.IMPLEMENTED, screenStop.availability)

        val speechStop = AndroidCapabilityCatalog.get("kira.android.voice.speak.stop")!!
        assertEquals(CapabilityAvailability.IMPLEMENTED, speechStop.availability)
    }

    @Test
    fun chatMemoryAndProviderOperationsHaveExplicitRiskClasses() {
        val history = AndroidCapabilityCatalog.get("kira.android.chat.history")!!
        assertEquals(CapabilityEffect.READ_ONLY, history.effect)

        val memoryRead = AndroidCapabilityCatalog.get("kira.android.memory.read")!!
        assertEquals(CapabilityEffect.READ_ONLY, memoryRead.effect)

        val memoryWrite = AndroidCapabilityCatalog.get("kira.android.memory.write")!!
        assertEquals(CapabilityEffect.LOCAL_WRITE, memoryWrite.effect)
        assertTrue(memoryWrite.requiresUserConfirmation)

        val providerDiscovery = AndroidCapabilityCatalog.get("kira.android.provider.discover")!!
        assertEquals(CapabilityEffect.EXTERNAL_COMMUNICATION, providerDiscovery.effect)
        assertTrue(providerDiscovery.requiresUserConfirmation)
    }

    @Test
    fun speechAndDocumentContractsHaveBoundedInputsAndExplicitEffects() {
        val speak = AndroidCapabilityCatalog.get("kira.android.voice.speak")!!
        assertTrue(speak.requiresUserConfirmation)
        assertEquals(20_000, speak.inputs.single().maxLength)

        val document = AndroidCapabilityCatalog.get("kira.android.document.read")!!
        assertEquals(CapabilityEffect.READ_ONLY, document.effect)
        assertEquals(2_048, document.inputs.single().maxLength)
    }
}
