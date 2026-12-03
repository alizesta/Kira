"""Hardware-free tests for the opt-in Rust Local Voice application adapter."""
import threading
import time
import unittest
from unittest.mock import patch

from kira.app.native_local_voice import NativeLocalVoiceListener


class _FakeRuntime:
    def __init__(self, events=()):
        self.events = list(events)
        self.speak_calls = []
        self.muted = False
        self.interrupts = 0
        self.closed = False

    def poll_events(self):
        events, self.events = self.events, []
        return events

    def poll_levels(self):
        return {"output_level": 0.25, "capture_queue_depth": 1}

    def metrics(self):
        return {"is_speaking": self.is_speaking()}

    def is_speaking(self):
        return False

    def set_muted(self, muted):
        self.muted = bool(muted)

    def interrupt(self):
        self.interrupts += 1
        return 2

    def speak(self, *args):
        self.speak_calls.append(args)
        return len(self.speak_calls)

    def close(self):
        self.closed = True


class NativeLocalVoiceListenerTests(unittest.TestCase):
    def make_listener(self, settings=None, runtime=None):
        fake_runtime = runtime or _FakeRuntime()
        listener = NativeLocalVoiceListener(
            settings or {"voice_rate": 10, "voice_volume": 0.8},
            asr_manager=object(),
            runtime_factory=lambda: fake_runtime,
            use_qt_relay=False,
        )
        return listener, fake_runtime

    def test_character_piper_profile_and_prosody_are_forwarded_to_rust(self):
        settings = {
            "voice_rate": 10,
            "voice_volume": 0.8,
            "character_tts_profiles": {
                "kira": {"engine": "piper", "voice_id": "mana"},
                "ren": {"engine": "piper", "voice_id": "A:/voices/ren.onnx"},
            },
        }
        listener, runtime = self.make_listener(settings)
        listener._runtime = runtime
        listener._ready.set()

        result = listener.speak(
            "سلام",
            character_id="ren",
            rate=5,
            pitch=2,
        )

        self.assertEqual(result, [1])
        call = runtime.speak_calls[0]
        self.assertEqual(call[1], "ren")
        self.assertEqual(call[2], "A:/voices/ren.onnx")
        self.assertEqual(call[3], "A:/voices/ren.onnx")
        self.assertEqual(call[4], 1150)
        self.assertEqual(call[5], 800)
        self.assertEqual(call[6], 60)

    def test_non_piper_character_profile_is_rejected(self):
        listener, runtime = self.make_listener({
            "default_tts_backend": "piper",
            "character_tts_profiles": {"mika": {"engine": "kitten", "voice_id": "bella"}},
        })
        listener._runtime = runtime
        listener._ready.set()

        with self.assertRaisesRegex(RuntimeError, "supports Piper only"):
            listener.speak("سلام", character_id="mika")

        self.assertEqual(runtime.speak_calls, [])

    def test_mute_and_interrupt_are_forwarded_to_the_shared_runtime(self):
        listener, runtime = self.make_listener()
        listener._runtime = runtime
        listener._ready.set()

        listener.set_muted(True)
        self.assertTrue(runtime.muted)
        self.assertTrue(listener.interrupt())
        self.assertEqual(runtime.interrupts, 1)

    def test_recoverable_engine_error_does_not_close_capture_runtime(self):
        runtime = _FakeRuntime([{
            "type": "error",
            "code": "asr_runtime_error",
            "message": "temporary inference timeout",
        }])
        listener, runtime = self.make_listener(runtime=runtime)
        runtime_errors = []
        reported = threading.Event()
        listener.subscribe("runtime_error", lambda message: (runtime_errors.append(message), reported.set()))

        listener.start()
        self.assertTrue(reported.wait(2.0))
        self.assertTrue(listener.is_running())
        self.assertFalse(runtime.closed)

        listener.stop()
        self.assertTrue(listener.wait_for_shutdown(2.0))
        self.assertTrue(runtime.closed)
        self.assertIn("asr_runtime_error", runtime_errors[0])

    def test_native_transcripts_keep_cleanup_and_turn_hold_before_delivery(self):
        runtime = _FakeRuntime([{"type": "transcript_final", "text": "سلام کیرا"}])
        listener, runtime = self.make_listener(runtime=runtime)
        listener._turn_hold = None
        listener._is_hallucination = lambda _text: False
        listener._clean_speech_transcript = lambda text: text
        heard = []
        delivered = threading.Event()
        listener.subscribe("heard", lambda text: (heard.append(text), delivered.set()))

        with patch("kira.app.native_local_voice.call_rust", return_value=None), patch(
            "kira.app.native_local_voice.grace_for", return_value=0.0
        ):
            listener.start()
            self.assertTrue(delivered.wait(2.0))
            listener.stop()
            self.assertTrue(listener.wait_for_shutdown(2.0))

        self.assertEqual(heard, ["سلام کیرا"])
        self.assertTrue(runtime.closed)


if __name__ == "__main__":
    unittest.main()
