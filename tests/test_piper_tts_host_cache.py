"""Regression tests for the isolated Piper host's content-addressed WAV cache."""
import json
import tempfile
import unittest
from pathlib import Path

from kira import piper_tts_host


class PiperHostCacheTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.cache = Path(self.temp.name) / "cache"
        self.request = {
            "character_id": "kira",
            "voice_id": "mana",
            "text": "سلام کیرا",
            "model_path": "models/mana.onnx",
            "rate": 2,
            "prosody": {
                "pitch_semitones": 0.1,
                "length_scale": 1.0,
                "noise_scale": 0.667,
                "noise_w": 0.8,
                "pause_comma_ms": 180,
                "pause_sentence_ms": 320,
            },
        }

    def tearDown(self):
        self.temp.cleanup()

    def test_cache_identity_includes_text_model_rate_and_prosody(self):
        original = piper_tts_host._cache_identity(self.request)
        changed = dict(self.request, text="سلام رن")
        self.assertNotEqual(original, piper_tts_host._cache_identity(changed))
        changed = dict(self.request, character_id="ren")
        self.assertNotEqual(original, piper_tts_host._cache_identity(changed))
        changed = dict(self.request, voice_id="other-voice")
        self.assertNotEqual(original, piper_tts_host._cache_identity(changed))
        changed = dict(self.request, model_path="models/other.onnx")
        self.assertNotEqual(original, piper_tts_host._cache_identity(changed))
        changed = dict(self.request, rate=3)
        self.assertNotEqual(original, piper_tts_host._cache_identity(changed))
        changed = dict(self.request, prosody=dict(self.request["prosody"], pitch_semitones=0.2))
        self.assertNotEqual(original, piper_tts_host._cache_identity(changed))

    def test_selected_model_failure_falls_back_to_default_mana(self):
        calls = []

        class FakeVoice:
            def ensure_tts_ready(self, model_path):
                calls.append(model_path)
                if model_path:
                    raise RuntimeError("selected model unavailable")

        request = dict(self.request)
        resolved = piper_tts_host._prepare_piper_model(FakeVoice(), request)
        self.assertEqual(resolved, "")
        self.assertEqual(request["model_path"], "")
        self.assertEqual(calls, ["models/mana.onnx", ""])

    def test_default_model_failure_remains_actionable(self):
        calls = []

        class FakeVoice:
            def ensure_tts_ready(self, model_path):
                calls.append(model_path)
                raise RuntimeError("model load failed")

        request = dict(self.request)
        with self.assertRaisesRegex(RuntimeError, "صدای پیش‌فرض Mana"):
            piper_tts_host._prepare_piper_model(FakeVoice(), request)
        self.assertEqual(calls, ["models/mana.onnx", ""])

    def test_default_model_failure_does_not_retry_itself(self):
        calls = []

        class FakeVoice:
            def ensure_tts_ready(self, model_path):
                calls.append(model_path)
                raise RuntimeError("default unavailable")

        request = dict(self.request, model_path="")
        with self.assertRaisesRegex(RuntimeError, "default unavailable"):
            piper_tts_host._prepare_piper_model(FakeVoice(), request)
        self.assertEqual(calls, [""])

    def test_cache_hit_requires_matching_sha256_and_size(self):
        payload = b"RIFF" + b"\x00" * 60
        key = piper_tts_host._cache_identity(self.request)
        piper_tts_host._store_cache(self.cache, key, payload)
        self.assertEqual(piper_tts_host._load_cache(self.cache, key), payload)

        wav_path = self.cache / (key + ".wav")
        wav_path.write_bytes(b"RIFF" + b"corrupted")
        self.assertIsNone(piper_tts_host._load_cache(self.cache, key))
        self.assertFalse(wav_path.exists())
        self.assertFalse((self.cache / (key + ".json")).exists())

    def test_pruning_removes_orphaned_wav_files(self):
        self.cache.mkdir(parents=True)
        orphan = self.cache / ("f" * 64 + ".wav")
        orphan.write_bytes(b"RIFF" + b"\x00" * 64)
        key = piper_tts_host._cache_identity(self.request)
        piper_tts_host._store_cache(self.cache, key, b"RIFF" + b"\x01" * 64)
        self.assertFalse(orphan.exists())

    def test_cache_metadata_is_written_atomically_with_digest(self):
        payload = b"RIFF" + b"\x00" * 64
        key = piper_tts_host._cache_identity(self.request)
        piper_tts_host._store_cache(self.cache, key, payload)
        metadata = json.loads((self.cache / (key + ".json")).read_text(encoding="utf-8"))
        self.assertEqual(metadata["sha256"], piper_tts_host.hashlib.sha256(payload).hexdigest())
        self.assertEqual(metadata["size"], len(payload))
        self.assertEqual(metadata["key"], key)
        self.assertEqual(list(self.cache.glob("*.tmp")), [])


if __name__ == "__main__":
    unittest.main()
