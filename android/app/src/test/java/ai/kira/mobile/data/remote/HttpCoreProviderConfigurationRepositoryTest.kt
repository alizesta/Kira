package ai.kira.mobile.data.remote

import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class HttpCoreProviderConfigurationRepositoryTest {
    @Test
    fun routeSnapshotNeverExposesSecretFields() = runBlocking {
        val transport = FakeTransport().apply {
            response = JSONObject()
                .put("revision", 4)
                .put("settings", JSONObject().put("theme", "dark").put("refresh_token", "do-not-leak"))
                .put("cloud_routes", JSONArray().put(
                    JSONObject().put("provider_id", "gemini").put("model_id", "flash")
                        .put("enabled", true).put("api_key", "do-not-leak")
                ))
        }
        val snapshot = HttpCoreProviderConfigurationRepository(transport).snapshot()
        assertEquals(4L, snapshot.revision)
        assertTrue(snapshot.settingsJson.contains("dark"))
        assertTrue(snapshot.cloudRoutesJson.contains("gemini"))
        assertFalse(snapshot.settingsJson.contains("do-not-leak"))
        assertFalse(snapshot.cloudRoutesJson.contains("do-not-leak"))
    }

    @Test
    fun credentialUploadRequiresExplicitConsent() = runBlocking {
        val transport = FakeTransport()
        assertThrows(IllegalArgumentException::class.java) {
            runBlocking {
                HttpCoreProviderConfigurationRepository(transport)
                    .saveCredential("gemini", "private-key", explicitConsent = false)
            }
        }
        assertTrue(transport.paths.isEmpty())
    }

    @Test
    fun credentialDeleteRequiresExplicitConfirmation() = runBlocking {
        val transport = FakeTransport()
        assertThrows(IllegalArgumentException::class.java) {
            runBlocking {
                HttpCoreProviderConfigurationRepository(transport)
                    .deleteCredential("gemini", explicitConfirmation = false)
            }
        }
        assertTrue(transport.paths.isEmpty())
    }

    @Test
    fun unsupportedProvidersAreRejectedBeforeRemoteCall() = runBlocking {
        val transport = FakeTransport()
        assertThrows(IllegalArgumentException::class.java) {
            runBlocking {
                HttpCoreProviderConfigurationRepository(transport)
                    .saveCredential("unknown-provider", "secret", explicitConsent = true)
            }
        }
        assertTrue(transport.paths.isEmpty())
    }

    private class FakeTransport : CoreJsonTransport {
        var response = JSONObject().put("revision", 1).put("cloud_routes", JSONArray())
        val paths = mutableListOf<String>()
        override fun request(method: String, path: String, body: JSONObject?, authenticated: Boolean): JSONObject {
            paths += path
            return response
        }
    }
}
