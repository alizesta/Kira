"""The fake VoiceBackend must satisfy page-facing data and command needs without devices."""
import unittest

from kira.voice_backend.testing import FakeVoiceBackend


class FakeVoiceBackendTests(unittest.TestCase):
    def setUp(self):
        self.profiles = {"mika": {"engine": "kitten"}}
        self.backend = FakeVoiceBackend(
            settings={"character_tts_profiles": self.profiles},
            transcript="متن آزمایشی",
            clock=lambda: 42.0,
        )

    def test_fake_backend_supplies_page_catalogs_and_diagnostics(self):
        self.assertEqual({item.direction for item in self.backend.list_devices()}, {"input", "output"})
        self.assertTrue(self.backend.engine_catalog())
        self.assertTrue(self.backend.engine_status("shenava").ready)
        self.assertEqual(self.backend.diagnostics()["route"]["route"], "local")

    def test_fake_backend_executes_page_commands_and_emits_runtime_events(self):
        self.backend.set_route("gemini_live", "preview")
        self.backend.speak_test("سلام", character_id="mika")
        self.assertEqual(self.backend.transcribe_file("sample.wav"), "متن آزمایشی")
        self.assertTrue(self.backend.start_mic_test())
        self.assertTrue(self.backend.stop_mic_test())
        events = self.backend.drain_events()
        kinds = [event.type for event in events]
        self.assertIn("RouteChanged", kinds)
        self.assertIn("PlaybackStarted", kinds)
        self.assertIn("PlaybackFinished", kinds)
        self.assertIn("TranscriptFinal", kinds)
        self.assertIn("Started", kinds)
        self.assertIn("Stopped", kinds)
        self.assertTrue(all(event.timestamp == 42.0 for event in events))

    def test_fake_backend_preserves_character_profiles(self):
        self.backend.update_settings({"voice_rate": 140, "character_tts_profiles": {"bad": {}}})
        self.assertEqual(self.backend.settings["voice_rate"], 140)
        self.assertIs(self.backend.settings["character_tts_profiles"], self.profiles)


if __name__ == "__main__":
    unittest.main()
