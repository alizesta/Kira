"""Toolkit-neutral contracts shared by the legacy Voice adapter and future UI Bridge.

These types intentionally have no dependency on Qt, sounddevice, or a concrete
voice engine. Device and engine objects cross the application boundary as
immutable snapshots.
"""
from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Callable, Mapping, Protocol, Sequence


@dataclass(frozen=True, slots=True)
class EndpointId:
    host_api: str = ""
    name: str = ""
    index: int | None = None

    @classmethod
    def from_value(cls, value: Any) -> "EndpointId":
        if isinstance(value, cls):
            return value
        if isinstance(value, dict):
            try:
                index = value.get("index")
                index = None if index is None or index == "" else int(index)
            except (TypeError, ValueError, OverflowError):
                index = None
            return cls(
                host_api=str(value.get("host_api") or value.get("hostapi") or "").strip(),
                name=str(value.get("name") or "").strip(),
                index=index,
            )
        raw = str(value or "").strip()
        if not raw:
            return cls()
        return cls(name=raw)

    @classmethod
    def legacy(cls, name: str) -> "EndpointId":
        return cls(name=str(name or "").strip())

    def stable_key(self) -> str:
        if self.index is None:
            return f"{self.host_api}|{self.name}"
        return f"{self.host_api}|{self.name}|{self.index}"


@dataclass(frozen=True, slots=True)
class DeviceStatus:
    endpoint: EndpointId
    direction: str
    label: str
    available: bool = True
    is_default: bool = False
    selected: bool = False
    setting_value: str = ""
    error_code: str = ""
    error_message: str = ""


@dataclass(frozen=True, slots=True)
class EngineStatus:
    engine_id: str
    name: str
    ready: bool
    state: str = "unavailable"
    initialized: bool = False
    error_code: str = ""
    error_message: str = ""
    capabilities: tuple[str, ...] = ()


@dataclass(frozen=True, slots=True)
class RouteState:
    route: str
    reason: str = ""


@dataclass(frozen=True, slots=True)
class VoiceError:
    code: str
    message: str
    recoverable: bool = False
    engine_id: str = ""


@dataclass(frozen=True, slots=True)
class Levels:
    input_rms: float = 0.0
    output_rms: float = 0.0
    capture_queue_depth: int = 0
    playback_queue_depth: int = 0
    dropped_frames: int = 0
    underruns: int = 0
    captured_frames: int = 0
    played_frames: int = 0


@dataclass(frozen=True, slots=True)
class VoiceEvent:
    """Event names intentionally mirror RuntimeEvent variant names where possible."""

    type: str
    details: dict[str, Any] = field(default_factory=dict)
    timestamp: float = 0.0


class VoiceBackend(Protocol):
    """Page-facing Voice facade; UI code exchanges commands and typed events only."""

    def start(self) -> Any: ...
    def stop(self) -> Any: ...
    def start_capture(self) -> bool: ...
    def stop_capture(self) -> bool: ...
    def release_output_for_live_route(self) -> bool: ...
    def run_controller_command(
        self, operation: str, action: Callable[[], Any], **details: Any
    ) -> Any: ...
    def list_devices(self, direction: str | None = None) -> list[DeviceStatus]: ...
    def select_devices(
        self,
        input_device: EndpointId | str | None = None,
        output_device: EndpointId | str | None = None,
    ) -> list[DeviceStatus]: ...
    def engine_catalog(self) -> list[EngineStatus]: ...
    def engine_status(self, engine_id: str) -> EngineStatus: ...
    def set_route(self, route: str, reason: str = "") -> RouteState: ...
    def record_route_state(self, route: str, reason: str = "") -> RouteState: ...
    def update_settings(self, values: dict[str, Any], *, persist: bool = False) -> dict[str, Any]: ...
    def speak(self, text: str, *, character_id: str | None = None, emotion: Any = None) -> Any: ...
    def speak_test(self, text: str, *, character_id: str | None = None) -> Any: ...
    def stream_reset(self, character_id: str | None = None) -> Any: ...
    def stream_text(self, text: str, final: bool = False, *, character_id: str | None = None) -> Any: ...
    def stream_end(self) -> Any: ...
    def set_character_profile(self, character_id: str, profile: dict[str, Any]) -> Any: ...
    def settings_snapshot(self) -> dict[str, Any]: ...
    def apply_settings_snapshot(self, payload: Mapping[str, Any], *, persist: bool = False) -> dict[str, Any]: ...
    def play_file(self, path: str) -> Any: ...
    def transcribe_file(self, path: str) -> str: ...
    def start_mic_test(self) -> bool: ...
    def stop_mic_test(self) -> bool: ...
    def interrupt(self) -> bool: ...
    def drain_events(self, limit: int = 128) -> list[VoiceEvent]: ...
    def poll_levels(self) -> Levels: ...
    def diagnostics(self) -> dict[str, Any]: ...
    def dispose(self) -> bool: ...
