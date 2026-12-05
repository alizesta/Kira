package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.ProviderRoute

/** Unknown or paid models are never eligible for automatic routing. */
object FreeModelPolicy {
    fun isVerifiedFreeChatModel(providerId: String, modelId: String): Boolean {
        val provider = providerId.trim().lowercase()
        val model = modelId.trim()
        if (model.isEmpty()) return false
        return when (provider) {
            "gemini" -> model in setOf("gemini-3.8-flash", "gemini-2.5-flash", "gemini-2.5-flash-lite")
            "openrouter" -> model.endsWith(":free")
            // Leanstral 26.03 is retired; Mistral currently exposes no verified free chat model.
            "mistral" -> false
            else -> false
        }
    }

    fun verifiedModels(providerId: String, modelIds: List<String>): List<String> =
        modelIds.map(String::trim).filter { it.isNotEmpty() && isVerifiedFreeChatModel(providerId, it) }.distinct()

    fun selectRoutes(routes: List<ProviderRoute>): List<ProviderRoute> =
        routes.asSequence()
            .filter { it.enabled && it.hasKey && it.supportsChat && it.verifiedFree && isVerifiedFreeChatModel(it.providerId, it.modelId) }
            .sortedWith(compareBy<ProviderRoute> { it.priority }.thenBy { it.providerId })
            .toList()
}
