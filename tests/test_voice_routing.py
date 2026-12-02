"""Versioned Voice settings and Local/Live route policy tests."""
import unittest

from kira.voice_backend.routing import (
    VOICE_SETTINGS_SCHEMA_VERSION,
    apply_versioned_voice_settings,
    resolve_voice_route,
    versioned_voice_settings_snapshot,
)


class VoiceRoutingTests(unittest.TestCase):
    def test_live_fallback_is_opt_in(self):
        decision = resolve_voice_route(
            "gemini_live",
            local_ready=True,
            gemini_live_ready=False,
            allow_local_fallback=True,
        )
        self.assertEqual(decision.active, "local")
        self.assertEqual(decision.fallback_reason, "gemini_live_unavailable")
        with self.assertRaisesRegex(RuntimeError, "fallback is disabled"):
            resolve_voice_route(
                "gemini_live",
                local_ready=True,
                gemini_live_ready=False,
                allow_local_fallback=False,
            )

    def test_ready_live_route_never_falls_back(self):
        decision = resolve_voice_route(
            "gemini_live",
            local_ready=True,
            gemini_live_ready=True,
            allow_local_fallback=True,
        )
        self.assertEqual(decision.active, "gemini_live")
        self.assertEqual(decision.fallback_reason, "")

    def test_snapshot_is_versioned_allowlisted_and_round_trips(self):
        legacy = {
            "voice_rate": 125,
            "voice_volume": 0.75,
            "character_tts_profiles": {"mika": {"engine": "kitten"}},
            "api_key": "must-not-cross-the-bridge",
        }
        payload = versioned_voice_settings_snapshot(legacy)
        self.assertEqual(payload["schema_version"], VOICE_SETTINGS_SCHEMA_VERSION)
        self.assertEqual(payload["values"], {"voice_rate": 125, "voice_volume": 0.75})
        target = {"character_tts_profiles": legacy["character_tts_profiles"], "unrelated": True}
        apply_versioned_voice_settings(target, payload)
        self.assertEqual(target["voice_rate"], 125)
        self.assertIs(target["character_tts_profiles"], legacy["character_tts_profiles"])
        self.assertTrue(target["unrelated"])

    def test_snapshot_rejects_unknown_keys_and_versions(self):
        target = {}
        with self.assertRaisesRegex(ValueError, "unsupported keys"):
            apply_versioned_voice_settings(
                target, {"schema_version": 1, "values": {"api_key": "secret"}}
            )
        with self.assertRaisesRegex(ValueError, "version"):
            apply_versioned_voice_settings(target, {"schema_version": 2, "values": {}})

    def test_snapshot_rejects_non_finite_values_and_oversized_data(self):
        with self.assertRaises(ValueError):
            versioned_voice_settings_snapshot({"voice_volume": float("nan")})
        with self.assertRaises(ValueError):
            versioned_voice_settings_snapshot({"voice_native_components": {"x" * 100000: True}})


if __name__ == "__main__":
    unittest.main()
