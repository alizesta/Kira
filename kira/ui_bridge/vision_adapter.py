"""Narrow Bridge adapter for the existing Eye Mode / Vision controller."""
from __future__ import annotations

import base64
from collections.abc import Mapping
from typing import Any


class VisionBridgeAdapter:
    """Expose explicit, bounded Vision actions without exposing Qt widgets to React."""

    def __init__(self, presentation_context: Any) -> None:
        self._context = presentation_context
        self._controller = presentation_context.controllers.require("attachments_vision")
        self._event_hub = None
        self._audio_listener = None
        self._audio_status = "inactive"
        self._audio_unsubscribes: list[Any] = []

    @staticmethod
    def _read(value: Any, name: str, default: Any = None) -> Any:
        if isinstance(value, Mapping):
            return value.get(name, default)
        return getattr(value, name, default)

    def bind_event_hub(self, event_hub: Any) -> None:
        """Publish the real Game Audio listener lifecycle without exporting captured audio."""
        self._event_hub = event_hub
        self._sync_game_audio_listener()

    def _detach_audio_signals(self) -> None:
        for unsubscribe in self._audio_unsubscribes:
            try:
                unsubscribe()
            except Exception:
                pass
        self._audio_unsubscribes.clear()

    def _event_scope(self) -> dict[str, str]:
        """Scope Game Audio lifecycle events to Kira's session, never other characters."""
        state = getattr(self._context, "state", None)
        sessions = getattr(state, "sessions", None)
        session = sessions.get("kira") if isinstance(sessions, Mapping) else None
        session_id = str(getattr(session, "session_id", "") or "")
        scope = {"character_id": "kira"}
        if session_id:
            scope["session_id"] = session_id
        return scope

    def _publish_audio_state(self, *, active: bool | None = None, error: str | None = None) -> None:
        hub = self._event_hub
        if hub is None:
            return
        context = self._context
        profile = str(getattr(context.state, "_game_mode_profile", "") or "")
        permissions = context.services.game_mode_application_service.permissions(profile)
        self._sync_game_audio_listener()
        listener = getattr(context.adapters, "game_audio_listener", None)
        is_running = getattr(listener, "isRunning", None)
        actual_active = bool(is_running()) if callable(is_running) else False
        payload = {
            "active": actual_active if active is None else bool(active),
            "eye_mode_enabled": bool(getattr(context.state, "_game_mode_enabled", False)),
            "profile": profile,
            "permitted": bool(permissions.get("game_audio_loopback", False)),
        }
        payload["status"] = self._audio_status
        if error:
            payload["error"] = str(error)[:512]
            self._audio_status = "error"
            payload["status"] = self._audio_status
            hub.publish("game_audio.error", payload, **self._event_scope())
        else:
            hub.publish("game_audio.state", payload, **self._event_scope())

    def _sync_game_audio_listener(self) -> None:
        listener = getattr(self._context.adapters, "game_audio_listener", None)
        if listener is self._audio_listener:
            return
        self._detach_audio_signals()
        self._audio_listener = listener
        if listener is None:
            self._audio_status = "inactive"
            self._publish_audio_state(active=False)
            return
        self._audio_status = "listening" if bool(getattr(listener, "isRunning", lambda: False)()) else "inactive"
        hub = self._event_hub
        if hub is not None:
            def on_error(message: str) -> None:
                self._publish_audio_state(error=message)

            def on_finished() -> None:
                self._audio_status = "stopped"
                self._publish_audio_state(active=False)

            def on_state(status: str) -> None:
                self._audio_status = str(status or "unknown")[:32]
                self._publish_audio_state()

            for signal_name, callback in (
                ("state", on_state),
                ("error", on_error),
                ("finished", on_finished),
            ):
                try:
                    self._audio_unsubscribes.append(
                        hub.attach_signal(listener, signal_name, callback)
                    )
                except (TypeError, RuntimeError):
                    continue
        self._publish_audio_state()


    def snapshot(self) -> dict[str, Any]:
        self._sync_game_audio_listener()
        context = self._context
        settings = context.services.settings
        controller = self._controller
        privacy = self._read(
            context.services.vision_application_service,
            "desktop_capture_application_service",
        )
        monitors = []
        for monitor in controller._capture_service().list_monitors():
            monitors.append({
                "id": str(self._read(monitor, "id", "") or ""),
                "name": str(self._read(monitor, "name", "") or ""),
                "primary": bool(self._read(monitor, "primary", False)),
            })
        interval_seconds, frames_per_minute = controller._live_budget_values()
        profile = str(getattr(context.state, "_game_mode_profile", "") or "")
        permissions = context.services.game_mode_application_service.permissions(profile)
        listener = getattr(context.adapters, "game_audio_listener", None)
        is_running = getattr(listener, "isRunning", None)
        game_audio_active = bool(is_running()) if callable(is_running) else False
        return {
            "eye_mode_enabled": bool(getattr(context.state, "_game_mode_enabled", False)),
            "profile": profile,
            "vision_mode": str(settings.get("vision_mode") or "smart"),
            "monitor_id": str(
                self._read(privacy, "selected_monitor_id", None)
                or settings.get("desktop_vision_monitor_id")
                or ""
            ),
            "capture_enabled": bool(self._read(privacy, "enabled", False)),
            "interval_seconds": float(interval_seconds),
            "frames_per_minute": int(frames_per_minute),
            "permissions": dict(permissions) if isinstance(permissions, Mapping) else {},
            "game_audio_active": game_audio_active,
            "game_audio_status": self._audio_status,
            "game_audio_permitted": bool(self._read(permissions, "game_audio_loopback", False)),
            "monitors": monitors,
        }

    def set_eye_enabled(self, enabled: bool) -> dict[str, Any]:
        self._controller.set_game_mode(bool(enabled))
        self._sync_game_audio_listener()
        return self.snapshot()

    def set_profile(self, profile: str) -> dict[str, Any]:
        self._controller.set_eye_mode_profile(str(profile))
        self._sync_game_audio_listener()
        return self.snapshot()

    def set_mode(self, mode: str) -> dict[str, Any]:
        self._controller.set_vision_mode(str(mode))
        return self.snapshot()

    def set_monitor(self, monitor_id: str) -> dict[str, Any]:
        if not self._controller.set_desktop_monitor(str(monitor_id or "")):
            raise ValueError("Selected monitor is no longer available")
        return self.snapshot()

    def set_budget(self, interval_seconds: float, frames_per_minute: int) -> dict[str, Any]:
        interval = float(interval_seconds)
        frames = int(frames_per_minute)
        if not 1.0 <= interval <= 60:
            raise ValueError("Vision frame interval must be between 1 and 60 seconds")
        if not 1 <= frames <= 60:
            raise ValueError("Vision frame budget must be between 1 and 60 frames per minute")
        self._controller.set_live_frame_budget(interval, frames)
        return self.snapshot()

    def allow_window(self, kind: str, value: str) -> dict[str, Any]:
        normalized_kind = str(kind or "").strip().lower()
        normalized_value = str(value or "").strip()
        if normalized_kind not in {"exe", "title", "path"}:
            raise ValueError("Allow rule kind must be exe, title, or path")
        if not normalized_value or len(normalized_value) > 512:
            raise ValueError("Allow rule value must contain 1 to 512 characters")
        if not self._controller.allow_desktop_window(normalized_kind, normalized_value):
            raise ValueError("Vision privacy policy rejected the allow rule")
        return self.snapshot()

    def capture_attachment(self) -> dict[str, Any]:
        """Capture only after an explicit click and through the existing privacy gate."""
        runtime = self._controller._vision_runtime()
        captured = runtime.snapshot_service.capture_explicit_window()
        if not captured.allowed:
            reason = str(getattr(captured, "reason", "") or "privacy policy blocked capture")
            raise PermissionError(reason)
        frame = captured.frame
        if frame is None or (callable(getattr(frame, "isNull", None)) and frame.isNull()):
            raise RuntimeError("No approved foreground-window frame was captured")
        maximum = int(getattr(
            self._context.services.chat_application_service,
            "max_image_bytes",
            15 * 1024 * 1024,
        ))
        encoded = b""
        for quality in (85, 75, 65, 55, 45, 35):
            encoded = runtime.frame_codec.encode_jpeg(frame, quality)
            if encoded and len(encoded) <= maximum:
                break
        if not encoded or len(encoded) > maximum:
            from PySide6.QtCore import Qt
            reduced = frame.scaled(1280, 720, Qt.KeepAspectRatio, Qt.SmoothTransformation)
            for quality in (55, 45, 35):
                encoded = runtime.frame_codec.encode_jpeg(reduced, quality)
                if encoded and len(encoded) <= maximum:
                    break
        if not encoded or len(encoded) > maximum:
            raise ValueError("Captured image exceeds the attachment size limit")
        return {
            "kind": "image",
            "name": "screen-capture.jpg",
            "b64": base64.b64encode(encoded).decode("ascii"),
            "size": len(encoded),
        }
