package ai.kira.mobile.application

import ai.kira.mobile.domain.model.AndroidCapabilityDescriptor
import ai.kira.mobile.domain.model.CapabilityAvailability
import ai.kira.mobile.domain.model.CapabilityEffect
import ai.kira.mobile.domain.model.CapabilityInputField
import ai.kira.mobile.domain.model.CapabilityInputType
import ai.kira.mobile.domain.model.CapabilityPermission
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CapabilityInputValidatorTest {
    private val descriptor = AndroidCapabilityDescriptor(
        id = "kira.android.test.echo",
        version = 1,
        inputs = listOf(
            CapabilityInputField("text", CapabilityInputType.STRING, maxLength = 8),
            CapabilityInputField("enabled", CapabilityInputType.BOOLEAN, required = false)
        ),
        permission = CapabilityPermission.NONE,
        effect = CapabilityEffect.READ_ONLY,
        availability = CapabilityAvailability.IMPLEMENTED,
        requiresUserConfirmation = false,
        maxInputBytes = 128,
        timeoutMillis = 1_000,
        concurrencyLimit = 1,
        minimumAndroidApi = 26
    )

    @Test
    fun acceptsOnlyDeclaredBoundedFields() {
        assertNotNull(CapabilityInputValidator.validate(descriptor, """{"text":"hello","enabled":true}"""))
    }

    @Test
    fun rejectsUnknownFieldsAndWrongTypes() {
        assertNull(CapabilityInputValidator.validate(descriptor, """{"text":"hello","admin":true}"""))
        assertNull(CapabilityInputValidator.validate(descriptor, """{"text":5}"""))
        assertNull(CapabilityInputValidator.validate(descriptor, """{"text":"   "}"""))
    }

    @Test
    fun rejectsFieldAndPayloadSizeOverflow() {
        assertNull(CapabilityInputValidator.validate(descriptor, """{"text":"123456789"}"""))
        assertNull(CapabilityInputValidator.validate(descriptor, """{"text":"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"}"""))
    }
}

class CapabilityConfirmationLedgerTest {
    @Test
    fun grantsAreBoundToScopeCharacterAndExactInputAndAreOneUse() {
        var now = 10_000L
        val ledger = CapabilityConfirmationLedger(nowMillis = { now })
        val input = """{"text":"read this"}"""
        val digest = CapabilityInputValidator.digest(input)
        val token = ledger.issue("kira.android.voice.speak", "local:device", "device", "kira", digest)

        assertFalse(ledger.consume(token, "kira.android.voice.speak", "local:other", "device", "kira", digest))
        assertFalse(ledger.consume(token, "kira.android.voice.speak", "local:device", "device", "ren", digest))
        assertFalse(ledger.consume(token, "kira.android.voice.speak", "local:device", "device", "kira", CapabilityInputValidator.digest("""{"text":"different"}""")))
        assertTrue(ledger.consume(token, "kira.android.voice.speak", "local:device", "device", "kira", digest))
        assertFalse(ledger.consume(token, "kira.android.voice.speak", "local:device", "device", "kira", digest))
    }

    @Test
    fun expiredGrantCannotBeConsumed() {
        var now = 1_000L
        val ledger = CapabilityConfirmationLedger(nowMillis = { now }, ttlMillis = 100L)
        val digest = CapabilityInputValidator.digest("{}")
        val token = ledger.issue("kira.android.test.echo", "local:device", "device", null, digest)
        now += 101L

        assertFalse(ledger.consume(token, "kira.android.test.echo", "local:device", "device", null, digest))
    }
}