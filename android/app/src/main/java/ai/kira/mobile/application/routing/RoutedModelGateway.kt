package ai.kira.mobile.application.routing

import ai.kira.mobile.domain.model.ModelEvent
import ai.kira.mobile.domain.model.ModelFailureKind
import ai.kira.mobile.domain.model.ModelGatewayException
import ai.kira.mobile.domain.model.ModelRequest
import ai.kira.mobile.domain.repository.ModelGateway
import ai.kira.mobile.domain.policy.DeviceModeCapabilityBoundary
import ai.kira.mobile.domain.repository.ProviderRepository
import ai.kira.mobile.domain.repository.ProviderTransport
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.withContext

class RoutedModelGateway(
    private val repository: ProviderRepository,
    private val transport: ProviderTransport,
    private val selector: ProviderRouteSelector = ProviderRouteSelector()
) : ModelGateway {
    override fun stream(request: ModelRequest): Flow<ModelEvent> = flow {
        DeviceModeCapabilityBoundary.requireLocalScope(request.accountId, request.deviceId)
        val routes = withContext(Dispatchers.IO) {
            val configuredRoutes = repository.routes(request.accountId, request.deviceId)
            configuredRoutes.forEach { route ->
                DeviceModeCapabilityBoundary.requireLocalRoute(route, request.accountId, request.deviceId)
            }
            selector.select(configuredRoutes)
                .filter { route ->
                    request.imageAttachments.isEmpty() ||
                        (route.providerId == "gemini" && route.modelId.startsWith("gemini-", ignoreCase = true))
                }
                .take(MAX_ATTEMPTS)
        }
        if (routes.isEmpty()) throw ModelGatewayException(
            ModelFailureKind.NO_ELIGIBLE_ROUTE, false,
            if (request.imageAttachments.isEmpty()) {
                "No enabled provider with a verified free chat model is configured."
            } else {
                "Screen context requires an enabled, verified free Gemini vision model in Device mode."
            }
        )

        var lastFailure: ModelGatewayException? = null
        for ((index, route) in routes.withIndex()) {
            var emittedText = false
            try {
                val key = withContext(Dispatchers.IO) {
                    repository.apiKey(request.accountId, request.deviceId, route.providerId)
                }
                transport.stream(route, key, request).collect { event ->
                    if (event is ModelEvent.TextDelta && event.text.isNotEmpty()) emittedText = true
                    emit(event)
                }
                return@flow
            } catch (error: CancellationException) {
                throw error
            } catch (error: ModelGatewayException) {
                if (!error.safeToFailover || emittedText || index == routes.lastIndex) throw error
                lastFailure = error
            } catch (error: Exception) {
                throw ModelGatewayException(
                    ModelFailureKind.NETWORK_UNCERTAIN, false,
                    "Provider execution failed with an uncertain outcome.", error
                )
            }
        }
        throw lastFailure ?: ModelGatewayException(
            ModelFailureKind.PROVIDER_UNAVAILABLE, false,
            "No eligible provider route completed the request."
        )
    }

    private companion object { const val MAX_ATTEMPTS = 2 }
}
