"""Guarded Python/Rust selector over the existing VoiceApplicationService.

This class never creates an audio owner. The service remains responsible for
opening devices and chooses NativeLocalVoiceListener on the next capture.
"""
from __future__ import annotations

from copy import deepcopy
from typing import Any, Callable, Mapping


class RustVoiceBackend:
    """Select the native Local Voice path without creating a second device owner."""

    def __init__(self, voice_service: Any, *, settings: dict[str, Any],
                 settings_writer: Callable[[str, Any, str | None], Any] | None = None,
                 route_controller: Any = None) -> None:
        if voice_service is None or not isinstance(settings, dict):
            raise TypeError("voice_service and mutable settings are required")
        self.voice_service = voice_service
        self.settings = settings
        self.settings_writer = settings_writer
        self.route_controller = route_controller
        self.backend = getattr(voice_service, "backend", None)
        if self.backend is None:
            raise TypeError("VoiceApplicationService has no typed backend")

    @staticmethod
    def _is_running(listener: Any) -> bool:
        if listener is None:
            return False
        for name in ("is_running", "isRunning"):
            method = getattr(listener, name, None)
            if callable(method):
                try:
                    return bool(method())
                except (RuntimeError, TypeError):
                    return True
        return False

    def _ensure_idle(self) -> None:
        controller = self.route_controller
        if controller is not None:
            if bool(getattr(controller, "_voice_session_requested", False)):
                raise RuntimeError("Stop the active Local/Gemini Live session before switching Voice backend.")
            mode = str(getattr(controller, "_voice_mode", "idle") or "idle")
            if mode not in {"", "idle"}:
                raise RuntimeError("The Voice route is active; stop it before switching backend.")
            worker = getattr(controller, "_gemini_worker", None)
            is_running = getattr(worker, "isRunning", None)
            if callable(is_running) and is_running():
                raise RuntimeError("Gemini Live is still releasing its audio devices.")
        for name in ("listener", "stopping_listener"):
            if self._is_running(getattr(self.voice_service, name, None)):
                raise RuntimeError("The microphone worker is still active; wait for it to stop.")
        if self._is_running(getattr(self.backend, "_mic_test_listener", None)):
            raise RuntimeError("The microphone test is still active.")
        speaking = getattr(self.voice_service, "is_speaking", None)
        if callable(speaking) and speaking():
            raise RuntimeError("Wait until speech playback has finished before switching backend.")

    def _component_settings(self, enabled: bool) -> dict[str, Any]:
        raw = self.settings.get("voice_native_components")
        values = deepcopy(dict(raw)) if isinstance(raw, Mapping) else {}
        values["local_voice"] = bool(enabled)
        return values

    def _check_rust_compatibility(self, candidate: dict[str, Any]) -> None:
        resolver = getattr(self.backend, "native_flags", None)
        resolve = getattr(resolver, "resolve", None)
        if not callable(resolve):
            raise RuntimeError("Native Voice availability cannot be checked by the current runtime.")
        flag = resolve("local_voice", candidate)
        if flag.source == "environment" and not flag.enabled:
            raise RuntimeError("KIRA_VOICE_LOCAL_RUST explicitly forces the Python backend.")
        if not flag.available:
            raise RuntimeError(flag.reason or "The native Local Voice extension is unavailable.")
        if not bool(candidate.get("local_voice_tts", True)):
            raise RuntimeError("Enable local Piper TTS before selecting the native Local runtime.")
        language = str(candidate.get("stt_language") or "fa").strip().casefold()
        if language not in {"fa", "auto"}:
            raise RuntimeError("The native Local runtime currently requires Persian or automatic STT language.")
        manager = getattr(self.voice_service, "asr_manager", None)
        if manager is None or not callable(getattr(manager, "select", None)):
            raise RuntimeError("The Local ASR manager is unavailable.")
        engine_id, model_id = manager.select(candidate)
        if str(engine_id).casefold() != "shenava":
            raise RuntimeError("The native Local runtime currently requires Shenava ASR.")
        discover = getattr(manager, "discover", None)
        state = discover(candidate) if callable(discover) else {}
        if not isinstance(state, Mapping) or not bool(state.get("ready")):
            detail = str(state.get("error_message") or state.get("error_code") or "selected Shenava model is not ready") if isinstance(state, Mapping) else "ASR readiness is unavailable"
            raise RuntimeError("Shenava must be installed and verified first: " + detail)
        if str(candidate.get("default_tts_backend") or candidate.get("tts_engine") or "piper").strip().casefold() != "piper":
            raise RuntimeError("The native Local runtime currently requires Piper as the default TTS backend.")
        profiles = candidate.get("character_tts_profiles")
        if isinstance(profiles, Mapping):
            for character_id, profile in profiles.items():
                if not isinstance(profile, Mapping):
                    continue
                engine = str(profile.get("engine") or profile.get("backend") or "piper").strip().casefold()
                if engine != "piper":
                    raise RuntimeError("Character '" + str(character_id) + "' uses a non-Piper voice profile; switch it to Piper first.")
        candidate["local_voice_asr_model"] = str(model_id)

    # Stable VoiceBackend-compatible facade. NativeLocalVoiceListener owns
    # CPAL/WASAPI when enabled; this adapter never opens another device stream.
    _FACADE_ATTRIBUTES = frozenset({
        "settings", "route_setter", "native_flags", "_mic_test_listener",
        "route_state", "record_route_state", "list_devices", "select_devices",
        "engine_catalog", "engine_status", "set_route", "update_settings",
        "speak", "speak_test", "stream_reset", "stream_text", "stream_end",
        "set_character_profile", "settings_snapshot", "apply_settings_snapshot",
        "play_file", "transcribe_file", "start_mic_test", "stop_mic_test",
        "interrupt", "drain_events", "poll_levels", "diagnostics", "dispose", "publish_event",
        "start_capture", "stop_capture", "run_controller_command",
    })

    def __getattr__(self, name: str) -> Any:
        if name in self._FACADE_ATTRIBUTES or name.startswith("_mic_test_"):
            backend = object.__getattribute__(self, "backend")
            return getattr(backend, name)
        raise AttributeError(name)

    def start(self) -> Any:
        return self.voice_service.start()

    def stop(self) -> Any:
        return self.voice_service.stop()

    def release_output_for_live_route(self) -> Any:
        method = getattr(self.voice_service, "release_output_for_live_route", None)
        if not callable(method):
            raise RuntimeError("Voice output release is unavailable.")
        return method()

    def status(self) -> dict[str, Any]:
        resolver = getattr(self.backend, "native_flags", None)
        resolve = getattr(resolver, "resolve", None)
        flag = resolve("local_voice", self.settings) if callable(resolve) else None
        state = {
            "selected": "rust" if bool(getattr(flag, "enabled", False)) else "python",
            "available": bool(getattr(flag, "available", False)),
            "effective": bool(getattr(flag, "effective", False)),
            "source": str(getattr(flag, "source", "unknown")),
            "reason": str(getattr(flag, "reason", "")),
            "environment_key": str(getattr(flag, "environment_key", "KIRA_VOICE_LOCAL_RUST")),
            "active": False,
        }
        for candidate in (getattr(self.voice_service, "listener", None),
                          getattr(self.voice_service, "stopping_listener", None)):
            if candidate is not None and type(candidate).__name__ == "NativeLocalVoiceListener":
                state["active"] = self._is_running(candidate)
                break
        if not state["reason"] and state["selected"] == "rust" and not state["available"]:
            state["reason"] = "The native Local Voice runtime is not available."
        return state

    def set_mode(self, mode: str) -> dict[str, Any]:
        selected = str(mode or "").strip().casefold()
        if selected not in {"python", "rust"}:
            raise ValueError("backend must be 'python' or 'rust'")
        self._ensure_idle()
        enabled = selected == "rust"
        candidate = dict(self.settings)
        component_settings = self._component_settings(enabled)
        candidate["voice_native_components"] = component_settings
        resolver = getattr(self.backend, "native_flags", None)
        resolve = getattr(resolver, "resolve", None)
        if callable(resolve):
            current = resolve("local_voice", candidate)
            if current.source == "environment" and current.enabled != enabled:
                forced = "Rust" if current.enabled else "Python"
                raise RuntimeError("KIRA_VOICE_LOCAL_RUST explicitly forces the " + forced + " backend.")
        if enabled:
            self._check_rust_compatibility(candidate)
        if not callable(self.settings_writer):
            raise RuntimeError("The persistent Settings service is unavailable; backend mode was not changed.")
        self.settings_writer("voice_native_components", component_settings, None)
        self.backend.update_settings({"voice_native_components": component_settings})
        checker = getattr(self.voice_service, "_native_local_voice_enabled", None)
        if enabled and callable(checker):
            try:
                if not checker():
                    raise RuntimeError("VoiceApplicationService rejected the native Local compatibility check.")
            except Exception:
                rollback = self._component_settings(False)
                rollback["local_voice"] = False
                self.settings_writer("voice_native_components", rollback, None)
                self.backend.update_settings({"voice_native_components": rollback})
                raise
        return self.status()
