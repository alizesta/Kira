"""Native Voice flag resolution and availability reporting tests."""
import unittest

from kira.voice_backend.native_flags import NativeFlagResolver


class NativeVoiceFlagTests(unittest.TestCase):
    def resolver(self, environ=None):
        probes = {
            "asr": lambda: (True, ""),
            "tts": lambda: (False, "TTS bridge is not built"),
            "voice_text": lambda: (True, ""),
            "gemini_live_audio": lambda: (True, ""),
            "gemini_live_transport": lambda: (False, "Live transport is not built"),
        }
        return NativeFlagResolver(environ=environ or {}, probes=probes)

    def test_environment_true_overrides_persisted_false(self):
        state = self.resolver({"KIRA_TTS_RUST": "YES"}).resolve(
            "tts", {"voice_native_components": {"tts": False}}
        )
        self.assertTrue(state.enabled)
        self.assertFalse(state.available)
        self.assertFalse(state.effective)
        self.assertEqual(state.source, "environment")
        self.assertEqual(state.reason, "TTS bridge is not built")

    def test_environment_false_overrides_persisted_true(self):
        state = self.resolver({"KIRA_ASR_RUST": "0"}).resolve(
            "asr", {"voice_native_components": {"asr": True}}
        )
        self.assertFalse(state.enabled)
        self.assertTrue(state.available)
        self.assertFalse(state.effective)
        self.assertEqual(state.source, "environment")

    def test_persisted_component_map_overrides_legacy_setting(self):
        state = self.resolver().resolve(
            "tts",
            {
                "voice_native_components": {"tts": {"enabled": False}},
                "local_voice_tts_runtime": "rust",
            },
        )
        self.assertFalse(state.enabled)
        self.assertEqual(state.source, "settings")

    def test_legacy_setting_remains_supported(self):
        state = self.resolver().resolve("tts", {"local_voice_tts_runtime": "rust"})
        self.assertTrue(state.enabled)
        self.assertFalse(state.effective)
        self.assertEqual(state.source, "legacy")

    def test_legacy_voice_text_boolean_remains_supported(self):
        state = self.resolver().resolve("voice_text", {"voice_text_rust_enabled": True})
        self.assertTrue(state.enabled)
        self.assertTrue(state.effective)
        self.assertEqual(state.source, "legacy")

    def test_unset_native_flag_defaults_off(self):
        state = self.resolver().resolve("gemini_live_transport", {})
        self.assertFalse(state.enabled)
        self.assertFalse(state.effective)
        self.assertEqual(state.source, "default")

    def test_settings_provider_supplies_legacy_settings_when_omitted(self):
        resolver = self.resolver()
        values = {"voice_native_components": {"voice_text": True}}
        resolver.set_settings_provider(lambda: values)
        self.assertTrue(resolver.resolve("voice_text").enabled)

    def test_invalid_environment_value_fails_closed_and_reports_reason(self):
        state = self.resolver({"KIRA_GEMINI_LIVE_RUST": "sometimes"}).resolve(
            "gemini_live_audio",
            {"voice_native_components": {"gemini_live_audio": True}},
        )
        self.assertFalse(state.enabled)
        self.assertEqual(state.source, "environment")
        self.assertIn("invalid boolean", state.reason)


if __name__ == "__main__":
    unittest.main()
