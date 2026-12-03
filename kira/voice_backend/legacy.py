"""Legacy VoiceBackend adapter over Kira's current application services.

Importing this module does not load Qt or audio hardware libraries. Output
enumeration and the default microphone-test Listener are resolved lazily; callers
may inject providers for deterministic UI previews and owner tests.
"""
from __future__ import annotations

from collections.abc import Callable, Mapping
import logging
import queue
import time
from typing import Any

from .contracts import (
    DeviceStatus,
    EndpointId,
    EngineStatus,
    Levels,
    RouteState,
    VoiceError,
    VoiceEvent,
)
from .native_flags import NativeFlagResolver, resolve_native_flags
from .settings_map import VOICE_SETTING_KEYS, apply_voice_settings
from .settings_map import CHARACTER_TTS_PROFILES_KEY
from .routing import (
    apply_versioned_voice_settings,
    resolve_voice_route,
    versioned_voice_settings_snapshot,
)


_LOGGER = logging.getLogger(__name__)


def _connect_signal(
    owner: Any,
    name: str,
    callback: Callable[..., Any],
    connections: list[tuple[Any, Callable[..., Any]]] | None = None,
) -> bool:
    signal = getattr(owner, name, None)
    connect = getattr(signal, "connect", None)
    if not callable(connect):
        return False
    try:
        connect(callback)
        if connections is not None:
            connections.append((signal, callback))
        return True
    except (RuntimeError, TypeError):
        return False


def _disconnect_connections(connections: list[tuple[Any, Callable[..., Any]]]) -> None:
    while connections:
        signal, callback = connections.pop()
        disconnect = getattr(signal, "disconnect", None)
        if callable(disconnect):
            try:
                disconnect(callback)
            except (RuntimeError, TypeError):
                pass


class LegacyVoiceBackend:
    """Expose the current Python/Qt Voice implementation behind a typed contract.

    Args:
        voice_service: Existing VoiceApplicationService instance.
        settings: The shared legacy settings dictionary.
        input_devices_provider: Optional callable returning sounddevice-compatible
            input endpoint dictionaries. Defaults to sounddevice enumeration.
        output_devices_provider: Shell callback returning Qt output endpoint
            objects/dictionaries; kept injected to avoid importing Qt here.
        listener_factory: Shell callback constructing the existing Listener.
        route_setter: Optional runtime callback that starts/stops a route. Without
            it set_route updates the persisted selection only, not a live session.
        mic_test callbacks: Optional shell-owned start/stop hooks for the existing
            STT test screen.
    """

    def __init__(
        self,
        voice_service: Any,
        settings: dict[str, Any],
        *,
        input_devices_provider: Callable[[], Any] | None = None,
        output_devices_provider: Callable[[], Any] | None = None,
        listener_factory: Callable[[dict[str, Any]], Any] | None = None,
        route_getter: Callable[[], Any] | None = None,
        route_setter: Callable[[str, str], Any] | None = None,
        mic_test_start: Callable[[], Any] | None = None,
        mic_test_stop: Callable[[], Any] | None = None,
        interrupt_callback: Callable[[], Any] | None = None,
        levels_provider: Callable[[], Any] | None = None,
        diagnostics_provider: Callable[[], Any] | None = None,
        persist: Callable[[dict[str, Any]], Any] | None = None,
        native_flags: NativeFlagResolver | None = None,
        clock: Callable[[], float] = time.time,
    ) -> None:
        if voice_service is None:
            raise TypeError("voice_service is required")
        if not isinstance(settings, dict):
            raise TypeError("settings must be a mutable dictionary")
        self.voice_service = voice_service
        self.settings = settings
        self.asr_manager = getattr(voice_service, "asr_manager", None)
        self.input_devices_provider = input_devices_provider
        self.output_devices_provider = output_devices_provider
        self.listener_factory = listener_factory
        self.route_getter = route_getter
        self.route_setter = route_setter
        self.mic_test_start_callback = mic_test_start
        self.mic_test_stop_callback = mic_test_stop
        self.interrupt_callback = interrupt_callback
        self.levels_provider = levels_provider
        self.diagnostics_provider = diagnostics_provider
        self.persist = persist
        self.native_flags = native_flags or resolve_native_flags()
        if self.asr_manager is not None:
            configure = getattr(self.asr_manager, "set_settings", None)
            if callable(configure):
                configure(settings)
        self._clock = clock
        self._events: queue.Queue[VoiceEvent] = queue.Queue(maxsize=2048)
        self._speaker_connections: list[tuple[Any, Callable[..., Any]]] = []
        self._listener_connections: list[tuple[Any, Callable[..., Any]]] = []
        self._mic_test_listener = None
        self._last_levels = Levels()
        self._disposed = False
        self._connect_speaker_events()

    def publish_event(self, event_type: str, **details: Any) -> None:
        """Publish an application-owned event through the typed Voice event stream."""
        name = str(event_type or "").strip()
        if not name or len(name) > 80:
            raise ValueError("Voice event type must contain 1 to 80 characters")
        self._emit(name, **details)

    def _emit(self, event_type: str, **details: Any) -> None:
        event = VoiceEvent(event_type, dict(details), float(self._clock()))
        try:
            self._events.put_nowait(event)
        except queue.Full:
            try:
                self._events.get_nowait()
            except queue.Empty:
                pass
            try:
                self._events.put_nowait(event)
            except queue.Full:
                _LOGGER.debug("Voice event queue remained full; dropped %s", event_type)
        except Exception:
            _LOGGER.debug("Could not enqueue Voice event %s", event_type, exc_info=True)

    def run_controller_command(
        self, operation: str, action: Callable[[], Any], **details: Any
    ) -> Any:
        """Run one shell-owned transition and publish typed command lifecycle events."""
        name = str(operation or "").strip().casefold()
        if not name or len(name) > 64:
            raise ValueError("controller command name must contain 1 to 64 characters")
        if not callable(action):
            raise TypeError("controller command action must be callable")
        if self._disposed:
            raise RuntimeError("Voice backend has been disposed")
        context = {
            str(key): value
            for key, value in details.items()
            if key not in {"operation", "code", "message"}
            and isinstance(value, (str, int, float, bool))
        }
        self._emit("CommandStarted", operation=name, **context)
        try:
            result = action()
        except Exception as exc:
            self._emit(
                "Error",
                operation=name,
                code="controller_command_failed",
                message=f"{type(exc).__name__}: {exc}",
                **context,
            )
            raise
        self._emit("CommandCompleted", operation=name, **context)
        return result

    def _connect_speaker_events(self) -> None:
        speaker = getattr(self.voice_service, "speaker", None)
        epoch = lambda: max(0, int(getattr(speaker, "_gen", 0) or 0))
        _connect_signal(speaker, "started", lambda: self._emit("PlaybackStarted", turn_epoch=epoch()), self._speaker_connections)
        _connect_signal(speaker, "finished", lambda: self._emit("PlaybackFinished", turn_epoch=epoch()), self._speaker_connections)
        _connect_signal(speaker, "cancelled", lambda: self._emit("PlaybackInterrupted", turn_epoch=epoch()), self._speaker_connections)
        _connect_signal(speaker, "level", self._on_speaker_level, self._speaker_connections)
        _connect_signal(speaker, "error", lambda message: self._emit(
            "Error", operation="tts", code="tts_failed", message=str(message)
        ), self._speaker_connections)

    def _on_speaker_level(self, value: Any) -> None:
        try:
            level = max(0.0, min(1.0, float(value)))
        except (TypeError, ValueError, OverflowError):
            level = 0.0
        self._last_levels = Levels(
            input_rms=self._last_levels.input_rms,
            output_rms=level,
            capture_queue_depth=self._last_levels.capture_queue_depth,
            playback_queue_depth=self._last_levels.playback_queue_depth,
            dropped_frames=self._last_levels.dropped_frames,
            underruns=self._last_levels.underruns,
            captured_frames=self._last_levels.captured_frames,
            played_frames=self._last_levels.played_frames,
        )
        self._emit(
            "MetricsSnapshot",
            captured_frames=self._last_levels.captured_frames,
            played_frames=self._last_levels.played_frames,
            dropped_frames=self._last_levels.dropped_frames,
            underruns=self._last_levels.underruns,
            output_rms=level,
        )

    @staticmethod
    def _endpoint_from_input_entry(item: Mapping[str, Any]) -> EndpointId:
        try:
            index = int(item.get("index")) if item.get("index") is not None else None
        except (TypeError, ValueError, OverflowError):
            index = None
        return EndpointId(
            host_api=str(item.get("hostapi") or item.get("host_api") or "").strip(),
            name=str(item.get("name") or item.get("label") or "").strip(),
            index=index,
        )

    @staticmethod
    def _endpoint_from_output_entry(item: Any) -> tuple[EndpointId, str, bool]:
        if isinstance(item, Mapping):
            endpoint = EndpointId.from_value(item.get("endpoint") or item)
            label = str(item.get("label") or item.get("name") or endpoint.name).strip()
            is_default = bool(item.get("is_default") or item.get("isDefault"))
            return endpoint, label, is_default
        description = getattr(item, "description", None)
        try:
            name = str(description() if callable(description) else description or "").strip()
        except RuntimeError:
            name = ""
        device_id = getattr(item, "id", None)
        if callable(device_id):
            try:
                device_id = device_id()
            except RuntimeError:
                device_id = None
        endpoint = EndpointId(name=str(device_id or name).strip(), host_api="Qt")
        return endpoint, name or endpoint.name, False

    def _input_entries(self) -> list[dict[str, Any]]:
        if callable(self.input_devices_provider):
            supplied = self.input_devices_provider()
            return [dict(item) for item in supplied or () if isinstance(item, Mapping)]
        try:
            import sounddevice as sd
            from ..audio_devices import input_device_entries
            entries = input_device_entries(sd)
            try:
                default_input = int(sd.default.device[0])
            except (AttributeError, IndexError, TypeError, ValueError):
                default_input = -1
            for entry in entries:
                entry["is_default"] = int(entry.get("index", -2)) == default_input
            return entries
        except (ImportError, OSError, RuntimeError) as exc:
            self._emit("Error", operation="enumerate_input_devices", code="input_devices_unavailable", message=str(exc))
            return []

    def _output_entries(self) -> list[Any]:
        if callable(self.output_devices_provider):
            try:
                return list(self.output_devices_provider() or ())
            except Exception as exc:
                self._emit("Error", operation="enumerate_output_devices", code="output_devices_unavailable", message=str(exc))
                return []
        try:
            from PySide6.QtMultimedia import QMediaDevices

            devices = list(QMediaDevices.audioOutputs())
            default_device = QMediaDevices.defaultAudioOutput()
            default_id = default_device.id()
            result = []
            for device in devices:
                raw_id = device.id()
                endpoint_name = raw_id.decode(errors="replace") if isinstance(raw_id, bytes) else str(raw_id)
                result.append({
                    "endpoint": {"host_api": "Qt", "name": endpoint_name},
                    "name": device.description(),
                    "label": device.description(),
                    "is_default": raw_id == default_id,
                })
            return result
        except (ImportError, OSError, RuntimeError, AttributeError):
            return []

    def list_devices(self, direction: str | None = None) -> list[DeviceStatus]:
        """Enumerate input and output endpoints without importing Qt."""
        selected_input = str(self.settings.get("mic_device") or "")
        selected_output = str(self.settings.get("output_device") or "")
        normalized = str(direction or "").strip().casefold()
        if normalized not in {"", "input", "output"}:
            raise ValueError("direction must be 'input', 'output', or None")
        result: list[DeviceStatus] = []
        if normalized in {"", "input"}:
            input_entries = self._input_entries()
            has_default_input = any(bool(entry.get("is_default")) for entry in input_entries)
            for index, entry in enumerate(input_entries):
                endpoint = self._endpoint_from_input_entry(entry)
                token = str(entry.get("value") or endpoint.stable_key())
                is_default = bool(entry.get("is_default")) or (not has_default_input and index == 0)
                result.append(DeviceStatus(
                    endpoint=endpoint,
                    direction="input",
                    label=str(entry.get("label") or endpoint.name),
                    available=True,
                    is_default=is_default,
                    selected=bool(
                        (selected_input and selected_input in {token, endpoint.name, endpoint.stable_key()})
                        or (not selected_input and is_default)
                    ),
                    setting_value=token,
                ))
        if normalized in {"", "output"}:
            output_entries = self._output_entries()
            has_default_output = any(
                bool(item.get("is_default") or item.get("isDefault"))
                for item in output_entries if isinstance(item, Mapping)
            )
            for index, item in enumerate(output_entries):
                endpoint, label, is_default = self._endpoint_from_output_entry(item)
                is_default = is_default or (not has_default_output and index == 0)
                result.append(DeviceStatus(
                    endpoint=endpoint,
                    direction="output",
                    label=label,
                    available=bool(label),
                    is_default=is_default,
                    selected=bool(
                        (selected_output and selected_output in {endpoint.name, endpoint.stable_key(), label})
                        or (not selected_output and is_default)
                    ),
                    setting_value=label or endpoint.name,
                ))
        return result

    def _device_setting_value(
        self, value: EndpointId | str | None, direction: str
    ) -> str:
        if value is None:
            return ""
        if isinstance(value, EndpointId):
            for device in self.list_devices(direction):
                if device.endpoint == value and device.setting_value:
                    return device.setting_value
            return value.name if direction == "output" else value.stable_key()
        return str(value).strip()

    def select_devices(
        self,
        input_device: EndpointId | str | None = None,
        output_device: EndpointId | str | None = None,
    ) -> list[DeviceStatus]:
        updates: dict[str, Any] = {}
        if input_device is not None:
            updates["mic_device"] = self._device_setting_value(input_device, "input")
        if output_device is not None:
            updates["output_device"] = self._device_setting_value(output_device, "output")
        self.update_settings(updates)
        if input_device is not None:
            self._emit("DeviceSelected", input=True, device_id=self.settings.get("mic_device", ""))
        if output_device is not None:
            self._emit("DeviceSelected", input=False, device_id=self.settings.get("output_device", ""))
        return self.list_devices()

    def engine_catalog(self) -> list[EngineStatus]:
        result: list[EngineStatus] = []
        manager = self.asr_manager
        if manager is not None:
            try:
                selected_asr = str(self.settings.get("local_voice_asr_backend") or "shenava").strip().lower()
                for item in manager.catalog(self.settings):
                    engine_id = str(item.get("id") or "")
                    if engine_id == selected_asr:
                        result.append(self.engine_status(engine_id))
                    else:
                        result.append(EngineStatus(
                            engine_id=engine_id,
                            name=str(item.get("label") or item.get("name") or engine_id),
                            ready=False,
                            state="available",
                            capabilities=tuple(sorted(str(value) for value in item.get("capabilities") or ())),
                        ))
            except Exception as exc:
                result.append(EngineStatus(
                    "asr", "ASR", False, "failed", error_code="catalog_failed",
                    error_message=f"{type(exc).__name__}: {exc}",
                ))
        bridge = getattr(self.voice_service, "tts_bridge", None)
        backends = getattr(bridge, "backends", {})
        if isinstance(backends, Mapping):
            for engine_id, backend in backends.items():
                try:
                    speakers = backend.get_speakers()
                    ready = bool(speakers) or str(engine_id) == "gemini_cloud"
                    reason = ""
                except Exception as exc:
                    ready, reason = False, f"{type(exc).__name__}: {exc}"
                result.append(EngineStatus(
                    engine_id=str(engine_id),
                    name=str(engine_id).replace("_", " ").title(),
                    ready=ready,
                    state="available" if ready else "unavailable",
                    error_code="" if ready else "backend_unavailable",
                    error_message=reason,
                    capabilities=("tts",),
                ))
        result.append(EngineStatus(
            engine_id="gemini_live",
            name="Gemini Live",
            ready=self.route_state().route == "gemini_live",
            state="active" if self.route_state().route == "gemini_live" else "available",
            capabilities=("duplex_audio", "transcription", "video"),
        ))
        for component, flag in self.native_flags.resolve_all(self.settings).items():
            result.append(EngineStatus(
                engine_id=f"native:{component}",
                name=f"Native {component.replace('_', ' ').title()}",
                ready=flag.effective,
                state="ready" if flag.effective else ("unavailable" if flag.enabled else "disabled"),
                error_code="" if flag.effective or not flag.enabled else "native_component_unavailable",
                error_message=flag.reason,
                capabilities=("native",),
            ))
        return result

    def engine_status(self, engine_id: str) -> EngineStatus:
        key = str(engine_id or "").strip().casefold()
        selected_asr = str(self.settings.get("local_voice_asr_backend") or "shenava").strip().lower()
        if key in {"asr", "shenava", selected_asr} and self.asr_manager is not None:
            try:
                state = self.asr_manager.discover(self.settings)
                return EngineStatus(
                    engine_id=str(state.get("engine_id") or key),
                    name=str(state.get("engine_name") or key),
                    ready=bool(state.get("ready")),
                    state=str(state.get("state") or "unavailable"),
                    initialized=bool(state.get("initialized")),
                    error_code=str(state.get("error_code") or ""),
                    error_message=str(state.get("error_message") or ""),
                    capabilities=tuple(sorted(str(v) for v in state.get("capabilities") or ())),
                )
            except Exception as exc:
                return EngineStatus(key, key, False, "failed", error_code="status_failed",
                                    error_message=f"{type(exc).__name__}: {exc}")
        bridge = getattr(self.voice_service, "tts_bridge", None)
        backends = getattr(bridge, "backends", {})
        if key in backends:
            try:
                speakers = backends[key].get_speakers()
                ready = bool(speakers) or key == "gemini_cloud"
                return EngineStatus(key, key.replace("_", " ").title(), ready,
                                    "available" if ready else "unavailable",
                                    capabilities=("tts",))
            except Exception as exc:
                return EngineStatus(key, key, False, "failed",
                                    error_code="backend_unavailable",
                                    error_message=f"{type(exc).__name__}: {exc}")
        if key == "gemini_live":
            state = self.route_state()
            return EngineStatus(key, "Gemini Live", state.route == key,
                                "active" if state.route == key else "available",
                                capabilities=("duplex_audio", "transcription", "video"))
        native_key = key.removeprefix("native:")
        if native_key in {"asr", "tts", "voice_text", "local_voice", "gemini_live_audio", "gemini_live_transport"}:
            flag = self.native_flags.resolve(native_key, self.settings)
            return EngineStatus(
                engine_id=f"native:{native_key}",
                name=f"Native {native_key.replace('_', ' ').title()}",
                ready=flag.effective,
                state="ready" if flag.effective else ("unavailable" if flag.enabled else "disabled"),
                error_code="" if flag.effective or not flag.enabled else "native_component_unavailable",
                error_message=flag.reason,
                capabilities=("native",),
            )
        return EngineStatus(key, key or "Unknown", False, "unavailable",
                            error_code="unsupported_engine",
                            error_message="Voice engine is not registered")

    def route_state(self) -> RouteState:
        if callable(self.route_getter):
            try:
                current = self.route_getter()
                if isinstance(current, RouteState):
                    return current
                if isinstance(current, Mapping):
                    return RouteState(str(current.get("route") or "local"),
                                      str(current.get("reason") or ""))
                if current is not None:
                    return RouteState(str(current), "")
            except Exception as exc:
                return RouteState(str(self.settings.get("voice_engine") or "local"),
                                  f"route state unavailable: {type(exc).__name__}: {exc}")
        return RouteState(str(self.settings.get("voice_engine") or "local"))

    def record_route_state(self, route: str, reason: str = "") -> RouteState:
        """Record a route already activated by the application controller."""
        selected = str(route or "").strip().casefold()
        if selected not in {"local", "gemini_live"}:
            raise ValueError("route must be 'local' or 'gemini_live'")
        state = RouteState(selected, str(reason or ""))
        self.update_settings({"voice_engine": selected})
        self._emit("RouteChanged", route=state.route, reason=state.reason)
        return state

    def set_route(self, route: str, reason: str = "") -> RouteState:
        selected = str(route or "").strip().casefold()
        if selected not in {"local", "gemini_live"}:
            raise ValueError("route must be 'local' or 'gemini_live'")
        if callable(self.route_setter):
            try:
                result = self.route_setter(selected, str(reason or ""))
            except Exception as exc:
                if selected != "gemini_live":
                    self._emit("Error", operation="set_route", code="route_switch_failed",
                               message=f"{type(exc).__name__}: {exc}")
                    raise
                local_ready = self.voice_service is not None and getattr(self.voice_service, "speaker", None) is not None
                try:
                    decision = resolve_voice_route(
                        selected,
                        local_ready=local_ready,
                        gemini_live_ready=False,
                        allow_local_fallback=bool(self.settings.get("voice_local_fallback", False)),
                    )
                except (RuntimeError, ValueError) as policy_error:
                    self._emit("Error", operation="set_route", code="route_unavailable",
                               message=str(policy_error))
                    raise policy_error from exc
                fallback_reason = f"{decision.fallback_reason}: {type(exc).__name__}: {exc}"
                try:
                    fallback_result = self.route_setter(decision.active, fallback_reason)
                except Exception as fallback_error:
                    self._emit("Error", operation="set_route", code="local_fallback_failed",
                               message=f"{type(fallback_error).__name__}: {fallback_error}")
                    raise RuntimeError("Gemini Live failed and Local fallback could not start") from fallback_error
                if isinstance(fallback_result, RouteState):
                    state = fallback_result
                elif isinstance(fallback_result, Mapping):
                    state = RouteState(str(fallback_result.get("route") or decision.active),
                                       str(fallback_result.get("reason") or fallback_reason))
                else:
                    state = RouteState(decision.active, fallback_reason)
                self._emit("RouteFallback", requested=selected, active=state.route,
                           reason=state.reason)
            else:
                if isinstance(result, RouteState):
                    state = result
                elif isinstance(result, Mapping):
                    state = RouteState(str(result.get("route") or selected),
                                       str(result.get("reason") or reason))
                else:
                    state = RouteState(selected, str(reason or ""))
        else:
            state = RouteState(selected, str(reason or ""))
        self.update_settings({"voice_engine": state.route})
        self._emit("RouteChanged", route=state.route, reason=state.reason)
        return state

    def settings_snapshot(self) -> dict[str, Any]:
        """Return the versioned bridge snapshot without mutating legacy settings."""
        return versioned_voice_settings_snapshot(self.settings)

    def apply_settings_snapshot(
        self, payload: Mapping[str, Any], *, persist: bool = False
    ) -> dict[str, Any]:
        """Apply a validated v1 snapshot while preserving non-Voice settings and profiles."""
        values = apply_versioned_voice_settings({}, payload)
        return self.update_settings(values, persist=persist)

    def update_settings(self, values: dict[str, Any], *, persist: bool = False) -> dict[str, Any]:
        before_profiles = self.settings.get(CHARACTER_TTS_PROFILES_KEY)
        apply_voice_settings(self.settings, values)
        # Reassigning the same shared mapping lets the existing app service refresh
        # TTS routing without replacing character-specific profile data.
        try:
            self.voice_service.settings = self.settings
        except (AttributeError, TypeError):
            pass
        if self.asr_manager is not None:
            configure = getattr(self.asr_manager, "set_settings", None)
            if callable(configure):
                configure(self.settings)
        if before_profiles is not self.settings.get(CHARACTER_TTS_PROFILES_KEY):
            raise RuntimeError("character_tts_profiles must remain untouched by Voice settings updates")
        if persist and callable(self.persist):
            self.persist(self.settings)
        self._emit("SettingsChanged", keys=sorted(key for key in values if key in VOICE_SETTING_KEYS))
        return dict(self.settings)

    def start_capture(self) -> bool:
        if self._disposed:
            return False
        start = getattr(self.voice_service, "start_recording", None)
        if not callable(start):
            raise RuntimeError("Voice recording lifecycle is unavailable")
        self.run_controller_command("capture_start", start)
        return True

    def stop_capture(self) -> bool:
        stop_recording = getattr(self.voice_service, "stop_recording", None)
        if not callable(stop_recording):
            return False
        self.run_controller_command("capture_stop", stop_recording)
        return True

    def start(self) -> bool:
        return self.start_capture()

    def stop(self) -> bool:
        stopped = self.stop_capture()
        return self.interrupt() or stopped

    def release_output_for_live_route(self) -> bool:
        """Release Local output before the exclusive Rust Live device owner starts."""
        release = getattr(self.voice_service, "release_output_for_live_route", None)
        if callable(release):
            self.run_controller_command("live_device_handoff_release", release, route="gemini_live")
            return True

        def release_legacy_output() -> None:
            stop_speaking = getattr(self.voice_service, "stop_speaking", None)
            if callable(stop_speaking):
                stop_speaking()
            speaker = getattr(self.voice_service, "speaker", None)
            close_native = getattr(speaker, "_close_native_tts", None)
            if callable(close_native):
                close_native()

        self.run_controller_command(
            "live_device_handoff_release", release_legacy_output, route="gemini_live"
        )
        return True

    def speak(self, text: str, *, character_id: str | None = None, emotion: Any = None) -> Any:
        value = str(text or "").strip()
        if not value:
            raise ValueError("speech text must not be empty")
        speak = getattr(self.voice_service, "speak", None)
        if not callable(speak):
            raise RuntimeError("Voice speech service is unavailable")
        return self.run_controller_command(
            "speak",
            lambda: speak(value, character_id=character_id, emotion=emotion),
            character_id=str(character_id or ""),
        )

    def speak_test(self, text: str, *, character_id: str | None = None) -> Any:
        value = str(text or "").strip()
        if not value:
            raise ValueError("test speech text must not be empty")
        self.speak(value, character_id=character_id)
        return True

    def stream_reset(self, character_id: str | None = None) -> Any:
        method = getattr(self.voice_service, "stream_reset", None)
        if not callable(method):
            raise RuntimeError("Voice streaming is unavailable")
        return self.run_controller_command(
            "stream_reset", lambda: method(character_id=character_id),
            character_id=str(character_id or ""),
        )

    def stream_text(
        self, text: str, final: bool = False, *, character_id: str | None = None
    ) -> Any:
        method = getattr(self.voice_service, "stream_text", None)
        if not callable(method):
            raise RuntimeError("Voice streaming is unavailable")
        return self.run_controller_command(
            "stream_text",
            lambda: method(text, final=final, character_id=character_id),
            character_id=str(character_id or ""),
            final=bool(final),
        )

    def stream_end(self) -> Any:
        method = getattr(self.voice_service, "stream_end", None)
        if not callable(method):
            raise RuntimeError("Voice streaming is unavailable")
        return self.run_controller_command("stream_end", method)

    def set_character_profile(self, character_id: str, profile: dict[str, Any]) -> Any:
        method = getattr(self.voice_service, "set_character_tts_profile", None)
        if not callable(method):
            raise RuntimeError("Character TTS profiles are unavailable")
        return self.run_controller_command(
            "set_character_profile", lambda: method(character_id, profile),
            character_id=str(character_id),
        )

    def play_file(self, path: str) -> Any:
        value = str(path or "").strip()
        if not value:
            raise ValueError("audio file path must not be empty")
        self.run_controller_command("play_file", lambda: self.voice_service.play_file(value))
        return True

    def transcribe_file(self, path: str) -> str:
        if self.asr_manager is None:
            raise RuntimeError("ASR manager is unavailable")
        try:
            result = self.run_controller_command(
                "transcribe_file",
                lambda: self.asr_manager.transcribe_file(str(path), self.settings),
            )
        except Exception as exc:
            error = VoiceError(
                code=str(getattr(exc, "code", "asr_failed")),
                message=str(exc),
                recoverable=str(getattr(exc, "code", "")) not in {"unsupported_engine", "model_missing"},
                engine_id=str(getattr(exc, "engine_id", "")),
            )
            self._emit("AsrError", turn_epoch=0, code=error.code, message=error.message)
            raise
        self._emit("TranscriptFinal", turn_epoch=0, role="user", text=str(result or ""))
        return str(result or "")

    def start_mic_test(self) -> bool:
        if self._disposed:
            return False
        native_listener = getattr(self.voice_service, "listener", None)
        if native_listener is None:
            native_listener = getattr(self.voice_service, "stopping_listener", None)
        wait_for_shutdown = getattr(native_listener, "wait_for_shutdown", None)
        if callable(wait_for_shutdown) and getattr(native_listener, "is_running", lambda: False)():
            if native_listener is getattr(self.voice_service, "listener", None):
                self.stop_capture()
            if not wait_for_shutdown(8.0):
                self._emit(
                    "Error", operation="start_mic_test", code="native_device_busy",
                    message="Rust Local Voice did not release the microphone for the test listener",
                )
                return False
        if callable(self.mic_test_start_callback):
            result = self.mic_test_start_callback()
            return result is not False
        if not callable(self.listener_factory):
            try:
                from ..listener import Listener
                from ..settings_schema import DEFAULTS

                model_name = str(
                    self.settings.get("local_voice_asr_model")
                    or DEFAULTS.get("local_voice_asr_model")
                    or ""
                )
                language = str(self.settings.get("stt_language") or DEFAULTS.get("stt_language") or "fa")
                listener_factory = lambda values: Listener(
                    model_name,
                    language,
                    None,
                    sensitivity=int(values.get("mic_sensitivity", 100)),
                    barge_in=bool(values.get("barge_in", DEFAULTS.get("barge_in", True))),
                    settings=values,
                    asr_manager=self.asr_manager,
                )
            except (ImportError, OSError, RuntimeError) as exc:
                self._emit("Error", operation="start_mic_test", code="mic_test_unavailable",
                           message=f"{type(exc).__name__}: {exc}")
                return False
        else:
            listener_factory = self.listener_factory
        current = self._mic_test_listener
        if current is not None and bool(getattr(current, "isRunning", lambda: False)()):
            return True
        listener = listener_factory(self.settings)
        for signal_name, event_name in (
            ("heard", "TranscriptFinal"),
            ("partial_heard", "TranscriptPartial"),
            ("interrupted", "PlaybackInterrupted"),
            ("state", "StateChanged"),
            ("note", "Note"),
        ):
            signal = getattr(listener, signal_name, None)
            connect = getattr(signal, "connect", None)
            if callable(connect):
                if event_name.startswith("Transcript"):
                    callback = lambda text, kind=event_name: self._emit(kind, turn_epoch=0, role="user", text=str(text))
                elif event_name == "StateChanged":
                    callback = lambda state: self._emit("StateChanged", state=str(state))
                elif event_name == "PlaybackInterrupted":
                    callback = lambda message=None: self._emit("PlaybackInterrupted", turn_epoch=0)
                else:
                    callback = lambda message=None, kind=event_name: self._emit(kind, message=str(message or ""))
                try:
                    connect(callback)
                    self._listener_connections.append((signal, callback))
                except (RuntimeError, TypeError):
                    continue
        _connect_signal(listener, "error", lambda message: self._emit(
            "AsrError", turn_epoch=0, code="mic_test_failed", message=str(message)
        ), self._listener_connections)
        _connect_signal(listener, "finished", lambda: self._on_mic_test_finished(listener), self._listener_connections)
        self._mic_test_listener = listener
        try:
            listener.start()
            return True
        except Exception as exc:
            self._mic_test_listener = None
            _disconnect_connections(self._listener_connections)
            self._emit("Error", operation="start_mic_test", code="mic_test_start_failed",
                       message=f"{type(exc).__name__}: {exc}")
            return False

    def _on_mic_test_finished(self, listener: Any) -> None:
        if self._mic_test_listener is listener:
            self._mic_test_listener = None
        _disconnect_connections(self._listener_connections)
        self._emit("Stopped", source="mic_test")

    def stop_mic_test(self) -> bool:
        if callable(self.mic_test_stop_callback):
            result = self.mic_test_stop_callback()
            return result is not False
        listener = self._mic_test_listener
        if listener is None:
            return False
        try:
            listener.stop()
            return True
        except RuntimeError:
            self._mic_test_listener = None
            return False

    def interrupt(self) -> bool:
        return bool(self.run_controller_command("interrupt", self._interrupt_impl))

    def _interrupt_impl(self) -> bool:
        interrupted = False
        if callable(self.interrupt_callback):
            try:
                interrupted = self.interrupt_callback() is not False
            except Exception as exc:
                self._emit("Error", operation="interrupt", code="interrupt_failed", message=str(exc))
        speaker = getattr(self.voice_service, "speaker", None)
        had_session = getattr(speaker, "_session", None) is not None
        epoch = max(0, int(getattr(speaker, "_gen", 0) or 0))
        try:
            self.voice_service.stop_speaking()
            interrupted = True
        except Exception as exc:
            self._emit("Error", operation="interrupt", code="interrupt_failed", message=str(exc))
        # Speaker emits its cancelled signal when a reply session existed. Avoid
        # publishing a duplicate event; still cover injected speakers without it.
        if not had_session:
            self._emit("PlaybackInterrupted", turn_epoch=epoch)
        return interrupted

    def drain_events(self, limit: int = 128) -> list[VoiceEvent]:
        try:
            maximum = max(0, min(4096, int(limit)))
        except (TypeError, ValueError, OverflowError):
            maximum = 128
        if maximum == 0:
            return []
        if self.asr_manager is not None:
            poll = getattr(self.asr_manager, "poll_events", None)
            if callable(poll):
                try:
                    for raw in poll():
                        if not isinstance(raw, Mapping):
                            continue
                        kind = str(raw.get("type") or "")
                        mapped = {
                            "transcript_final": "TranscriptFinal",
                            "transcript_partial": "TranscriptPartial",
                            "error": "AsrError",
                        }.get(kind, kind)
                        self._emit(mapped, **dict(raw))
                except Exception as exc:
                    self._emit(
                        "AsrError",
                        turn_epoch=0,
                        code="event_drain_failed",
                        message=f"{type(exc).__name__}: {exc}",
                    )
        result: list[VoiceEvent] = []
        for _ in range(maximum):
            try:
                result.append(self._events.get_nowait())
            except queue.Empty:
                break
        return result

    def poll_levels(self) -> Levels:
        supplied = None
        listener = getattr(self.voice_service, "listener", None)
        if listener is None:
            listener = getattr(self.voice_service, "stopping_listener", None)
        native_poll = getattr(listener, "poll_levels", None)
        if callable(native_poll):
            try:
                supplied = native_poll()
            except Exception as exc:
                self._emit("Error", operation="poll_levels", code="native_levels_unavailable", message=str(exc))
        if supplied is None and callable(self.levels_provider):
            try:
                supplied = self.levels_provider()
            except Exception as exc:
                self._emit("Error", operation="poll_levels", code="levels_unavailable", message=str(exc))
        try:
            if isinstance(supplied, Levels):
                self._last_levels = supplied
            elif isinstance(supplied, Mapping):
                self._last_levels = Levels(
                    input_rms=max(0.0, min(1.0, float(supplied.get("input_level", supplied.get("input_rms", 0.0)) or 0.0))),
                    output_rms=max(0.0, min(1.0, float(supplied.get("output_level", supplied.get("output_rms", self._last_levels.output_rms)) or 0.0))),
                    capture_queue_depth=max(0, int(supplied.get("capture_queue_depth", 0) or 0)),
                    playback_queue_depth=max(0, int(supplied.get("playback_queue_depth", 0) or 0)),
                    dropped_frames=max(0, int(supplied.get("capture_drops", supplied.get("dropped_frames", 0)) or 0)),
                    underruns=max(0, int(supplied.get("playback_underruns", supplied.get("underruns", 0)) or 0)),
                    captured_frames=max(0, int(supplied.get("captured_frames", 0) or 0)),
                    played_frames=max(0, int(supplied.get("played_frames", 0) or 0)),
                )
        except (TypeError, ValueError, OverflowError) as exc:
            self._emit("Error", operation="poll_levels", code="levels_unavailable", message=str(exc))
        return self._last_levels

    def _performance_diagnostics(self) -> dict[str, Any]:
        """Collect bounded, JSON-safe voice metrics without warming up optional engines."""
        result: dict[str, Any] = {}
        try:
            from ..voice_performance import snapshot as python_voice_metrics
            result["legacy_python"] = python_voice_metrics()
        except Exception as exc:
            result["legacy_python_error"] = f"{type(exc).__name__}: {exc}"

        try:
            from .. import persian_ezafe
            result["ezafe"] = persian_ezafe.status()
        except Exception as exc:
            result["ezafe_error"] = f"{type(exc).__name__}: {exc}"

        try:
            if self.asr_manager is not None:
                result["asr"] = self.asr_manager.diagnostics()
        except Exception as exc:
            result["asr_error"] = f"{type(exc).__name__}: {exc}"

        try:
            import kira_voice_text
            diagnostics = getattr(kira_voice_text, "diagnostics", None)
            if callable(diagnostics):
                result["rust_text"] = diagnostics()
        except ImportError:
            pass
        except Exception as exc:
            result["rust_text_error"] = f"{type(exc).__name__}: {exc}"

        # The unified Local runtime is owned by the active listener, not Speaker.
        for listener_name in ("listener", "stopping_listener"):
            listener = getattr(self.voice_service, listener_name, None)
            metrics = getattr(listener, "metrics", None)
            if callable(metrics):
                try:
                    snapshot = metrics()
                    if snapshot:
                        result["rust_local_voice"] = snapshot
                        break
                except Exception as exc:
                    result["rust_local_voice_error"] = f"{type(exc).__name__}: {exc}"

        # Speaker composition differs between direct and lazy Qt adapters.
        candidates = [self.voice_service]
        for owner in tuple(candidates):
            for attribute in ("speaker", "_speaker"):
                try:
                    candidate = getattr(owner, attribute, None)
                except Exception:
                    candidate = None
                if candidate is not None and candidate not in candidates:
                    candidates.append(candidate)
        for owner in candidates:
            try:
                runtime = getattr(owner, "_native_tts", None)
                metrics = getattr(runtime, "metrics", None)
                if runtime is not None and callable(metrics):
                    result["rust_tts"] = metrics()
                    break
            except Exception as exc:
                result["rust_tts_error"] = f"{type(exc).__name__}: {exc}"
                break
        return result

    def diagnostics(self) -> dict[str, Any]:
        route = self.route_state()
        state = self.asr_manager.discover(self.settings) if self.asr_manager is not None else {}
        native = {
            key: {
                "enabled": value.enabled,
                "available": value.available,
                "effective": value.effective,
                "source": value.source,
                "reason": value.reason,
            }
            for key, value in self.native_flags.resolve_all(self.settings).items()
        }
        supplied: dict[str, Any] = {}
        if callable(self.diagnostics_provider):
            try:
                supplied = dict(self.diagnostics_provider() or {})
            except Exception as exc:
                supplied = {"diagnostics_error": f"{type(exc).__name__}: {exc}"}
        return {
            "route": {"route": route.route, "reason": route.reason},
            "asr": {
                "engine_id": str(state.get("engine_id") or ""),
                "model_id": str(state.get("model_id") or ""),
                "state": str(state.get("state") or "unknown"),
                "ready": bool(state.get("ready")),
                "error_code": str(state.get("error_code") or ""),
            },
            "selected_devices": {
                "input": str(self.settings.get("mic_device") or ""),
                "output": str(self.settings.get("output_device") or ""),
            },
            "native_components": native,
            "speaker_active": bool(getattr(self.voice_service, "is_speaking", lambda: False)()),
            "performance": self._performance_diagnostics(),
            "extra": supplied,
        }

    def dispose(self) -> bool:
        if self._disposed:
            return True
        self.stop_mic_test()
        listener = self._mic_test_listener
        is_running = getattr(listener, "isRunning", None)
        if callable(is_running):
            try:
                if is_running():
                    return False
            except RuntimeError:
                return False
        self._mic_test_listener = None
        _disconnect_connections(self._listener_connections)
        _disconnect_connections(self._speaker_connections)
        self._disposed = True
        return True
