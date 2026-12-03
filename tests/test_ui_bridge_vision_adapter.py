from __future__ import annotations

import base64
from types import SimpleNamespace

import pytest

from kira.ui_bridge.vision_adapter import VisionBridgeAdapter


class _FakeFrame:
    def isNull(self):
        return False

    def scaled(self, *_args):
        return self


class _FakeCodec:
    def encode_jpeg(self, _frame, _quality):
        return b"jpeg-frame"


class _FakeSnapshot:
    def capture_explicit_window(self):
        return SimpleNamespace(allowed=True, frame=_FakeFrame())


class _FakeCapture:
    def list_monitors(self):
        return [SimpleNamespace(id="display-1", name="Main", primary=True)]


class _FakeController:
    def __init__(self):
        self.enabled = False
        self.profile = None
        self.mode = None
        self.monitor = None
        self.budget = None
        self.allow_rule = None

    def _capture_service(self):
        return _FakeCapture()

    def _live_budget_values(self):
        return 5.0, 6

    def set_game_mode(self, enabled):
        self.enabled = enabled

    def set_eye_mode_profile(self, profile):
        self.profile = profile

    def set_vision_mode(self, mode):
        self.mode = mode

    def set_desktop_monitor(self, monitor_id):
        self.monitor = monitor_id
        return True

    def set_live_frame_budget(self, interval_seconds, frames_per_minute):
        self.budget = (interval_seconds, frames_per_minute)

    def allow_desktop_window(self, kind, value):
        self.allow_rule = (kind, value)
        return True

    def _vision_runtime(self):
        return SimpleNamespace(
            snapshot_service=_FakeSnapshot(),
            frame_codec=_FakeCodec(),
        )


class _FakeControllers:
    def __init__(self, controller):
        self.controller = controller

    def require(self, _name):
        return self.controller


def _adapter():
    controller = _FakeController()
    context = SimpleNamespace(
        controllers=_FakeControllers(controller),
        services=SimpleNamespace(
            settings={
                "vision_mode": "balanced",
                "desktop_vision_monitor_id": "display-1",
            },
            vision_application_service=SimpleNamespace(
                desktop_capture_application_service=SimpleNamespace(
                    enabled=True, selected_monitor_id="display-1"
                )
            ),
            game_mode_application_service=SimpleNamespace(
                permissions=lambda profile: {
                    "vision_capture": profile == "competitive_safe",
                    "game_audio_loopback": True,
                }
            ),
            chat_application_service=SimpleNamespace(max_image_bytes=1024),
        ),
        state=SimpleNamespace(
            _game_mode_enabled=False,
            _game_mode_profile="competitive_safe",
            sessions={"kira": SimpleNamespace(session_id="kira-session-1")},
        ),
        adapters=SimpleNamespace(
            game_audio_listener=SimpleNamespace(isRunning=lambda: True)
        ),
    )
    return VisionBridgeAdapter(context), controller


def test_snapshot_reads_real_eye_mode_and_monitor_state():
    adapter, _controller = _adapter()
    snapshot = adapter.snapshot()
    assert snapshot["eye_mode_enabled"] is False
    assert snapshot["profile"] == "competitive_safe"
    assert snapshot["monitor_id"] == "display-1"
    assert snapshot["capture_enabled"] is True
    assert snapshot["game_audio_active"] is True
    assert snapshot["monitors"] == [{"id": "display-1", "name": "Main", "primary": True}]


def test_vision_mutations_delegate_to_the_existing_controller():
    adapter, controller = _adapter()
    adapter.set_eye_enabled(True)
    adapter.set_profile("story")
    adapter.set_mode("quality")
    adapter.set_monitor("display-2")
    adapter.set_budget(2.5, 12)
    adapter.allow_window("exe", "game.exe")
    assert controller.enabled is True
    assert controller.profile == "story"
    assert controller.mode == "quality"
    assert controller.monitor == "display-2"
    assert controller.budget == (2.5, 12)
    assert controller.allow_rule == ("exe", "game.exe")


def test_vision_budget_and_allow_rules_are_bounded():
    adapter, _controller = _adapter()
    with pytest.raises(ValueError):
        adapter.set_budget(0.1, 12)
    with pytest.raises(ValueError):
        adapter.allow_window("url", "https://example.com")


def test_capture_attachment_returns_only_privacy_approved_jpeg_bytes():
    adapter, _controller = _adapter()
    result = adapter.capture_attachment()
    assert result["kind"] == "image"
    assert result["name"] == "screen-capture.jpg"
    assert base64.b64decode(result["b64"]) == b"jpeg-frame"


class _FakeSignal:
    def __init__(self):
        self.callbacks = []

    def connect(self, callback):
        self.callbacks.append(callback)

    def disconnect(self, callback):
        self.callbacks.remove(callback)

    def emit(self, *args):
        for callback in tuple(self.callbacks):
            callback(*args)


class _FakeGameAudioListener:
    def __init__(self):
        self.state = _FakeSignal()
        self.error = _FakeSignal()
        self.finished = _FakeSignal()
        self.running = True

    def isRunning(self):
        return self.running


def test_game_audio_listener_state_and_error_are_published_without_transcript_text():
    from kira.ui_bridge.events import BridgeEventHub

    adapter, _controller = _adapter()
    listener = _FakeGameAudioListener()
    adapter._context.adapters.game_audio_listener = listener
    hub = BridgeEventHub()
    received = []
    hub.subscribe(received.append)
    adapter.bind_event_hub(hub)

    listener.state.emit("transcribing")
    listener.error.emit("local recognizer unavailable")

    event_types = [item["event"]["event_type"] for item in received]
    assert "game_audio.state" in event_types
    assert "game_audio.error" in event_types
    state_payload = received[-2]["event"]["payload"]
    error_payload = received[-1]["event"]["payload"]
    assert received[-2]["event"]["character_id"] == "kira"
    assert received[-2]["event"]["session_id"] == "kira-session-1"
    assert received[-1]["event"]["character_id"] == "kira"
    assert received[-1]["event"]["session_id"] == "kira-session-1"
    assert state_payload["status"] == "transcribing"
    assert state_payload["permitted"] is True
    assert error_payload["status"] == "error"
    assert error_payload["error"] == "local recognizer unavailable"
    assert "transcript" not in error_payload
    hub.close()
