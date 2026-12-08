# Voice Runtime Consolidation Preflight — KRP-022

**Date:** 2026-12-08
**Branch:** new-main
**Status:** IMPLEMENTATION IN PROGRESS (2026-12-08). The original preflight remains the source-ownership baseline; the implemented routing slice and remaining acceptance gates are appended in §9.
**Preflight execution:** The initial inspection was read-only. Subsequent implementation is recorded in §9; no microphone, speaker, model, credential or device setting was accessed or changed.

## 1. Existing Rust Voice foundation

### kira_voice_runtime

The Rust runtime already owns foundational audio contracts and bounded primitives: AudioBuffer/AudioFrame/AudioSpec, sample clock/format, SPSC queues/buffer pool, capture/playback device contracts, CPAL device runtime, diagnostics/metrics, DSP/resampling, VAD/segmentation, turn hold buffer, route snapshots, TTS scheduler/cancellation/events and Piper process backend.

AudioDeviceRuntime/AudioPlaybackRuntime are native device owners. TTS scheduler and device queues are bounded; turn epochs prevent stale output from being played after a new turn or barge-in. This crate should remain the shared audio runtime rather than creating another audio engine or device owner.

### Text and ASR/TTS components

- kira_voice_text contains deterministic Persian/Arabic text normalization, number expansion, speech cleanup, sentence splitting/stream splitting, PCM helpers and emotion prosody. Golden vectors compare its outputs with the Python behavior.
- kira_voice_asr_protocol defines the Shenava host JSON-lines contract, fixed 16 kHz audio, 80-dim features, 25-second maximum utterance, bounded protocol line size and typed errors.
- kira_voice_asr_host is a separate Sherpa-ONNX Shenava process with validated model/token paths, bounded thread count, finite sample/rate/length validation and job/turn-epoch correlation.
- kira_voice_asr_bridge exposes Sherpa ASR/VAD turn lifecycle and cancellation through a PyO3 bridge.
- kira_voice_tts_bridge exposes a PyTtsRuntime over AudioPlaybackRuntime, PiperProcessBackend, PiperWavAdapter and TtsScheduler; it has per-request character ID, turn epoch, synthesis/playback cancellation, bounded staging queues and device diagnostics.
- kira_voice_live_bridge owns a CPAL LiveAudioRuntime with bounded input/output/event queues, turn epochs, capture/playback metrics and a worker thread for Live transport audio.
- kira_voice_ezafe_host is a separate ONNX/tokenizer worker for Persian ezafe prediction; it has a bounded token length and explicit JSON-line request/reply contract.

These are existing Rust components, not yet one production Voice application service owned by the Rust Runtime.

## 2. Current Python/Qt orchestration still present

- kira/app/voice_application.py owns VoiceApplicationService, listener lifecycle, wake/sleep/stop phrase interpretation, callbacks, ASRManager, TTSBridge and LegacyVoiceBackend. It is toolkit-neutral but Python-owned.
- kira/asr_manager.py owns local ASR selection, adapter registry, engine lifecycle, model discovery/install, initialization, cancellation and shutdown. Shenava may run through a Python Sherpa adapter, native host process or Rust ASR bridge depending on flags.
- kira/tts_bridge.py owns per-character engine selection/profile routing for Piper, Kitten and cloud TTS adapters. It currently injects LocalSpeakerBackend over the legacy Qt Speaker.
- kira/voice.py owns Python Piper synthesis/cache/text processing and Qt Multimedia playback via QObject, QAudioSink, QMediaDevices, QTimer and QBuffer.
- kira/voice_backend/legacy.py is the current Voice backend facade for device enumeration/selection, route state, settings, TTS/ASR catalog and events. It uses Qt QMediaDevices for output enumeration and sounddevice for input enumeration.
- kira/voice_backend/rust.py is a compatibility selector/facade. It does not open a second device stream; NativeLocalVoiceListener owns CPAL/WASAPI when enabled.
- kira/app/native_local_voice.py coordinates the native local listener/worker. It is still Python application orchestration around Rust runtime bridges.

## 3. Native Local Voice is not yet full backend parity

The current native local selector explicitly constrains its supported combination: local Piper TTS, Shenava ASR, Persian or automatic STT language and compatible character TTS profiles. It refuses to enable native Local Voice when a character profile uses a non-Piper engine. Other existing paths include Kitten TTS, Gemini cloud TTS and Gemini Live.

Do not treat the optional native-local flag as proof that the full Voice feature is already migrated. KRP-022 must preserve all existing backend choices, settings, character profiles, routing and error behavior while converging their orchestration on one Rust Runtime.

## 4. Target ownership

Rust Runtime owns Voice application lifecycle and one canonical Voice service per process. kira_voice_runtime remains the single low-level audio/device owner; domain adapters provide local/cloud ASR/TTS engines and Live transports. Tauri supplies OS/device permission and lifecycle adapters; React renders state and controls.

Required single-owner invariants:
- one active microphone/capture owner for the current capture session;
- one playback device owner and one TTS scheduler for the local playback route;
- Live mode and local mode cannot concurrently own the same input/output endpoints;
- one ASR engine lifecycle and one cancellation/turn-epoch authority;
- one TTS route/profile resolver with explicit CharacterId;
- no Python Speaker/QAudioSink or sounddevice stream after Qt/Python retirement;
- no duplicate timers, worker loops, device enumerators or settings writers.

## 5. Behavior and compatibility requirements

- Persian-first speech text: preserve Persian normalization, zero-width joiner handling, number expansion, sentence splitting, safe stream chunk boundaries and ezafe behavior.
- TTS profiles: preserve per-character engine/voice/model/gain/prosody configuration; Kira/Ren/Mika may share installable engines but retain their own voice profile.
- TTS engines: local Piper Persian, Kitten (English-only), Gemini Cloud and Gemini Live remain explicit supported routes where configured.
- ASR: preserve Shenava local recognition, model/runtime discovery, install/cancel, language/rate/utterance limits and typed error categories; preserve any existing cloud/Live transcription routes.
- Streaming: preserve incremental text, prefetch window, sentence boundaries, output ordering, turn epoch, cancellation, barge-in and terminal playback events.
- Audio: preserve sample format/rate conversion, device selection, input gain/output volume, VAD/noise reduction, underrun/overflow metrics, device-lost recovery and bounded queues.
- Wake/sleep/stop: preserve wake-word parsing, stop/sleep commands, barge-in, listener restart and pending request cancellation.
- Emotion/prosody: consume the Rust Emotion projection from KRP-021; no Python mood import or separate per-character prosody owner.
- Settings: consume typed Voice settings and character TTS profiles from KRP-020; do not mutate a shared Python settings dict.

## 6. Migration order

1. KRP-011–013 establish shared clock/deadline/cancellation/events and one Runtime owner.
2. Integrate kira_voice_runtime directly into the Runtime; keep one CPAL device manager and one TTS scheduler.
3. Move VoiceApplicationService wake/sleep/turn orchestration and ASRManager engine selection into Rust application services.
4. Port per-character TTSBridge profile routing and all supported engine choices; do not reduce to the currently gated Piper-only native combination.
5. Integrate Shenava ASR host/bridge and Live transport behind typed process/provider ports with explicit lifecycle, bounded protocol and cancellation.
6. Replace Qt Speaker/QAudioSink and sounddevice/Qt device discovery with Tauri/native device adapters backed by the single Rust device runtime.
7. Move Persian text/ezafe/prosody paths to Rust helpers and remove Python fallback only after golden parity and performance tests pass.
8. Move Voice settings changes through KRP-020 and Emotion metadata through KRP-021.
9. Remove Python VoiceApplicationService, ASRManager, TTSBridge, legacy Speaker/backend and PyO3 application wrappers only after all callers use the one Rust Runtime.

## 7. Required verification

- Persian/English golden text, number expansion, normalization, sentence split and streamed chunk boundary parity;
- local Piper end-to-end playback with selected/default device, per-character profiles and Emotion prosody;
- Kitten and Gemini Cloud route selection/failure behavior; Gemini Live input/output lifecycle and provider cancellation;
- Shenava model missing/incompatible, initialization, inference timeout, malformed audio, maximum utterance and process crash cases;
- mic/speaker open failure, device hot-unplug/replug, exclusive ownership, no duplicate streams and clean release;
- TTS queue saturation, prefetch, stale turn epoch, barge-in, cancellation during synthesis and during playback, exactly one terminal event;
- ASR cancellation, listener restart, wake/sleep/stop phrases, VAD and partial transcript delivery;
- no audio frame/chunk from an old character/session/turn leaks into a new one;
- shutdown drains workers before checkpointing/releasing devices; no orphan process or QAudioSink remains;
- supported backend matrix covers all current settings and character profiles, not only Piper + Shenava.

## 8. Verification boundary

Reviewed: Rust Voice runtime/text/ASR/TTS/Live host surfaces, VoiceApplicationService, ASRManager, TTSBridge, Voice legacy/Rust backends, native flags and Qt Speaker entry point.

No audio hardware, model files, native worker binaries or provider credentials were available or accessed. No playback/recording test, ASR/TTS inference, performance test or Windows device lifecycle test was run. This preflight does not certify native Voice runtime ABI or owner device behavior. KRP-022 implementation remains ordered after KRP-011–013 and gated by KRP-005.

**No source code or device settings were modified.**

## 9. KRP-022 implementation progress — 2026-12-08

Implemented source changes:

- Added `RoutedWavTtsEngine` to `kira_voice_runtime`. One `TtsScheduler` now dispatches an immutable `TtsProfileSnapshot` to the configured Piper, Kitten or Cloud WAV backend; absent backends fail closed rather than silently switching engines.
- Added boxed `TtsEngine` delegation so the app can inject a runtime-selected backend router without creating another scheduler or playback device.
- Added `LocalVoiceRuntime::open_with_tts_engine`. The compatibility `open` path still constructs Piper, while the injected path accepts Kitten/Cloud configurations without requiring a Python/Piper executable path.
- Added `LocalVoiceRuntime::speak_with_profile`; the app can pass the actual per-character engine/voice/model/rate/volume/prosody snapshot instead of the legacy method's hard-coded Piper profile.
- Updated `kira_app::VoiceRuntimeService` with an injectable TTS engine factory. `SettingsVoiceProfileProvider` now maps per-character Piper/Kitten/Gemini Cloud aliases to the Rust engine kinds; Local speech dispatches the resolved engine through the single scheduler. Piper remains the compatibility default when no factory is supplied; Kitten/Cloud requests fail closed unless a router is injected.
- Enforced Kitten's English-only text constraint at the Rust WAV adapter boundary. Persian text continues through Piper/Cloud backends.
- Added five focused regression tests across `tts_wav.rs`, `local.rs` and `voice.rs` for routed engine dispatch, missing backend failure, Kitten language rejection, non-Piper config validation and Gemini Cloud profile aliases. Existing adapter tests were adjusted to use English text for Kitten.

These tests are authored, not passing: no Cargo/rustc toolchain or local checkout is available here, and GitHub Actions were not run.

### Remaining KRP-022 acceptance

1. Supply and wire real Kitten and Gemini Cloud synthesis backends through `VoiceTtsEngineFactory`, including secure credential retrieval, timeout/retry behavior and provider error mapping. The generic Cloud WAV adapter is not proof of a real Gemini Cloud provider.
2. Connect `VoiceProfileProvider` to the final KRP-020 Settings owner and KRP-021 Emotion projection; deliver emotion/prosody per character without introducing a second settings or mood owner.
3. Integrate the Shenava ASR lifecycle, device enumeration/selection, permissions, hot-plug recovery and Live transport through the final Tauri 2 host; verify exclusive microphone/speaker ownership.
4. Add explicit SessionContext/CharacterId admission to every Voice request and event, including Gemini Live; current app requests still carry a character ID string and rely on the caller's session boundary.
5. Port wake/sleep/stop orchestration and production caller cutover; remove Python `VoiceApplicationService`, `ASRManager`, `TTSBridge`, Qt Speaker and compatibility wrappers only after parity and device tests.
6. Run `cargo test -p kira-voice-runtime`, `cargo test -p kira-app`, Clippy, Windows builds, and physical microphone/speaker/model tests for Piper, Kitten, Gemini Cloud and Gemini Live. None has run in this session.

No Python/Qt voice code, provider credentials, model files or device settings were deleted or modified. KRP-022 remains in progress.
