package ai.kira.mobile.application.chat

import ai.kira.mobile.data.remote.CoreFailureKind
import ai.kira.mobile.data.remote.CoreTransportException
import ai.kira.mobile.domain.model.ModelFailureKind
import ai.kira.mobile.domain.model.ModelGatewayException

/** Distinguishes confirmed provider/Core rejections from requests with an unknown commit outcome. */
internal object ChatOutboxFailurePolicy {
    fun isKnownRejected(failure: Throwable?): Boolean = when (failure) {
        is ModelGatewayException -> when (failure.kind) {
            ModelFailureKind.NO_ELIGIBLE_ROUTE,
            ModelFailureKind.UNAUTHORIZED,
            ModelFailureKind.RATE_LIMITED,
            ModelFailureKind.REQUEST_REJECTED -> true
            ModelFailureKind.PROVIDER_UNAVAILABLE -> failure.safeToFailover
            ModelFailureKind.NETWORK_UNCERTAIN,
            ModelFailureKind.INVALID_RESPONSE -> false
        }
        is CoreTransportException -> failure.kind in setOf(
            CoreFailureKind.UNAUTHORIZED,
            CoreFailureKind.FORBIDDEN,
            CoreFailureKind.NOT_FOUND,
            CoreFailureKind.CONFLICT,
            CoreFailureKind.RATE_LIMITED,
            CoreFailureKind.REQUEST_REJECTED
        )
        else -> false
    }

    fun safeErrorCode(failure: Throwable?): String = when (failure) {
        is ModelGatewayException -> failure.kind.name
        is CoreTransportException -> failure.kind.name
        else -> "REQUEST_OUTCOME_UNKNOWN"
    }
}
