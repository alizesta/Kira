package ai.kira.mobile.application.chat

import ai.kira.mobile.data.remote.CoreFailureKind
import ai.kira.mobile.data.remote.CoreTransportException
import ai.kira.mobile.domain.model.ModelFailureKind
import ai.kira.mobile.domain.model.ModelGatewayException
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatOutboxFailurePolicyTest {
    @Test
    fun confirmedProviderRejectionsAreNotMarkedUncertain() {
        listOf(
            ModelFailureKind.NO_ELIGIBLE_ROUTE,
            ModelFailureKind.UNAUTHORIZED,
            ModelFailureKind.RATE_LIMITED,
            ModelFailureKind.REQUEST_REJECTED
        ).forEach { kind ->
            assertTrue(ChatOutboxFailurePolicy.isKnownRejected(ModelGatewayException(kind, false, "rejected")))
        }
        assertTrue(
            ChatOutboxFailurePolicy.isKnownRejected(
                ModelGatewayException(ModelFailureKind.PROVIDER_UNAVAILABLE, true, "connection not established")
            )
        )
    }

    @Test
    fun providerFailuresWithPossibleCommitRemainUncertain() {
        listOf(
            ModelFailureKind.NETWORK_UNCERTAIN,
            ModelFailureKind.INVALID_RESPONSE,
            ModelFailureKind.PROVIDER_UNAVAILABLE
        ).forEach { kind ->
            assertFalse(ChatOutboxFailurePolicy.isKnownRejected(ModelGatewayException(kind, false, "unknown")))
        }
    }

    @Test
    fun coreClientRejectionsAreKnownButServerAndNetworkFailuresAreUncertain() {
        listOf(
            CoreFailureKind.UNAUTHORIZED,
            CoreFailureKind.FORBIDDEN,
            CoreFailureKind.NOT_FOUND,
            CoreFailureKind.RATE_LIMITED,
            CoreFailureKind.REQUEST_REJECTED
        ).forEach { kind ->
            assertTrue(ChatOutboxFailurePolicy.isKnownRejected(CoreTransportException(kind, message = "rejected")))
        }
        listOf(
            CoreFailureKind.CONFLICT,
            CoreFailureKind.SERVER_UNAVAILABLE,
            CoreFailureKind.INVALID_RESPONSE,
            CoreFailureKind.NETWORK_UNCERTAIN
        ).forEach { kind ->
            assertFalse(ChatOutboxFailurePolicy.isKnownRejected(CoreTransportException(kind, message = "unknown")))
        }
    }
}
