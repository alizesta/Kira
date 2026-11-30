"""Unit tests for provider-neutral per-character TTS routing."""
import unittest

from kira.tts_bridge import CallableTTSBackend, LocalSpeakerBackend, TTSBridge


class FakeBackend:
    def __init__(self, speakers):
        self.speakers = speakers
        self.calls = []

    def get_speakers(self):
        return list(self.speakers)

    def speak(self, text, *, character_id, emotion=None, voice_id=None):
        call = (text, character_id, emotion, voice_id)
        self.calls.append(call)
        return call


class TTSBridgeTests(unittest.TestCase):
    def setUp(self):
        self.local = FakeBackend([
            {"id": "mana", "name": "Mana"},
            {"id": "custom-fa", "name": "Custom Persian"},
        ])
        self.cloud = FakeBackend([
            {"id": "cloud-kira", "name": "Kira Cloud"},
            {"id": "cloud-ren", "name": "Ren Cloud"},
        ])
        self.bridge = TTSBridge(
            {"local": self.local, "cloud": self.cloud},
            {
                "kira": {"engine": "local", "voice_id": "mana"},
                "ren": {"engine": "cloud", "voice_id": "cloud-ren"},
                "mika": {"engine": "cloud", "voice_id": "cloud-kira"},
            },
            default_engine="local",
        )

    def test_speak_routes_each_character_to_its_mapped_backend_and_voice(self):
        self.bridge.speak("hello", "kira", ["happy"])
        self.bridge.speak("hello", "ren", ["sad"])
        self.bridge.speak("hello", "mika", ["calm"])
        self.assertEqual(self.local.calls, [("hello", "kira", ["happy"], "mana")])
        self.assertEqual(self.cloud.calls, [
            ("hello", "ren", ["sad"], "cloud-ren"),
            ("hello", "mika", ["calm"], "cloud-kira"),
        ])

    def test_get_speakers_returns_selected_character_backend(self):
        self.assertEqual(
            [item["id"] for item in self.bridge.get_speakers("ren")],
            ["cloud-kira", "cloud-ren"],
        )
        self.assertTrue(all(item["engine"] == "cloud" for item in self.bridge.get_speakers("ren")))

    def test_unknown_character_uses_default_engine_without_cross_character_profile(self):
        self.bridge.speak("hi", "new-character")
        self.assertEqual(self.local.calls[-1], ("hi", "new-character", None, None))
        self.assertEqual(self.cloud.calls, [])

    def test_empty_text_is_a_noop(self):
        self.assertIsNone(self.bridge.speak("  ", "kira"))
        self.assertEqual(self.local.calls, [])

    def test_unregistered_profile_backend_is_rejected(self):
        self.bridge.profiles["ren"]["engine"] = "missing"
        with self.assertRaisesRegex(ValueError, "not registered"):
            self.bridge.speak("hi", "ren")

    def test_profile_rejects_unknown_voice_id_when_backend_exposes_inventory(self):
        with self.assertRaisesRegex(ValueError, "not available"):
            self.bridge.set_character_profile("ren", {"engine": "cloud", "voice_id": "missing"})

    def test_profile_accepts_valid_engine_and_voice(self):
        self.bridge.set_character_profile("ren", {"engine": "local", "voice_id": "custom-fa"})
        self.bridge.speak("سلام", "ren")
        self.assertEqual(self.local.calls[-1], ("سلام", "ren", None, "custom-fa"))

    def test_local_kitten_backend_lists_all_supported_models(self):
        speaker = type("Speaker", (), {"settings": {}})()
        backend = LocalSpeakerBackend(speaker, "kitten")
        self.assertEqual(
            [item["id"] for item in backend.get_speakers()],
            ["pico", "nano", "mini"],
        )

    def test_callable_adapter_for_cloud_sdk_callbacks(self):
        calls = []
        backend = CallableTTSBackend(
            lambda: [{"id": "voice-a", "name": "Voice A"}],
            lambda text, **kwargs: calls.append((text, kwargs)) or "queued",
        )
        bridge = TTSBridge({"cloud": backend}, default_engine="cloud")
        result = bridge.speak("hello", "kira", "happy")
        self.assertEqual(result, "queued")
        self.assertEqual(calls, [("hello", {
            "character_id": "kira", "emotion": "happy", "voice_id": None,
        })])


if __name__ == "__main__":
    unittest.main()
