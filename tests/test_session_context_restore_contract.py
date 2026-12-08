"""Static regression contracts for per-character session identity isolation."""
import ast
import unittest
from pathlib import Path


SOURCE = Path(__file__).resolve().parents[1] / "kira" / "ui" / "main_window_session.py"
RUNTIME_SOURCE = Path(__file__).resolve().parents[1] / "kira" / "ui" / "main_window_runtime.py"


def method_node(name, path=SOURCE):
    tree = ast.parse(path.read_text(encoding="utf-8"))
    return next(
        node for node in ast.walk(tree)
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name == name
    )


class SessionContextRestoreContract(unittest.TestCase):
    def test_as_restores_settings_from_surviving_session_not_stale_previous_id(self):
        method = method_node("_as")
        source = ast.unparse(method)
        self.assertIn("restored.cid", source)
        self.assertNotIn("prev_cid", source)
        self.assertIn("self.context.state.sessions.get(prev.cid) is prev", source)
        self.assertIn("self.context.state.front", source)

    def test_switch_updates_front_and_settings_identity_together(self):
        method = method_node("switch_session")
        source = ast.unparse(method)
        self.assertIn("self.context.state.front = self.context.state.cur = sess", source)
        self.assertIn('self.context.services.settings["active_character_id"] = cid', source)
        self.assertIn("self.context.services.mood_service.set_active_character", source)

    def test_background_streaming_does_not_control_shared_front_voice_or_bubble(self):
        active = ast.unparse(method_node("body_active", RUNTIME_SOURCE))
        begin = ast.unparse(method_node("_stream_begin", RUNTIME_SOURCE))
        speak = ast.unparse(method_node("_speak_stream", RUNTIME_SOURCE))
        flush = ast.unparse(method_node("_stream_flush", RUNTIME_SOURCE))
        self.assertIn("self.context.state.cur is self.context.state.front", active)
        self.assertIn("self.context.state.cur is self.context.state.front", begin)
        self.assertIn("self.context.state.cur is not self.context.state.front", speak)
        self.assertIn("self.context.state.cur is self.context.state.front", flush)
        self.assertIn("bubble.set_live", flush)
        self.assertIn("self.context.state.cur is self.context.state.front", flush)

    def test_switch_cleans_shared_front_audio_and_attachment_ui_without_global_queue_clear(self):
        method = method_node("switch_session")
        source = ast.unparse(method)
        self.assertIn("safe_stop_speaker", source)
        self.assertIn("stream_reset", source)
        self.assertIn("clear_upload_tiles", source)
        self.assertNotIn("chat_application_service.clear", source)
        self.assertNotIn("coordinator.clear", source)

    def test_background_completion_and_error_callbacks_are_front_ui_guarded(self):
        done = ast.unparse(method_node("on_stream_done", RUNTIME_SOURCE))
        error = ast.unparse(method_node("on_error", RUNTIME_SOURCE))
        finish = ast.unparse(method_node("finish_request", RUNTIME_SOURCE))
        events = ast.unparse(method_node("on_stream_event", RUNTIME_SOURCE))
        self.assertIn("self.context.state.cur is self.context.state.front", done)
        self.assertIn("self.context.state.cur is self.context.state.front", error)
        self.assertIn("front_session", finish)
        self.assertIn("if front_session", finish)
        self.assertIn("self.context.state.cur is self.context.state.front", events)
        self.assertIn("self.context.state.cur is self.context.state.front", ast.unparse(method_node("on_stream_done", RUNTIME_SOURCE)))
        self.assertIn("if front_session", error)

    def test_final_response_renders_even_when_provider_did_not_emit_chunks(self):
        done = ast.unparse(method_node("on_stream_done", RUNTIME_SOURCE))
        flush = ast.unparse(method_node("_stream_flush", RUNTIME_SOURCE))
        self.assertIn("self.context.session._stream_text = raw", done)
        self.assertIn("self.context.session._stream_dirty = True", done)
        self.assertLess(
            done.index("self.context.session._stream_text = raw"),
            done.index("self._stream_flush(final=True)"),
        )
        self.assertIn("if final and self.context.session._stream_pos is None", flush)
        self.assertIn('self.feature_controller("session").add_chat("assistant", text)', flush)

    def test_background_tool_events_do_not_mutate_front_progress_status(self):
        events = ast.unparse(method_node("on_tool_event", RUNTIME_SOURCE))
        self.assertIn("self.context.state.cur is self.context.state.front", events)
        self.assertIn("kode_activity", events)


if __name__ == "__main__":
    unittest.main()
