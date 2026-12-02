# Kira Voice Stack Audit — Task 0

**Branch:** new-main  
**Audited head:** 54cb79d0b9ead84e725e4993a9842098c04ef8ba  
**Date:** 2026-12-02  
**Method:** GitHub source inspection. No local build, unit test, audio-device test or hardware benchmark was run. No production code changed.

## Executive finding

Kira currently has two separate audio-device stacks:

1. Local Voice: Python sounddevice microphone input → Python queue → NumPy VAD/segmentation → synchronous Sherpa-ONNX/Shenava inference → Python application. TTS is synthesized through Python Piper/Kitten wrappers and played by Qt QAudioSink.
2. Gemini Live: a separate Python QThread/asyncio worker opens its own sounddevice input and output streams, sends/receives audio through Google GenAI Live, and plays returned PCM in a PortAudio callback.

The UI stops the Local listener before opening Gemini Live, so the current design avoids intentionally running two microphone streams at once. It is a sequential hand-off between two independent stacks, not a shared device owner.

The Rust workspace currently contains kira-core, emotional_engine and memory_engine. There is no voice/audio crate and no audio-specific Rust dependency. Existing Rust extension crates already use PyO3 0.30.1 and maturin, providing a project precedent for the future bridge.

## 1. Ownership map

| Concern | Current source | Current execution owner |
|---|---|---|
| Input device discovery/identity | kira/audio_devices.py | Python + sounddevice/PortAudio |
| Local microphone capture | kira/listener.py::Listener.run | Python QThread + PortAudio callback |
| Local input buffering | Listener queue.Queue(maxsize=64) | Python |
| Input gain/clip | Listener callback | NumPy in Python callback |
| VAD/endpointing | kira/vad.py::Segmenter | Python + NumPy |
| Noise reduction | kira/noise_reduction.py::SpectralNoiseReducer | Python + NumPy FFT |
| ASR lifecycle/routing | kira/asr_manager.py::ASRManager | Python |
| Shenava inference | kira/local_voice.py::transcribe_shenava | Python wrapper + native sherpa-onnx |
| Local resampling | kira/local_voice.py::_resample_mono_float32 | NumPy linear interpolation |
| Transcript cleanup/grace | kira/speech_text.py and Listener | Python |
| Piper synthesis | kira/local_voice.py | Python Piper binding + native runtime |
| Kitten synthesis | kira/kitten_tts.py | Python Kitten + ONNX Runtime |
| Sentence streaming/prefetch/cancel | kira/voice.py::Speaker | Python threads/conditions |
| Local output playback | kira/voice.py::_PcmPlayer | Qt QAudioSink |
| Gemini Live capture/playback | kira/gemini_live.py::GeminiLiveWorker | Python QThread + sounddevice |
| Gemini audio queues | Gemini worker | Python queue / asyncio.Queue |
| Gemini transport | Gemini worker _run_session | Google GenAI SDK + Python asyncio |
| Gemini Cloud TTS | kira/gemini_tts.py | Python Google GenAI SDK, then Speaker |
| TTS profile/backend routing | kira/tts_bridge.py | Python |
| Application lifecycle | kira/app/voice_application.py | Python |
| UI lifecycle/device controls | kira/ui/main_window_runtime_voice.py and voice settings | Python/Qt |
| Rust/PyO3 baseline | rust/emotional_engine, rust/memory_engine | Rust; no audio functions found |

## 2. Local capture, VAD and ASR

- Listener is a Qt QThread. It initializes ASR before opening the microphone.
- Local input is mono float32 at 16,000 Hz with blocksize 512 samples = 32 ms.
- audio_devices.open_input_stream waits up to two seconds for the first callback. If the selected endpoint opens but produces no callback, it closes it and retries the Windows default once.
- The PortAudio callback copies channel 0, optionally applies NumPy gain/clipping, and puts the block into queue.Queue(maxsize=64). On overflow it removes the oldest block and retries the newest.
- The Listener worker consumes blocks and runs Segmenter. Final ASR inference is synchronous on this same Listener worker thread.
- Segmenter uses 16 kHz/512-sample blocks, 12 calibration blocks (~384 ms), 3 onset blocks (~96 ms), 12 pre-roll blocks (~384 ms), 6 tail blocks (~192 ms), 300 ms minimum voiced audio and 25 s maximum segment.
- VAD uses NumPy FFT energy in 100–4000 Hz, adaptive noise floor and hysteresis. Barge-in compares mic level with Kira's playback-level estimate.
- SpectralNoiseReducer calibrates from quiet frames and denoises a completed segment before ASR; it is not a continuous callback filter.
- Shenava is loaded through sherpa_onnx.OfflineRecognizer.from_nemo_ctc at 16 kHz, 80 feature dimensions, CPU provider and 1–8 threads (default 4). This is an offline CTC recognizer, not a genuine streaming recognizer.
- ASRManager's Shenava adapter advertises partial_transcripts, but Listener disables partial preview by default because preview re-decodes the entire active utterance and blocks its capture consumer. When explicitly enabled, the current code permits at most one preview per utterance. Resolve this capability mismatch in Task 4.
- Local resampling for non-16 kHz sources uses NumPy interpolation. Live mic capture is already requested at 16 kHz.

## 3. Local TTS and playback

- Speaker owns sentence splitting, bounded prefetch, retry, temporary/cache files, generation-based cancellation and Qt playback coordination.
- Synthesis runs in Python worker threads. Sentences are synthesized ahead of playback within a bounded prefetch window.
- Piper uses Python piper bindings and produces WAV. Python assembles clause/sentence pauses and optional emotion prosody.
- Kitten uses its ONNX CPU path and produces WAV; it is documented as English-only. Persian/Arabic text is routed to Piper.
- Local playback uses Qt QAudioSink and Qt QMediaDevices for output selection/fallback. Local capture and local playback therefore have different owners/APIs: PortAudio input and Qt output.
- Speaker's generation counter invalidates old synthesis and queued playback. Rust must preserve this cancellation behavior with a turn epoch and stale-output flush.
- Per-character TTS profiles live in character_tts_profiles. Preserve character_id, engine/model/voice, rate, volume and emotion isolation.

## 4. Gemini Live

- GeminiLiveWorker is a separate Qt QThread with its own asyncio loop and Google GenAI Live session.
- It opens mono int16 sounddevice input at 16 kHz and output at 24 kHz.
- Both provider packet sizes are 40 ms: 640 input frames and 960 output frames.
- Input queue capacity is 12 chunks (~480 ms); output queue capacity is 60 chunks (~2.4 s). Overflow drops the oldest chunk to favor fresh audio.
- Input callback may allocate/convert using NumPy, create bytes and call loop.call_soon_threadsafe per chunk.
- Output callback takes a Python threading.Lock, drains a Python queue, concatenates bytes, allocates NumPy arrays, scales/clips and emits Qt signals. This is not an allocation-free real-time callback.
- Gemini Live preserves native duplex semantics and does not use local ASR/Piper. Preserve that separation in the Rust provider.
- Input selection uses host-API-aware device identity. Live output selection currently uses device name and falls back to system default.
- UI explicitly stops the local Listener and waits for its worker to finish before launching Gemini Live. Failure/closure can trigger configured Local fallback.
- The target architecture should replace the two stream owners with one Rust device runtime and route changes that do not reopen competing streams.

## 5. Settings compatibility

Relevant current defaults in kira/settings_schema.py:

| Setting | Current value |
|---|---|
| voice_engine | gemini_live |
| gemini_live_provider | empty provider ID; credentials remain in provider manager |
| gemini_live_model | gemini-3.8-live |
| gemini_voice | Zephyr |
| gemini_tts_model | gemini-2.5-flash-preview-tts |
| voice_local_fallback | true |
| gemini_live_proactive_audio | true |
| local_asr_partial_preview | false |
| stream_speech | true |
| voice_rate / voice_volume | 0 / 0.9 |
| output_device / mic_device | empty = Windows default |
| mic_gain | 100 |
| local_voice_asr / realtime_asr_enabled | true / true |
| local_voice_asr_backend | shenava |
| tts_engine / default_tts_backend | piper / piper |
| kitten_model | mini |
| local_voice_tts | true |
| local_voice_asr_model | SajjadMajdi/shenava-koochik-fa-int8 |
| local_voice_tts_model | empty = bundled/default voice |
| stt_language / mic_sensitivity / barge_in | fa / 100 / true |
| character_tts_profiles | per-character engine/model/voice profiles |

Keep these settings readable during migration. Introduce versioned Rust settings only with a compatibility translation layer.

## 6. Dependencies and Rust workspace

Python audio-related dependencies:
- requirements-audio.txt: sounddevice 0.5.x, Windows PyAudioWPatch 0.2.x, miniaudio 1.63.x.
- requirements-voice-local.txt: persian-speech, piper-tts, sherpa-onnx 2.x, transformers, huggingface-hub, onnxruntime, hf_xet and Pillow constraints.
- Kitten uses separate requirement files and deliberately avoids installing the large PyTorch stack.
- Gemini uses the existing Google GenAI SDK and Python asyncio transport.

Rust workspace:
- rust/Cargo.toml members: kira-core, emotional_engine, memory_engine; resolver 2.
- Existing crates use edition 2021 and Rust 1.85.
- Existing PyO3 is 0.30.1; extension crates use maturin and cdylib + rlib.
- No CPAL, Rubato, rtrb, Tokio or audio-specific Rust crate/dependency currently exists.
- Do not make the voice runtime depend on emotional_engine. Add a new independent workspace member after reviewing dependency policy.

## 7. Migration risks / decisions

1. Two independent device stacks must become one device owner; route switching must be atomic and must not create duplicate streams.
2. Current formats differ: Local input float32/16 kHz; Live input int16/16 kHz; Live output int16/24 kHz; Piper/Kitten WAV sample rates are model-specific. Use typed sample-format/rate/channel metadata.
3. Do not force provider packet size to equal hardware callback quantum: Local currently consumes 32 ms blocks while Live sends 40 ms packets.
4. Shenava currently performs offline whole-segment decode. Task 4 must either keep final decode on a worker or verify a truly streaming model/API; never fake partials by decoding the whole utterance in the capture callback.
5. Gemini output callback currently locks, allocates, uses NumPy and emits Qt signals. Rust callback should only transfer samples to/from preallocated rings; worker tasks handle DSP, events and network.
6. Denoising currently occurs on complete segments. Making it continuous changes CPU cost and audio quality; keep optional and benchmark.
7. Separate synthesis engines from output playback. Preserve Piper/Kitten and Gemini Cloud TTS contracts while moving playback scheduling into Rust.
8. Gemini Cloud TTS is request/response WAV synthesis; Gemini Live is native duplex audio. Do not merge these provider semantics.
9. Character profile snapshots must travel with each synthesis request to avoid in-flight profile races or cross-character leakage.
10. Input endpoint identity is host-API-aware; output identity is less stable/name-based. Design a common endpoint identity while keeping old settings readable.
11. No hardware latency, dropped-frame, recovery or barge-in measurements can be inferred from source. Owner must run the baseline on Windows.

## 8. Baseline procedure (owner-run; no measurements claimed)

Use the same PC, Windows audio backend, microphone/headset, output device, model, language, network and settings before/after migration. Record monotonic timestamps and sample counters.

| Metric | Measurement | Report |
|---|---|---|
| Capture callback duration | callback entry to return | P50/P95/P99/max |
| Input queue age | sample capture to consumer dequeue | P50/P95/P99/max |
| Capture-to-final-ASR | first speech sample to final transcript | P50/P95/P99 |
| Endpoint delay | last voiced sample to segment event | P50/P95/P99 |
| First TTS audio | sentence available to first audible sample | cold/warm P50/P95/P99 |
| Live first audio | accepted input to first played output PCM | P50/P95/P99 |
| Barge-in | user onset/interrupt accepted to stale output silent | P50/P95/P99 |
| Input drops / output underruns | lost input frames / unfilled output frames | count and rate |
| Device recovery | disconnect to capture/playback restored | duration and success |
| Soak stability | 30 min per route | CPU, memory, queue high-water, errors |

Workload: 10 short, 10 normal and 5 long Persian Local utterances; 10 Local barge-in trials; 10 Live turns and 10 Live barge-in trials; 10 Local↔Live route-switch cycles; device reconnect where possible; 30-minute soak per route. Keep cold and warm model results separate.

## 9. File/symbol migration map

| Existing implementation | Planned Rust destination |
|---|---|
| audio_devices.py | devices/discovery.rs, devices/capture.rs |
| listener.py::Listener | devices/capture.rs, runtime/session.rs, event bridge |
| vad.py::Segmenter | vad/detector.rs, vad/endpointing.rs |
| noise_reduction.py | dsp/noise_reduction.rs |
| asr_manager.py | asr/engine.rs |
| local_voice.py Shenava functions | asr/sherpa.rs native FFI |
| local_voice.py resampling | dsp/resampler.rs |
| local_voice.py Piper functions | tts/piper.rs native adapter |
| kitten_tts.py | tts/kitten.rs if native API is viable |
| voice.py::Speaker | tts/streaming.rs, playback/scheduler.rs, playback/interruption.rs |
| voice_prosody.py | tts/prosody.rs / DSP helpers |
| gemini_live.py::GeminiLiveWorker | providers/gemini_live/* and shared device runtime |
| gemini_tts.py | distinct cloud TTS adapter |
| tts_bridge.py | routing/tts.rs and profile contract |
| app/voice_application.py | thin Python orchestration facade |
| ui/main_window_runtime_voice.py | remains Python UI; remove device lifecycle after cutover |

## 10. Existing regression tests to preserve

Not executed during this audit:
- tests/test_audio_devices.py
- tests/test_voice_input.py
- tests/test_asr_manager.py
- tests/test_noise_reduction.py
- tests/test_local_tts_synthesis.py
- tests/test_voice_tts.py
- tests/test_voice_stop.py
- tests/test_voice_application.py
- tests/test_voice_application_wiring.py
- tests/test_gemini_live.py
- tests/test_gemini_live_models.py
- tests/test_gemini_live_video_wiring.py
- tests/test_gemini_tts.py
- tests/test_kitten_tts_runtime.py
- tests/test_voice_prosody.py
- tests/test_voice_audio_cache.py

## 11. Task 0 result / Task 1 entry conditions

Task 0 source audit is complete. It confirmed:
- two separate audio-device stacks;
- Python-owned capture/output callbacks, queues and lifecycle;
- Python/NumPy VAD, denoising and resampling;
- offline Shenava CTC inference;
- Python Piper/Kitten synthesis and Qt playback;
- character-specific TTS profiles and settings that must remain compatible;
- existing Rust/PyO3 workspace but no voice crate or audio dependencies.

Task 1 may now begin with these constraints:
1. Add an independent workspace crate, candidate path rust/kira_voice_runtime; do not depend on emotional_engine.
2. Select/document the backend and queue dependencies before adding them; evaluate Windows WASAPI behavior and callback guarantees.
3. Define typed PCM/frame/clock/overflow/shutdown contracts first, covering Local float32, Live int16 and model-specific WAV rates.
4. Keep hardware callback quantum, internal DSP frame and provider packetization separate.
5. Keep Python Local and Gemini paths as rollback until Rust parity is owner-verified.
