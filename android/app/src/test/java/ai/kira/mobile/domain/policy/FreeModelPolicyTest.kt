package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ProviderRoute
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FreeModelPolicyTest {
    @Test
    fun acceptsOnlyExplicitlyVerifiedFreeChatModelIds() {
        assertTrue(FreeModelPolicy.isVerifiedFreeChatModel("gemini", "gemini-2.5-flash"))
        assertTrue(FreeModelPolicy.isVerifiedFreeChatModel("openrouter", "provider/model:free"))
        assertFalse(FreeModelPolicy.isVerifiedFreeChatModel("openrouter", "provider/model"))
        assertFalse(FreeModelPolicy.isVerifiedFreeChatModel("mistral", "labs-leanstral-2603"))
        assertFalse(FreeModelPolicy.isVerifiedFreeChatModel("mistral", "mistral-moderation-2603"))
    }

    @Test
    fun retiredMistralModelCannotRouteEvenWhenOldCacheClaimsItWasFree() {
        val route = ProviderRoute(
            accountId = AccountId("local:device-1"),
            deviceId = DeviceId("device-1"),
            providerId = "mistral",
            modelId = "labs-leanstral-2603",
            baseUrl = "https://api.mistral.ai/v1",
            enabled = true,
            priority = 0,
            hasKey = true,
            supportsChat = true,
            verifiedFree = true
        )

        assertTrue(FreeModelPolicy.selectRoutes(listOf(route)).isEmpty())
    }
}
