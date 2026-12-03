"""Application-owned Voice lifecycle orchestration.

The service implements the core VoiceService contract while treating Speaker,
Listener and GUI scheduling as injected adapters. It imports no Qt modules.
"""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import re
from typing import Any, Callable

from ..core.interfaces.voice_service import VoiceService
from ..asr_manager import ASRManager
from ..core.interfaces.voice_ports import SpeakerPort, VoiceListenerPort
from ..tts_bridge import LocalSpeakerBackend, TTSBridge
from ..voice_backend.native_flags import resolve_native_flag, set_native_settings_provider
from .native_local_voice import NativeLocalVoiceListener


WAKE_RE = re.compile(
    r"(?:(?:هی|سلام|hey|hi)[\s\u200c]*)?(?:کی[\s\u200c]?را|کایرا|کیرآ|کیارا|kira|keira|kyra|kiera)",
    re.I,
)
STOP_RE = re.compile(
    r"^\W*(?:بس\s*کن|بسه|ساکت(?:\s*شو)?|صبر\s*کن|وایسا|وایستا|stop|be\s*quiet)\W*$",
    re.I,
)
SLEEP_RE = re.compile(r"بخواب|خداحافظ|شب بخیر|good\s*night", re.I)


@dataclass(frozen=True)
class VoiceTranscriptDecision:
    action: str
    text: str = ""


class VoiceApplicationService(VoiceService):
    """Coordinate speech output and non-blocking microphone worker lifecycle."""

    def __init__(
        self,
        *,
        speaker: SpeakerPort,
        listener_factory: Callable[[], VoiceListenerPort],
        on_heard: Callable[[str], None],
        on_interrupted: Callable[[], None],
        on_state: Callable[[str], None],
        on_error: Callable[[str], None],
        on_note: Callable[[str], None],
        on_finished: Callable[[Any, bool, bool], None],
        on_waiting: Callable[[], None],
        on_partial: Callable[[str], None] | None = None,
        asr_manager: ASRManager | None = None,
        tts_backends: dict[str, Any] | None = None,
        voice_backend_options: dict[str, Any] | None = None,
    ) -> None:
        if speaker is None or not callable(listener_factory):
            raise TypeError("speaker and listener_factory are required")
        self.speaker = speaker
        settings = getattr(speaker, "settings", None)
        self._settings = settings if isinstance(settings, dict) else {}
        settings = self._settings
        set_native_settings_provider(lambda: self._settings)
        backends = {
            "piper": LocalSpeakerBackend(speaker, "piper"),
            "kitten": LocalSpeakerBackend(speaker, "kitten"),
        }
        supplied_backends = dict(tts_backends or {})
        if "gemini_cloud" not in supplied_backends and (
            callable(getattr(speaker, "speak_with_synthesizer", None))
            and callable(getattr(speaker, "prepare_generated_audio", None))
        ):
            from ..gemini_tts import GeminiTTSBackend
            backends["gemini_cloud"] = GeminiTTSBackend(
                speaker, lambda: self._settings
            )
        backends.update(supplied_backends)
        profiles = settings.get("character_tts_profiles", {})
        default_engine = str(
            settings.get("default_tts_backend") or settings.get("tts_engine") or "piper"
        ).strip().lower()
        if default_engine not in backends:
            default_engine = "piper"
        self.tts_bridge = TTSBridge(backends, profiles, default_engine=default_engine)
        self._stream_character_id = str(settings.get("active_character_id") or "kira").strip().lower()
        self._stream_cloud_mode = False
        self._stream_cloud_text = ""
        self._stream_emotion = None
        self.asr_manager = asr_manager if asr_manager is not None else ASRManager()
        self.asr_manager.set_settings(self._settings)
        self.listener_factory = listener_factory
        self.on_heard = on_heard
        self.on_interrupted = on_interrupted
        self.on_state = on_state
        self.on_error = on_error
        self.on_note = on_note
        self.on_finished = on_finished
        self.on_waiting = on_waiting
        self.on_partial = on_partial
        self.listener: VoiceListenerPort | None = None
        self.stopping_listener: VoiceListenerPort | None = None
        self.restart_after_stop = False
        self._disposed = False
        # The typed facade is available to future Bridge/UI hosts immediately;
        # it stays on the legacy adapters until a caller injects shell ports.
        from ..voice_backend.legacy import LegacyVoiceBackend
        backend_options = dict(voice_backend_options or {})
        reserved_options = {"voice_service", "settings"}.intersection(backend_options)
        if reserved_options:
            raise TypeError(
                "voice_backend_options cannot override: " + ", ".join(sorted(reserved_options))
            )
        self.backend = LegacyVoiceBackend(self, self._settings, **backend_options)

    def start(self) -> None:
        if self._disposed:
            raise RuntimeError("VoiceApplicationService has been disposed")

    def stop(self) -> None:
        self.stop_all()

    def dispose(self) -> bool:
        """Stop audio and release the listener only after its worker has exited."""
        if self._disposed:
            return True
        self.stop_all()
        if self._is_running(self.listener) or self._is_running(self.stopping_listener):
            return False
        backend = getattr(self, "backend", None)
        if backend is not None and not backend.dispose():
            return False
        speaker_idle = getattr(self.speaker, "is_idle", None)
        if callable(speaker_idle) and not speaker_idle():
            return False
        self.listener = None
        self.stopping_listener = None
        self.restart_after_stop = False
        self.asr_manager.shutdown()
        self._disposed = True
        return True

    @staticmethod
    def interpret_transcript(
        text: str, *, wake_enabled: bool, awake: bool
    ) -> VoiceTranscriptDecision:
        """Resolve wake/sleep/stop phrases before forwarding speech to Chat."""
        value = str(text or "")
        if wake_enabled:
            if not awake:
                match = WAKE_RE.search(value)
                if not match:
                    return VoiceTranscriptDecision("ignore")
                remainder = value[match.end():].lstrip(" ،,.!؟?؛").strip()
                if len(remainder) < 2:
                    return VoiceTranscriptDecision("wake_only")
                value = remainder
                return VoiceTranscriptDecision("wake_submit", value)
            if SLEEP_RE.search(value):
                return VoiceTranscriptDecision("sleep", value)
        if STOP_RE.match(value.strip()):
            return VoiceTranscriptDecision("stop")
        return VoiceTranscriptDecision("submit", value)

    @staticmethod
    def _is_running(listener: VoiceListenerPort | None) -> bool:
        if listener is None:
            return False
        try:
            return bool(listener.is_running())
        except RuntimeError:
            # A worker can be released between its completion notification and a caller action.
            return False

    def _native_local_voice_enabled(self) -> bool:
        """Enable the unified Rust owner only when its required engines/profiles are compatible."""
        self._sync_tts_settings()
        if not resolve_native_flag("local_voice", self.settings).effective:
            return False
        if not bool(self.settings.get("local_voice_tts", True)):
            return False
        try:
            engine_id, _model_id = self.asr_manager.select(self.settings)
        except Exception:
            return False
        if str(engine_id).strip().lower() != "shenava":
            return False
        try:
            from .. import local_voice
            from ..native_shenava import ShenavaNativeWorker
            model_path, tokens_path = local_voice._resolve_shenava_model_files(_model_id)
            host_path = ShenavaNativeWorker.resolve_host_path()
            if not all(Path(value).is_file() for value in (model_path, tokens_path, host_path)):
                return False
        except Exception:
            return False
        language = str(self.settings.get("stt_language") or "fa").strip().lower()
        if language not in {"fa", "auto", ""}:
            return False
        profiles = self.settings.get("character_tts_profiles")
        if isinstance(profiles, dict):
            for profile in profiles.values():
                if isinstance(profile, dict):
                    engine = str(profile.get("engine") or self.tts_bridge.default_engine).strip().lower()
                    if engine != "piper":
                        return False
        return self.tts_bridge.default_engine == "piper"

    def _active_native_local_listener(self, *, include_stopping: bool = False):
        listeners = (self.listener, self.stopping_listener) if include_stopping else (self.listener,)
        for listener in listeners:
            if isinstance(listener, NativeLocalVoiceListener) and listener.is_running():
                return listener
        return None

    def _sync_native_listener_settings(self, listener=None):
        target = listener or self._active_native_local_listener()
        if target is None:
            return
        values = getattr(self.speaker, "settings", None)
        target.settings = values if isinstance(values, dict) else self.settings

    def _publish_voice_event(self, event_type: str, **details: Any) -> None:
        backend = getattr(self, "backend", None)
        publish = getattr(backend, "publish_event", None)
        if callable(publish):
            try:
                publish(event_type, **details)
            except Exception:
                pass

    def _native_listener_attached(self) -> bool:
        return any(
            isinstance(listener, NativeLocalVoiceListener)
            for listener in (self.listener, self.stopping_listener)
        )

    def _on_listener_heard(self, text: str) -> None:
        value = str(text or "")
        if self._native_listener_attached():
            self._publish_voice_event("TranscriptFinal", turn_epoch=0, role="user", text=value)
        self.on_heard(value)

    def _on_listener_partial(self, text: str) -> None:
        value = str(text or "")
        if self._native_listener_attached():
            self._publish_voice_event("TranscriptPartial", turn_epoch=0, text=value)
        if callable(self.on_partial):
            self.on_partial(value)

    def _on_listener_interrupted(self) -> None:
        # The Speaker.cancelled signal publishes PlaybackInterrupted exactly once.
        self.on_interrupted()

    def _on_listener_state(self, state: str) -> None:
        self._publish_voice_event("ListenerState", state=str(state or ""))
        self.on_state(str(state or ""))

    def _on_listener_error(self, message: str) -> None:
        value = str(message or "")
        self._publish_voice_event(
            "ListenerError", operation="listener", code="listener_error", message=value
        )
        self.on_error(value)

    def _on_listener_runtime_error(self, message: str) -> None:
        value = str(message or "")
        self._publish_voice_event(
            "Error", operation="native_local_runtime", code="recoverable_runtime_error",
            message=value, recoverable=True,
        )

    def _on_listener_note(self, message: str) -> None:
        value = str(message or "")
        self._publish_voice_event("Note", operation="listener", message=value)
        self.on_note(value)

    def start_recording(self) -> None:
        """Start one listener; defer replacement until the prior listener worker has fully exited."""
        if self._disposed:
            raise RuntimeError("VoiceApplicationService has been disposed")
        if self.listener is not None:
            self.stop_recording()
        previous = self.stopping_listener
        if previous is not None and self._is_running(previous):
            self.restart_after_stop = True
            self.on_waiting()
            return
        if previous is not None:
            self.stopping_listener = None
        self.restart_after_stop = False
        listener = (
            NativeLocalVoiceListener(self.settings, self.asr_manager)
            if self._native_local_voice_enabled()
            else self.listener_factory()
        )
        if isinstance(listener, NativeLocalVoiceListener):
            for event_name, signal_name in (
                ("playback_started", "started"),
                ("playback_finished", "finished"),
                ("interrupted", "cancelled"),
                ("level", "level"),
            ):
                signal = getattr(self.speaker, signal_name, None)
                emit = getattr(signal, "emit", None)
                if callable(emit):
                    listener.subscribe(event_name, emit)
        listener.subscribe("heard", self._on_listener_heard)
        if callable(self.on_partial):
            listener.subscribe("partial", self._on_listener_partial)
        listener.subscribe("interrupted", self._on_listener_interrupted)
        listener.subscribe("state", self._on_listener_state)
        listener.subscribe("error", self._on_listener_error)
        listener.subscribe("note", self._on_listener_note)
        if isinstance(listener, NativeLocalVoiceListener):
            listener.subscribe("runtime_error", self._on_listener_runtime_error)
        listener.subscribe("finished", lambda current=listener: self._listener_finished(current))
        self.listener = listener
        try:
            listener.start()
        except Exception:
            self.listener = None
            raise

    def stop_recording(self) -> None:
        """Request non-blocking listener shutdown and retain ownership until its finished signal."""
        self.restart_after_stop = False
        if self.listener is not None:
            listener, self.listener = self.listener, None
            try:
                listener.stop()
            except RuntimeError:
                self.stopping_listener = None
                return
            if self._is_running(listener):
                self.stopping_listener = listener
            elif self.stopping_listener is listener:
                self.stopping_listener = None

    def _listener_finished(self, listener: VoiceListenerPort) -> None:
        was_current = self.listener is listener
        if was_current:
            self.listener = None
        if self.stopping_listener is listener:
            self.stopping_listener = None
        restart_requested = self.restart_after_stop
        self.restart_after_stop = False
        self._publish_voice_event(
            "ListenerFinished", was_current=bool(was_current),
            restart_requested=bool(restart_requested),
        )
        self.on_finished(listener, was_current, restart_requested)

    def apply_character_settings(self, settings: dict[str, Any], overrides=None):
        """Apply only the supported per-character voice overrides to Speaker."""
        effective = dict(settings)
        effective.update({
            key: value
            for key, value in (overrides or {}).items()
            if key in ("voice_rate", "voice_volume")
        })
        # Keep the shared application settings object intact; the Speaker receives
        # a per-character snapshot so rate/volume overrides never leak globally.
        self.speaker.settings = effective
        native_listener = self._active_native_local_listener()
        if native_listener is not None:
            native_listener.settings = effective
        return effective

    @property
    def settings(self):
        return self._settings

    @settings.setter
    def settings(self, value):
        if not isinstance(value, dict):
            raise TypeError("Voice settings must be a dictionary")
        self._settings = value
        set_native_settings_provider(lambda: self._settings)
        self.speaker.settings = value
        for listener in (self.listener, self.stopping_listener):
            if isinstance(listener, NativeLocalVoiceListener):
                listener.settings = value
        self.asr_manager.set_settings(value)
        backend = getattr(self, "backend", None)
        if backend is not None:
            backend.settings = value
        self.tts_bridge.set_profiles(value.get("character_tts_profiles") or {})
        configured_default = str(
            value.get("default_tts_backend") or value.get("tts_engine") or ""
        ).strip().lower()
        if configured_default in self.tts_bridge.backends:
            self.tts_bridge.set_default_engine(configured_default)

    def set_emotion(self, emotions=(), intensity=None) -> None:
        """Forward reply emotion metadata to local prosody and buffered cloud synthesis."""
        emotion_ids = [emotions] if isinstance(emotions, str) else list(emotions or ())
        self._stream_emotion = {"emotions": emotion_ids, "intensity": intensity}
        setter = getattr(self.speaker, "set_emotion", None)
        if callable(setter):
            setter(emotions, intensity)

    def _sync_tts_settings(self) -> None:
        """Refresh routing from the live settings dict mutated by UI autosave."""
        settings = self.settings or {}
        self.tts_bridge.set_profiles(settings.get("character_tts_profiles") or {})
        configured = str(
            settings.get("default_tts_backend") or settings.get("tts_engine") or ""
        ).strip().lower()
        if configured in self.tts_bridge.backends and configured != self.tts_bridge.default_engine:
            self.tts_bridge.set_default_engine(configured)
        speaker_settings = getattr(self.speaker, "settings", None)
        if isinstance(speaker_settings, dict) and speaker_settings is not settings:
            # Speaker may hold a per-character rate/volume snapshot; synchronize
            # routing/model keys without overwriting those isolated audio controls.
            for key in (
                "character_tts_profiles", "default_tts_backend", "tts_engine",
                "kitten_model", "local_voice_tts_model", "local_voice_tts",
                "gemini_tts_model", "gemini_live_provider",
            ):
                if key in settings:
                    speaker_settings[key] = settings[key]
                else:
                    speaker_settings.pop(key, None)
            if configured:
                speaker_settings["default_tts_backend"] = configured

    def get_speakers(self, character_id: str | None = None):
        """List voices exposed by the backend mapped to the requested or active character."""
        self._sync_tts_settings()
        if character_id is None:
            character_id = self.settings.get("active_character_id") or "kira"
        return self.tts_bridge.get_speakers(character_id)

    def register_tts_backend(self, engine_id: str, backend: Any) -> None:
        """Register an optional cloud/plugin backend without coupling the core to its SDK."""
        key = str(engine_id or "").strip().lower()
        if not key or key in ("piper", "kitten"):
            raise ValueError("A non-empty, non-reserved TTS backend id is required")
        if not callable(getattr(backend, "get_speakers", None)) or not callable(getattr(backend, "speak", None)):
            raise TypeError("TTS backend must implement get_speakers() and speak()")
        self.tts_bridge.backends[key] = backend
        settings = self.settings or {}
        configured_default = str(
            settings.get("default_tts_backend") or settings.get("tts_engine") or ""
        ).strip().lower()
        if configured_default == key:
            self.tts_bridge.set_default_engine(key)

    def set_default_tts_backend(self, engine_id: str) -> None:
        settings = self.settings
        if not isinstance(settings, dict):
            raise TypeError("Voice settings must be a mutable mapping")
        selected = str(engine_id).strip().lower()
        self.tts_bridge.set_default_engine(selected)
        settings["default_tts_backend"] = selected
        if selected in ("piper", "kitten"):
            settings["tts_engine"] = selected
        speaker_settings = getattr(self.speaker, "settings", None)
        if isinstance(speaker_settings, dict) and speaker_settings is not settings:
            speaker_settings["default_tts_backend"] = selected

    def set_character_tts_profile(self, character_id: str, profile: dict[str, Any]) -> None:
        if not isinstance(profile, dict):
            raise TypeError("TTS character profile must be a mapping")
        settings = self.settings
        if not isinstance(settings, dict):
            raise TypeError("Voice settings must be a mutable mapping")
        previous_profiles = settings.get("character_tts_profiles")
        profiles = dict(previous_profiles) if isinstance(previous_profiles, dict) else {}
        profiles[str(character_id).strip().lower()] = dict(profile)
        settings["character_tts_profiles"] = profiles
        speaker_settings = getattr(self.speaker, "settings", None)
        previous_speaker_profiles = (
            speaker_settings.get("character_tts_profiles")
            if isinstance(speaker_settings, dict) else None
        )
        if isinstance(speaker_settings, dict) and speaker_settings is not settings:
            speaker_settings["character_tts_profiles"] = profiles
        try:
            self.tts_bridge.set_character_profile(character_id, profile)
        except Exception:
            if previous_profiles is None:
                settings.pop("character_tts_profiles", None)
            else:
                settings["character_tts_profiles"] = previous_profiles
            if isinstance(speaker_settings, dict) and speaker_settings is not settings:
                if previous_speaker_profiles is None:
                    speaker_settings.pop("character_tts_profiles", None)
                else:
                    speaker_settings["character_tts_profiles"] = previous_speaker_profiles
            raise

    def speak(self, text, rate=None, pitch=None, cache=False, *, character_id=None, emotion=None):
        self._sync_tts_settings()
        settings = self.settings or {}
        cid = character_id or settings.get("active_character_id") or "kira"
        self._stream_cloud_text = ""
        self._stream_cloud_mode = False
        native_listener = self._active_native_local_listener()
        if native_listener is not None:
            self._sync_native_listener_settings(native_listener)
            return native_listener.speak(text, character_id=cid, emotion=emotion, rate=rate, pitch=pitch)
        return self.tts_bridge.speak(
            text, cid, emotion=emotion, rate=rate, pitch=pitch, cache=cache
        )

    def stop_speaking(self) -> None:
        self._stream_cloud_text = ""
        self._stream_cloud_mode = False
        native_listener = self._active_native_local_listener()
        if native_listener is not None:
            native_listener.interrupt()
            return
        self.speaker.stop()

    def release_output_for_live_route(self) -> None:
        """Release the unified Local device owner before Gemini Live opens the same endpoints."""
        native_listener = self._active_native_local_listener(include_stopping=True)
        if native_listener is not None:
            self.stop_recording()
            if not native_listener.wait_for_shutdown(8.0):
                raise RuntimeError("Rust Local Voice did not release its audio devices for Gemini Live")
        self.stop_speaking()
        close_native = getattr(self.speaker, "_close_native_tts", None)
        if callable(close_native):
            close_native()

    def stream_reset(self, character_id: str | None = None) -> None:
        self._sync_tts_settings()
        settings = self.settings or {}
        cid = str(character_id or settings.get("active_character_id") or "kira").strip().lower()
        self._stream_character_id = cid
        profile = self.tts_bridge.profiles.get(cid, {})
        engine = str(profile.get("engine") or self.tts_bridge.default_engine).strip().lower()
        self._stream_cloud_mode = engine not in ("piper", "kitten")
        self._stream_cloud_text = ""
        self._stream_emotion = None
        native_listener = self._active_native_local_listener()
        self._stream_native_mode = native_listener is not None
        if self._stream_native_mode:
            self._sync_native_listener_settings(native_listener)
            native_listener.stream_reset(cid)
            return
        if self._stream_cloud_mode:
            self.speaker.stop()
            return
        try:
            self.speaker.stream_reset(character_id=cid)
        except TypeError:
            self.speaker.stream_reset()

    def stream_text(self, text: str, final: bool = False, *, character_id: str | None = None) -> None:
        cid = str(character_id or self._stream_character_id or "kira").strip().lower()
        self._stream_character_id = cid
        if getattr(self, "_stream_native_mode", False):
            native_listener = self._active_native_local_listener()
            if native_listener is not None:
                native_listener.stream_text(text, final=final, character_id=cid, emotion=self._stream_emotion)
            return
        if self._stream_cloud_mode:
            # Cloud backends without a streaming contract receive the final accumulated
            # text once, never every growing partial snapshot.
            self._stream_cloud_text = str(text or "")
            return
        try:
            self.speaker.stream_text(text, final=final, character_id=cid)
        except TypeError:
            self.speaker.stream_text(text, final=final)

    def stream_end(self) -> None:
        if getattr(self, "_stream_native_mode", False):
            native_listener = self._active_native_local_listener()
            self._stream_native_mode = False
            if native_listener is not None:
                native_listener.stream_end(emotion=self._stream_emotion)
            return
        if self._stream_cloud_mode:
            text = self._stream_cloud_text
            character_id = self._stream_character_id
            emotion = self._stream_emotion
            self._stream_cloud_text = ""
            self._stream_cloud_mode = False
            if text.strip():
                try:
                    self.tts_bridge.speak(text, character_id, emotion=emotion)
                except Exception as exc:
                    self.on_error(f"TTS synthesis failed: {type(exc).__name__}: {exc}")
            return
        self.speaker.stream_end()

    def play_file(self, path: str) -> None:
        native_listener = self._active_native_local_listener(include_stopping=True)
        if native_listener is not None:
            self.stop_recording()
            if not native_listener.wait_for_shutdown(8.0):
                raise RuntimeError("Rust Local Voice did not release its audio devices for file playback")
        self.speaker.play_file(path)

    def is_speaking(self) -> bool:
        native_listener = self._active_native_local_listener()
        if native_listener is not None:
            return native_listener.is_speaking()
        return bool(self.speaker.is_speaking())

    def begin_speaking(self) -> None:
        listener = self.listener
        if listener is not None:
            listener.begin_speaking()

    def end_speaking(self) -> None:
        listener = self.listener
        if listener is not None:
            listener.end_speaking()

    def unmute_if_idle(self) -> None:
        listener = self.listener
        if listener is not None and not self.is_speaking():
            listener.set_muted(False)

    def stop_all(self) -> None:
        self.stop_recording()
        self.stop_speaking()
