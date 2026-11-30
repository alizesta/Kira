"""Tests for the concrete Gemini cloud TTS adapter."""
import io
import unittest
import wave
from types import SimpleNamespace

from kira.gemini_tts import GeminiTTSBackend


class FakeSpeaker:
    def __init__(self):
        self.calls = []
        self.audio = []

    def speak_with_synthesizer(self, text, synthesizer, **kwargs):
        self.calls.append((text, synthesizer, kwargs))
        return "queued"

    def prepare_generated_audio(self, audio, tag):
        self.audio.append((audio, tag))
        return (f"{tag}.wav", [0.1, 0.2])


class FakeClient:
    def __init__(self, response=None, error=None):
        self.response = response
        self.error = error
        self.calls = []
        self.models = self

    def generate_content(self, **kwargs):
        self.calls.append(kwargs)
        if self.error is not None:
            raise self.error
        return self.response


def audio_response(payload=b"RIFF" + b"fake-wav"):
    part = SimpleNamespace(inline_data=SimpleNamespace(data=payload))
    candidate = SimpleNamespace(content=SimpleNamespace(parts=[part]))
    return SimpleNamespace(candidates=[candidate])


class GeminiTTSBackendTests(unittest.TestCase):
    def setUp(self):
        self.settings = {
            "gemini_live_provider": "google",
            "gemini_tts_model": "gemini-2.5-flash-preview-tts",
            "providers": {
                "google": {
                    "service": "google",
                    "api_key": "test-google-key",
                }
            },
        }
        self.speaker = FakeSpeaker()
        self.client = FakeClient(response=audio_response())
        self.backend = GeminiTTSBackend(
            self.speaker,
            lambda: self.settings,
            client_factory=lambda key: self._client_for_key(key),
        )
        self.client_keys = []

    def _client_for_key(self, key):
        self.client_keys.append(key)
        return self.client

    def test_exposes_supported_google_voices(self):
        voices = self.backend.get_speakers()
        self.assertIn("Kore", [item["id"] for item in voices])
        self.assertEqual(len(voices), 30)
        self.assertIn("Zubenelgenubi", [item["id"] for item in voices])
        self.assertTrue(all(item["engine"] == "gemini_cloud" for item in voices))

    def test_speak_queues_async_synthesis_and_uses_character_voice(self):
        result = self.backend.speak("Hello there.", character_id="ren", emotion=["happy"])
        self.assertEqual(result, "queued")
        text, synthesize, options = self.speaker.calls[0]
        self.assertEqual(text, "Hello there.")
        self.assertEqual(options["character_id"], "ren")
        self.assertEqual(options["voice_id"], "Charon")

        session = SimpleNamespace(gen=7)
        path, envelope = synthesize("Hello there.", session)
        self.assertTrue(path.startswith("gemini_cloud_7_"))
        self.assertTrue(path.endswith(".wav"))
        self.assertEqual(envelope, [0.1, 0.2])
        self.assertEqual(self.client_keys, ["test-google-key"])
        request = self.client.calls[0]
        self.assertEqual(request["model"], "gemini-2.5-flash-preview-tts")
        self.assertIn("cheerful", request["contents"])
        self.assertIn("Hello there.", request["contents"])
        self.assertEqual(
            request["config"]["speech_config"]["voice_config"]["prebuilt_voice_config"]["voice_name"],
            "Charon",
        )
        self.assertEqual(self.speaker.audio[0][0], b"RIFFfake-wav")

    def test_raw_gemini_pcm_is_wrapped_as_valid_24khz_wav(self):
        pcm = b"\x01\x00" * 32
        wav_payload = GeminiTTSBackend._extract_audio(audio_response(pcm))
        with wave.open(io.BytesIO(wav_payload), "rb") as audio:
            self.assertEqual(audio.getnchannels(), 1)
            self.assertEqual(audio.getsampwidth(), 2)
            self.assertEqual(audio.getframerate(), 24000)
            self.assertEqual(audio.readframes(audio.getnframes()), pcm)

    def test_emotion_metadata_maps_to_cloud_speech_style(self):
        self.assertEqual(
            self.backend._style_for_emotion({"emotions": ["thinking"], "intensity": 60}),
            "thoughtful and measured",
        )
        self.assertEqual(self.backend._style_for_emotion("neutral"), "")

    def test_profile_voice_overrides_character_default(self):
        self.backend.speak("Hi", character_id="kira", voice_id="Zephyr")
        _, synthesize, _ = self.speaker.calls[0]
        synthesize("Hi", SimpleNamespace(gen=1))
        request = self.client.calls[0]
        self.assertEqual(
            request["config"]["speech_config"]["voice_config"]["prebuilt_voice_config"]["voice_name"],
            "Zephyr",
        )

    def test_missing_selected_google_connection_fails_closed(self):
        self.settings["gemini_live_provider"] = "missing"
        self.backend.speak("Hello", character_id="kira")
        _, synthesize, _ = self.speaker.calls[0]
        with self.assertRaisesRegex(RuntimeError, "اتصال Google"):
            synthesize("Hello", SimpleNamespace(gen=1))
        self.assertEqual(self.client.calls, [])

    def test_non_google_provider_is_rejected(self):
        self.settings["gemini_live_provider"] = "custom-google"
        self.settings["providers"]["custom-google"] = {"base_url": "https://example.test/v1", "api_key": "test-key"}
        self.backend.speak("Hello", character_id="kira")
        _, synthesize, _ = self.speaker.calls[0]
        with self.assertRaisesRegex(RuntimeError, "Provider گوگل"):
            synthesize("Hello", SimpleNamespace(gen=1))

    def test_missing_audio_payload_is_rejected(self):
        self.client.response = SimpleNamespace(candidates=[
            SimpleNamespace(content=SimpleNamespace(parts=[]))
        ])
        self.backend.speak("Hello", character_id="mika")
        _, synthesize, _ = self.speaker.calls[0]
        with self.assertRaisesRegex(RuntimeError, "WAV معتبر"):
            synthesize("Hello", SimpleNamespace(gen=1))

    def test_permanent_api_errors_are_not_retried(self):
        class BadRequest(Exception):
            code = 400

        error = self.backend._map_api_error(BadRequest("invalid request"))
        self.assertEqual(error.status_code, 400)
        self.assertFalse(error.retryable)

        programming_error = self.backend._map_api_error(ValueError("bad response shape"))
        self.assertFalse(programming_error.retryable)

    def test_api_errors_are_classified_for_existing_tts_retry_worker(self):
        class TemporaryAPIError(Exception):
            code = 503

        self.client.error = TemporaryAPIError("temporary")
        self.backend.speak("Hello", character_id="kira")
        _, synthesize, _ = self.speaker.calls[0]
        with self.assertRaises(RuntimeError) as caught:
            synthesize("Hello", SimpleNamespace(gen=1))
        self.assertEqual(caught.exception.status_code, 503)
        self.assertTrue(caught.exception.retryable)
        self.assertTrue(caught.exception.same_target_retryable)


if __name__ == "__main__":
    unittest.main()
