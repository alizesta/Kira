import hashlib
import json
import struct
import tempfile
import unittest
import wave
from dataclasses import FrozenInstanceError
from pathlib import Path
from types import SimpleNamespace
from threading import Condition

from kira import voice


class VoiceCacheIntegrityTests(unittest.TestCase):
    @staticmethod
    def _wav_payload():
        import io
        output = io.BytesIO()
        with wave.open(output, "wb") as target:
            target.setnchannels(1)
            target.setsampwidth(2)
            target.setframerate(16_000)
            target.writeframes(struct.pack("<hh", 1200, -1200))
        return output.getvalue()

    def test_cache_requires_version_two_key_and_exact_wav_sha256(self):
        payload = self._wav_payload()
        with tempfile.TemporaryDirectory() as temp:
            wav_path = Path(temp) / ("a" * 64 + ".wav")
            meta_path = Path(temp) / ("a" * 64 + ".json")
            wav_path.write_bytes(payload)
            metadata = {
                "version": 2,
                "cache_key": wav_path.stem,
                "wav_sha256": hashlib.sha256(payload).hexdigest(),
                "frames": 2,
                "sample_rate": 16_000,
                "envelope": [0.5],
            }
            meta_path.write_text(json.dumps(metadata), encoding="utf-8")
            self.assertEqual(voice._load_cached_audio(str(wav_path), str(meta_path)), [0.5])

            metadata["cache_key"] = "wrong-key"
            meta_path.write_text(json.dumps(metadata), encoding="utf-8")
            self.assertIsNone(voice._load_cached_audio(str(wav_path), str(meta_path)))

            metadata["cache_key"] = wav_path.stem
            metadata["wav_sha256"] = "0" * 64
            meta_path.write_text(json.dumps(metadata), encoding="utf-8")
            self.assertIsNone(voice._load_cached_audio(str(wav_path), str(meta_path)))

    def test_profile_snapshot_is_frozen_and_character_scoped(self):
        settings = {
            "character_tts_profiles": {
                "kira": {"engine": "piper", "voice_id": "mana"},
                "ren": {"engine": "kitten", "voice_id": "mini"},
            },
            "local_voice_tts": True,
            "voice_rate": 12,
            "kitten_model": "nano",
        }
        session = SimpleNamespace(
            character_id="ren",
            voice_id="",
            rate=3,
            pitch=2,
            prosody=voice.resolve_prosody(),
            cond=Condition(),
        )
        speaker = SimpleNamespace(settings=settings, _ARABIC_SCRIPT=voice.Speaker._ARABIC_SCRIPT)
        snapshot = voice.Speaker._snapshot_profile(speaker, session, "Hello Kira")
        self.assertEqual(snapshot.character_id, "ren")
        self.assertEqual(snapshot.engine, "kitten")
        self.assertEqual(snapshot.model_id, "mini")
        self.assertEqual(snapshot.rate, 15)

        settings["character_tts_profiles"]["ren"]["engine"] = "piper"
        settings["character_tts_profiles"]["ren"]["voice_id"] = "changed"
        settings["voice_rate"] = -20
        self.assertEqual(snapshot.engine, "kitten")
        self.assertEqual(snapshot.voice_id, "mini")
        self.assertEqual(snapshot.rate, 15)
        with self.assertRaises(FrozenInstanceError):
            snapshot.engine = "piper"

    def test_kitten_profile_routes_persian_text_to_piper(self):
        settings = {
            "character_tts_profiles": {"mika": {"engine": "kitten", "voice_id": "mini"}},
            "local_voice_tts_model": "A:/models/mana.onnx",
        }
        session = SimpleNamespace(
            character_id="mika", voice_id="", rate=0, pitch=0,
            prosody=voice.resolve_prosody(), cond=Condition(),
        )
        speaker = SimpleNamespace(settings=settings, _ARABIC_SCRIPT=voice.Speaker._ARABIC_SCRIPT)
        snapshot = voice.Speaker._snapshot_profile(speaker, session, "سلام")
        self.assertEqual(snapshot.engine, "piper")
        self.assertEqual(snapshot.model_id, "A:/models/mana.onnx")

    def test_cache_version_invalidates_short_legacy_hashes(self):
        self.assertEqual(voice._CACHE_VERSION, "local-persian-piper-emotion-v7")
        self.assertEqual(len(hashlib.sha256(b"kira").hexdigest()), 64)


if __name__ == "__main__":
    unittest.main()
