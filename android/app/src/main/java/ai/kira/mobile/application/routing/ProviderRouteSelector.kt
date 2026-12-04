package ai.kira.mobile.application.routing

import ai.kira.mobile.domain.model.ProviderRoute
import ai.kira.mobile.domain.policy.FreeModelPolicy

class ProviderRouteSelector {
    fun select(routes: List<ProviderRoute>): List<ProviderRoute> = FreeModelPolicy.selectRoutes(routes)
}
