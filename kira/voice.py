"""Kira local-only speech output: Piper synthesis and Qt audio playback."""
import atexit
from dataclasses import dataclass
from collections import deque
from pathlib import Path
import sys
import logging
import hashlib
import io
import json
import math
import os
import re
import shutil
import tempfile
import threading
import wave

from .config import DATA_DIR
from .voice_performance import measure as measure_voice_stage
from .voice_text_bridge import call_rust, new_stream_splitter
from .speech_split import StreamSplitter, split_sentences, strip_think
from .retry_utils import run_with_retry
from .leak_guard import strip_blocks, scrub_lines
from .voice_prosody import apply_audio_effects, resolve_prosody, split_comma_clauses, join_wavs_with_pauses, prepend_wav_silence
from PySide6.QtCore import QObject, Signal, Slot, QTimer, QElapsedTimer, QBuffer, QByteArray, QIODevice
from PySide6.QtMultimedia import QAudio, QAudioFormat, QAudioSink, QMediaDevices

SR = 24000
PIPER_FA = "Mana Persian Piper"
CACHE_DIR = DATA_DIR / "voice_cache"
CACHE_DIR.mkdir(exist_ok=True)
HOP_MS = 40
_CACHE_LOCK = threading.RLock()
_CACHE_VERSION = "local-persian-piper-emotion-v7"


def _valid_cached_envelope(envelope, frames, sample_rate):
    """Reject truncated, malformed, non-finite, or out-of-range lip-sync metadata."""
    if not isinstance(envelope, list) or frames <= 0 or sample_rate <= 0:
        return False
    hop = max(1, sample_rate * HOP_MS // 1000)
    expected = (frames + hop - 1) // hop
    return len(envelope) == expected and all(
        isinstance(value, (int, float)) and math.isfinite(value) and 0.0 <= value <= 1.0
        for value in envelope
    )


def _load_cached_audio(wav_path, meta_path):
    """Load a cache entry only when the envelope matches the exact WAV payload."""
    try:
        with open(wav_path, "rb") as stream:
            payload = stream.read()
        with wave.open(io.BytesIO(payload), "rb") as existing:
            frames = existing.getnframes()
            sample_rate = existing.getframerate()
        with open(meta_path, encoding="utf-8") as stream:
            metadata = json.load(stream)
        envelope = metadata.get("envelope") if isinstance(metadata, dict) else None
        if (
            isinstance(metadata, dict)
            and metadata.get("version") == 2
            and metadata.get("cache_key") == os.path.splitext(os.path.basename(wav_path))[0]
            and metadata.get("wav_sha256") == hashlib.sha256(payload).hexdigest()
            and metadata.get("frames") == frames
            and metadata.get("sample_rate") == sample_rate
            and _valid_cached_envelope(envelope, frames, sample_rate)
        ):
            return envelope
    except (OSError, ValueError, TypeError, EOFError, wave.Error, json.JSONDecodeError):
        return None
    return None


def _atomic_write(path, payload):
    """Publish a completed cache file atomically so readers never see partial output."""
    parent = os.path.dirname(path) or "."
    os.makedirs(parent, exist_ok=True)
    descriptor, temporary = tempfile.mkstemp(prefix=".kira-tts-", suffix=".tmp", dir=parent)
    try:
        with os.fdopen(descriptor, "wb") as stream:
            stream.write(payload)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
    except Exception:
        try:
            os.close(descriptor)
        except OSError:
            pass
        try:
            os.remove(temporary)
        except OSError:
            pass
        raise


PLAYBACK_START_TIMEOUT_MS = 8000   # a sentence that has not become audible by then is skipped


def _envelope(pcm, rate):
    """Loudness per 40 ms (0..1) from 16-bit samples; drives the mouth."""
    import numpy as np
    native = call_rust("envelope_i16", pcm.astype(np.int16, copy=False).tolist(), int(rate))
    if native is not None:
        return native
    a = pcm.astype(np.float32) / 32768.0
    hop = max(1, rate * HOP_MS // 1000)
    n = max(1, (len(a) + hop - 1) // hop)
    # Pad the final hop so even a very short valid utterance cannot fail reshape().
    padded = np.pad(a, (0, n * hop - len(a)))
    env = np.sqrt((padded.reshape(n, hop) ** 2).mean(axis=1))
    ref = float(np.percentile(env, 95)) or 1.0
    return (np.clip(env / ref, 0, 1) ** 0.8).tolist()


_EMOJI = re.compile("[\U0001F000-\U0001FAFF\u2600-\u27BF\uFE0F\u200d]")


def clean_for_speech(text):
    native = call_rust("clean_for_speech", str(text or ""))
    if native is not None:
        return native
    text = scrub_lines(strip_blocks(text))                          # analysis blocks / echoed notes are never spoken
    text = re.sub(r"\[(neutral|happy|excited|sad|bored|angry|shy|surprised|thinking)\]", "", text, flags=re.I)
    text = re.sub(r"https?://\S+", "", text)
    text = _EMOJI.sub("", text)
    text = re.sub(r"[*_`#>~|]", "", text)
    return re.sub(r"\s+", " ", text).strip()


def _split_sentences(text):
    native = call_rust("split_sentences", str(text or ""))
    return native if native is not None else split_sentences(text)


def _strip_think(text):
    native = call_rust("strip_think", str(text or ""))
    return native if native is not None else strip_think(text)



PREFETCH = 2                    # sentences made ahead of the one that is playing
STREAM_MARGIN = 40              # (reserved) characters kept back; the splitter itself waits for a safe boundary



class _PcmPlayer(QObject):
    """Plays one 16-bit PCM .wav straight through QAudioSink (no media demuxer, so it starts almost at once).

    The whole sentence is loaded into memory (Piper sentences are a few hundred KB at most) and pulled by the sink.
    Emits playingChanged(True) when audio really flows and playingChanged(False) when the buffer is used up."""
    playingChanged = Signal(bool)
    failed = Signal(str)

    def __init__(self, path, device, volume, parent=None):
        super().__init__(parent)
        with wave.open(path, "rb") as w:
            params, frames = w.getparams(), w.readframes(w.getnframes())
        if params.comptype != "NONE" or params.sampwidth != 2 or params.nframes <= 0:
            raise ValueError("فقط WAV خام ۱۶ بیتی پشتیبانی می‌شود")
        fmt = QAudioFormat()
        fmt.setSampleRate(int(params.framerate))
        fmt.setChannelCount(int(params.nchannels))
        fmt.setSampleFormat(QAudioFormat.SampleFormat.Int16)
        if not device.isFormatSupported(fmt):
            raise RuntimeError("دستگاه خروجی این قالب صدا را پشتیبانی نمی‌کند")
        self.duration_ms = int(1000 * params.nframes / max(1, params.framerate))
        self._active = False
        self._buffer = QBuffer(self)
        self._buffer.setData(QByteArray(frames))
        self._buffer.open(QIODevice.OpenModeFlag.ReadOnly)
        self._sink = QAudioSink(device, fmt, self)
        self._sink.setVolume(max(0.0, min(1.0, float(volume))))
        self._sink.stateChanged.connect(self._on_state)

    def start(self):
        self._sink.start(self._buffer)

    def isPlaying(self):
        return self._active

    def _on_state(self, state):
        if state == QAudio.State.ActiveState and not self._active:
            self._active = True
            self.playingChanged.emit(True)
        elif state in (QAudio.State.IdleState, QAudio.State.StoppedState):
            if self._sink.error() != QAudio.Error.NoError:
                self.failed.emit(f"خطای خروجی صدا ({self._sink.error().name})")
            elif self._active:
                self._active = False
                self.playingChanged.emit(False)

    def stop(self):
        try:
            self._sink.stateChanged.disconnect(self._on_state)      # a stop() from Speaker must not re-enter Speaker
        except (RuntimeError, TypeError):
            pass
        self._active = False
        self._sink.stop()


def _silent_remove(path):
    try:
        os.remove(path)
    except OSError:
        pass

@dataclass(frozen=True)
class ProfileSnapshot:
    """Immutable synthesis settings captured for one queued sentence."""
    character_id: str
    engine: str
    voice_id: str
    model_id: str
    rate: int
    local_enabled: bool
    prosody_items: tuple

    def prosody_dict(self):
        return dict(self.prosody_items)


class _Session:
    """One spoken reply: its sentences in order, what is already synthesized, and how far playback is."""

    def __init__(self, gen, rate=0, pitch=0, cache=False, keep=False, prosody=None,
                 character_id="kira", voice_id=None, emotion=None):
        self.gen, self.rate, self.pitch, self.cache, self.keep = gen, rate, pitch, cache, keep
        self.character_id = str(character_id or "kira").strip().lower()
        self.voice_id = str(voice_id or "").strip()
        self.emotion = emotion
        self.prosody = dict(prosody or resolve_prosody())
        self.splitter = new_stream_splitter() or StreamSplitter()
        self.consumed = ""              # cleaned reply text already handed to the splitter (streaming mode)
        self.sentences = []             # texts, in speaking order
        self.paths = {}                 # index -> already existing audio file (play_file)
        self.ready = {}                 # index -> (path, envelope) waiting for its turn; (None, []) = this sentence failed
        self.next_play = 0
        self.input_done = False
        self.playing = False
        self.worker = None
        self.cond = threading.Condition()
        self.error_sent = False
        self.streaming = False          # fed while the reply is still being written
        self.synthesizer = None          # optional injected cloud/backend sentence synthesizer
        self.profile_snapshot = None     # immutable snapshot for the sentence currently being synthesized


class Speaker(QObject):
    """Speaks a reply sentence by sentence: the first sentence is made and played while the following ones are already
    being made (PREFETCH ahead), so speech starts after ONE short sentence instead of after the whole reply.

    started / finished / level are emitted once for the whole reply (the microphone logic depends on that)."""
    started = Signal()
    finished = Signal()
    cancelled = Signal()
    level = Signal(float)
    error = Signal(str)
    _ready = Signal(int, int, str, list)
    _failed = Signal(int, str)

    def __init__(self, settings, parent=None):
        super().__init__(parent)
        self.settings = settings            # shared dict, read on every call
        self._tmp = tempfile.mkdtemp(prefix="kira_tts_")
        atexit.register(shutil.rmtree, self._tmp, True)      # do not leave kira_tts_* folders in %TEMP% after every launch
        self._gen = 0
        self._session = None
        self._worker_lock = threading.Lock()
        self._worker_threads = set()
        self._fx = None
        self._out = None
        self._env = []
        self._began = False                 # audio of this reply has started (and not finished yet)
        self._item_began = False            # the current sentence is audible
        self._wav = None
        self._keep = False
        self._prosody = resolve_prosody()  # direct/non-streaming speech must start with a defined neutral profile
        self._clock = QElapsedTimer()
        self._timer = QTimer(self)
        self._timer.setInterval(HOP_MS)
        self._timer.timeout.connect(self._tick)
        self._ready.connect(self._on_ready)
        self._failed.connect(self._on_failed)
        # Windows can invalidate the audio device (headset/Bluetooth/driver change, a game taking the device):
        # "AUDCLNT_E_DEVICE_INVALIDATED". Keeping a QMediaDevices alive lets Qt notice the change; each new
        # sentence is then bound to the CURRENT default output instead of a stale one.
        self._devices = None            # created lazily on first playback (needs a working audio backend)
        self._prefer_default_output = False  # do not reuse a stale endpoint after Windows invalidates it
        self._stream_dead = False       # a live reply was stopped (barge-in / stop / device change): its rest is NOT spoken
        self._stream_character_id = "kira"
        self._native_tts = None
        self._native_tts_timer = QTimer(self)
        self._native_tts_timer.setInterval(20)
        self._native_tts_timer.timeout.connect(self._poll_native_tts)
        self._native_session_gen = None
        self._native_python_audio = False
        self._native_request_id = 1
        self._native_pending_sentences = deque()
        self._native_request_map = {}
        atexit.register(self._close_native_tts)
        self._tts_warmup_timer = None
        if bool(self.settings.get("local_voice_tts", True)):
            # Let the window paint and the event loop settle before optional model warm-up.
            self._tts_warmup_timer = QTimer(self)
            self._tts_warmup_timer.setSingleShot(True)
            self._tts_warmup_timer.timeout.connect(self._warmup_local_tts)
            self._tts_warmup_timer.start(10000)

    def _warmup_local_tts(self):
        self._tts_warmup_timer = None
        if not bool(self.settings.get("local_voice_tts", True)) or self._native_tts_enabled():
            return
        try:
            from . import local_voice
            selected_tts = str(self.settings.get("local_voice_tts_model") or "").strip()

            def prepare_local_tts():
                # First-run setup (Piper package + default Mana voice) is intentionally
                # performed off the Qt thread. ensure_tts_ready stores diagnostics on failure.
                try:
                    local_voice.ensure_tts_ready(selected_tts)
                except Exception:
                    pass

            threading.Thread(
                target=prepare_local_tts,
                daemon=True,
                name="kira-tts-setup",
            ).start()
        except Exception:
            pass

    def _native_tts_enabled(self):
        from .voice_backend.native_flags import resolve_native_flag

        return resolve_native_flag("tts", self.settings).effective

    def _ensure_native_tts(self, turn_epoch):
        if self._native_tts is not None:
            return True
        if not self._native_tts_enabled():
            return False
        try:
            import kira_voice_tts_bridge
            try:
                timeout = max(5, min(120, int(float(os.environ.get("KIRA_TTS_TIMEOUT_SECONDS", "120")))))
            except (TypeError, ValueError, OverflowError):
                timeout = 120
            output_device = "" if self._prefer_default_output else str(
                self.settings.get("output_device") or ""
            ).strip()
            temp_dir = Path(tempfile.gettempdir()) / "kira_tts_native"
            self._native_tts = kira_voice_tts_bridge.TtsRuntime(
                sys.executable,
                str(Path(__file__).resolve().parents[1]),
                str(temp_dir),
                output_device,
                int(turn_epoch),
                timeout,
            )
            self._native_session_gen = int(turn_epoch)
            self._native_tts_timer.start()
            self._watch_devices()
            return True
        except Exception as exc:
            self._close_native_tts()
            self._report(
                f"راه‌اندازی خروجی Rust TTS ناموفق بود؛ مسیر پشتیبان فعال می‌شود: {type(exc).__name__}: {exc}"
            )
            return False

    def _activate_native_session(self, session):
        if not self._ensure_native_tts(session.gen):
            return False
        if self._native_session_gen != session.gen:
            try:
                self._native_tts.begin_turn(int(session.gen))
                self._native_session_gen = int(session.gen)
            except Exception as exc:
                self._report(f"شروع نوبت Rust TTS ناموفق بود: {type(exc).__name__}: {exc}")
                self._close_native_tts()
                return False
        return True

    def _pump_native_sentences(self):
        runtime = self._native_tts
        if runtime is None:
            return
        while self._native_pending_sentences:
            generation, index, text, snapshot = self._native_pending_sentences[0]
            session = self._session
            if generation != self._gen or session is None or session.gen != generation:
                self._native_pending_sentences.popleft()
                continue
            if snapshot.engine != "piper" or not snapshot.local_enabled:
                self._native_pending_sentences.popleft()
                self._report("مسیر Rust TTS فقط برای Piper محلی فعال است؛ جمله به مسیر پشتیبان منتقل شد.")
                continue
            prosody = snapshot.prosody_dict()
            try:
                volume = float(self.settings.get("voice_volume", 0.9))
            except (TypeError, ValueError):
                volume = 0.9
            volume_milli = max(0, min(2000, int(round(volume * 1000))))
            rate_milli = max(500, min(1500, 1000 + int(snapshot.rate) * 10))
            pitch_milli = max(-550, min(550, int(round(float(prosody.get("pitch_semitones", 0.0)) * 1000))))
            length_scale_milli = max(500, min(1500, int(round(float(prosody.get("length_scale", 1.0)) * 1000))))
            noise_scale_milli = max(500, min(900, int(round(float(prosody.get("noise_scale", 0.667)) * 1000))))
            noise_w_milli = max(600, min(950, int(round(float(prosody.get("noise_w", 0.8)) * 1000))))
            comma_pause_ms = max(0, min(1500, int(prosody.get("pause_comma_ms", 180))))
            sentence_pause_ms = max(0, min(2500, int(prosody.get("pause_sentence_ms", 320))))
            request_id = self._native_request_id
            try:
                runtime.submit_sentence(
                    request_id=request_id,
                    turn_epoch=int(generation),
                    sentence_index=int(index),
                    character_id=snapshot.character_id,
                    text=text,
                    voice_id=snapshot.voice_id,
                    model_id=snapshot.model_id,
                    rate_milli=rate_milli,
                    volume_milli=volume_milli,
                    pitch_milli=pitch_milli,
                    length_scale_milli=length_scale_milli,
                    noise_scale_milli=noise_scale_milli,
                    noise_w_milli=noise_w_milli,
                    comma_pause_ms=comma_pause_ms,
                    sentence_pause_ms=sentence_pause_ms,
                )
            except Exception as exc:
                if "queue is full" in str(exc).casefold():
                    break
                self._native_pending_sentences.popleft()
                self._report(f"ارسال جمله به صف Rust TTS ناموفق بود: {type(exc).__name__}: {exc}")
                continue
            self._native_pending_sentences.popleft()
            self._native_request_map[request_id] = (generation, index)
            self._native_request_id = 1 if request_id >= (1 << 64) - 1 else request_id + 1

    def _pump_native_ready(self):
        runtime = self._native_tts
        session = self._session
        if runtime is None or session is None or session.gen != self._gen or session.playing:
            return
        while session.next_play in session.ready:
            index = session.next_play
            path, envelope = session.ready.pop(index)
            if not path:
                self._advance(session)
                continue
            try:
                volume = float(self.settings.get("voice_volume", 0.9))
            except (TypeError, ValueError):
                volume = 0.9
            volume_milli = max(0, min(2000, int(round(volume * 1000))))
            request_id = self._native_request_id
            try:
                runtime.play_wav(
                    request_id, int(session.gen), session.character_id, str(path), volume_milli
                )
            except Exception as exc:
                self._report(f"ارسال WAV به صف پخش Rust ناموفق بود: {type(exc).__name__}: {exc}")
                self._remove_temp(path)
                self._advance(session)
                continue
            session.playing = True
            self._native_request_map[request_id] = (session.gen, index)
            self._native_request_id = 1 if request_id >= (1 << 64) - 1 else request_id + 1
            self._remove_temp(path)
            return

    def _complete_native_python_request(self, request_id, generation):
        mapping = self._native_request_map.pop(request_id, None)
        if not self._native_python_audio or mapping is None:
            return
        request_generation, sentence_index = mapping
        session = self._session
        if (
            session is not None
            and request_generation == generation == self._gen
            and session.gen == generation
            and session.playing
            and sentence_index == session.next_play
        ):
            session.playing = False
            self._advance(session)

    def _poll_native_tts(self):
        runtime = self._native_tts
        if runtime is None:
            self._native_tts_timer.stop()
            return
        try:
            events = runtime.poll_events()
            for event in events:
                event_type = str(event.get("type") or "")
                request_id = int(event.get("request_id") or 0)
                generation = int(event.get("turn_epoch") or 0)
                if event_type == "playback_started":
                    if generation == self._native_session_gen and not self._began:
                        self._began = True
                        self._item_began = True
                        self.started.emit()
                elif event_type == "playback_finished":
                    self._complete_native_python_request(request_id, generation)
                    self._item_began = False
                elif event_type in {"synthesis_failed", "playback_error"}:
                    self._complete_native_python_request(request_id, generation)
                    self._report(str(event.get("message") or "خطای Rust TTS"))
                elif event_type in {"synthesis_cancelled", "playback_cancelled"}:
                    self._complete_native_python_request(request_id, generation)
                elif event_type in {"device_error", "device_lost"}:
                    self._report(str(event.get("message") or "دستگاه خروجی Rust TTS قطع شد."))
                    self._session = None
                    self._close_native_tts()
                    self._end()
                    return
            levels = runtime.poll_levels()
            self.level.emit(float(levels.get("level", 0.0)))
            if self._native_python_audio:
                self._pump_native_ready()
            else:
                self._pump_native_sentences()
            session = self._session
            if session is not None and session.gen == self._gen and session.input_done and runtime.is_idle():
                if self._native_python_audio:
                    worker_done = session.worker is None or not session.worker.is_alive()
                    synthesis_done = session.next_play >= len(session.sentences) and not session.ready
                    should_finish = worker_done and synthesis_done
                else:
                    should_finish = not self._native_pending_sentences
                if should_finish:
                    self._session = None
                    self._end()
        except Exception as exc:
            self._report(f"خطای پل Rust TTS: {type(exc).__name__}: {exc}")
            self._session = None
            self._close_native_tts()
            self._end()

    def _close_native_tts(self):
        try:
            self._native_tts_timer.stop()
        except Exception:
            pass
        runtime, self._native_tts = self._native_tts, None
        self._native_session_gen = None
        self._native_python_audio = False
        self._native_pending_sentences.clear()
        self._native_request_map.clear()
        if runtime is not None:
            try:
                runtime.close()
            except Exception:
                pass

    def _watch_devices(self):
        if self._devices is None:
            try:
                self._devices = QMediaDevices(self)
                self._devices.audioOutputsChanged.connect(self._on_devices_changed)
            except Exception:
                self._devices = None

    @staticmethod
    def _same_output_device(left, right):
        if left is None or right is None:
            return left is right
        try:
            left_id, right_id = bytes(left.id()), bytes(right.id())
            if left_id and right_id:
                return left_id == right_id
        except Exception:
            pass
        try:
            return left.description() == right.description()
        except Exception:
            return left is right

    def _system_default_output(self):
        """Resolve the Windows default with an enumerated endpoint as a last resort."""
        try:
            device = QMediaDevices.defaultAudioOutput()
            if device is not None and not device.isNull():
                return device
            outputs = QMediaDevices.audioOutputs()
            return outputs[0] if outputs else None
        except Exception:
            return None

    def _fallback_output(self, excluded):
        """Find a different endpoint after the configured output rejects a WAV format."""
        try:
            candidates = []
            default = QMediaDevices.defaultAudioOutput()
            if default is not None and not default.isNull():
                candidates.append(default)
            candidates.extend(QMediaDevices.audioOutputs())
            for candidate in candidates:
                if candidate is not None and not candidate.isNull() and not self._same_output_device(candidate, excluded):
                    return candidate
        except Exception:
            return None
        return None

    def _default_output(self):
        """Use the saved endpoint when available, otherwise use the current Windows default."""
        try:
            wanted = "" if self._prefer_default_output else str(self.settings.get("output_device") or "").strip()
            if wanted:
                for dev in QMediaDevices.audioOutputs():
                    if dev.description() == wanted:
                        return dev
            return self._system_default_output()
        except Exception:
            return self._system_default_output()

    def _on_devices_changed(self):
        # Windows may invalidate an endpoint without removing its friendly name.
        # Prefer the system default after a device-change notification.
        self._prefer_default_output = True
        self._close_native_tts()
        if self._fx is not None:
            self.error.emit("دستگاه خروجی صدا تغییر کرد؛ پخش فعلی متوقف شد و از خروجی پیش‌فرض ویندوز استفاده می‌شود.")
        self.stop()

    # ---- public ----
    def speak(self, text, rate=None, pitch=None, cache=False, *, character_id="kira", emotion=None, voice_id=None):
        """Speak a complete text using the requested character's configured engine and voice."""
        try:
            pieces = [c for c in (clean_for_speech(x) for x in _split_sentences(text)) if c]
            if not pieces:
                return
            if isinstance(emotion, dict):
                emotion_ids = emotion.get("emotions") or ()
                emotion_intensity = emotion.get("intensity")
            else:
                emotion_ids = emotion
                emotion_intensity = None
            if isinstance(emotion_ids, str):
                emotion_ids = [emotion_ids]
            elif not isinstance(emotion_ids, (list, tuple, set)):
                emotion_ids = ()
            prosody = (
                dict(resolve_prosody(emotion_ids, emotion_intensity))
                if emotion_ids is not None else dict(self._prosody)
            )
            self.stop()
            self._prosody = prosody
            sess = self._new_session(
                rate, pitch, cache, character_id=character_id,
                voice_id=voice_id, emotion=emotion_ids,
            )
            sess.prosody = dict(prosody)
            sess.input_done = True
            self._enqueue(sess, pieces)
        except Exception as e:                # a voice problem must never break the chat
            self._report(f"شروع صدا ناموفق بود: {type(e).__name__}: {e}")

    def speak_with_synthesizer(
        self, text, synthesizer, *, character_id="kira", voice_id=None,
        emotion=None, rate=None, pitch=None, cache=False,
    ):
        """Run an injected sentence synthesizer off the Qt thread using the normal playback queue."""
        if not callable(synthesizer):
            raise TypeError("synthesizer must be callable")
        try:
            pieces = [piece for piece in (clean_for_speech(item) for item in _split_sentences(text)) if piece]
            if not pieces:
                return
            emotion_ids = [emotion] if isinstance(emotion, str) else emotion
            prosody = dict(resolve_prosody(emotion_ids)) if emotion_ids is not None else dict(self._prosody)
            self.stop()
            self._prosody = prosody
            session = self._new_session(
                rate, pitch, cache, character_id=character_id,
                voice_id=voice_id, emotion=emotion_ids,
            )
            session.prosody = dict(prosody)
            session.sentences = pieces
            session.input_done = True
            session.synthesizer = synthesizer
            if self._native_tts_enabled() and self._activate_native_session(session):
                self._native_python_audio = True
                self._start_worker(session)
            else:
                self._close_native_tts()
                self._start_worker(session)
        except Exception as exc:
            self._report(f"شروع صدای ابری ناموفق بود: {type(exc).__name__}: {exc}")

    def prepare_generated_audio(self, audio: bytes, tag: str):
        """Validate a generated WAV and stage it in Speaker's managed temporary directory."""
        safe_tag = re.sub(r"[^a-zA-Z0-9_-]", "_", str(tag or "cloud"))
        return self._save_local_wav(
            f"generated_{safe_tag}", audio, False, "", ""
        )

    def stream_active(self):
        s = self._session
        return s is not None and not s.input_done

    def stream_text(self, full_text, final=False, *, character_id=None):
        """Speak a reply WHILE it is being written. `full_text` is the cleaned reply so far (it only grows); every sentence that is
        complete is queued at once, the unfinished tail waits. final=True also speaks the tail."""
        try:
            if self._stream_dead:
                return
            cid = str(character_id or self._stream_character_id or "kira").strip().lower()
            self._stream_character_id = cid
            s = self._session
            if s is None or s.input_done or s.character_id != cid:
                prosody = dict(self._prosody)
                self.stop()
                self._stream_dead = False
                self._prosody = prosody
                s = self._new_session(None, None, False, character_id=cid)
                s.streaming = True
            full_text = _strip_think(full_text or "")
            delta = full_text[len(s.consumed):] if len(full_text) > len(s.consumed) else ""
            s.consumed = full_text if len(full_text) >= len(s.consumed) else s.consumed
            pieces = s.splitter.push(delta)
            if final:
                pieces += s.splitter.flush()
                s.input_done = True
            self._enqueue(s, pieces)
            if final:
                with s.cond:
                    s.cond.notify_all()
                self._pump()
        except Exception as e:
            self._report(f"شروع صدا ناموفق بود: {type(e).__name__}: {e}")

    def stream_reset(self, character_id=None):
        """Start a new character-scoped reply with neutral prosody."""
        self._stream_dead = False
        if character_id is not None:
            self._stream_character_id = str(character_id or "kira").strip().lower()
        self.set_emotion((), 0)

    def set_emotion(self, emotions=(), intensity=None):
        """Bind parsed reply emotion to the current and upcoming sentence synthesis."""
        self._prosody = resolve_prosody(emotions, intensity)
        session = self._session
        if session is not None and session.streaming:
            # Share the lock used by synthesis when it snapshots a sentence profile.
            # Running synthesis remains consistent; queued sentences get the new emotion.
            with session.cond:
                session.prosody = dict(self._prosody)

    def stream_end(self):
        """The reply is complete: speak what is left, then finish."""
        if self._session is not None and not self._session.input_done:
            self.stream_text(self._session.consumed, final=True)

    def play_file(self, path):
        """Play a user-supplied WAV through Rust when enabled; retain the Qt fallback."""
        try:
            self.stop()
            sess = self._new_session(None, None, False, keep=True)
            sess.sentences = [""]
            sess.paths[0] = str(path)
            sess.input_done = True
            if str(path).lower().endswith(".wav") and self._activate_native_session(sess):
                self._native_python_audio = False
                try:
                    volume = float(self.settings.get("voice_volume", 0.9))
                except (TypeError, ValueError):
                    volume = 0.9
                volume_milli = max(0, min(2000, int(round(volume * 1000))))
                request_id = self._native_request_id
                try:
                    self._native_tts.play_wav(
                        request_id, int(sess.gen), sess.character_id, str(path), volume_milli
                    )
                    self._native_request_map[request_id] = (sess.gen, 0)
                    self._native_request_id = 1 if request_id >= (1 << 64) - 1 else request_id + 1
                    return
                except Exception as exc:
                    self._report(f"پخش WAV با Rust ناموفق بود؛ مسیر پشتیبان فعال می‌شود: {type(exc).__name__}: {exc}")
                    self._close_native_tts()
            self._close_native_tts()
            self._start_worker(sess)
        except Exception as e:
            self._report(f"پخش فایل صدا ناموفق بود: {type(e).__name__}: {e}")

    def _report(self, message):
        """Tell the UI about a voice problem without ever raising (the UI shows it at most once per 10 minutes)."""
        try:
            self.error.emit(message)
        except Exception:
            pass

    def _drop_player(self, fx, out):
        """Detach and release a player. Tolerates a C++ object that is already gone or a half-initialised player."""
        if fx is not None:
            # QObject destruction disconnects its signals. Avoid manually disconnecting
            # PySide bound slots after Qt may already have invalidated the wrapper.
            for call in ("stop", "deleteLater"):
                try:
                    getattr(fx, call)()
                except Exception:
                    pass
        if out is not None:
            try:
                out.deleteLater()
            except Exception:
                pass

    def stop(self):
        """Stop everything: the sentence that plays, the ones already made and the ones still being made. Safe to call any number
        of times, with nothing playing, and from inside a player signal.

        The player is taken out of `self._fx` BEFORE it is stopped: stopping a player may emit a state signal that
        calls stop() again, and the inner call used to set `self._fx = None` under the outer one (-> NoneType.deleteLater)."""
        self._gen += 1
        if self._native_tts is not None:
            try:
                self._native_tts.begin_turn(int(self._gen))
                self._native_session_gen = int(self._gen)
            except Exception as exc:
                self._report(f"لغو نوبت Rust TTS ناموفق بود: {type(exc).__name__}: {exc}")
                self._close_native_tts()
        self._native_pending_sentences.clear()
        self._native_request_map.clear()
        try:
            self._timer.stop()
        except Exception:
            pass
        sess, self._session = self._session, None
        if sess is not None:
            self.cancelled.emit()
        if sess is not None and sess.streaming and not sess.input_done:
            self._stream_dead = True                            # do not restart the same reply from the middle
        if sess is not None:
            with sess.cond:
                sess.cond.notify_all()                          # wakes the worker: it sees the new generation and exits
            for path, _env in list(sess.ready.values()):        # sentences that were made but never played
                self._remove_temp(path)
            sess.ready.clear()
        fx, out = self._fx, self._out
        self._fx = None
        self._out = None
        self._drop_player(fx, out)
        try:
            self._end()
        except Exception:
            pass

    # ---- sessions ----
    def _new_session(self, rate, pitch, cache, keep=False, *, character_id="kira", voice_id=None, emotion=None):
        self._gen += 1
        emotion_ids = [emotion] if isinstance(emotion, str) else emotion
        prosody = resolve_prosody(emotion_ids) if emotion_ids is not None else self._prosody
        s = _Session(
            self._gen, int(rate or 0), int(pitch or 0), bool(cache), keep, prosody,
            character_id=character_id, voice_id=voice_id, emotion=emotion,
        )
        self._session = s
        return s

    def _snapshot_profile(self, session, text):
        """Freeze character routing and prosody before a sentence enters synthesis."""
        profile_map = self.settings.get("character_tts_profiles") or {}
        character_id = str(getattr(session, "character_id", "kira") or "kira").strip().lower()
        profile = profile_map.get(character_id, {}) if isinstance(profile_map, dict) else {}
        profile = profile if isinstance(profile, dict) else {}
        engine = str(
            profile.get("engine")
            or self.settings.get("default_tts_backend")
            or self.settings.get("tts_engine")
            or "piper"
        ).strip().lower()
        if engine not in ("piper", "kitten"):
            engine = str(self.settings.get("tts_engine") or "piper").strip().lower()
            if engine not in ("piper", "kitten"):
                engine = "piper"

        voice_id = str(getattr(session, "voice_id", "") or profile.get("voice_id") or "").strip()
        if engine == "kitten" and self._ARABIC_SCRIPT.search(str(text)):
            # KittenTTS is English-only; keep Persian/Arabic speech on Piper.
            engine, voice_id = "piper", ""

        if engine == "kitten":
            model_id = str(
                voice_id or profile.get("model") or self.settings.get("kitten_model") or "mini"
            ).strip().lower()
        elif voice_id == "mana":
            model_id = ""
        elif voice_id:
            model_id = voice_id
        else:
            model_id = str(self.settings.get("local_voice_tts_model") or "").strip()

        try:
            base_rate = int(self.settings.get("voice_rate", 0))
        except (TypeError, ValueError):
            base_rate = 0
        try:
            session_rate = int(getattr(session, "rate", 0) or 0)
        except (TypeError, ValueError):
            session_rate = 0
        rate = max(-50, min(50, base_rate + session_rate))
        with session.cond:
            prosody = dict(session.prosody or resolve_prosody())
        try:
            pitch_offset = float(getattr(session, "pitch", 0) or 0) * 0.03
        except (TypeError, ValueError):
            pitch_offset = 0.0
        prosody["pitch_semitones"] = max(
            -0.55,
            min(0.55, float(prosody.get("pitch_semitones", 0.0)) + pitch_offset),
        )
        return ProfileSnapshot(
            character_id=character_id,
            engine=engine,
            voice_id=voice_id,
            model_id=model_id,
            rate=rate,
            local_enabled=bool(self.settings.get("local_voice_tts", True)),
            prosody_items=tuple(sorted(prosody.items())),
        )

    def _enqueue(self, s, pieces):
        pieces = [c for c in (clean_for_speech(x) for x in pieces) if c]
        if not pieces:
            return
        snapshots = [self._snapshot_profile(s, piece) for piece in pieces]
        native_eligible = (
            self._native_tts_enabled()
            and all(snapshot.local_enabled for snapshot in snapshots)
        )
        if native_eligible and self._activate_native_session(s):
            with s.cond:
                start_index = len(s.sentences)
                s.sentences.extend(pieces)
                s.cond.notify_all()
            if all(snapshot.engine == "piper" for snapshot in snapshots):
                self._native_python_audio = False
                for offset, (piece, snapshot) in enumerate(zip(pieces, snapshots)):
                    self._native_pending_sentences.append(
                        (s.gen, start_index + offset, piece, snapshot)
                    )
                self._pump_native_sentences()
            else:
                # Kitten remains hosted by the existing Python adapter; its WAV
                # is handed to the Rust playback queue without a second output owner.
                self._native_python_audio = True
                self._start_worker(s)
            return
        if self._native_tts is not None:
            self._close_native_tts()
        with s.cond:
            s.sentences.extend(pieces)
            s.cond.notify_all()
        self._start_worker(s)

    def _start_worker(self, s):
        with self._worker_lock:
            self._worker_threads = {
                worker for worker in self._worker_threads if worker.is_alive()
            }
            if s.worker is not None and s.worker.is_alive():
                return

            worker = threading.Thread(
                target=self._run_session,
                args=(s,),
                daemon=True,
                name=f"kira-tts-{s.gen}",
            )
            s.worker = worker
            self._worker_threads.add(worker)
            try:
                worker.start()
            except Exception:
                self._worker_threads.discard(worker)
                s.worker = None
                raise

    def is_idle(self):
        """Return True only after synthesis and playback queues have drained."""
        if self._native_tts is not None:
            session = self._session
            if session is not None and not session.input_done:
                return False
            if self._native_python_audio and session is not None:
                worker_done = session.worker is None or not session.worker.is_alive()
                if not worker_done or session.next_play < len(session.sentences) or session.ready:
                    return False
            return not self._native_pending_sentences and self._native_tts.is_idle()
        with self._worker_lock:
            self._worker_threads = {
                worker for worker in self._worker_threads if worker.is_alive()
            }
            return not self._worker_threads

    def _remove_temp(self, path):
        try:
            if path and path.startswith(self._tmp):
                os.remove(path)
        except OSError:
            pass

    # ---- worker thread: makes the sentences in order, never more than PREFETCH ahead of playback ----
    def _run_session(self, s):
        idx = 0
        while True:
            with s.cond:
                while True:
                    if s.gen != self._gen:
                        return
                    if idx < len(s.sentences) and idx <= s.next_play + PREFETCH:
                        break
                    if s.input_done and idx >= len(s.sentences):
                        return
                    s.cond.wait(0.25)
                text = s.sentences[idx]
            try:
                profile_snapshot = self._snapshot_profile(s, text)
                with s.cond:
                    s.profile_snapshot = profile_snapshot
                if idx in s.paths:
                    result = (s.paths[idx], [])
                elif callable(s.synthesizer):
                    result = run_with_retry(
                        lambda: s.synthesizer(text, s),
                        cancel_event=lambda: s.gen != self._gen,
                    )
                else:
                    result = run_with_retry(
                        lambda: self._synth(s, idx, text, profile_snapshot),
                        cancel_event=lambda: s.gen != self._gen,
                    )
            except Exception as exc:
                result = None
                if s.gen == self._gen:
                    self._failed.emit(
                        s.gen, f"ساخت صدا ناموفق بود: {type(exc).__name__}: {exc}"
                    )
            if s.gen != self._gen:
                if result:
                    self._remove_temp(result[0])
                return
            self._ready.emit(
                s.gen, idx, result[0] if result else "", result[1] if result else []
            )
            idx += 1

    def _synth(self, s, idx, text, profile_snapshot=None):
        """Synthesize one sentence using its immutable character/profile snapshot."""
        from . import local_voice
        from .voice_prosody import expand_persian_numbers

        snapshot = profile_snapshot or self._snapshot_profile(s, text)
        if not snapshot.local_enabled:
            raise RuntimeError("استفاده از TTS محلی غیرفعال است؛ از بخش مدل‌های Local آن را فعال کن.")
        if snapshot.engine == "kitten":
            return self._synth_kitten(s, idx, text, snapshot)

        model_path = snapshot.model_id
        try:
            local_voice.ensure_tts_ready(model_path)
            self._tts_fallback_for = ""
        except Exception as selected_error:
            if not model_path:
                raise
            previous_failure = getattr(self, "_tts_fallback_for", "")
            self._tts_fallback_for = model_path
            try:
                local_voice.ensure_tts_ready("")
            except Exception as fallback_error:
                raise RuntimeError(
                    "مدل Piper انتخاب‌شده آماده نشد و صدای پیش‌فرض Mana هم قابل بارگذاری نیست؛ "
                    f"مدل انتخابی: {type(selected_error).__name__}: {selected_error}؛ "
                    f"مدل پیش‌فرض: {type(fallback_error).__name__}: {fallback_error}"
                ) from fallback_error
            if previous_failure != model_path:
                logging.getLogger(__name__).warning(
                    "Selected local Piper voice is unavailable; using the bundled Mana voice: %s: %s",
                    type(selected_error).__name__, selected_error,
                )
            model_path = ""

        spoken_text = expand_persian_numbers(local_voice.normalize_persian_tts_text(text))
        if not spoken_text:
            raise RuntimeError("متن قابل‌خواندن برای تولید صدا باقی نمانده است.")
        rate = snapshot.rate
        prosody = snapshot.prosody_dict()
        identity = local_voice.tts_cache_identity(model_path) if s.cache else model_path
        cache_identity = {
            "version": _CACHE_VERSION,
            "character_id": snapshot.character_id,
            "engine": snapshot.engine,
            "voice_id": snapshot.voice_id,
            "model_identity": repr(identity),
            "rate": rate,
            "prosody": prosody,
            "leading_pause_ms": prosody["pause_sentence_ms"] if idx > 0 else 0,
            "text": spoken_text,
        }
        cache_key = hashlib.sha256(
            json.dumps(cache_identity, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
        ).hexdigest()
        tag = f"kira_{s.gen}_{idx}"
        base = str(CACHE_DIR) if s.cache else self._tmp
        wav_path = os.path.join(base, cache_key + ".wav")
        meta_path = os.path.join(base, cache_key + ".json")

        with _CACHE_LOCK:
            if s.cache and os.path.isfile(wav_path) and os.path.isfile(meta_path):
                envelope = _load_cached_audio(wav_path, meta_path)
                if envelope is not None:
                    return wav_path, envelope
                for stale in (wav_path, meta_path):
                    try:
                        os.remove(stale)
                    except OSError:
                        pass

            with measure_voice_stage("legacy_sentence_postprocess"):
                clauses = split_comma_clauses(spoken_text)
                audio_parts = []
                for clause_index, clause in enumerate(clauses):
                    with measure_voice_stage("legacy_tts_synthesis"):
                        audio = local_voice.synthesize_persian(
                            clause, model_path, rate, prosody=prosody, postprocess=False
                        )
                    pause = prosody["pause_comma_ms"] if clause_index < len(clauses) - 1 else 0
                    audio_parts.append((audio, pause))
                with measure_voice_stage("legacy_wav_join"):
                    audio = join_wavs_with_pauses(audio_parts)
                # Put inter-sentence silence at the START of each subsequent sentence.
                # This avoids an unremovable trailing pause when a live stream ends
                # before another sentence arrives.
                if idx > 0:
                    with measure_voice_stage("legacy_wav_silence"):
                        audio = prepend_wav_silence(audio, prosody["pause_sentence_ms"])
                try:
                    with measure_voice_stage("legacy_audio_effects"):
                        audio = apply_audio_effects(audio, prosody)
                except Exception:
                    self._report("پس‌پردازش اختیاری صدای احساسی انجام نشد؛ خروجی اصلی Piper حفظ شد.")
                return self._save_local_wav(tag, audio, s.cache, wav_path, meta_path)

    _ARABIC_SCRIPT = re.compile(r"[\u0600-\u06FF\u0750-\u077F\uFB50-\uFDFF\uFE70-\uFEFF]")

    def _use_kitten(self, text):
        """KittenTTS is English-only: a sentence with Persian/Arabic letters always goes to Piper."""
        return (str(self.settings.get("default_tts_backend") or self.settings.get("tts_engine") or "piper").lower() == "kitten"
                and not self._ARABIC_SCRIPT.search(str(text)))

    def _synth_kitten(self, s, idx, text, profile_snapshot=None):
        """One English sentence with KittenTTS 2 using its immutable profile snapshot."""
        from . import kitten_tts
        snapshot = profile_snapshot or self._snapshot_profile(s, text)
        model = str(snapshot.model_id or "mini").lower()
        if not kitten_tts.runtime_installed():
            raise RuntimeError("KittenTTS نصب نیست؛ از تنظیمات صدا دکمه «نصب و تست KittenTTS» را بزن.")
        spoken = clean_for_speech(text)
        if not spoken:
            raise RuntimeError("متن قابل‌خواندن برای تولید صدا باقی نمانده است.")
        model_info = kitten_tts.model_info(model)
        cache_identity = {
            "version": _CACHE_VERSION,
            "character_id": snapshot.character_id,
            "engine": "kitten",
            "model": model_info.get("id", model),
            "voice_id": snapshot.voice_id,
            "leading_pause_ms": snapshot.prosody_dict().get("pause_sentence_ms", 0) if idx > 0 else 0,
            "text": spoken,
        }
        cache_key = hashlib.sha256(
            json.dumps(cache_identity, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
        ).hexdigest()
        base = str(CACHE_DIR) if s.cache else self._tmp
        wav_path = os.path.join(base, cache_key + ".wav")
        meta_path = os.path.join(base, cache_key + ".json")
        with _CACHE_LOCK:
            if s.cache and os.path.isfile(wav_path) and os.path.isfile(meta_path):
                envelope = _load_cached_audio(wav_path, meta_path)
                if envelope is not None:
                    return wav_path, envelope
            with measure_voice_stage("legacy_kitten_tts_synthesis"):
                audio = kitten_tts.synthesize(spoken, model)
            if idx > 0:
                prosody = snapshot.prosody_dict()
                audio = prepend_wav_silence(audio, prosody["pause_sentence_ms"])
            return self._save_local_wav(f"kira_{s.gen}_{idx}", audio, s.cache, wav_path, meta_path)

    def _save_local_wav(self, tag, audio, cache, wav_path, meta_path):
        """Validate Piper WAV output, calculate lip-sync data, and publish cache atomically."""
        import numpy as np

        if not isinstance(audio, (bytes, bytearray)) or not bytes(audio).startswith(b"RIFF"):
            raise RuntimeError("مدل Piper خروجی WAV معتبر تولید نکرد.")
        payload = bytes(audio)
        try:
            with wave.open(io.BytesIO(payload), "rb") as wav:
                channels = max(1, int(wav.getnchannels()))
                sample_rate = int(wav.getframerate())
                frames = int(wav.getnframes())
                pcm = np.frombuffer(wav.readframes(frames), dtype=np.int16)
                if channels > 1:
                    pcm = pcm[::channels]
                if pcm.size == 0 or sample_rate <= 0 or frames <= 0:
                    raise RuntimeError("مدل Piper فایل صوتی خالی یا نامعتبر تولید کرد.")
                if pcm.size != frames:
                    raise RuntimeError("ساختار کانال‌های WAV با تعداد فریم‌ها سازگار نیست.")
                envelope = _envelope(pcm, sample_rate)
        except (OSError, wave.Error) as exc:
            raise RuntimeError(f"خواندن خروجی WAV ناموفق بود: {exc}") from exc

        path = wav_path if cache else os.path.join(self._tmp, f"{tag}.wav")
        if cache:
            _atomic_write(path, payload)
            metadata = {
                "version": 2,
                "cache_key": os.path.splitext(os.path.basename(wav_path))[0],
                "wav_sha256": hashlib.sha256(payload).hexdigest(),
                "frames": frames,
                "sample_rate": sample_rate,
                "envelope": envelope,
            }
            _atomic_write(
                meta_path,
                json.dumps(metadata, separators=(",", ":"), allow_nan=False).encode("utf-8"),
            )
        else:
            with open(path, "wb") as stream:
                stream.write(payload)
        return path, envelope


    # ---- GUI thread ----
    @Slot(int, str)
    def _on_failed(self, gen, msg):
        if gen == self._gen:
            self.error.emit(msg)

    @Slot(int, int, str, list)
    def _on_ready(self, gen, idx, path, env):
        s = self._session
        if s is None or gen != self._gen or s.gen != gen:
            self._remove_temp(path)                                # an old reply: drop its audio
            return
        s.ready[idx] = (path or None, env)
        self._pump()

    def _advance(self, s):
        with s.cond:
            s.next_play += 1
            s.cond.notify_all()                                    # lets the worker make the next sentence

    def _pump(self):
        if self._native_tts is not None:
            if self._native_python_audio:
                self._pump_native_ready()
            else:
                self._pump_native_sentences()
            return
        """Start the next sentence when the current one is over; finish the reply when nothing is left."""
        try:
            while True:
                s = self._session
                if s is None or s.playing:
                    return
                if s.next_play in s.ready:
                    path, env = s.ready.pop(s.next_play)
                    if not path:                                   # this sentence could not be made: skip it
                        self._advance(s)
                        continue
                    s.playing = True
                    self._start_playback(s, path, env)
                    return
                if s.input_done and s.next_play >= len(s.sentences):
                    self._session = None
                    self._end()                                    # emits finished once for the whole reply
                return
        except Exception as e:
            self.stop()
            self._report(f"پخش صدا ناموفق بود: {type(e).__name__}: {e}")

    def _start_playback(self, s, wav, env):
        """Play one made sentence through QAudioSink on the chosen (or default) output device."""
        self._wav, self._env, self._item_began = wav, env, False
        self._keep = s.keep or not wav.startswith(self._tmp)
        self._watch_devices()
        if not str(wav).lower().endswith(".wav"):
            self._on_player_failed(None, "فقط فایل WAV پشتیبانی می‌شود (mp3 و ogg دیگر پخش نمی‌شوند).")
            return
        device = self._default_output()
        if device is None:
            self._on_player_failed(None, "هیچ دستگاه خروجی صدایی در ویندوز در دسترس نیست.")
            return
        try:
            volume = float(self.settings.get("voice_volume", 0.9))
        except (TypeError, ValueError):
            volume = 0.9
        try:
            player = _PcmPlayer(wav, device, volume, self)
        except Exception as selected_error:
            fallback = self._fallback_output(device)
            if fallback is None:
                self._on_player_failed(
                    None,
                    f"خروجی انتخاب‌شده صدا را پشتیبانی نکرد ({selected_error}) و خروجی جایگزین در دسترس نیست.",
                )
                return
            try:
                player = _PcmPlayer(wav, fallback, volume, self)
                logging.getLogger(__name__).warning(
                    "Selected audio output rejected playback; using fallback device %s",
                    fallback.description(),
                )
            except Exception as fallback_error:
                self._on_player_failed(
                    None,
                    f"خروجی انتخاب‌شده ناموفق بود ({selected_error})؛ خروجی جایگزین هم باز نشد ({fallback_error}).",
                )
                return
        self._out = None
        self._fx = player
        player.playingChanged.connect(self._on_playing)
        player.failed.connect(lambda message, p=player: self._on_player_failed(p, message))
        player.start()
        if self._fx is not player:
            return
        # Safety nets: a sentence that never becomes audible is skipped, and one that never reports its end is closed.
        QTimer.singleShot(PLAYBACK_START_TIMEOUT_MS, lambda p=player: self._on_player_failed(p, "پخش صدا شروع نشد."))
        QTimer.singleShot(player.duration_ms + 1500, lambda p=player: self._on_playing_end(p))

    def _on_playing_end(self, player):
        if player is self._fx and self._item_began:
            self._item_finished()

    def _on_player_failed(self, player, message=""):
        """The sentence that should be playing never started (or failed): report it and go on with the next one."""
        if player is not self._fx or self._item_began:
            return
        self._report(f"پخش صدا ناموفق بود: {message or 'خطای پخش'}")
        self._item_finished()

    def _item_started(self):
        self._item_began = True
        self._clock.start()
        self._timer.start()
        if not self._began:
            self._began = True
            self.started.emit()

    def _item_finished(self):
        """The sentence that was playing is over: release it and go on with the next (or finish the reply)."""
        s = self._session
        fx, out = self._fx, self._out
        self._fx = None
        self._out = None
        self._item_began = False
        try:
            self._timer.stop()
        except Exception:
            pass
        self._drop_player(fx, out)
        self.level.emit(0.0)
        if self._wav and not self._keep:
            self._remove_temp(self._wav)
        self._wav = None
        if s is not None and s is self._session:
            s.playing = False
            self._advance(s)
            self._pump()

    def _on_playing(self, playing: bool | None = None):
        # PySide/Qt builds differ: playingChanged may invoke Python slots with
        # the bool argument or with no arguments. Support both signal signatures.
        fx = self._fx
        if fx is None:
            return
        if playing is None:
            try:
                playing = bool(fx.isPlaying())
            except (AttributeError, RuntimeError):
                return
        if playing:
            if not self._item_began:
                self._item_started()
        elif self._item_began:
            self._item_finished()

    def _tick(self):
        i = self._clock.elapsed() // HOP_MS
        if not self._env:
            t = self._clock.elapsed() / 1000.0
            self.level.emit(abs(math.sin(t * 11)) * 0.6 * (0.6 + 0.4 * math.sin(t * 3.1)) + 0.1)
        else:
            self.level.emit(self._env[i] if i < len(self._env) else 0.0)

    def _end(self):
        self._prosody = resolve_prosody()
        if self._began:
            self._began = False
            self.level.emit(0.0)
            self.finished.emit()
        if self._wav and not self._keep:
            self._remove_temp(self._wav)
            self._wav = None
