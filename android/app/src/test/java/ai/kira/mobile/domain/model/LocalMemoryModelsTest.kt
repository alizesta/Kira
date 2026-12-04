package ai.kira.mobile.domain.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class LocalMemoryModelsTest {
    private val account = AccountId("local:device-1")
    private val device = DeviceId("device-1")
    private val character = CharacterId.KIRA
    private val session = SessionId("session-1")

    @Test
    fun sessionMemoryRequiresSessionAndFutureExpiry() {
        val valid = NewLocalMemory(
            account, device, character, LocalMemoryKind.SESSION, session,
            "temporary context", 1_000L, 2_000L
        )
        assertEquals(session, valid.sessionId)
        assertThrows(IllegalArgumentException::class.java) {
            NewLocalMemory(account, device, character, LocalMemoryKind.SESSION, session, "expired", 2_000L, 2_000L)
        }
        assertThrows(IllegalArgumentException::class.java) {
            NewLocalMemory(account, device, character, LocalMemoryKind.SESSION, null, "missing session", 1_000L, 2_000L)
        }
    }

    @Test
    fun longTermMemoryCannotCarrySessionOrExpiry() {
        val valid = NewLocalMemory(
            account, device, character, LocalMemoryKind.LONG_TERM, null,
            "stable preference", 1_000L, null
        )
        assertNull(valid.sessionId)
        assertNull(valid.expiresAtMillis)
        assertThrows(IllegalArgumentException::class.java) {
            NewLocalMemory(account, device, character, LocalMemoryKind.LONG_TERM, session, "wrong scope", 1_000L, null)
        }
    }

    @Test
    fun memoryContentIsBoundedAndNonBlank() {
        assertThrows(IllegalArgumentException::class.java) {
            NewLocalMemory(account, device, character, LocalMemoryKind.LONG_TERM, null, "  ", 1_000L, null)
        }
        assertThrows(IllegalArgumentException::class.java) {
            NewLocalMemory(account, device, character, LocalMemoryKind.LONG_TERM, null, "x".repeat(8_001), 1_000L, null)
        }
    }
}
