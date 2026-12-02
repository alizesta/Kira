"""Deterministic, hardware-free VoiceBackend implementation for tests and previews."""
from __future__ import annotations

from collections import deque
from collections.abc import Mapping
import time
from typing import Any, Callable

from .contracts import (
    DeviceStatus,
    EndpointId,
    EngineStatus,
    Levels,
    RouteState,
    VoiceEvent,
)
from .settings_map import apply_voice_settings


class FakeVoiceBackend:
    """In-memory VoiceBackend with the same commands/events as the production facade."""

    def __init__(
        self,
        *,
        devices: list[DeviceStatus] | None = None,
        engines: list[EngineStatus] | None = None,
        settings: dict[str, Any] | None = None,
        transcript: str = "Fake transcript",
        levels: Levels | None = None,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self.settings = settings if isinstance(settings, dict) else {}
        self.devices = list(devices) if devices is not None else [
            DeviceStatus(EndpointId("Fake", "Fake Microphone", 0), "input", "Fake Microphone",
                         is_default=True, selected=True, setting_value="fake:mic"),
            DeviceStatus(EndpointId("Fake", "Fake Speakers", 1), "output", "Fake Speakers",
                         is_default=True, selected=True, setting_value="Fake Speakers"),
        ]
        self.engines = list(engines) if engines is not None else [
            EngineStatus("shenava", "Shenava (fake)", True, "ready", True, capabilities=("offline",)),
            EngineStatus("piper", "Piper (fake)", True, "ready", True, capabilities=("tts",)),
            EngineStatus("gemini_live", "Gemini Live (fake)", False, "available",
                         capabilities=("duplex_audio", "transcription")),
        ]
        self._route = RouteState("local")
        self._events: deque[VoiceEvent] = deque()
        self._clock = clock
        self._transcript = str(transcript)
        self._levels = levels or Levels()
        self._mic_running = False
        self._disposed = False
        self.spoken: list[tuple[str, str | None]] = []
        self.played_files: list[str] = []
        self.transcribed_files: list[str] = []

    def _emit(self, event_type: str, **details: Any) -> None:
        self._events.append(VoiceEvent(event_type, dict(details), float(self._clock())))

    def list_devices(self, direction: str | None = None) -> list[DeviceStatus]:
        key = str(direction or "").strip().casefold()
        if key not in {"", "input", "output"}:
            raise ValueError("direction must be 'input', 'output', or None")
        return [item for item in self.devices if not key or item.direction == key]

    def select_devices(
        self,
        input_device: EndpointId | str | None = None,
        output_device: EndpointId | str | None = None,
    ) -> list[DeviceStatus]:
        updates: list[DeviceStatus] = []
        for direction, value in (("input", input_device), ("output", output_device)):
            if value is None:
                continue
            match = next(
                (
                    item for item in self.devices
                    if item.direction == direction and (
                        item.endpoint == value
                        or item.setting_value == str(value)
                        or item.endpoint.name == str(value)
                    )
                ),
                None,
            )
            if match is None:
                raise ValueError(f"Unknown fake {direction} device: {value}")
            selected = DeviceStatus(
                endpoint=match.endpoint, direction=match.direction, label=match.label,
                available=match.available, is_default=match.is_default, selected=True,
                setting_value=match.setting_value, error_code=match.error_code,
                error_message=match.error_message,
            )
            self.devices = [
                DeviceStatus(
                    endpoint=item.endpoint, direction=item.direction, label=item.label,
                    available=item.available, is_default=item.is_default,
                    selected=(item is match), setting_value=item.setting_value,
                    error_code=item.error_code, error_message=item.error_message,
                ) if item.direction == direction else item
                for item in self.devices
            ]
            setting_key = "mic_device" if direction == "input" else "output_device"
            self.settings[setting_key] = match.setting_value
            updates.append(selected)
            self._emit("DeviceSelected", input=direction == "input", device_id=match.setting_value)
        return self.list_devices()

    def engine_catalog(self) -> list[EngineStatus]:
        return list(self.engines)

    def engine_status(self, engine_id: str) -> EngineStatus:
        for engine in self.engines:
            if engine.engine_id == str(engine_id):
                return engine
        return EngineStatus(str(engine_id), str(engine_id), False, "unavailable",
                            error_code="unsupported_engine", error_message="Unknown fake engine")

    def set_route(self, route: str, reason: str = "") -> RouteState:
        key = str(route or "").strip().casefold()
        if key not in {"local", "gemini_live"}:
            raise ValueError("route must be 'local' or 'gemini_live'")
        self._route = RouteState(key, str(reason or ""))
        self.settings["voice_engine"] = key
        self._emit("RouteChanged", route=key, reason=self._route.reason)
        return self._route

    def update_settings(self, values: dict[str, Any], *, persist: bool = False) -> dict[str, Any]:
        before_profiles = self.settings.get("character_tts_profiles")
        apply_voice_settings(self.settings, values)
        if self.settings.get("character_tts_profiles") is not before_profiles:
            raise RuntimeError("character_tts_profiles must remain untouched")
        self._emit("SettingsChanged", keys=sorted(values))
        return dict(self.settings)

    def speak_test(self, text: str, *, character_id: str | None = None) -> bool:
        value = str(text or "").strip()
        if not value:
            raise ValueError("test speech text must not be empty")
        self.spoken.append((value, character_id))
        self._emit("PlaybackStarted", turn_epoch=0)
        self._emit("PlaybackFinished", turn_epoch=0)
        return True

    def play_file(self, path: str) -> bool:
        value = str(path or "").strip()
        if not value:
            raise ValueError("audio file path must not be empty")
        self.played_files.append(value)
        return True

    def transcribe_file(self, path: str) -> str:
        value = str(path or "").strip()
        if not value:
            raise ValueError("audio file path must not be empty")
        self.transcribed_files.append(value)
        self._emit("TranscriptFinal", turn_epoch=0, role="user", text=self._transcript)
        return self._transcript

    def start_mic_test(self) -> bool:
        if self._disposed:
            return False
        self._mic_running = True
        self._emit("Started")
        self._emit("StateChanged", state="listening")
        return True

    def stop_mic_test(self) -> bool:
        if not self._mic_running:
            return False
        self._mic_running = False
        self._emit("Stopped")
        return True

    def interrupt(self) -> bool:
        self._emit("PlaybackInterrupted", turn_epoch=0)
        return True

    def drain_events(self, limit: int = 128) -> list[VoiceEvent]:
        try:
            maximum = max(0, min(4096, int(limit)))
        except (TypeError, ValueError, OverflowError):
            maximum = 128
        result = []
        while self._events and len(result) < maximum:
            result.append(self._events.popleft())
        return result

    def poll_levels(self) -> Levels:
        return self._levels

    def diagnostics(self) -> dict[str, Any]:
        return {
            "route": {"route": self._route.route, "reason": self._route.reason},
            "selected_devices": {
                "input": self.settings.get("mic_device", ""),
                "output": self.settings.get("output_device", ""),
            },
            "mic_test_running": self._mic_running,
            "engine_count": len(self.engines),
        }

    def dispose(self) -> bool:
        self.stop_mic_test()
        self._disposed = True
        return True
