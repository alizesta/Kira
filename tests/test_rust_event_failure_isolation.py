from __future__ import annotations

import logging
import tempfile
import traceback
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

from kira.emotion.rust_director import RustEmotionDirector
from kira.emotion.rust_errors import RustEmotionRuntimeError
from kira.emotion.rust_runtime_integration import RustEmotionIntegration
from kira.ui.main_window_runtime import RuntimeController


class RustEventFailureIsolationTests(unittest.TestCase):
    @staticmethod
    def _library():
        return SimpleNamespace(
            reactions={
                "neutral": {
                    "face": {"lid": 0.0, "raise": 0.0, "open": 0.0, "blush": 0.0, "smile": 0.35},
                    "gesture": "idle",
                    "base_mood": "neutral",
                }
            },
            emotions={},
        )

    def test_integration_logs_native_exception_chain_and_event_context(self):
        class FailingRuntime:
            directory = Path("test-user-data/emotion_runtime")

            @staticmethod
            def apply_event_and_save(_event, _now):
                raise PermissionError("SQLite database is read-only")

        integration = RustEmotionIntegration()
        integration._runtimes["kira"] = FailingRuntime()
        event = {
            "event_id": "event-123",
            "character_id": "kira",
            "occurred_at": 42.0,
            "confidence": 1.0,
            "provenance": "emotion_library",
            "payload": {"kind": "library_event", "name": "response_started"},
        }

        with self.assertLogs("kira.emotion.rust_runtime_integration", level="ERROR") as captured:
            with self.assertRaises(RustEmotionRuntimeError) as raised:
                integration.apply_event("kira", event, 42.0)

        self.assertIn("event_id=event-123", captured.output[0])
        self.assertIn("payload_kind=library_event", captured.output[0])
        self.assertIn("test-user-data/emotion_runtime", captured.output[0])
        self.assertIsNotNone(captured.records[0].exc_info)
        cause_chain = "".join(traceback.format_exception(*captured.records[0].exc_info))
        self.assertIn("SQLite database is read-only", cause_chain)
        self.assertIsInstance(raised.exception.__cause__, PermissionError)

    def test_reply_emotion_checkpoint_failure_does_not_escape_completed_reply(self):
        mood_service = SimpleNamespace(
            on_event=Mock(),
            on_reply=Mock(side_effect=OSError("emotion checkpoint failed")),
        )
        director = RustEmotionDirector(
            mood_service,
            character_id=lambda: "kira",
            library=self._library(),
        )
        meta = SimpleNamespace(
            emotions=["happy"],
            intensity=45.0,
            text="The completed chat response",
        )

        with self.assertLogs("kira.emotion.rust_director", level="ERROR") as captured:
            result = director.on_reply(meta)

        self.assertFalse(result)
        mood_service.on_reply.assert_called_once_with(
            ["happy"], 45.0, now=None,
            text="The completed chat response", character_id="kira",
        )
        self.assertIn("continuing completed chat response", captured.output[0])
        self.assertEqual(director.engine.serial, 1)

    def test_director_keeps_chat_and_clears_transient_state_when_event_save_fails(self):
        mood_service = SimpleNamespace(
            on_event=Mock(side_effect=OSError("emotion checkpoint unavailable"))
        )
        director = RustEmotionDirector(
            mood_service,
            character_id=lambda: "kira",
            library=self._library(),
        )
        director._speaking = True
        director._listening = True

        with self.assertLogs("kira.emotion.rust_director", level="WARNING") as captured:
            director.event("response_failed")

        mood_service.on_event.assert_called_once_with("response_failed", character_id="kira")
        self.assertIn("continuing chat", captured.output[0])
        self.assertFalse(director._speaking)
        self.assertFalse(director._listening)
        self.assertEqual(director.engine.serial, 1)

    def test_runtime_error_cleanup_finishes_even_when_director_event_raises(self):
        class Harness:
            on_error = RuntimeController.on_error

            def __init__(self):
                front = SimpleNamespace()
                self.context = SimpleNamespace(
                    state=SimpleNamespace(_closing=False, cur=front, front=front),
                    session=SimpleNamespace(
                        timer=SimpleNamespace(stop=Mock()),
                        _stream_pos=object(),
                        _speech_live=False,
                    ),
                    adapters=SimpleNamespace(
                        director=SimpleNamespace(
                            event=Mock(side_effect=RuntimeError("Rust event failed"))
                        )
                    ),
                )
                self.features = {
                    "session": SimpleNamespace(
                        add_chat=Mock(),
                        t=lambda _key, **_kwargs: "response error",
                    ),
                    "lifecycle": SimpleNamespace(check_status=Mock()),
                }
                self.finish_calls = []
                self.badge_calls = []
                self.pending_calls = 0

            def _stream_flush(self, *, final=False):
                self.flushed = final

            def feature_controller(self, name):
                return self.features[name]

            def finish_request(self, result):
                self.finish_calls.append(result)

            def set_badge(self, *args, **kwargs):
                self.badge_calls.append((args, kwargs))

            def _send_next_pending(self):
                self.pending_calls += 1

        controller = Harness()
        with self.assertLogs("kira.ui.main_window_runtime", level="ERROR"):
            controller.on_error("provider failed")

        self.assertEqual(controller.finish_calls, [None])
        self.assertIsNone(controller.context.session._stream_pos)
        self.assertTrue(controller.flushed)
        self.assertEqual(controller.pending_calls, 1)
        controller.context.adapters.director.event.assert_called_once_with("response_failed")


if __name__ == "__main__":
    unittest.main()
