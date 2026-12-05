"""Gemini Live worker with Python SDK and opt-in Rust-owned audio/network paths.

The KIRA_GEMINI_LIVE_RUST and KIRA_GEMINI_LIVE_TRANSPORT_RUST environment
overrides, or the matching voice_native_components settings, opt into available
Rust device/audio and raw Tokio WebSocket paths. Python retains UI/video handling.
The default remains the Google GenAI Python SDK plus sounddevice. Live audio
never routes through local STT or Piper.
"""
from __future__ import annotations

import asyncio
import json
import queue
import threading

from .voice_backend.native_flags import resolve_native_flags

from PySide6.QtCore import QThread, Signal

from .audio_devices import resolve_input_device
from .settings_schema import GEMINI_LIVE_MODELS_WITHOUT_PROACTIVE_AUDIO


INPUT_RATE = 16_000
OUTPUT_RATE = 24_000
CHANNELS = 1
INPUT_CHUNK_FRAMES = 640       # 40 ms: smaller microphone packets reach Live sooner.
OUTPUT_CHUNK_FRAMES = 960      # 40 ms at 24 kHz, keeping playback responsive.
MAX_INPUT_CHUNKS = 12          # bounded to 480 ms; the queue drops stale audio when congested.
MAX_OUTPUT_CHUNKS = 60         # at 40 ms per frame, caps queued playback at 2.4 seconds.
MAX_VIDEO_CHUNKS = 1
MAX_VIDEO_FRAME_BYTES = 128 * 1024
VIDEO_FRAME_INTERVAL_SECONDS = 1.0
MAX_NATIVE_RECONNECT_ATTEMPTS = 5


def _split_pcm_frames(data: bytes, *, frame_bytes: int = OUTPUT_CHUNK_FRAMES * CHANNELS * 2) -> tuple[bytes, ...]:
    """Split arbitrary Live audio payloads into sample-aligned 40 ms playback frames."""
    payload = bytes(data or b"")
    payload = payload[:len(payload) - (len(payload) % 2)]
    size = max(2, int(frame_bytes))
    size -= size % 2
    return tuple(payload[offset:offset + size] for offset in range(0, len(payload), size))


def live_language_code(settings: dict) -> str:
    """Map Kira's STT language preference to a Gemini Live language code."""
    language = str((settings or {}).get("stt_language") or "fa").strip().lower()
    return {"fa": "fa", "en": "en-US"}.get(language, "")


def build_live_system_instruction(settings: dict, *, vision_guidance: str = "") -> str:
    """Use the same active character profile as normal Kira chat in the Live session."""
    from .personality import build_system_prompt
    from .services.character_service import CharacterProfileService
    from .chat.context_builder import ContextBuilder
    from .domain.chat import ContextRequest

    settings = settings if isinstance(settings, dict) else {}
    characters = CharacterProfileService()
    active_character_id = characters.active_id(settings)
    profile = characters.active(settings)
    if active_character_id == "kira":
        # Kira's canonical identity lives in characters/kira.py, not the
        # editable card in personas.py. Use the exact same core as text chat.
        from .characters.kira import PROFILE as KIRA_PROFILE
        profile = KIRA_PROFILE
    prompt = ContextBuilder(build_system_prompt).build(ContextRequest(
        settings=settings,
        voice_input=True,
        character_id=active_character_id,
        character_profile=profile,
        character_block=characters.prompt_for(settings),
    )).system_prompt
    language_code = live_language_code(settings)
    if language_code == "fa":
        language_rule = (
            "[LIVE LANGUAGE REQUIREMENT]\n"
            "RESPOND IN PERSIAN (FARSI, language code fa). YOU MUST RESPOND UNMISTAKABLY IN PERSIAN. "
            "Recognize the user's microphone speech as Persian. Use natural, colloquial spoken Persian, "
            "not English and not formal translated Persian. Keep product names and technical terms in their "
            "usual form when appropriate. Switch to another language only when the user clearly speaks it "
            "or explicitly asks you to."
        )
    elif language_code == "en-US":
        language_rule = (
            "[LIVE LANGUAGE REQUIREMENT]\n"
            "Respond in natural conversational English unless the user clearly switches language."
        )
    else:
        language_rule = (
            "[LIVE LANGUAGE REQUIREMENT]\n"
            "Automatically recognize the language the user is speaking and answer in that same language. "
            "Do not default to English when the user is speaking Persian."
        )

    live_boundary = (
        "[GEMINI LIVE SESSION BOUNDARY]\n"
        "This is Kira's direct real-time voice conversation, not a separate generic assistant persona. "
        "Keep the active character identity, relationship, temperament, respect and speaking style above. "
        "The session can hear microphone audio and speak back. It has no chat tools, computer-control tools, "
        "file access or web-search tools unless such a tool is explicitly supplied to this Live session. "
        "Never claim to have searched, opened, changed or executed anything. If the user asks for an action "
        "that requires Kira's application tools, explain naturally that it can be carried out through the "
        "normal Kira chat, without pretending it has already happened. "
        "Keep the conversation warm, lively and natural rather than clipped to one-word replies. Usually use "
        "one or a few short spoken sentences, show genuine curiosity, and ask a relevant follow-up when it "
        "fits naturally; do not force a question into every turn or repeat canned check-ins."
    )
    parts = [prompt, language_rule, live_boundary]
    visual = str(vision_guidance or "").strip()
    if visual:
        parts.append(visual)
    return "\n\n".join(part for part in parts if part)


def build_native_live_setup_payload(config, model: str) -> dict:
    """Serialize the existing SDK config to the raw Gemini Live camelCase wire shape."""
    values = config.model_dump(mode="json", by_alias=True, exclude_none=True)
    if not isinstance(values, dict):
        raise TypeError("Gemini Live config serialization did not produce an object")
    return {"setup": {"model": f"models/{str(model or '').strip()}", **values}}


def build_live_connect_config(types, settings: dict, *, model: str, system_instruction: str = ""):
    """Build the Live API config with explicit language and low-latency turn detection."""
    language_code = live_language_code(settings)
    speech_values = {
        "voice_config": types.VoiceConfig(
            prebuilt_voice_config=types.PrebuiltVoiceConfig(
                voice_name=str((settings or {}).get("gemini_voice") or "Zephyr")
            )
        )
    }
    if language_code:
        speech_values["language_code"] = language_code
    transcription_values = {"language_codes": [language_code]} if language_code else {}
    config_values = {
        "response_modalities": ["AUDIO"],
        "speech_config": types.SpeechConfig(**speech_values),
        "input_audio_transcription": types.AudioTranscriptionConfig(**transcription_values),
        "output_audio_transcription": types.AudioTranscriptionConfig(),
        "realtime_input_config": types.RealtimeInputConfig(
            automatic_activity_detection=types.AutomaticActivityDetection(
                start_of_speech_sensitivity=types.StartSensitivity.START_SENSITIVITY_HIGH,
                end_of_speech_sensitivity=types.EndSensitivity.END_SENSITIVITY_HIGH,
                prefix_padding_ms=40,
                silence_duration_ms=480,
            ),
            activity_handling=types.ActivityHandling.START_OF_ACTIVITY_INTERRUPTS,
            turn_coverage=types.TurnCoverage.TURN_INCLUDES_ONLY_ACTIVITY,
        ),
    }
    if system_instruction:
        config_values["system_instruction"] = str(system_instruction)
    proactivity_type = getattr(types, "ProactivityConfig", None)
    model_supports_proactive_audio = str(model or "").casefold() not in GEMINI_LIVE_MODELS_WITHOUT_PROACTIVE_AUDIO
    if (callable(proactivity_type) and model_supports_proactive_audio
            and bool((settings or {}).get("gemini_live_proactive_audio", True))):
        config_values["proactivity"] = proactivity_type(proactive_audio=True)
    return types.LiveConnectConfig(**config_values)


class LiveVideoFrameGate:
    """Validate JPEG frames and enforce a one-frame-per-second ceiling."""

    def __init__(self, *, interval: float = VIDEO_FRAME_INTERVAL_SECONDS,
                 max_bytes: int = MAX_VIDEO_FRAME_BYTES, clock=None):
        import time
        self.interval = max(0.0, float(interval))
        self.max_bytes = max(1, int(max_bytes))
        self._clock = clock or time.monotonic
        self._lock = threading.Lock()
        self._last_at = None

    def accept(self, jpeg: bytes) -> bool:
        payload = bytes(jpeg or b"")
        if (len(payload) < 4 or len(payload) > self.max_bytes
                or not payload.startswith(b"\xff\xd8")
                or not payload.endswith(b"\xff\xd9")):
            return False
        now = self._clock()
        with self._lock:
            if self._last_at is not None and now - self._last_at < self.interval:
                return False
            self._last_at = now
        return True

    def reset(self) -> None:
        with self._lock:
            self._last_at = None


def _is_google_provider(provider_id: str, provider: dict) -> bool:
    pid = str(provider_id or "").strip().lower()
    return (
        pid == "google"
        or pid.startswith("google_")
        or str(provider.get("service") or "").strip().lower() == "google"
        or "generativelanguage.googleapis.com" in str(provider.get("base_url") or "").lower()
    )


def resolve_google_api_key(settings: dict, provider_id: str = "") -> str:
    """Resolve only the selected Google connection; auto-select only when none was chosen."""
    providers = settings.get("providers") or {}
    selected = str(provider_id or settings.get("gemini_live_provider") or "").strip()
    if selected:
        provider = providers.get(selected)
        if not isinstance(provider, dict) or not _is_google_provider(selected, provider):
            return ""
        return str(provider.get("api_key") or "").strip()

    for pid, provider in providers.items():
        if not isinstance(provider, dict):
            continue
        key = str(provider.get("api_key") or "").strip()
        if key and _is_google_provider(pid, provider):
            return key
    return ""

def _device_index(sd, wanted: str, *, input_device: bool):
    """Resolve the selected PortAudio endpoint; input uses host-API-aware identities."""
    wanted = str(wanted or "").strip()
    if not wanted:
        return None
    if input_device:
        return resolve_input_device(sd, wanted)
    devices = sd.query_devices()
    for index, device in enumerate(devices):
        if device.get("max_output_channels", 0) > 0 and device.get("name") == wanted:
            return index
    return None  # Device was disconnected; use the current system default.


def _open_output_stream(sd, preferred_device, callback):
    """Open a selected PortAudio output, retrying once with the OS default."""
    candidates = [preferred_device]
    if preferred_device is not None:
        candidates.append(None)
    failures = []
    for device in candidates:
        stream = None
        try:
            stream = sd.OutputStream(
                device=device,
                samplerate=OUTPUT_RATE,
                channels=CHANNELS,
                dtype="int16",
                blocksize=OUTPUT_CHUNK_FRAMES,
                callback=callback,
            )
            stream.start()
            return stream
        except Exception as exc:
            failures.append(f"{device!r}: {type(exc).__name__}: {exc}")
            if stream is not None:
                try:
                    stream.close()
                except Exception:
                    pass
    raise RuntimeError(
        "Gemini Live output could not open on the selected or Windows default device: "
        + " | ".join(failures)
    )


class GeminiLiveWorker(QThread):
    """Low-latency PCM audio streaming to/from Gemini Live on a dedicated thread."""

    state_changed = Signal(str)
    connected = Signal()
    transcript = Signal(str, str)  # role, text
    failed = Signal(str)
    audio_playback_changed = Signal(bool)
    audio_level = Signal(float)

    def __init__(self, *, api_key: str, model: str, settings: dict, system_instruction: str = "", parent=None):
        super().__init__(parent)
        self.api_key = str(api_key or "").strip()
        self.model = str(model or "gemini-3.8-live").strip()
        self.settings = settings
        self.system_instruction = str(system_instruction or "").strip()
        self._stop = threading.Event()
        self._loop = None
        self._main_task = None
        self._input_chunks = None  # asyncio.Queue, created on the session event loop
        self._video_chunks = None  # one-slot asyncio.Queue, created on the session event loop
        self._video_ready = threading.Event()
        self._video_gate = LiveVideoFrameGate()
        self._send_lock = None  # asyncio.Lock shared by audio/video senders
        self._output_chunks: queue.Queue[bytes] = queue.Queue(MAX_OUTPUT_CHUNKS)
        try:
            self._mic_gain = max(0.5, min(3.0, float(settings.get("mic_gain", 100)) / 100.0))
        except (TypeError, ValueError):
            self._mic_gain = 1.0
        try:
            self._output_gain = max(0.0, min(1.0, float(settings.get("voice_volume", 0.9))))
        except (TypeError, ValueError):
            self._output_gain = 0.9
        self._playback_tail = b""
        self._playback_lock = threading.Lock()
        self._output_speaking = False
        self._output_silence_buffers = 0
        self._input_stream = None
        self._output_stream = None
        native_flags = resolve_native_flags()
        self._use_rust_transport = native_flags.resolve("gemini_live_transport", self.settings).effective
        self._use_rust_audio = native_flags.resolve("gemini_live_audio", self.settings).effective
        self._rust_transport = None
        self._rust_audio_runtime = None
        self._rust_output_tail = bytearray()
        self._rust_audio_device_failure = ""
        self._failure = ""
        self._transcript_buffers = {"user": [], "assistant": []}

    @property
    def video_ready(self) -> bool:
        return self._video_ready.is_set() and not self._stop.is_set()

    def send_video_frame(self, jpeg: bytes) -> bool:
        """Queue a new JPEG without blocking the capture/UI thread."""
        if not self.video_ready or not self._video_gate.accept(jpeg):
            return False
        loop = self._loop
        if loop is None:
            self._video_gate.reset()
            return False
        native_transport = self._rust_transport
        if native_transport is not None:
            return bool(native_transport.send_video_frame(bytes(jpeg)))
        try:
            loop.call_soon_threadsafe(self._queue_video_frame, bytes(jpeg))
            return True
        except RuntimeError:
            self._video_gate.reset()
            return False

    def _queue_video_frame(self, payload: bytes) -> None:
        frames = self._video_chunks
        if frames is None or self._stop.is_set():
            return
        if frames.full():
            try:
                frames.get_nowait()
            except asyncio.QueueEmpty:
                pass
        try:
            frames.put_nowait(payload)
        except asyncio.QueueFull:
            pass

    def _clear_video_queue_on_loop(self) -> None:
        frames = self._video_chunks
        if frames is None:
            return
        while True:
            try:
                frames.get_nowait()
            except asyncio.QueueEmpty:
                break

    def clear_video_frames(self) -> None:
        """Discard queued images as soon as Live/source permission closes."""
        self._video_gate.reset()
        native_transport = self._rust_transport
        if native_transport is not None:
            try:
                native_transport.clear_video_frame()
            except Exception:
                pass
        loop = self._loop
        if loop is not None and not loop.is_closed():
            try:
                loop.call_soon_threadsafe(self._clear_video_queue_on_loop)
            except RuntimeError:
                pass

    def stop(self):
        self._stop.set()
        self._video_ready.clear()
        self.clear_video_frames()
        loop, task = self._loop, self._main_task
        if loop is not None and task is not None:
            try:
                loop.call_soon_threadsafe(task.cancel)
            except RuntimeError:
                pass

    def _on_input(self, indata, frames, timing, status):
        if self._stop.is_set() or self._loop is None:
            return
        import numpy as np
        audio = indata
        if self._mic_gain != 1.0:
            audio = np.clip(indata.astype(np.float32) * self._mic_gain, -32768, 32767).astype("<i2")
        payload = audio.tobytes()
        try:
            self._loop.call_soon_threadsafe(self._queue_input_chunk, payload)
        except RuntimeError:
            pass

    def _queue_input_chunk(self, payload):
        chunks = self._input_chunks
        if chunks is None or self._stop.is_set():
            return
        if chunks.full():
            try:
                chunks.get_nowait()
            except asyncio.QueueEmpty:
                pass
        try:
            chunks.put_nowait(payload)
        except asyncio.QueueFull:
            pass

    def _on_output(self, outdata, frames, timing, status):
        needed = frames * CHANNELS * 2
        with self._playback_lock:
            if len(self._playback_tail) < needed:
                pieces = [self._playback_tail]
                total = len(self._playback_tail)
                self._playback_tail = b""
                while total < needed:
                    try:
                        chunk = self._output_chunks.get_nowait()
                    except queue.Empty:
                        break
                    pieces.append(chunk)
                    total += len(chunk)
                self._playback_tail = b"".join(pieces)
            chunk, self._playback_tail = self._playback_tail[:needed], self._playback_tail[needed:]
        outdata.fill(0)
        level = 0.0
        if chunk and self._output_gain > 0:
            import numpy as np
            # PCM samples are 16-bit; ignore an incomplete trailing byte rather
            # than letting malformed Live data raise in PortAudio's callback.
            if len(chunk) % 2:
                chunk = chunk[:-1]
            samples = np.frombuffer(chunk, dtype="<i2").astype(np.float32)
            if self._output_gain != 1.0:
                samples *= self._output_gain
            outdata[:len(samples), 0] = np.clip(samples, -32768, 32767).astype("<i2")
            if samples.size:
                level = float(np.sqrt(np.mean(samples * samples)) / 32768.0)
        transition = None
        with self._playback_lock:
            if level >= 0.0015:
                self._output_silence_buffers = 0
                if not self._output_speaking:
                    self._output_speaking = True
                    transition = True
            else:
                self._output_silence_buffers += 1
                if self._output_speaking and self._output_silence_buffers >= 8:
                    self._output_speaking = False
                    transition = False
        self.audio_level.emit(min(1.0, level * 4.0))
        if transition is not None:
            self.audio_playback_changed.emit(transition)

    def _queue_output_pcm(self, payload: bytes) -> None:
        """Bound queued playback by audio duration, not by provider message count."""
        rust_runtime = self._rust_audio_runtime
        if rust_runtime is not None:
            for chunk in _split_pcm_frames(payload):
                self._rust_output_tail.extend(chunk)
                while len(self._rust_output_tail) >= OUTPUT_CHUNK_FRAMES * CHANNELS * 2:
                    packet_size = OUTPUT_CHUNK_FRAMES * CHANNELS * 2
                    packet = bytes(self._rust_output_tail[:packet_size])
                    del self._rust_output_tail[:packet_size]
                    rust_runtime.submit_output_packet(packet)
            return
        for chunk in _split_pcm_frames(payload):
            try:
                self._output_chunks.put_nowait(chunk)
            except queue.Full:
                # Prefer the freshest live audio; each discarded item is only 40 ms.
                try:
                    self._output_chunks.get_nowait()
                except queue.Empty:
                    pass
                try:
                    self._output_chunks.put_nowait(chunk)
                except queue.Full:
                    pass

    def _flush_rust_output_tail(self) -> None:
        runtime = self._rust_audio_runtime
        if runtime is None or not self._rust_output_tail:
            return
        packet_size = OUTPUT_CHUNK_FRAMES * CHANNELS * 2
        tail = bytes(self._rust_output_tail)
        self._rust_output_tail.clear()
        if len(tail) % 2:
            tail = tail[:-1]
        if tail:
            runtime.submit_output_packet(tail + bytes(max(0, packet_size - len(tail))))

    async def _poll_rust_audio(self):
        while not self._stop.is_set():
            runtime = self._rust_audio_runtime
            if runtime is None:
                return
            events = runtime.poll_events()
            if events:
                self._rust_audio_device_failure = "; ".join(events)
                raise RuntimeError("Rust Gemini Live audio device failure: " + self._rust_audio_device_failure)
            level = max(0.0, min(1.0, float(runtime.output_level())))
            transition = None
            with self._playback_lock:
                if level >= 0.0015:
                    self._output_silence_buffers = 0
                    if not self._output_speaking:
                        self._output_speaking = True
                        transition = True
                else:
                    self._output_silence_buffers += 1
                    if self._output_speaking and self._output_silence_buffers >= 8:
                        self._output_speaking = False
                        transition = False
            self.audio_level.emit(min(1.0, level * 4.0))
            if transition is not None:
                self.audio_playback_changed.emit(transition)
            await asyncio.sleep(0.04)

    def _clear_output(self):
        native_transport = self._rust_transport
        if native_transport is not None:
            try:
                native_transport.interrupt()
            except Exception:
                pass
            with self._playback_lock:
                was_speaking = self._output_speaking
                self._output_speaking = False
                self._output_silence_buffers = 0
            self.audio_level.emit(0.0)
            if was_speaking:
                self.audio_playback_changed.emit(False)
            return
        rust_runtime = self._rust_audio_runtime
        if rust_runtime is not None:
            self._rust_output_tail.clear()
            rust_runtime.interrupt()
            with self._playback_lock:
                was_speaking = self._output_speaking
                self._output_speaking = False
                self._output_silence_buffers = 0
            self.audio_level.emit(0.0)
            if was_speaking:
                self.audio_playback_changed.emit(False)
            return
        with self._playback_lock:
            while True:
                try:
                    self._output_chunks.get_nowait()
                except queue.Empty:
                    break
            self._playback_tail = b""
            was_speaking = self._output_speaking
            self._output_speaking = False
            self._output_silence_buffers = 0
        self.audio_level.emit(0.0)
        if was_speaking:
            self.audio_playback_changed.emit(False)

    async def _send_audio(self, session, types):
        while not self._stop.is_set():
            if self._rust_audio_runtime is not None:
                chunk = await asyncio.to_thread(self._rust_audio_runtime.read_input_packet, 100)
                if chunk is None:
                    continue
            else:
                chunk = await self._input_chunks.get()
            async with self._send_lock:
                await session.send_realtime_input(
                    audio=types.Blob(data=chunk, mime_type=f"audio/pcm;rate={INPUT_RATE}")
                )

    async def _send_video(self, session, types):
        while not self._stop.is_set():
            chunk = await self._video_chunks.get()
            if self._stop.is_set():
                return
            async with self._send_lock:
                await session.send_realtime_input(
                    video=types.Blob(data=chunk, mime_type="image/jpeg")
                )

    async def _receive(self, session):
        while not self._stop.is_set():
            async for response in session.receive():
                if self._stop.is_set():
                    return
                go_away = getattr(response, "go_away", None)
                if go_away is not None:
                    raise RuntimeError(f"Gemini Live is closing the session: {go_away}")
                content = getattr(response, "server_content", None)
                if content is None:
                    continue
                if getattr(content, "interrupted", False):
                    self._clear_output()
                model_turn = getattr(content, "model_turn", None)
                for part in getattr(model_turn, "parts", ()) if model_turn else ():
                    inline = getattr(part, "inline_data", None)
                    data = getattr(inline, "data", None) if inline else None
                    if data:
                        self._queue_output_pcm(data)
                input_transcription = getattr(content, "input_transcription", None)
                output_transcription = getattr(content, "output_transcription", None)
                input_text = str(getattr(input_transcription, "text", "") or "")
                output_text = str(getattr(output_transcription, "text", "") or "")
                if input_text:
                    self._transcript_buffers["user"].append(input_text)
                if output_text:
                    self._transcript_buffers["assistant"].append(output_text)
                if getattr(content, "turn_complete", False):
                    self._flush_rust_output_tail()
                    for role in ("user", "assistant"):
                        value = "".join(self._transcript_buffers[role]).strip()
                        if value:
                            self.transcript.emit(role, value)
                        self._transcript_buffers[role].clear()
            if not self._stop.is_set():
                raise ConnectionError("Gemini Live receive stream ended unexpectedly")

    async def _run_session(self):
        if self._stop.is_set():
            return
        from google import genai
        from google.genai import types
        if self._use_rust_transport:
            from kira_voice_live_bridge import GeminiLiveTransport
            LiveAudioRuntime = None
            sd = None
        elif self._use_rust_audio:
            from kira_voice_live_bridge import LiveAudioRuntime
            GeminiLiveTransport = None
            sd = None
        else:
            import sounddevice as sd
            LiveAudioRuntime = None
            GeminiLiveTransport = None

        if not self.api_key:
            raise RuntimeError("کلید Google AI در بخش اتصالات انتخاب نشده است.")
        client = None if self._use_rust_transport else genai.Client(api_key=self.api_key)
        self._input_chunks = None if (self._use_rust_audio or self._use_rust_transport) else asyncio.Queue(MAX_INPUT_CHUNKS)
        self._video_chunks = asyncio.Queue(MAX_VIDEO_CHUNKS)
        self._send_lock = asyncio.Lock()
        config = build_live_connect_config(
            types,
            self.settings,
            model=self.model,
            system_instruction=self.system_instruction,
        )

        if self._use_rust_transport:
            setup_payload = build_native_live_setup_payload(config, self.model)
            self._rust_transport = await asyncio.to_thread(
                GeminiLiveTransport,
                self.api_key,
                json.dumps(setup_payload, ensure_ascii=False, separators=(",", ":")),
                str(self.settings.get("mic_device", "") or ""),
                str(self.settings.get("output_device", "") or ""),
                self._mic_gain,
                self._output_gain,
            )
            self._video_ready.set()
            self.state_changed.emit("gemini_connecting")
            while not self._stop.is_set():
                for raw_event in self._rust_transport.drain_events():
                    try:
                        event = json.loads(raw_event)
                    except (TypeError, ValueError):
                        continue
                    kind = str(event.get("type") or "")
                    details = event.get("details") if isinstance(event.get("details"), dict) else {}
                    if kind in {"connected", "session_resumed"}:
                        self.connected.emit()
                        self.state_changed.emit("gemini_live")
                    elif kind in {"reconnecting", "session_reset", "go_away"}:
                        self.state_changed.emit("gemini_connecting")
                    elif kind == "transcript":
                        role = str(details.get("role") or "")
                        text = str(details.get("text") or "")
                        if role in {"user", "assistant"} and text:
                            self.transcript.emit(role, text)
                    elif kind == "playback_interrupted":
                        with self._playback_lock:
                            was_speaking = self._output_speaking
                            self._output_speaking = False
                            self._output_silence_buffers = 0
                        self.audio_level.emit(0.0)
                        if was_speaking:
                            self.audio_playback_changed.emit(False)
                    elif kind == "fatal_error":
                        raise RuntimeError(str(details.get("message") or "Gemini Live native transport failed"))
                    elif kind == "recoverable_error":
                        self.state_changed.emit("gemini_connecting")
                level = max(0.0, min(1.0, float(self._rust_transport.output_level())))
                transition = None
                with self._playback_lock:
                    if level >= 0.0015:
                        self._output_silence_buffers = 0
                        if not self._output_speaking:
                            self._output_speaking = True
                            transition = True
                    else:
                        self._output_silence_buffers += 1
                        if self._output_speaking and self._output_silence_buffers >= 8:
                            self._output_speaking = False
                            transition = False
                self.audio_level.emit(min(1.0, level * 4.0))
                if transition is not None:
                    self.audio_playback_changed.emit(transition)
                if self._rust_transport.is_stopped() and not self._stop.is_set():
                    raise RuntimeError("Gemini Live native transport stopped unexpectedly")
                await asyncio.sleep(0.02)
            return

        if self._use_rust_audio:
            self._rust_audio_device_failure = ""
            self._rust_audio_runtime = await asyncio.to_thread(
                LiveAudioRuntime,
                str(self.settings.get("mic_device", "") or ""),
                str(self.settings.get("output_device", "") or ""),
                self._mic_gain,
                self._output_gain,
                1,
            )
            self._rust_output_tail.clear()
            reconnect_attempt = 0
            while not self._stop.is_set():
                try:
                    connected_at = None
                    async with client.aio.live.connect(model=self.model, config=config) as session:
                        if self._stop.is_set():
                            return
                        connected_at = asyncio.get_running_loop().time()
                        self._video_ready.set()
                        self.connected.emit()
                        self.state_changed.emit("gemini_live")
                        async with asyncio.TaskGroup() as group:
                            group.create_task(self._send_audio(session, types))
                            group.create_task(self._send_video(session, types))
                            group.create_task(self._receive(session))
                            group.create_task(self._poll_rust_audio())
                except asyncio.CancelledError:
                    raise
                except Exception as exc:
                    if connected_at is not None and asyncio.get_running_loop().time() - connected_at >= 30.0:
                        reconnect_attempt = 0
                    if self._rust_audio_device_failure:
                        raise RuntimeError(
                            "Gemini Live audio device failure: " + self._rust_audio_device_failure
                        ) from exc
                    if self._stop.is_set():
                        return
                    reconnect_attempt += 1
                    self._video_ready.clear()
                    self._video_gate.reset()
                    self._clear_video_queue_on_loop()
                    self._clear_output()
                    self._transcript_buffers = {"user": [], "assistant": []}
                    self._rust_audio_runtime.clear_input_queue()
                    if reconnect_attempt > MAX_NATIVE_RECONNECT_ATTEMPTS:
                        raise RuntimeError(
                            f"Gemini Live reconnect failed after {MAX_NATIVE_RECONNECT_ATTEMPTS} retries: "
                            f"{self._format_failure(exc)}"
                        ) from exc
                    self.state_changed.emit("gemini_connecting")
                    await asyncio.sleep(min(2 ** (reconnect_attempt - 1), 8))
                    continue
                if self._stop.is_set():
                    return
                if connected_at is not None and asyncio.get_running_loop().time() - connected_at >= 30.0:
                    reconnect_attempt = 0
                reconnect_attempt += 1
                self._video_ready.clear()
                self._video_gate.reset()
                self._clear_video_queue_on_loop()
                self._clear_output()
                self._transcript_buffers = {"user": [], "assistant": []}
                self._rust_audio_runtime.clear_input_queue()
                if reconnect_attempt > MAX_NATIVE_RECONNECT_ATTEMPTS:
                    raise RuntimeError(
                        f"Gemini Live session ended after {MAX_NATIVE_RECONNECT_ATTEMPTS} retries"
                    )
                self.state_changed.emit("gemini_connecting")
                await asyncio.sleep(min(2 ** (reconnect_attempt - 1), 8))
            return

        async with client.aio.live.connect(model=self.model, config=config) as session:
            if self._stop.is_set():
                return
            mic_device = _device_index(sd, self.settings.get("mic_device", ""), input_device=True)
            output_device = _device_index(sd, self.settings.get("output_device", ""), input_device=False)
            self._input_stream = sd.InputStream(
                device=mic_device, samplerate=INPUT_RATE, channels=CHANNELS,
                dtype="int16", blocksize=INPUT_CHUNK_FRAMES, callback=self._on_input,
            )
            self._output_stream = _open_output_stream(sd, output_device, self._on_output)
            self._input_stream.start()
            self._video_ready.set()
            self.connected.emit()
            self.state_changed.emit("gemini_live")
            async with asyncio.TaskGroup() as group:
                group.create_task(self._send_audio(session, types))
                group.create_task(self._send_video(session, types))
                group.create_task(self._receive(session))

    def _close_audio(self):
        try:
            self._clear_output()
        except Exception:
            pass
        native_transport = self._rust_transport
        self._rust_transport = None
        if native_transport is not None:
            try:
                native_transport.stop()
            except Exception:
                pass
        rust_runtime = self._rust_audio_runtime
        self._rust_audio_runtime = None
        if rust_runtime is not None:
            try:
                rust_runtime.close()
            except Exception:
                pass
        for stream in (self._input_stream, self._output_stream):
            if stream is None:
                continue
            try:
                stream.stop()
            except Exception:
                pass
            try:
                stream.close()
            except Exception:
                pass
        self._input_stream = self._output_stream = None

    @staticmethod
    def _format_failure(exc):
        """Unwrap TaskGroup errors so fallback notices retain the actual cause."""
        nested = getattr(exc, "exceptions", None)
        if nested:
            details = "; ".join(GeminiLiveWorker._format_failure(item) for item in nested)
            return f"{type(exc).__name__}: {details}"
        return f"{type(exc).__name__}: {exc}"

    def run(self):
        self.state_changed.emit("gemini_connecting")
        try:
            self._loop = asyncio.new_event_loop()
            asyncio.set_event_loop(self._loop)
            self._main_task = self._loop.create_task(self._run_session())
            self._loop.run_until_complete(self._main_task)
        except asyncio.CancelledError:
            pass
        except Exception as exc:
            if not self._stop.is_set():
                self._failure = self._format_failure(exc)
        finally:
            self._video_ready.clear()
            self._video_gate.reset()
            self._close_audio()
            if self._loop is not None:
                pending = asyncio.all_tasks(self._loop)
                for task in pending:
                    task.cancel()
                if pending:
                    try:
                        self._loop.run_until_complete(asyncio.gather(*pending, return_exceptions=True))
                    except Exception:
                        pass
                self._loop.close()
            self._loop = self._main_task = None
            self._input_chunks = None
            self._video_chunks = None
            self._send_lock = None
            if self._failure:
                self.failed.emit(self._failure)
            self.state_changed.emit("stopped")
