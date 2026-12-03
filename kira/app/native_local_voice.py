"""Opt-in adapter for the Rust-owned full-duplex Local Voice runtime."""
from __future__ import annotations

import os
from pathlib import Path
import sys
import tempfile
import threading
import time
from typing import Any, Callable

from ..speech_split import StreamSplitter, strip_think
from ..speech_fixes import SpeechFixes
from ..speech_text import clean_transcript, grace_for, is_hallucination, merge_text
from ..voice_text_bridge import call_rust
from ..voice_prosody import resolve_prosody


class NativeLocalVoiceListener:
    """VoiceListenerPort backed by one Rust LocalVoiceRuntime instance.

    Rust owns the CPAL capture/playback streams, VAD, ASR scheduling and Piper
    playback. This Python thread only polls bounded typed events and forwards
    them to the application callbacks.
    """

    _EVENTS = frozenset({
        "heard", "partial", "interrupted", "state", "error", "note", "finished",
        "playback_started", "playback_finished", "level", "runtime_error",
    })

    def __init__(
        self,
        settings: dict[str, Any],
        asr_manager: Any,
        *,
        runtime_factory: Callable[[], Any] | None = None,
        use_qt_relay: bool = True,
    ) -> None:
        if not isinstance(settings, dict):
            raise TypeError("settings must be a mutable dictionary")
        if asr_manager is None:
            raise TypeError("asr_manager is required")
        self.settings = settings
        self.asr_manager = asr_manager
        self._runtime_factory = runtime_factory
        self._callbacks: dict[str, list[Callable[..., Any]]] = {name: [] for name in self._EVENTS}
        self._relay = self._create_qt_relay() if use_qt_relay else None
        self._stop = threading.Event()
        self._ready = threading.Event()
        self._thread: threading.Thread | None = None
        self._runtime: Any = None
        self._runtime_lock = threading.RLock()
        self._runtime_error: BaseException | None = None
        self._last_runtime_fault_at = 0.0
        self._muted = False
        self._stream_splitter: StreamSplitter | None = None
        self._stream_consumed = ""
        self._stream_character_id = "kira"
        self.language = None if str(settings.get("stt_language") or "fa").strip().lower() in {"", "auto"} else str(settings.get("stt_language") or "fa")
        self.fixes = SpeechFixes()
        self._turn_hold = None
        try:
            from kira_voice_asr_bridge import TurnHoldBuffer
            self._turn_hold = TurnHoldBuffer(40)
        except (ImportError, OSError, TypeError):
            self._turn_hold = None
        self._pending = ""
        self._pending_until = 0.0
        self._pending_since = 0.0
        self._partial_last_text = ""
        self._speech_active = False
        self.engine_name = "Shenava · Rust Local Runtime"
        self.via = "local:shenava-rust-runtime"
        self.kira_level = 0.0
        self.kira_speaking = False
        self._playback_active = False
        self._playback_finish_pending = False

    def subscribe(self, event: str, callback: Callable[..., Any]):
        name = str(event or "").strip().lower()
        if name not in self._EVENTS:
            raise ValueError(f"unsupported native Voice event: {event!r}")
        if not callable(callback):
            raise TypeError("event callback must be callable")
        self._callbacks[name].append(callback)

        def unsubscribe() -> None:
            try:
                self._callbacks[name].remove(callback)
            except ValueError:
                pass

        return unsubscribe

    def _create_qt_relay(self):
        """Create a lazy Qt signal relay so UI callbacks run on their owning thread."""
        try:
            from PySide6.QtCore import QObject, Signal, Slot

            owner = self

            class _Relay(QObject):
                event = Signal(str, object)

                def __init__(self):
                    super().__init__()
                    self.event.connect(self.dispatch)

                @Slot(str, object)
                def dispatch(self, name, args):
                    owner._deliver(name, *tuple(args or ()))

            return _Relay()
        except (ImportError, RuntimeError):
            return None

    def _deliver(self, event: str, *args: Any) -> None:
        for callback in tuple(self._callbacks.get(event, ())):
            try:
                callback(*args)
            except Exception:
                continue

    def _emit(self, event: str, *args: Any) -> None:
        relay = self._relay
        if relay is not None:
            relay.event.emit(event, tuple(args))
            return
        self._deliver(event, *args)

    def _emit_runtime_fault(self, message: str) -> None:
        now = time.monotonic()
        if now - self._last_runtime_fault_at < 5.0:
            return
        self._last_runtime_fault_at = now
        detail = f"Recoverable Rust Local Voice runtime fault: {message}"
        self._emit("runtime_error", detail)
        self._emit("note", detail)

    def _is_hallucination(self, text: str) -> bool:
        native = call_rust("is_hallucination", str(text or ""), settings=self.settings)
        return bool(native) if native is not None else is_hallucination(text)

    def _clean_speech_transcript(self, text: str) -> str:
        native = call_rust("clean_transcript", str(text or ""), self.language, settings=self.settings)
        if native is None:
            return clean_transcript(text, self.language, self.fixes)
        cleaned = self.fixes.apply(native) if native else ""
        return "" if cleaned and self._is_hallucination(cleaned) else cleaned

    def _emit_partial(self, text: str) -> None:
        value = str(text or "").strip()
        if value == self._partial_last_text:
            return
        self._partial_last_text = value
        self._emit("partial", value)

    def _accept_asr_text(self, text: str) -> None:
        value = str(text or "").strip()
        if not value or self._is_hallucination(value):
            return
        self.fixes.refresh()
        cleaned = self._clean_speech_transcript(value)
        if not cleaned:
            return
        if self._turn_hold is not None:
            self._pending = self._turn_hold.push_segment(cleaned)
        else:
            merged = call_rust("merge_text", self._pending, cleaned, settings=self.settings)
            self._pending = str(merged) if merged is not None else merge_text(self._pending, cleaned)
            now = time.monotonic()
            grace = call_rust("grace_for", self._pending, settings=self.settings)
            self._pending_until = now + (float(grace) if grace is not None else grace_for(self._pending))
            self._pending_since = self._pending_since or now
        self._emit_partial(self._pending)

    def _flush_pending(self, force: bool = False) -> None:
        if self._speech_active:
            return
        if self._turn_hold is not None:
            self._pending = self._turn_hold.pending()
            if not self._pending:
                return
            if force:
                completed = self._turn_hold.flush()
            else:
                if not self._turn_hold.is_due():
                    return
                completed = self._turn_hold.take_due()
            if not completed:
                return
            pending = completed
        else:
            pending = self._pending
            if not pending:
                return
            now = time.monotonic()
            if not force and now < self._pending_until and now - self._pending_since < 40.0:
                return
        self.fixes.refresh()
        final_text = self._clean_speech_transcript(pending)
        self._pending, self._pending_since, self._pending_until = "", 0.0, 0.0
        if len(final_text) > 1:
            self._emit_partial("")
            self._emit("heard", final_text)
        else:
            self._emit_partial("")

    @staticmethod
    def _bounded_int(value: Any, default: int, low: int, high: int) -> int:
        try:
            return max(low, min(high, int(value)))
        except (TypeError, ValueError, OverflowError):
            return default

    def _build_runtime(self):
        if callable(self._runtime_factory):
            return self._runtime_factory()
        import kira_voice_tts_bridge
        from .. import local_voice
        from ..native_shenava import ShenavaNativeWorker

        engine_id, model_id = self.asr_manager.select(self.settings)
        if str(engine_id).strip().lower() != "shenava":
            raise RuntimeError(
                "Rust Local Voice requires the Shenava ASR engine; select Shenava or disable local_voice_runtime."
            )
        model_path, tokens_path = local_voice._resolve_shenava_model_files(model_id)
        host_path = ShenavaNativeWorker.resolve_host_path()
        root = Path(__file__).resolve().parents[2]
        temp_dir = Path(tempfile.gettempdir()) / "kira_local_voice_native"
        try:
            threads = self._bounded_int(os.environ.get("KIRA_ASR_THREADS", 4), 4, 1, 8)
            asr_timeout = self._bounded_int(os.environ.get("KIRA_ASR_TIMEOUT_SECONDS", 30), 30, 5, 120)
            tts_timeout = self._bounded_int(os.environ.get("KIRA_TTS_TIMEOUT_SECONDS", 120), 120, 5, 120)
        except Exception:
            threads, asr_timeout, tts_timeout = 4, 30, 120
        try:
            mic_gain = float(self.settings.get("mic_gain", 100)) / 100.0
        except (TypeError, ValueError, OverflowError):
            mic_gain = 1.0
        mic_gain_milli = max(500, min(3000, int(round(mic_gain * 1000))))
        return kira_voice_tts_bridge.LocalVoiceRuntime(
            str(host_path),
            str(model_path),
            str(tokens_path),
            sys.executable,
            str(root),
            str(temp_dir),
            str(self.settings.get("mic_device") or "").strip(),
            str(self.settings.get("output_device") or "").strip(),
            self._bounded_int(self.settings.get("mic_sensitivity", 100), 100, 50, 200),
            bool(self.settings.get("barge_in", True)),
            threads,
            asr_timeout,
            tts_timeout,
            1,
            mic_gain_milli,
        )

    def start(self) -> None:
        if self.is_running():
            return
        self._stop.clear()
        self._ready.clear()
        self._runtime_error = None
        self._thread = threading.Thread(
            target=self._run,
            name="Kira-Rust-LocalVoice",
            daemon=True,
        )
        self._thread.start()

    def _run(self) -> None:
        runtime = None
        try:
            self._emit("state", "loading")
            runtime = self._build_runtime()
            with self._runtime_lock:
                self._runtime = runtime
                if self._muted:
                    runtime.set_muted(True)
            self._ready.set()
            self._emit("state", "listening")
            next_level_at = 0.0
            while not self._stop.is_set():
                try:
                    with self._runtime_lock:
                        current = self._runtime
                        events = current.poll_events() if current is not None else ()
                except Exception as exc:
                    self._emit_runtime_fault(f"{type(exc).__name__}: {exc}")
                    self._stop.wait(0.05)
                    continue
                for event in events or ():
                    if not isinstance(event, dict):
                        continue
                    kind = str(event.get("type") or "").strip().lower()
                    message = str(event.get("message") or "")
                    if kind == "transcript_final":
                        self._accept_asr_text(str(event.get("text") or ""))
                        self._emit("state", "listening")
                    elif kind == "transcript_partial":
                        transcript = str(event.get("text") or "").strip()
                        if transcript and not self._is_hallucination(transcript):
                            self.fixes.refresh()
                            cleaned = self._clean_speech_transcript(transcript)
                            if cleaned:
                                self._emit_partial(cleaned)
                    elif kind == "speech_started":
                        self._speech_active = True
                        self._emit("state", "hearing")
                    elif kind == "speech_ended":
                        self._speech_active = False
                        self._emit("state", "transcribing")
                    elif kind == "playback_interrupted":
                        self._playback_finish_pending = True
                        self._emit("interrupted")
                    elif kind == "playback_started":
                        if not self._playback_active:
                            self._playback_active = True
                            self._emit("playback_started")
                    elif kind == "playback_finished":
                        self._playback_finish_pending = True
                    elif kind in {"synthesis_failed", "playback_error", "synthesis_cancelled", "playback_cancelled"}:
                        self._playback_finish_pending = True
                    elif kind in {"error", "asr_error"}:
                        self._playback_finish_pending = True
                        code = str(event.get("code") or "native_voice_error")
                        detail = f"[{code}] {message or 'Native Local Voice failed'}"
                        recoverable = (
                            kind == "asr_error"
                            or code.startswith(("asr_", "tts_", "playback_"))
                            or code in {"pending_audio_limit", "runtime_poll_failed", "runtime_poll_panicked"}
                        )
                        if recoverable:
                            self._emit("runtime_error", detail)
                            self._emit("note", detail)
                        else:
                            self._emit("error", detail)
                    elif kind == "device_lost":
                        self._playback_finish_pending = True
                        self._emit("error", f"[device_lost] {message or 'Audio device disconnected'}")
                try:
                    with self._runtime_lock:
                        active_runtime = self._runtime
                        still_speaking = bool(active_runtime is not None and active_runtime.is_speaking())
                except Exception as exc:
                    self._emit_runtime_fault(f"{type(exc).__name__}: {exc}")
                    still_speaking = self._playback_active
                if self._playback_finish_pending and not still_speaking:
                    self._playback_finish_pending = False
                    if self._playback_active:
                        self._playback_active = False
                        self._emit("playback_finished")
                self._flush_pending()
                now = time.monotonic()
                if now >= next_level_at:
                    try:
                        levels = self.poll_levels()
                        self._emit("level", float(levels.get("output_level", 0.0)))
                    except Exception as exc:
                        self._emit_runtime_fault(f"{type(exc).__name__}: {exc}")
                    next_level_at = now + 0.05
                self._stop.wait(0.01)
        except BaseException as exc:
            self._runtime_error = exc
            self._ready.set()
            self._emit("error", f"Rust Local Voice initialization/runtime failed: {type(exc).__name__}: {exc}")
        finally:
            with self._runtime_lock:
                current, self._runtime = self._runtime, None
            if current is not None:
                try:
                    current.close()
                except Exception as exc:
                    self._emit("error", f"Rust Local Voice shutdown failed: {type(exc).__name__}: {exc}")
            elif runtime is not None:
                try:
                    runtime.close()
                except Exception:
                    pass
            if self._playback_active:
                self._playback_active = False
                self._playback_finish_pending = False
                self._emit("playback_finished")
            self._emit("state", "stopped")
            self._emit("finished")

    def stop(self) -> None:
        self._stop.set()

    def is_running(self) -> bool:
        thread = self._thread
        return bool(thread is not None and thread.is_alive())

    def isRunning(self) -> bool:
        """Qt-compatible lifecycle probe used by the existing window controller."""
        return self.is_running()

    @property
    def raw_listener(self):
        """Match the UI adapter's finished-callback contract."""
        return self

    def wait_for_shutdown(self, timeout: float = 5.0) -> bool:
        thread = self._thread
        if thread is None:
            return True
        thread.join(max(0.0, float(timeout)))
        return not thread.is_alive()

    def _ready_runtime(self, timeout: float = 10.0):
        if not self._ready.wait(max(0.0, float(timeout))):
            raise RuntimeError("Rust Local Voice is still initializing")
        if self._runtime_error is not None:
            raise RuntimeError(str(self._runtime_error)) from self._runtime_error
        with self._runtime_lock:
            runtime = self._runtime
        if runtime is None:
            raise RuntimeError("Rust Local Voice session is not running")
        return runtime

    def set_muted(self, muted: bool) -> None:
        self._muted = bool(muted)
        try:
            with self._runtime_lock:
                runtime = self._runtime
                if runtime is not None:
                    runtime.set_muted(self._muted)
        except Exception as exc:
            self._emit_runtime_fault(f"{type(exc).__name__}: {exc}")

    def begin_speaking(self) -> None:
        self.kira_speaking = True
        # Rust detects playback directly from the shared device owner's output queue.

    def end_speaking(self) -> None:
        self.kira_speaking = False

    def interrupt(self) -> bool:
        try:
            with self._runtime_lock:
                runtime = self._runtime
                if runtime is None:
                    return False
                runtime.interrupt()
                self._playback_finish_pending = True
                return True
        except Exception as exc:
            self._emit_runtime_fault(f"{type(exc).__name__}: {exc}")
            return False

    def is_speaking(self) -> bool:
        try:
            with self._runtime_lock:
                runtime = self._runtime
                return bool(runtime is not None and runtime.is_speaking())
        except Exception as exc:
            self._emit_runtime_fault(f"{type(exc).__name__}: {exc}")
            return False

    def poll_levels(self) -> dict[str, Any]:
        with self._runtime_lock:
            runtime = self._runtime
            return dict(runtime.poll_levels()) if runtime is not None else {}

    def metrics(self) -> dict[str, Any]:
        with self._runtime_lock:
            runtime = self._runtime
            return dict(runtime.metrics()) if runtime is not None else {}

    def _profile(self, character_id: str) -> tuple[str | None, str | None]:
        profiles = self.settings.get("character_tts_profiles")
        profile = profiles.get(character_id, {}) if isinstance(profiles, dict) else {}
        if not isinstance(profile, dict):
            profile = {}
        engine = str(profile.get("engine") or self.settings.get("default_tts_backend") or self.settings.get("tts_engine") or "piper").strip().lower()
        if engine != "piper":
            raise RuntimeError(
                f"Character '{character_id}' uses '{engine}' TTS; the Rust Local runtime currently supports Piper only."
            )
        voice_id = str(profile.get("voice_id") or "").strip() or None
        if voice_id == "mana":
            model_id = None
        elif voice_id:
            model_id = voice_id
        else:
            model_id = str(self.settings.get("local_voice_tts_model") or "").strip() or None
        return voice_id, model_id

    def _speak_piece(
        self, text: str, character_id: str, emotion: Any = None,
        rate: Any = None, pitch: Any = None,
    ) -> int:
        runtime = self._ready_runtime()
        cid = str(character_id or "kira").strip().lower()
        if not cid or len(cid) > 80:
            raise ValueError("character_id must be a non-empty identifier")
        voice_id, model_id = self._profile(cid)
        base_rate = self._bounded_int(self.settings.get("voice_rate", 0), 0, -50, 50)
        session_rate = self._bounded_int(rate, 0, -50, 50)
        effective_rate = max(-50, min(50, base_rate + session_rate))
        rate_milli = max(500, min(1500, 1000 + effective_rate * 10))
        volume = self.settings.get("voice_volume", 0.9)
        try:
            volume_milli = max(0, min(2000, int(round(float(volume) * 1000))))
        except (TypeError, ValueError, OverflowError):
            volume_milli = 900
        emotion_ids = emotion.get("emotions", ()) if isinstance(emotion, dict) else emotion
        intensity = emotion.get("intensity") if isinstance(emotion, dict) else None
        if isinstance(emotion_ids, str):
            emotion_ids = (emotion_ids,)
        elif not isinstance(emotion_ids, (list, tuple, set)):
            emotion_ids = ()
        prosody = resolve_prosody(emotion_ids, intensity)
        try:
            pitch_offset = float(pitch or 0) * 0.03
        except (TypeError, ValueError, OverflowError):
            pitch_offset = 0.0
        try:
            pitch_milli = max(-550, min(550, int(round((float(prosody.get("pitch_semitones", 0.0)) + pitch_offset) * 1000))))
            length_scale_milli = max(500, min(1500, int(round(float(prosody.get("length_scale", 1.0)) * 1000))))
            noise_scale_milli = max(500, min(900, int(round(float(prosody.get("noise_scale", 0.667)) * 1000))))
            noise_w_milli = max(600, min(950, int(round(float(prosody.get("noise_w", 0.8)) * 1000))))
            comma_pause_ms = max(0, min(1500, int(prosody.get("pause_comma_ms", 180))))
            sentence_pause_ms = max(0, min(2500, int(prosody.get("pause_sentence_ms", 320))))
        except (TypeError, ValueError, OverflowError):
            pitch_milli, length_scale_milli, noise_scale_milli = 0, 1000, 667
            noise_w_milli, comma_pause_ms, sentence_pause_ms = 800, 180, 320
        return int(runtime.speak(
            str(text),
            cid,
            voice_id,
            model_id,
            rate_milli,
            volume_milli,
            pitch_milli,
            length_scale_milli,
            noise_scale_milli,
            noise_w_milli,
            comma_pause_ms,
            sentence_pause_ms,
        ))

    def speak(
        self, text: str, *, character_id: str = "kira", emotion: Any = None,
        rate: Any = None, pitch: Any = None,
    ):
        from ..speech_split import split_sentences

        pieces = split_sentences(str(text or ""))
        request_ids = []
        for piece in pieces:
            request_ids.append(self._speak_piece(piece, character_id, emotion, rate, pitch))
        return request_ids

    def stream_reset(self, character_id: str = "kira") -> None:
        self._stream_splitter = StreamSplitter()
        self._stream_consumed = ""
        self._stream_character_id = str(character_id or "kira").strip().lower()

    def stream_text(self, full_text: str, final: bool = False, *, character_id: str | None = None, emotion: Any = None):
        cid = str(character_id or self._stream_character_id or "kira").strip().lower()
        if cid != self._stream_character_id or self._stream_splitter is None:
            self.stream_reset(cid)
        clean = strip_think(full_text or "")
        delta = clean[len(self._stream_consumed):] if len(clean) >= len(self._stream_consumed) else ""
        if len(clean) >= len(self._stream_consumed):
            self._stream_consumed = clean
        pieces = self._stream_splitter.push(delta)
        if final:
            pieces.extend(self._stream_splitter.flush())
        return [self._speak_piece(piece, cid, emotion) for piece in pieces]

    def stream_end(self, *, emotion: Any = None):
        if self._stream_splitter is None:
            return []
        pieces = self._stream_splitter.flush()
        self._stream_splitter = None
        self._stream_consumed = ""
        return [self._speak_piece(piece, self._stream_character_id, emotion) for piece in pieces]

    def close_output_for_handoff(self) -> bool:
        self.stop()
        return self.wait_for_shutdown(8.0)
