package ai.kira.mobile.domain.model

enum class ProviderApiStyle { OPENAI_COMPATIBLE, GEMINI }

data class ProviderDefinition(val id: String, val displayName: String, val baseUrl: String, val apiStyle: ProviderApiStyle)

object ProviderCatalog {
    private val definitions = listOf(
        ProviderDefinition("gemini", "Google Gemini", "https://generativelanguage.googleapis.com/v1beta", ProviderApiStyle.GEMINI),
        ProviderDefinition("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", ProviderApiStyle.OPENAI_COMPATIBLE),
        ProviderDefinition("mistral", "Mistral", "https://api.mistral.ai/v1", ProviderApiStyle.OPENAI_COMPATIBLE)
    )
    fun all(): List<ProviderDefinition> = definitions
    fun get(providerId: String): ProviderDefinition =
        definitions.firstOrNull { it.id == providerId.trim().lowercase() }
            ?: throw IllegalArgumentException("Provider is not in the supported catalog.")
}
