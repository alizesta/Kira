"""Microphone listener: adapter-backed local ASR plus speech segmentation (kira/vad.py).

Behaviour (see vad.py / speech_text.py for the details):
  * less sensitive to room noise: speech-band level, measured noise floor, onset check, hysteresis;
  * colloquial Persian: a colloquial `initial_prompt`, stricter filtering of Whisper's invented text, text clean-up;
  * pauses between sentences: a finished piece of speech is held for a short grace time (longer after a comma or a
    connecting word like "و / که / ولی"); if the person goes on talking, the pieces are joined into ONE message;
  * end of speech: trailing silence is trimmed and the end is judged relative to how loud this person speaks;
  * barge-in: while Kira talks the microphone keeps listening; the person's voice, clearly louder than Kira's own
    voice coming back through the microphone, emits `interrupted` and the sentence is still transcribed.
"""
import os
import queue
import threading
import time

from PySide6.QtCore import QThread, Signal

from .asr_manager import ASRManager, ASRError
from .speech_fixes import SpeechFixes
from .voice_text_bridge import call_rust
from .speech_text import clean_transcript, grace_for, is_hallucination, merge_text
from .vad import BLOCK, RATE, Segmenter

MAX_HOLD_S = 40.0               # a message is never held longer than this, however many pauses there were
PARTIAL_INTERVAL_S = 0.85       # decode the active utterance periodically; the full hypothesis may revise earlier words
PARTIAL_MIN_AUDIO_S = 0.55
PARTIAL_MIN_GROWTH_S = 0.35


class Listener(QThread):
    heard = Signal(str)
    partial_heard = Signal(str)  # replaceable full hypothesis while the user is still speaking
    state = Signal(str)     # loading | listening | hearing | transcribing
    error = Signal(str)
    interrupted = Signal()  # the person started talking while Kira was speaking
    note = Signal(str)      # non-fatal information from local speech engines

    def __init__(self, model_name="small", language="fa", parent=None, sensitivity=100, barge_in=True, settings=None, asr_manager=None):
        super().__init__(parent)
        self.language = None if language in ("", "auto") else language
        self.sensitivity = sensitivity
        self.settings = settings if settings is not None else {}
        self.barge_in = bool(barge_in)
        self.muted = False
        self.kira_speaking = False      # set by the window while Kira's voice is playing
        self.kira_level = 0.0           # her current output level 0..1 (the lip-sync envelope), used to tell her echo from a person
        self.barge_capturing = False    # an interruption is being recorded right now (the mic must not be muted under it)
        self._run = True
        self.asr_manager = asr_manager if asr_manager is not None else ASRManager()
        self.engine = ""
        self.engine_name = ""
        self._asr_initialized = False
        try:
            selected_engine, _selected_model = self.asr_manager.select(self.settings)
            self.engine = selected_engine
            self.engine_name = self.asr_manager.selected_engine_label(self.settings)
            self.via = f"local:{selected_engine}"
        except ASRError:
            # Preserve unsupported saved choices; never select an implicit fallback.
            self.via = ""
        self._sr = None
        self._seg = None
        self.fixes = SpeechFixes()      # the user's dictionary (hotwords + word fixes), re-read when the file changes
        self._pending, self._pending_until, self._pending_since = "", 0.0, 0.0
        self._turn_hold = None
        try:
            from kira_voice_asr_bridge import TurnHoldBuffer as RustTurnHoldBuffer
            self._turn_hold = RustTurnHoldBuffer(40)
        except (ImportError, OSError, TypeError):
            # Keep the existing Python policy as a rollback when the optional
            # Rust extension has not been built for this environment.
            self._turn_hold = None
        self._partial_last_at = 0.0
        self._partial_last_samples = 0
        self._partial_last_text = ""
        self._segment_partial_text = ""
        self._partial_decode_count = 0  # Offline CTC preview is intentionally unsupported.
        self._asr_jobs = queue.Queue(maxsize=2)
        self._asr_results = queue.Queue(maxsize=8)
        self._asr_generation = 0
        self._asr_worker = None
        self._asr_muted = False
        self._native_asr_epochs: dict[int, int] = {}

    # ---- called by the window ----
    def begin_kira_speech(self):
        """Kira starts talking: keep listening for an interruption, or mute completely when barge-in is off."""
        self.kira_level = 0.0
        if self.barge_in:
            self.kira_speaking, self.muted = True, False
        else:
            self.muted = True

    def end_kira_speech(self):
        """Kira stopped. The window unmutes shortly after (room echo), except when the person is already talking."""
        self.kira_speaking = False
        if not self.barge_capturing:
            self.muted = True

    def _input_device(self, sd):
        """Resolve the exact host-API endpoint; empty/legacy settings remain supported."""
        from .audio_devices import resolve_input_device

        wanted = str(getattr(self, "settings", {}).get("mic_device") or "").strip()
        return resolve_input_device(sd, wanted)

    def stop(self):
        # Never block the GUI thread for the old 4-second wait. The owner keeps the
        # QThread reference until finished and the window's close handler defers shutdown.
        self._run = False
        # Cancel native CTC decoding without acquiring the ASR manager's inference lock.
        cancel = getattr(self.asr_manager, "cancel_current", None)
        if callable(cancel):
            cancel()

    def _close_stream(self, stream):
        """Stop and release the microphone independently so one cleanup error cannot leak the device."""
        try:
            stream.stop()
        except Exception as exc:
            self.note.emit(f"بستن ورودی میکروفن: {type(exc).__name__}")
        try:
            stream.close()
        except Exception as exc:
            self.note.emit(f"آزادسازی ورودی میکروفن: {type(exc).__name__}")

    def _start_asr_worker(self):
        if self._asr_worker is not None and self._asr_worker.is_alive():
            return
        self._asr_jobs = queue.Queue(maxsize=2)
        self._asr_results = queue.Queue(maxsize=8)
        self._asr_worker = threading.Thread(
            target=self._asr_worker_loop,
            name="Kira-ASR-Inference-Worker",
            daemon=True,
        )
        self._asr_worker.start()

    def _asr_worker_loop(self):
        while True:
            job = self._asr_jobs.get()
            if job is None:
                return
            generation, model, audio = job
            if generation != self._asr_generation or not self._run:
                continue
            self.state.emit("transcribing")
            try:
                text = self.asr_manager.transcribe(audio, RATE, self.settings)
            except ASRError as exc:
                if generation == self._asr_generation and self._run:
                    self.error.emit(f"تشخیص گفتار ناموفق بود [{exc.code}]: {exc}")
                text = ""
            except Exception as exc:
                if generation == self._asr_generation and self._run:
                    self.error.emit(f"تشخیص گفتار ناموفق بود [inference_failed]: {type(exc).__name__}: {exc}")
                text = ""
            if generation != self._asr_generation or not self._run:
                continue
            try:
                self._asr_results.put_nowait((generation, text))
            except queue.Full:
                try:
                    self._asr_results.get_nowait()
                except queue.Empty:
                    pass
                try:
                    self._asr_results.put_nowait((generation, text))
                except queue.Full:
                    self.note.emit("صف نتیجه‌های ASR پر شد؛ یک نتیجه‌ی قدیمی کنار گذاشته شد.")

    def _submit_asr(self, model, audio):
        import numpy as np

        samples = np.asarray(audio, dtype=np.float32).reshape(-1).copy()
        if samples.size == 0:
            return
        if bool(getattr(self.asr_manager, "supports_async", False)):
            try:
                epoch = self.asr_manager.submit_async(samples, RATE, self.settings)
                if epoch:
                    self._native_asr_epochs[int(epoch)] = self._asr_generation
                    self.state.emit("transcribing")
                    return
            except ASRError as exc:
                self.error.emit(f"ارسال به موتور native ASR ناموفق بود [{exc.code}]: {exc}")
                return
            except Exception as exc:
                self.error.emit(f"ارسال به موتور native ASR ناموفق بود: {type(exc).__name__}: {exc}")
                return
        job = (self._asr_generation, model, samples)
        try:
            self._asr_jobs.put_nowait(job)
        except queue.Full:
            self.error.emit("صف تشخیص گفتار پر است؛ این قطعه برای جلوگیری از توقف ضبط رد شد.")

    def _drain_asr_results(self):
        received = False
        poll = getattr(self.asr_manager, "poll_events", None)
        if callable(poll) and self._native_asr_epochs:
            try:
                for event in poll():
                    try:
                        epoch = int(event.get("turn_epoch", -1))
                    except (AttributeError, TypeError, ValueError):
                        continue
                    generation = self._native_asr_epochs.pop(epoch, None)
                    if generation is None or generation != self._asr_generation:
                        continue
                    received = True
                    if event.get("type") == "transcript_final":
                        self._accept_asr_text(str(event.get("text") or ""))
                    elif event.get("type") == "error":
                        code = str(event.get("code") or "inference_failed")
                        message = str(event.get("message") or "Native ASR failed")
                        if code != "cancelled":
                            self.error.emit(f"تشخیص گفتار ناموفق بود [{code}]: {message}")
            except Exception as exc:
                self.error.emit(f"دریافت رویداد native ASR ناموفق بود: {type(exc).__name__}: {exc}")
        while True:
            try:
                generation, text = self._asr_results.get_nowait()
            except queue.Empty:
                break
            received = True
            if generation != self._asr_generation:
                continue
            self._accept_asr_text(text)
        if received and self._run:
            speaking = self._seg is not None and self._seg.speaking
            self.state.emit("hearing" if speaking else "listening")

    def _accept_asr_text(self, text):
        if not text or self._is_hallucination(text):
            text = self._segment_partial_text
        if text and not self._is_hallucination(text):
            if self._turn_hold is not None:
                self._pending = self._turn_hold.push_segment(str(text))
            else:
                native_merged = self._native_text_call("merge_text", self._pending, text)
                self._pending = native_merged if native_merged is not None else merge_text(self._pending, text)
                now = time.monotonic()
                native_grace = self._native_text_call("grace_for", self._pending)
                self._pending_until = now + (float(native_grace) if native_grace is not None else grace_for(self._pending))
            self._emit_partial(self._clean_speech_transcript(self._pending))
            self._pending_since = self._pending_since or time.monotonic()

    def _cancel_pending_asr(self):
        self._asr_generation += 1
        self._native_asr_epochs.clear()
        while True:
            try:
                self._asr_jobs.get_nowait()
            except queue.Empty:
                break
        while True:
            try:
                self._asr_results.get_nowait()
            except queue.Empty:
                break
        cancel = getattr(self.asr_manager, "cancel_current", None)
        if callable(cancel):
            cancel()

    def _stop_asr_worker(self):
        self._cancel_pending_asr()
        cancel = getattr(self.asr_manager, "cancel_current", None)
        worker = self._asr_worker
        self._asr_worker = None
        if worker is None:
            return
        try:
            self._asr_jobs.put_nowait(None)
        except queue.Full:
            try:
                self._asr_jobs.get_nowait()
            except queue.Empty:
                pass
            try:
                self._asr_jobs.put_nowait(None)
            except queue.Full:
                pass
        worker.join(timeout=3.0)
        if worker.is_alive():
            if callable(cancel):
                cancel()
            worker.join(timeout=2.0)

    # ---- thread ----
    def run(self):
        try:
            import numpy as np
            import sounddevice as sd
        except ImportError as exc:
            self.error.emit(f"بسته‌ی لازم نصب نیست: {exc.name}. دوباره install.bat را اجرا کن.")
            return
        except OSError as exc:
            self.error.emit(f"کتابخانه‌ی صوتی PortAudio پیدا نشد: {exc}")
            return

        self.state.emit("loading")
        if not self._run:
            return
        try:
            state = self.asr_manager.initialize(self.settings)
            self.engine = str(state.get("engine_id") or self.asr_manager.active_engine_id)
            self.engine_name = str(state.get("engine_name") or self.asr_manager.selected_engine_label(self.settings))
            self.via = f"local:{self.engine}"
            self._asr_initialized = True
        except ASRError as exc:
            self.error.emit(f"آماده‌سازی ASR ناموفق بود [{exc.code}]: {exc}")
            return
        except Exception as exc:
            self.error.emit(f"آماده‌سازی ASR ناموفق بود [initialization_failed]: {type(exc).__name__}: {exc}")
            return

        if not self._run:
            try:
                self.asr_manager.shutdown()
            finally:
                self._asr_initialized = False
            return

        q = queue.Queue(maxsize=64)  # bounded: partial ASR cannot create an ever-growing audio backlog
        if not bool(getattr(self.asr_manager, "supports_async", False)):
            self._start_asr_worker()
        try:
            gain = max(0.5, min(3.0, float(self.settings.get("mic_gain", 100)) / 100.0))
        except (TypeError, ValueError):
            gain = 1.0

        def callback(indata, frames, t, status):
            block = indata[:, 0].copy()
            if gain != 1.0:
                block = np.clip(block * gain, -1.0, 1.0)
            try:
                q.put_nowait(block)
            except queue.Full:
                try:
                    q.get_nowait()
                except queue.Empty:
                    pass
                try:
                    q.put_nowait(block)
                except queue.Full:
                    pass

        stream = None
        try:
            try:
                from .audio_devices import open_input_stream

                requested_device = str(self.settings.get("mic_device") or "").strip()
                device = self._input_device(sd)
                stream, opened_device = open_input_stream(
                    sd,
                    device,
                    callback,
                    samplerate=RATE,
                    channels=1,
                    dtype="float32",
                    blocksize=BLOCK,
                    first_callback_timeout=2.0,
                )
                if requested_device and opened_device is None:
                    self.note.emit(
                        "میکروفون ذخیره‌شده باز نشد؛ ورودی پیش‌فرض ویندوز فعال شد."
                    )
            except Exception as exc:
                self.error.emit(f"میکروفون باز نشد: {type(exc).__name__}: {exc}")
                return

            if not self._run:
                return

            try:
                use_rust_vad = str(os.environ.get("KIRA_VAD_RUST", "0")).strip().casefold() in {"1", "true", "yes", "on"}
                if use_rust_vad:
                    from kira_voice_asr_bridge import VadSegmenter as RustVadSegmenter
                    seg = RustVadSegmenter(self.sensitivity)
                else:
                    seg = Segmenter(self.sensitivity)
            except Exception as exc:
                self.error.emit(f"راه‌اندازی VAD انتخاب‌شده ناموفق بود: {type(exc).__name__}: {exc}")
                return
            self._seg = seg
            try:
                while self._run:
                    first = self._next_block(q)
                    if first is None or not seg.calibrate(first):
                        break
                if not self._run:
                    return
                self.state.emit("listening")
                while self._run:
                    try:
                        blk = q.get(timeout=0.05)
                    except queue.Empty:
                        self._drain_asr_results()
                        self._flush_pending()
                        continue
                    self._drain_asr_results()
                    self._flush_pending()
                    if self.muted:
                        if not self._asr_muted:
                            self._cancel_pending_asr()
                            self._asr_muted = True
                        seg.reset()
                        self.barge_capturing = False
                        self._flush_pending(force=True)
                        continue
                    self._asr_muted = False
                    for event in seg.feed(blk, self.kira_speaking, self.kira_level):
                        self._on_event(event, None)
                    if seg.speaking:
                        self._maybe_emit_partial(seg, None)
            finally:
                self._seg = None
        finally:
            if stream is not None:
                self._close_stream(stream)
            self._stop_asr_worker()
            if self._asr_initialized:
                self._asr_initialized = False
                try:
                    self.asr_manager.shutdown()
                except ASRError as exc:
                    self.error.emit(f"بستن موتور ASR ناموفق بود [{exc.code}]: {exc}")
                except Exception as exc:
                    self.error.emit(f"بستن موتور ASR ناموفق بود: {type(exc).__name__}: {exc}")


    def _next_block(self, q):
        while self._run:
            try:
                return q.get(timeout=0.2)
            except queue.Empty:
                continue
        return None

    def _on_event(self, ev, model):
        kind = ev[0]
        if kind == "barge":
            self.barge_capturing = True
            self.interrupted.emit()
        elif kind == "start":
            self._partial_last_at = 0.0
            self._partial_last_samples = 0
            self._partial_decode_count = 0
            self._segment_partial_text = ""
            self.state.emit("hearing")
        elif kind == "noise":
            self.barge_capturing = False
            self._segment_partial_text = ""
            if not self._pending:
                self._emit_partial("")
            if self._run:
                self.state.emit("listening")
        elif kind == "segment":
            self.barge_capturing = False
            # Copy and enqueue the completed segment. ASR runs on its own worker,
            # while this Listener thread keeps draining microphone blocks.
            self._submit_asr(model, ev[1])
            if self._run:
                self.state.emit("listening")

    def _native_text_call(self, name, *args):
        return call_rust(name, *args, settings=self.settings)

    def _is_hallucination(self, text):
        native = self._native_text_call("is_hallucination", str(text or ""))
        return bool(native) if native is not None else is_hallucination(text)

    def _clean_speech_transcript(self, text):
        native = self._native_text_call("clean_transcript", str(text or ""), self.language)
        if native is None:
            return clean_transcript(text, self.language, self.fixes)
        cleaned = self.fixes.apply(native) if native else ""
        return "" if cleaned and self._is_hallucination(cleaned) else cleaned

    def _emit_partial(self, text):
        """Publish a replaceable transcript snapshot; never append hypotheses together."""
        value = str(text or "").strip()
        if value == self._partial_last_text:
            return
        self._partial_last_text = value
        self.partial_heard.emit(value)

    def _maybe_emit_partial(self, segmenter, model):
        """Emit previews only for ASR adapters with genuine incremental support."""
        if not bool(getattr(self.asr_manager, "supports_partial", False)):
            return
        if not bool(self.settings.get("local_asr_partial_preview", False)):
            return
        if self._partial_decode_count >= 1:
            return
        now = time.monotonic()
        captured_samples = getattr(segmenter, "captured_samples", None)
        audio_samples = (
            int(captured_samples)
            if captured_samples is not None
            else len(segmenter.buf) * segmenter.block
        )
        if audio_samples < int(RATE * PARTIAL_MIN_AUDIO_S):
            return
        if now - self._partial_last_at < PARTIAL_INTERVAL_S:
            return
        if audio_samples - self._partial_last_samples < int(RATE * PARTIAL_MIN_GROWTH_S):
            return
        self._partial_last_at = now
        self._partial_last_samples = audio_samples
        audio = segmenter.snapshot()
        if not len(audio):
            return
        self._partial_decode_count += 1
        hypothesis = self._transcribe(model, audio)
        if not hypothesis or self._is_hallucination(hypothesis):
            return
        self.fixes.refresh()
        cleaned = self._clean_speech_transcript(hypothesis)
        if cleaned:
            self._segment_partial_text = cleaned
            native_merged = self._native_text_call("merge_text", self._pending, cleaned)
            self._emit_partial(native_merged if native_merged is not None else merge_text(self._pending, cleaned))

    def _flush_pending(self, force=False):
        """Hand the collected text over once the Rust/Python turn-hold deadline elapsed."""
        if self._turn_hold is not None:
            pending = self._turn_hold.pending()
            self._pending = pending
            if not pending:
                return
            if not force:
                if self._seg is not None and self._seg.speaking:
                    return
                completed = self._turn_hold.take_due()
                if completed is None:
                    return
            else:
                completed = self._turn_hold.flush()
            if not completed:
                return
            pending = completed
        else:
            pending = self._pending
            if not pending:
                return
            now = time.monotonic()
            if not force:
                if self._seg is not None and self._seg.speaking:
                    return
                if now < self._pending_until and now - self._pending_since < MAX_HOLD_S:
                    return
        self.fixes.refresh()
        text = self._clean_speech_transcript(pending)
        self._pending, self._pending_since, self._pending_until = "", 0.0, 0.0
        if len(text) > 1:
            self.partial_heard.emit("")
            self._partial_last_text = ""
            self._segment_partial_text = ""
            self.heard.emit(text)
        else:
            self._segment_partial_text = ""
            self._emit_partial("")

    # ---- local recognition: return the transcript or an empty string ----
    def _transcribe(self, model, audio):
        """Delegate all transcript hypotheses to the selected ASR adapter."""
        try:
            return self.asr_manager.transcribe(audio, RATE, self.settings)
        except ASRError as exc:
            self.error.emit(f"تشخیص گفتار ناموفق بود [{exc.code}]: {exc}")
            return ""
        except Exception as exc:
            self.error.emit(f"تشخیص گفتار ناموفق بود [inference_failed]: {type(exc).__name__}: {exc}")
            return ""
