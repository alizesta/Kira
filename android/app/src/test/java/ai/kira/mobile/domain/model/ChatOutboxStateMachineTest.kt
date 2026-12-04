package ai.kira.mobile.domain.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatOutboxStateMachineTest {
    @Test
    fun preparedRequestsMustBeMarkedInFlightBeforeDispatch() {
        assertTrue(ChatOutboxStateMachine.canTransition(ChatOutboxStatus.PREPARED, ChatOutboxStatus.IN_FLIGHT))
        assertTrue(ChatOutboxStateMachine.canTransition(ChatOutboxStatus.PREPARED, ChatOutboxStatus.ABANDONED))
        assertFalse(ChatOutboxStateMachine.canTransition(ChatOutboxStatus.PREPARED, ChatOutboxStatus.COMPLETED))
    }

    @Test
    fun inFlightRequestsCanCompleteOrBecomeUncertainButCannotReturnToPrepared() {
        assertTrue(ChatOutboxStateMachine.canTransition(ChatOutboxStatus.IN_FLIGHT, ChatOutboxStatus.COMPLETED))
        assertTrue(ChatOutboxStateMachine.canTransition(ChatOutboxStatus.IN_FLIGHT, ChatOutboxStatus.UNCERTAIN))
        assertFalse(ChatOutboxStateMachine.canTransition(ChatOutboxStatus.IN_FLIGHT, ChatOutboxStatus.PREPARED))
    }

    @Test
    fun terminalStatesCannotBeReplayedOrReopened() {
        listOf(ChatOutboxStatus.COMPLETED, ChatOutboxStatus.UNCERTAIN, ChatOutboxStatus.ABANDONED, ChatOutboxStatus.REJECTED)
            .forEach { status ->
                ChatOutboxStatus.values().forEach { target ->
                    assertFalse("$status -> $target must be forbidden", ChatOutboxStateMachine.canTransition(status, target))
                }
            }
    }

    @Test
    fun processRecoveryDistinguishesNotDispatchedFromUnknownOutcome() {
        assertEquals(ChatOutboxStatus.ABANDONED, ChatOutboxStateMachine.recoveredStatus(ChatOutboxStatus.PREPARED))
        assertEquals(ChatOutboxStatus.UNCERTAIN, ChatOutboxStateMachine.recoveredStatus(ChatOutboxStatus.IN_FLIGHT))
        assertEquals(null, ChatOutboxStateMachine.recoveredStatus(ChatOutboxStatus.COMPLETED))
        assertEquals(null, ChatOutboxStateMachine.recoveredStatus(ChatOutboxStatus.UNCERTAIN))
    }
}
