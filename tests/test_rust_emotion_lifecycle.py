from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from kira.emotion.rust_emotion_runtime import RustEmotionRuntime


class _NativeRuntime:
    def __init__(self):
        self.open_args = None
        self.close_args = None

    def open_character_json(self, *args):
        self.open_args = args
        return 12.5

    def close_character(self, *args):
        self.close_args = args
        return str(Path(args[1]) / f"{args[0]}.emotion.json")


class RustEmotionLifecycleAdapterTests(unittest.TestCase):
    def test_open_delegates_restore_or_legacy_import_to_native_runtime(self):
        with tempfile.TemporaryDirectory() as directory:
            native = _NativeRuntime()
            adapter = RustEmotionRuntime(native, directory)
            restored_at = adapter.open(
                "kira",
                "Kira",
                {"warmth": 0.7},
                20.0,
                None,
                "legacy-state.json",
                "legacy-mood.json",
                Path(directory) / "legacy",
            )

            self.assertEqual(restored_at, 12.5)
            profile = json.loads(native.open_args[0])
            self.assertEqual(profile["id"], "kira")
            self.assertEqual(profile["display_name"], "Kira")
            self.assertEqual(profile["baseline_traits"], {"warmth": 0.7})
            self.assertEqual(native.open_args[1], directory)
            self.assertEqual(native.open_args[3], "legacy-state.json")
            self.assertEqual(native.open_args[4], "legacy-mood.json")

    def test_close_flushes_the_native_generation(self):
        with tempfile.TemporaryDirectory() as directory:
            native = _NativeRuntime()
            adapter = RustEmotionRuntime(native, directory)
            saved = adapter.close("ren", 42.0)

            self.assertEqual(native.close_args, ("ren", directory, 42.0))
            self.assertEqual(saved, Path(directory) / "ren.emotion.json")

    def test_open_rejects_invalid_generation_timestamp_from_native_runtime(self):
        class InvalidNative(_NativeRuntime):
            def open_character_json(self, *args):
                return float("inf")

        with tempfile.TemporaryDirectory() as directory:
            adapter = RustEmotionRuntime(InvalidNative(), directory)
            with self.assertRaises(RuntimeError):
                adapter.open(
                    "mika", "Mika", {}, 20.0, None,
                    "legacy-state.json", "legacy-mood.json", directory,
                )


if __name__ == "__main__":
    unittest.main()
