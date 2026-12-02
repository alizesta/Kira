# Kira Native Voice Runtime — Implementation Tracker

> **Active Branch:** `new-main`
> **Last Updated:** 2026-12-02
> **Scope:** Move Kira's complete real-time audio infrastructure out of Python and into one independent Rust Voice Runtime. Python remains responsible for Qt/UI, conversation orchestration, personality, memory, tools and application-level decisions. Rust owns audio devices, capture/playback, buffering, DSP, VAD, audio routing, streaming transports and voice-engine integration.
> **Architecture:** [`VOICE_RUST_ARCHITECTURE_FA.md`](VOICE_RUST_ARCHITECTURE_FA.md) (design reference: decisions A1–A11, risk register, task graph). The tasks below are the execution contract; on conflict, this tracker wins.
> **Naming:** Tasks are ordered by dependency. Do not start a later task until its dependencies are implemented and reviewed. Tasks 0B, 1B, 1C, 6A and 6B were inserted without renumbering existing tasks; 0B, 1B and 1C can run in parallel with Tasks 1–3 where their dependencies allow.

---

## Mandatory Tracker & Agent Rules

1. **Single Source of Truth:** Every agent MUST read this tracker before starting a task and update its status. Claim a task before coding with `[~] - @Agent`; do not work on an already claimed task without coordination.
2. **Branch Discipline:** Work only on `new-main`. Never commit directly to `main` or the legacy `کیرا-rust` branch. Do not create extra branches or repository copies unless explicitly requested.
3. **Targeted Scope:** Read only files directly relevant to the assigned task. Do not make unrelated refactors or change unrelated behavior.
4. **Strict Character Isolation:** Any existing emotion, memory, profile, persistence and recovery operations MUST remain scoped by `character_id` (`kira`, `ren`, `mika`). Cross-character leakage is a critical defect. The shared voice hardware runtime itself is application-wide; character-specific voice profiles and TTS settings must remain explicitly scoped.
5. **Rust Quality:** Do not use `.unwrap()` or `.expect()` in non-test Rust code. Do not leave `todo!`, `unimplemented!`, placeholders or incomplete implementations.
6. **Testing Is Owner-Managed:** The repository owner performs and is responsible for running tests, builds and runtime verification. Agents MUST NOT run local tests, CI or GitHub Actions unless the owner explicitly requests it. Never claim tests passed when they were not run.
7. **Completion Approval:** Once implementation and static code review are complete, mark a task `[x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING`. Do not leave a task in progress solely because owner-run tests are pending. Record verification limitations directly in the task.
8. **Concise Updates:** Keep task descriptions and status updates short and factual. Do not append investigation diaries, progress reports or duplicate handoff histories to this tracker.
9. **Dependencies & Interfaces:** Inspect existing module declarations, Cargo workspace configuration, public interfaces and runtime ownership before changing signatures. Record every new Cargo dependency in the relevant task before adding it.
10. **No Unrequested UI/3D Scope:** Keep avatar rendering, animation, Qt/UI and presentation work in Python unless a task explicitly requires otherwise.
11. **Real-Time Safety:** Audio callbacks must never call Python, perform network or disk I/O, allocate, log synchronously, or wait on a blocking mutex. Keep callback work bounded and move processing to preallocated buffers/worker stages.
12. **Single Device Owner:** Exactly one Rust runtime owns each active capture/playback device. Local Voice and Gemini Live share that device owner; provider switching must not create competing microphone or speaker streams.
13. **Preserve Existing Behavior:** Do not remove the current Python audio path, Piper, Kitten, Sherpa/ASR, Gemini Live, device settings or user-facing controls until the equivalent Rust path is implemented and accepted. Keep a compatibility/fallback route during migration.
14. **Microphone and Barge-in Contract:** Microphone capture stays active while Kira speaks. Do not add automatic mic muting or echo suppression. User speech must be able to interrupt current playback/TTS without stopping capture. Any optional AEC/noise processing requires separate explicit approval. The existing user-chosen `barge_in=false` option (mic muted while Kira speaks) is a preserved user setting, not an automatic mute.
15. **No False Performance Claims:** Latency and throughput targets are design goals until measured on the owner's Windows hardware. Record P50/P95/P99 and dropped-frame/queue metrics; do not claim improvements without measurements.
16. **Parity First:** Pure logic moved from Python (text normalization, numbers/dates, prosody, sentence splitting, segmentation, turn hold/merge) must be verified against golden vectors generated from the existing Python implementation. Behavior changes require explicit owner approval.
17. **Fault Containment:** No panic, inference error, timeout or device failure may crash the process, cross the PyO3 boundary as an unwind, or stop microphone capture. Report typed errors/events instead.
18. **Gate Before Commit:** Engine hosting model, ONNX Runtime strategy and licensing must be decided in Voice Task 0B before Tasks 1C, 4 and 5 add engine dependencies.

---

## Voice Runtime Agent Brief

### Target ownership boundary

**Rust owns**
- Audio device discovery, opening, capture, playback, hot-plug and recovery.
- PCM format conversion, channel mixing, resampling, framing and buffer lifecycle.
- Real-time-safe queues, buffer pools, VAD, endpointing, segmentation and turn hold/merge.
- Optional noise reduction/filtering (disabled or conservative by default).
- Persian speech-text front-end, prosody and in-process audio effects (`kira_voice_text`).
- Local ASR/TTS native-engine adapters and streaming orchestration.
- Gemini Live audio transport, framing, cancellation and provider session lifecycle (device side first, network transport optional).
- Local/Live routing, playback scheduling, mixing, interruption, level tap and telemetry.
- PyO3 command/event boundary.

**Python retains**
- Qt/UI and user settings presentation.
- Conversation/LLM orchestration, personality, memory and tools.
- Application policy and high-level provider choice where not inherently audio-real-time.
- A thin facade that issues commands and drains typed events; no per-frame PCM processing (sole exception: Task 6A packet exchange until Task 6B is accepted).

### Non-negotiable runtime contracts

- One application-wide device owner; Local and Gemini Live never open competing streams.
- Capture remains live during playback; barge-in cancels the old turn (turn epoch) and flushes stale output without stopping microphone capture.
- No Python callback or GIL dependency from audio/device callback threads.
- No blocking, allocation, disk/network I/O or synchronous logging in the device callback.
- PCM is never re-encoded to WAV between internal stages; WAV exists only at cache/file boundaries.
- Native inference libraries may remain C/C++/ONNX behind Rust FFI; rewriting model inference in Rust is not a requirement.
- Gemini Live retains its native duplex semantics; it must not be forced through local ASR/TTS.
- Preserve existing settings and provider behavior through migration.

### Candidate crate layout

```text
rust/kira_voice_text/          (Task 1B — no audio/device dependency)
  src/ normalize/ numbers/ split/ clean/ turn_text/ prosody/ pcm/ effects/ ezafe/ (1C)
rust/kira_voice_runtime/
  Cargo.toml
  src/
    lib.rs
    config/       runtime settings and typed audio profiles
    runtime/      engine, session, turn epoch, lifecycle, recovery
    devices/      capture, playback, discovery, endpoint identity, hotplug
    buffers/      SPSC ring buffers, pools, bounded queues
    dsp/          format, resampler, channel mixer, filters, noise reduction
    vad/          detector, endpointing, segmentation
    turn/         hold/merge, barge-in decision
    asr/          engine traits and native adapters
    tts/          engine traits, Piper/Kitten/cloud-WAV adapters, streaming
    cache/        content-addressed TTS cache
    providers/    Gemini Live bridge/transport and session
    routing/      Local, Live and fallback routing
    playback/     mixer, scheduler, interruption, level tap
    telemetry/    latency, counters, diagnostics
    python/       PyO3 bridge
```

Crate/module names are a starting proposal, not permission to duplicate an existing workspace crate. Each task must inspect the current Cargo workspace and reuse existing infrastructure where appropriate.

---

# Voice Runtime Tasks

## Voice Task 0 — Existing Audio Stack Audit & Baseline

**Status:** [x] DONE — SOURCE AUDIT COMPLETE; OWNER HARDWARE BASELINE PENDING

**Audit:** [VOICE_STACK_AUDIT.md](VOICE_STACK_AUDIT.md)

**Findings:** Local Voice and Gemini Live currently own separate device stacks; capture/playback, queues, VAD/DSP, ASR/TTS orchestration and callbacks are Python-owned. Shenava is offline CTC, Local capture uses 16 kHz float32/512-sample (32 ms) blocks, Gemini uses 16 kHz input and 24 kHz output in 40 ms packets. Rust workspace has PyO3 precedent but no audio crate/dependencies. No hardware measurements are claimed.

**Scope**
- Read the current `new-main` implementations and call paths for microphone capture, playback, local ASR, Piper, Kitten, Gemini Live, VAD, settings and UI integration.
- Identify every Python-owned real-time operation and every existing native library/API that can be called from Rust.
- Trace device ownership and lifecycle to detect duplicate microphone/speaker opens, current local-mode mic activation failures, Piper playback failures and interruption behavior.
- Record existing sample formats/rates, frame sizes, queue capacities, threading model, settings keys and fallback behavior.
- Define reproducible baseline measurements for capture-to-ASR, first transcript, first TTS audio, Live first audio, barge-in and dropped frames.

**Acceptance criteria**
- A file/symbol-level ownership map and migration map exist.
- Existing settings and public behavior that must remain compatible are documented.
- Baseline measurement procedure and metric definitions are documented; do not invent measurements if hardware execution is unavailable.
- No production behavior is changed in this audit task.

## Voice Task 0B — Native Engine & Dependency Feasibility Spike

**Status:** [x] DONE — DECISIONS DOCUMENTED; OWNER PROBES PENDING.

**Depends on:** Voice Task 0.

**Scope**
- Produce `rust/VOICE_ENGINE_SPIKE.md` with a go/no-go decision per engine, from documentation/source inspection plus minimal probe programs; probes are executed by the owner only (rule 6). Unverified items stay marked `OWNER PROBE PENDING`.
- Sherpa-ONNX from Rust: official C API vs an existing crate; Shenava `from_nemo_ctc` parity (16 kHz, 80 features, CPU, 1–8 threads).
- Piper: native/C API availability, Persian phonemization (espeak-ng data), `.onnx.json` sidecar handling, Mana model; Kitten native feasibility.
- ALBERT ezafe: quantized ONNX + `tokenizers` crate offset parity.
- ONNX Runtime: one shared runtime vs several copies (sherpa, Piper, ezafe) in one Windows process; DLL loading/versioning.
- Licensing review of every candidate engine/library (Piper, espeak-ng, bindings).
- Windows audio: CPAL/WASAPI hot-plug and `AUDCLNT_E_DEVICE_INVALIDATED` handling vs OS notifications/polling.
- Engine hosting decision per engine: in-process, separate engine-host process, or Python host as interim.

**Acceptance criteria**
- Written decision + rationale per engine; chosen ONNX Runtime and hosting strategy; dependency list with versions and licenses.
- Risks R1–R3 in the architecture document are closed or carry a recorded decision.
- No production behavior changed; no unverified claim presented as fact.

**Implementation record (2026-12-02)**
- Added `rust/VOICE_ENGINE_SPIKE.md` with per-engine go/no-go decisions, hosting/ONNX strategy, Windows CPAL/WASAPI recommendation, candidate dependency/license register, R1–R3 decisions and owner-only probe checklist.
- No production behavior or Cargo dependencies changed. Documentation/source review only; all native builds, probes, device tests and model/license checks listed as owner-pending were not run by the agent.

## Voice Task 1 — Rust Runtime Crate, Contracts & Buffer Foundation

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD/TESTING PENDING.

**Depends on:** Voice Task 0.

**Scope**
- Create or extend the independent Rust voice-runtime crate within the existing Cargo workspace.
- Define typed audio formats, frame metadata, monotonic/sample timestamps, runtime errors, configuration and lifecycle contracts.
- Implement preallocated buffer pools and bounded SPSC queues with explicit overflow/underrun policies.
- Define traits/interfaces for capture, playback, resampling, VAD, ASR, TTS and provider transports.
- Define typed Rust-to-Python commands/events; Python must not receive PCM frame callbacks.

**Acceptance criteria**
- Crate compiles in the owner's environment when owner verification is run.
- No placeholder APIs or unimplemented branches.
- Queue capacity, overflow policy, ownership and shutdown behavior are explicit and documented.
- Unit-level test coverage is added but not executed by the agent under the owner-managed testing rule.

**Implementation record (2026-12-02)**
- Added independent workspace member `kira_voice_runtime` with typed PCM/spec/frame/sample-clock/error/config/lifecycle contracts.
- Added a bounded lock-free SPSC queue with single-owner endpoints, explicit reject-newest behavior, counters and documented overflow handling; added a preallocated PCM buffer pool with explicit exhaustion/recycle outcomes.
- Added Capture, Playback, Resampler, VAD, ASR, TTS and ProviderTransport traits, plus control-plane RuntimeCommand/RuntimeEvent types that carry no PCM.
- Added crate README and source-level unit tests for frame validation, queue behavior, buffer recycling and runtime configuration.
- Added no third-party Cargo dependencies. No CPAL/WASAPI, DSP, ASR/TTS, Tokio, device I/O or PyO3 bridge was introduced; those remain in their assigned later tasks.
- **Verification:** source and workspace files were fetched back from `new-main` for static inspection. Cargo build, tests, clippy and hardware checks were not run, per owner-managed testing rules.

## Voice Task 1B — Persian Text Front-End, Prosody & In-Process Audio Effects

**Status:** [x] OWNER APPROVED — IMPLEMENTATION COMPLETE; OWNER BUILD/PARITY/A-B VERIFICATION PENDING.

**Dependency register**
- `regex = 1` (MIT OR Apache-2.0) for deterministic parsing.
- `unicode-normalization = 0.1.25` (MIT OR Apache-2.0) for NFC.
- `serde = 1` and `serde_json = 1` (MIT OR Apache-2.0), dev-dependencies for the JSON parity corpus.
- `pyo3 = 0.30.1` (optional; MIT OR Apache-2.0) for the opt-in extension. No DSP/audio backend dependency was added.

**Implementation record — 2026-12-02**
- Added independent workspace crate `rust/kira_voice_text`; it has no dependency on device I/O, `kira_voice_runtime`, or `emotional_engine`.
- Ported Persian normalization/technical-name pronunciation, ASR normalization and transcript filters, Persian number/date/time expansion, prosody tables and clause splitting, sentence streaming/think-tag filtering, LeakGuard block/note cleaning, WAV join/leading silence, and RMS envelope extraction.
- Added in-process interleaved-i16 gain and WSOLA pitch shift (±0.55 semitones) with exact output frame count. WAV parsing, PCM processing, and WAV encoding all run in Rust; Python/ffmpeg remains only the fallback. Rust returns an explicit error rather than silently saturating on clipping.
- Added optional PyO3 exports and `KIRA_VOICE_TEXT_RUST=1` switch. Python remains the default in `voice.py`, `local_voice.py`, and `listener.py`; no default cutover was made.
- Static review removed all non-test Rust `.unwrap()`/`.expect()` calls; regex initialization failure paths now degrade safely.
- Updated `scripts/build_rust_extension.bat` to build/install the optional wheel and run a dedicated import/WAV/streaming smoke script.
- Added JSON golden-vector generator sourced from the existing Python functions. The checked-in corpus is seeded; the generator has not been run by the agent.
- `rust/Cargo.lock` was not regenerated: the workspace lockfile is already awaiting the Task 2 owner build/lockfile pass. The owner build will resolve the new crate dependencies as well.
- No Cargo build/test/clippy, PyO3 import, Python parity run, or audio A/B test was run by the agent, per the owner-managed testing rule. Those remain the owner's verification gate.

**Depends on:** Voice Task 0 only (independent of Tasks 1–3).

**Scope**
- New independent workspace crate `kira_voice_text`: no device/audio-backend dependency and no dependency on `emotional_engine` or `kira_voice_runtime`; optional PyO3 module following the existing PyO3/maturin precedent.
- Port pure logic from `local_voice.normalize_persian_tts_text` (incl. technical-term map), `speech_text` (`normalize_fa`, `is_hallucination`, `grace_for`, `merge_text`, `clean_transcript`), `voice_prosody` (number/date expansion, emotion→style tables, `resolve_prosody`, clause split, WAV join/leading-silence), `voice.clean_for_speech` and `_envelope`, `speech_split` and the `leak_guard` functions used for speech cleaning.
- Replace the per-sentence `ffmpeg` pitch subprocess and repeated WAV re-encoding with in-process gain + pitch (±0.55 semitone, duration-preserving) on un-encoded PCM; keep the `ffmpeg` path as a switchable fallback until owner A/B approval.
- Commit a golden-vector corpus (JSON) generated from the existing Python implementation: real Persian sentences, ZWNJ cases, Jalali/Gregorian dates, times, technical identifiers, emoji/links/markdown, streaming splitter inputs.
- Python call-sites in `voice.py`, `local_voice.py` and `listener.py` get a switch; default remains Python until owner acceptance.
- Record Cargo dependencies before adding (candidates: `pyo3` optional, `regex`, `unicode-normalization`, `serde`/`serde_json` for corpus tests).

**Acceptance criteria**
- Exact text parity on the corpus; prosody values equal within documented tolerance; sentence boundaries identical for streamed inputs.
- Pitch effect preserves duration within tolerance, never clips silently, and has an owner A/B listening result recorded.
- Leading-silence convention preserved (no trailing pause after a final sentence).
- Default behavior unchanged until the switch is flipped by the owner.

## Voice Task 1C — Native Persian Ezafe

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER MODEL-LICENSE / BUILD / PARITY / TIMING ACCEPTANCE PENDING.

**Dependency register (recorded before implementation)**
- `tokenizers = 0.21.4` (Apache-2.0; default features disabled, `fancy-regex` enabled instead of native Oniguruma) for the existing fast-tokenizer JSON and byte-offset mappings.
- `ort = 2.0.0-rc.10` (MIT OR Apache-2.0; ONNX Runtime 1.22.0; Rust 1.81 MSRV) in a separate worker process, with `std`, `download-binaries`, and `copy-dylibs` features. This pins a Rust-1.85-compatible ORT build and isolates its DLL from Python's independently installed ONNX Runtime.
- `serde = 1` and `serde_json = 1` (MIT OR Apache-2.0) for bounded JSON-lines worker IPC.
- The model snapshot is pinned to `45e02535444a1bdc00c6bae05443bacc1acb1d6a` for reproducibility. No model weights are bundled. The Hugging Face model-card license is not declared in the inspected model metadata; redistribution/use terms remain an explicit owner legal-review item. The Python bridge resolves the snapshot into the shared cache; the worker accepts paths and does not download files.

**Depends on:** Voice Task 1B and Voice Task 0B.

**Implementation record — 2026-12-02**
- Added `rust/kira_voice_ezafe_host` as a persistent, isolated Rust worker using `ort = 2.0.0-rc.10` (ONNX Runtime 1.22) and `tokenizers = 0.21.4` with the pure-Rust `fancy-regex` backend. It loads the model and fast-tokenizer JSON supplied by the Python bridge, runs tokenization/inference in Rust, preserves byte offsets, and inserts kasra before trailing punctuation.
- Pinned the model snapshot to `45e02535444a1bdc00c6bae05443bacc1acb1d6a`; no model weights are bundled. The worker communicates over JSON Lines and reports model-load and per-request inference times.
- Static review found and fixed a missing `revision` argument in the native cache resolver; Python and Rust now resolve the same pinned snapshot. Added a regression test for the revision pin and local-cache-first lookup.
- Integrated `kira/persian_ezafe.py` `KIRA_TTS_EZAFE_RUST=1` opt-in through the existing shared Hugging Face cache. When selected, the voice path does not import `transformers`; Python ONNX remains the default reference path until owner acceptance.
- Added bounded worker startup/response waits (120 s / 15 s), original-text fallback on initialization/IPC/inference failure, and exponential retry from 5 s up to 300 s. Piper synthesis remains non-fatal if the worker is unavailable.
- Updated `scripts/build_rust_extension.bat` to build the native worker and added focused Python/Rust tests for opt-in, fallback, byte offsets and punctuation.
- The model card/repository metadata inspected for this task does not declare a model license. The backend remains opt-in pending the owner's license review before redistribution or production enablement.
- No `rust/Cargo.lock`  regeneration, Cargo build/test/clippy, PyO3 or ONNX model run, golden-corpus parity run, or latency/audio A/B measurement was performed. These remain the owner's verification and acceptance gates.

**Scope**
- Port `persian_ezafe` using the ONNX Runtime/hosting strategy chosen in 0B: quantized `abreza/persian-ezafe-albert` plus the `tokenizers` crate with offset mapping, 512-token truncation, mark-insertion/trailing-punctuation rules, shared Hugging Face cache location and the `KIRA_TTS_EZAFE` switch.
- Preserve non-fatal behavior: any failure returns the source text; keep bounded retry/cooldown (5 s base, 300 s max).
- When the native backend is enabled, keep Python/`transformers` out of the voice inference path; retain the Python reference fallback as default until owner acceptance.

**Acceptance criteria**
- Identical insertion positions to Python on the corpus.
- No Python/`transformers` dependency in the voice path when enabled; failure never blocks synthesis.
- Cold-load and per-call timings recorded by the owner.

## Voice Task 2 — Native Device I/O & Single Hardware Ownership

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER LOCKFILE/BUILD/HARDWARE VERIFICATION PENDING.

**Depends on:** Voice Task 1.

**Dependency register (recorded before implementation)**
- `cpal = 0.16.0` (Apache-2.0; Rust 1.70 MSRV) for WASAPI-backed device discovery, capture and playback. No ASIO feature. Windows endpoint hot-plug will use debounced enumeration polling initially; no additional Windows crate is introduced.

**Scope**
- Implement microphone capture and speaker playback through the selected Windows audio backend (evaluate CPAL/WASAPI against current device requirements and the 0B findings).
- Centralize device discovery, default-device selection, explicit device selection, hot-plug and recovery; do not assume the backend reports hot-plug — use OS notifications or debounced polling.
- Define a common `EndpointId` (host API + name + index) readable from existing `mic_device` (host-API-aware) and `output_device` (name-based) settings; unmatched endpoints fall back to the Windows default.
- Preserve the first-callback watchdog: an endpoint that opens but delivers no callback within ~2 s is closed and the Windows default is retried once.
- Keep device callbacks bounded and allocation-free; callbacks only move samples to/from preallocated ring buffers, read an atomic turn epoch (epoch change ⇒ silence + drain) and update an atomic output-level tap (RMS of samples actually delivered, output-latency compensated).
- Support simultaneous capture and playback from one runtime.
- Expose device status and actionable errors to Python through the event queue.

**Acceptance criteria**
- Only one runtime owns each device stream.
- Capture continues while playback is active.
- Device disconnect/reconnect and invalid-device errors recover or fail explicitly without hanging the UI.
- Existing device settings remain compatible or have a documented migration.
- No Python code executes on audio callback threads; an allocation guard in test builds shows no allocation in callbacks.

**Implementation record (2026-12-02)**
- Added CPAL 0.16 WASAPI device discovery and simultaneous capture/playback under a process-wide single-owner guard.
- Added host/name/index EndpointId resolution, legacy name-only and host-aware settings constructors, unique-name fallback when backend indices differ, and Windows-default retry after the two-second first-callback watchdog.
- Added preallocated capture pool/SPSC queues, AudioFrame sample-clock metadata with shared turn epochs, bounded playback/reclaim queues, epoch-change drain plus a silent output quantum, F32/I16/U16 conversion, RMS output tap aligned to CPAL's predicted audible frame index, and worker-side device-failure events.
- Added debounced 500 ms device enumeration polling and endpoint identity/allocation-guard unit tests. The device monitor reports changes; the owner worker is responsible for dropping/reopening the runtime.
- Added dependency record before implementation: `cpal = 0.16.0` (Apache-2.0). No ASIO or extra Windows crate.
- **Verification:** GitHub source was fetched back for static review; no non-test `.unwrap()`/`.expect()` calls or callback-side heap allocation paths were found in the reviewed code. Tests, Cargo build, clippy, CI and Windows hardware probes were not run, per owner-managed verification rules. `rust/Cargo.lock` does not yet include CPAL and must be regenerated by the owner when resolving dependencies.
- **Static-review follow-up:** Fixed the I16 output callback error path so it publishes the worker-side device-loss event, and made both I16/U16 output paths advance the played-frame clock and latency-compensated level-tap index like F32. Added a unit test for sample-clock/level-tap advancement. These changes were source-reviewed only; Cargo build/test execution remains unavailable in the agent sandbox.

## Voice Task 3 — DSP, Resampling, VAD, Endpointing & Turn-Taking

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD/PARITY/PERFORMANCE/TESTING PENDING.

**Depends on:** Voice Task 2 and Voice Task 1B.

**Scope**
- Move PCM format conversion, sample normalization, channel mixing, resampling and framing into Rust.
- Select and benchmark resampling algorithms for the actual device rates and target ASR/Live formats; Rubato is a candidate, not a predetermined dependency.
- Port `Segmenter` (calibration, onset, pre-roll, tail, minimum voiced time, maximum segment, 100–4000 Hz band, adaptive floor, hysteresis) with parity first; improvements only with measured evidence.
- Barge-in decision uses the Task 2 output-level tap as Kira's level reference; no AEC, no automatic mute (rule 14).
- Turn hold/merge (`grace_for`, `merge_text`, maximum hold) uses `kira_voice_text`; Python receives only the merged final transcript.
- Add conservative optional noise reduction (segment-wise parity first; continuous mode optional, benchmarked, off by default); do not silently gate quiet speech.
- Keep all buffers reusable and all processing outside device callbacks.

**Acceptance criteria**
- Input/output sample counts and timestamps remain correct across supported sample-rate/channel combinations.
- No unbounded queue or per-frame heap allocation in the real-time path.
- Segment boundaries match Python within one block on an owner-recorded fixture set (short, normal, long, noisy, barge-in).
- Kira's own playback at normal volume does not self-trigger barge-in in the owner test.
- Noise processing can be disabled independently.

**Implementation record (2026-12-02)**
- Added worker-side signed PCM I16↔F32 conversion, finite-value normalization, interleaved channel downmix, mono expansion, caller-buffer resampling and a fixed-size PCM framer.
- Added a stateful linear resampler with cumulative source/output clocks, cross-frame sample history, turn/discontinuity reset, channel-layout conversion, format conversion and output-frame metadata preservation. Stateless sizing follows Python's ties-to-even frame-count rule; no Rubato dependency was added without measured evidence.
- Ported speech-band VAD with 100–4000 Hz energy, median startup calibration, adaptive floor, separate onset/stay thresholds, pre-roll, tail trimming, short-noise rejection, minimum/maximum segment duration and the 14/12-block barge-in detector. Added the `VadEngine` integration, explicit `SpeechBargeIn`, worker-set playback reference and completed-segment access.
- Added optional segment-wise 512/256 spectral subtraction with quiet-frame calibration and smoothed gain mask; independently switchable and disabled by default.
- Added `TurnHoldBuffer` using the existing `kira-voice-text` `grace_for` and `merge_text` functions with the 40-second hard cap. Exposed it through the PyO3 ASR bridge and wired `Listener` to use the Rust buffer for cross-segment merge/deadline/flush; the Python policy remains a compatibility fallback when the optional extension is absent. No Python or ASR work runs from the device callback.
- Completed the missing application hand-off: exposed `VadSegmenter` through the existing PyO3 bridge (calibration, feed, start/barge/segment/noise events, reset and snapshots) and wired `Listener` to select it with `KIRA_VAD_RUST=1`. The Python `Segmenter` remains the default rollback until owner parity acceptance; the Rust VAD runs on the Listener worker, not the microphone callback. The extension build smoke check now requires `VadSegmenter` and `TurnHoldBuffer` exports.
- Dependency register: added only the local workspace dependency `kira-voice-text = { path = "../kira_voice_text" }`; no new registry crate was introduced. The pre-existing CPAL lockfile resolution from Task 2 remains pending owner Cargo resolution.
- **Static review:** re-fetched the changed Rust sources; no non-test `.unwrap()`/`.expect()`, `todo!` or `unimplemented!` calls were found in the reviewed Task 3 production code. VAD/DSP frame processing uses preallocated storage; transcript string merging runs on the worker.
- **Owner verification pending:** Cargo build/test/clippy; lockfile generation; Python golden-vector and one-block VAD-boundary parity; barge-in/self-echo fixtures; noise-reduction A/B; sample-count/clock tests over 44.1→16 kHz and other actual device rates; resampler P50/P95/P99 benchmark. No build, test, CI, benchmark or hardware probe was run by the agent. The Python Listener now uses the Rust-exposed `TurnHoldBuffer` for cross-segment merge and deadline handling when the optional bridge is installed; Task 4 completes the native ASR hand-off. Owner parity fixtures and timing benchmarks remain pending.
## Voice Task 4 — Local ASR Native Integration

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD/PARITY/PERFORMANCE/TESTING PENDING.

**Depends on:** Voice Task 3 and Voice Task 0B.

**Scope**
- Integrate the current Sherpa-ONNX/Shenava model path through the native API/hosting strategy chosen in 0B.
- Report capabilities truthfully: Shenava is an offline CTC recognizer. Either run bounded preview decodes on the ASR worker with real cancellation (current default `local_asr_partial_preview=false`, at most one preview per utterance) or mark partials unsupported; never decode the full utterance on the capture/DSP thread.
- Move recognition scheduling, audio handoff, partial/final transcript events and cancellation into Rust; preserve `KIRA_ASR_THREADS` (1–8, default 4).
- Preserve lifecycle (validate → initialize → ready → shutdown with retry) and map failures to the existing `ASRError` codes (`runtime_missing`, `runtime_incompatible`, `model_missing`, `validation_failed`, `initialization_failed`, `inference_failed`, …).
- Add an inference deadline/watchdog; a timeout or failure never stops capture.

**Implementation progress (2026-12-02)**
- Added the `kira-voice-asr-protocol` workspace crate: bounded JSONL contract, typed job/turn IDs, final-transcript result, readiness handshake, stable error-code vocabulary, 16 kHz/25-second validation and protocol-line size limit.
- Added the isolated `kira-voice-asr-host` executable using `sherpa-onnx = 2.0.3`, NeMo CTC, CPU, 16 kHz/80 features, greedy decoding and the existing model/token files from Kira's shared Hugging Face cache. No model is downloaded or bundled by the host.
- Added the Windows build step for the host. Native selection is opt-in via `KIRA_ASR_RUST=1`; unset/false continues using the existing Python Sherpa adapter until owner build and model parity checks pass.
- Added the Python process supervisor: startup handshake, bounded IPC, job/turn correlation, 5–120-second watchdog (default 30 seconds), child-process termination for cancellation/timeout, restart on the next request, shared cached model paths and `KIRA_ASR_THREADS` clamped to 1–8.
- Updated the Shenava adapter to report offline CTC final-transcript capability only. Partial transcripts are not advertised or fabricated. WAV-file transcription and model downloading retain the existing cache path; native mode does not install the optional Python Sherpa package.
- Updated Listener to hand completed utterances to a bounded background inference queue while its microphone loop continues draining captured blocks; stale results are discarded after mute/stop. Native worker returns typed JSON results rather than raw microphone frames. Tests were added for protocol bounds and cancellation, but were not executed here.
- Added `SherpaAsrEngine` to `kira-voice-runtime`, implementing `AsrEngine` with a bounded 2-job command queue, a separate cancellation channel, queued-turn identity, explicit warmup/readiness handshake, and a dedicated process/IPC worker. It accepts mono F32/16 kHz frames, caps utterances at 400,000 samples, preserves 1–8 threads (default 4), and applies a 5–120-second inference deadline (default 30 seconds).
- Cancellation kills the isolated Sherpa process while capture continues; timeout/protocol/runtime errors produce typed `RuntimeEvent::AsrError`, success produces `TranscriptFinal`. No partial transcript is advertised for Shenava's offline CTC decoder.
- Hardened the Rust ASR IPC reader with a bounded two-response channel so an abnormal child process cannot grow an unbounded in-memory response queue; the ASR PyO3 module is now gated by its `python-extension` feature so default workspace builds do not reference an inactive optional dependency.
- Hardened ASR submission failure cleanup: if the worker channel disconnects after `finish_turn` takes ownership of an utterance, the engine now clears the abandoned active-turn state and sample buffer instead of remaining permanently stuck in an active turn.
- Added the optional `kira-voice-asr-bridge` PyO3 extension. Python receives typed final/error dictionaries; model initialization and worker shutdown release the GIL. The Windows build script builds, installs and import-smoke-checks this extension.
- Added `RustRuntimeShenavaWorker` and wired it into `ShenavaASRAdapter` behind the existing `KIRA_ASR_RUST=1` opt-in. It reuses Kira's resolved HF model/token paths and existing Python resampling path; no second model cache or Python ASR package is introduced.
- Updated Listener's native path to hand each completed utterance directly to the Rust runtime queue and poll typed final/error events. The Python ASR job thread/queue is not started when the Rust bridge is active. The existing Python Sherpa path and the earlier isolated-host supervisor remain as rollback when the bridge is not installed or native mode is disabled. Stale generations are discarded after mute/stop.
- Added regression coverage for manager async submission/event polling and Listener's Rust typed-event path. Tests are authored but not executed by the agent.
- **Implementation status:** all Task 4 source integration and typed-event wiring are complete. The PyO3 bridge exposes Rust `AsrEngine` final/error events and the Rust turn-hold API; `Listener` submits completed utterances to the Rust-owned bounded scheduler and polls typed events while capture continues. Shenava partial previews remain explicitly unsupported. Owner verification and model parity are still required before enabling the opt-in path by default.
- **Owner verification pending:** generate/commit `rust/Cargo.lock` with CPAL, `sherpa-onnx`, protocol and transitive dependencies; build the complete Rust workspace on Windows x64/MSVC; validate the real Shenava INT8 and FP32 models against the selected Sherpa version; run Python-vs-Rust Persian golden-corpus parity, cancellation/timeout/restart stress tests, microphone capture continuity, and cold-start/P50/P95/P99 inference benchmarks. No build, test, CI, model load or hardware probe was run by this agent.

**Acceptance criteria**
- Microphone capture never waits for ASR inference.
- Partial transcripts are emitted only when genuinely supported.
- Final transcript, endpoint and cancellation behavior are deterministic.
- Python receives typed transcript events, not audio frames; error codes match existing UI handling.


**Dependency register**
- `sherpa-onnx = 2.0.3` (upstream Apache-2.0) in the isolated host crate; native DLL/static-link and model-license packaging remain owner checks.
- `kira-voice-asr-protocol` is a local workspace crate; it uses `serde = 1.0` (MIT OR Apache-2.0) and `serde_json = 1.0` (MIT OR Apache-2.0; host runtime and protocol tests). The host also uses `serde_json = 1.0`.
- `kira-voice-runtime` now depends on local `kira-voice-asr-protocol` and `serde_json = 1.0`; `kira-voice-asr-bridge` depends on local `kira-voice-runtime` and optional `pyo3 = 0.30.1` under `python-extension`.
- No new Python package was added. The existing NumPy, threading, subprocess and queue APIs are reused.
- The workspace Cargo.lock has not been regenerated; Sherpa and the new local protocol crate are not yet resolved there.

**Implementation record — 2026-12-02**
- Added the process-isolated `kira-voice-asr-host` crate, pinned to Sherpa-ONNX 2.0.3. It configures the same Shenava NeMo CTC contract as Python: `model_type=nemo_ctc`, CPU, 16 kHz, 80 feature dimensions, greedy decoding and 1–8 threads (default 4).
- Added `kira-voice-asr-protocol` as a shared workspace crate for the existing JSON-lines supervisor contract. The protocol is bounded to 16 MiB per line, 25 seconds / 400,000 samples per utterance, and rejects invalid sample rates, empty audio and non-finite samples.
- Added a persistent Python supervisor with startup/inference deadlines, process restart after crash/timeout and kill-based cancellation. Cancellation generation distinguishes an intentional cancel from a runtime/IPC failure. The child remains opt-in via `KIRA_ASR_RUST=1`; Python Sherpa remains the default fallback until owner build and transcript parity pass.
- The Listener has a separate bounded ASR worker queue (2 pending jobs / 8 result events) so a decode does not block the microphone capture loop. Shenava is advertised as final-transcript-only; partial hypotheses are not falsely claimed.
- Added regression tests for the native protocol, host path, timeout, 25-second bound, cancellation identity, stale responses, oversized IPC lines and truthful partial capability.
- The dependency choices and versions above are recorded before adding the shared protocol dependency to the workspace and host.

**Owner acceptance gates before Task 4 can be marked fully verified**
- Preserve the current Python route as rollback until owner approval after the native build and transcript parity gates pass.
- Generate and commit `rust/Cargo.lock` with CPAL, Sherpa-ONNX, the ASR protocol/runtime bridge and all transitive dependencies.
- Build the complete Rust workspace and PyO3 bridge on Windows x64/MSVC; verify Sherpa-ONNX 2.0.3 native DLL/runtime packaging and both Shenava INT8/FP32 models.
- Run Python-vs-Rust Persian golden-corpus parity, queue saturation, cancellation during initialization/inference, timeout/restart stress, stale-turn rejection, microphone capture continuity, and cold-start/P50/P95/P99 inference benchmarks.

**Static review / owner verification**
- Static source review confirms the host configuration sets `model_type=nemo_ctc` and the Python supervisor verifies both job ID and turn epoch. The production paths do not claim Shenava partial transcripts.
- No Cargo build, Rust/Python tests, Clippy, Windows native link, model load, transcript corpus comparison, deadline/cancel stress run or latency benchmark was executed by the agent. These remain owner verification gates.
## Voice Task 5 — TTS, Streaming Playback & Barge-in

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD, TEST, WINDOWS AUDIO & LATENCY VERIFICATION PENDING.

**Depends on:** Voice Tasks 1, 2, 1B and 0B. DSP integration from Task 3 is used where required.

**Dependency register**
- `sha2 = 0.10` (MIT OR Apache-2.0) in `kira_voice_runtime` to verify Piper-host WAV SHA-256 responses.
- No new Python package. Kitten remains the optional English-only Python engine and cloud synthesis remains provider-managed in Python, consistent with Task 0B.

**Implementation record (2026-12-03)**
- Unified `TtsScheduler` and the Piper/Kitten/Cloud-WAV adapters on the single public `contracts::TtsEngine` interface. Rust owns bounded sentence scheduling, immutable character profile snapshots, bounded retry/event queues, turn cancellation, PCM conversion, clause/sentence pauses, volume and the lip-sync envelope.
- Piper runs in the isolated long-lived Python host selected by Task 0B. Rust enforces startup/inference deadlines and cancellation, verifies response identity, WAV size/RIFF and SHA-256, then decodes and plays on the Rust-owned output stream. The content-addressed cache includes character, voice, text, model, rate and prosody; it validates WAV+metadata digest, publishes atomically, and prunes to 256 entries / 512 MiB. Failed selected voices fall back to Mana with an actionable combined error if both fail.
- The Rust playback bridge caps decoded staging at 64 MiB and submits to the bounded device queue. It tracks completion and lip-sync against the playback clock, rejects stale turn epochs, clears failed request staging and reports typed playback errors. Scheduler idle now includes undrained result events, preventing a reply from being reported finished before a just-completed synthesis event is consumed.
- Kitten remains optional English-only and cloud TTS stays under the existing Python provider/orchestration boundary; both deliver sentence WAVs to the same Rust-owned playback path, without opening another output device. The WAV handoff now waits for each sentence's completion before advancing, retaining bounded prefetch and sentence order. The Qt/Python playback route remains available as rollback; no automatic mic mute or AEC was introduced.
- Preserved `stream_text`, `stream_reset`, `set_emotion`, `play_file`, selected-voice fallback and per-character profile behavior. The Rust and Python regression tests cover scheduler event-drain state, WAV digest validation, cache identity/integrity/pruning/model fallback and native WAV sentence backpressure. Tests were authored but **not executed**.

**Owner verification pending**
- Regenerate and commit `rust/Cargo.lock` for CPAL, Sherpa, `sha2` and the workspace dependency graph; build the Rust workspace and PyO3 bridge on Windows x64/MSVC, then verify imports.
- Run the authored Rust/Python tests and the owner-managed cancellation, stale-turn, queue-saturation, character-isolation, cache-hit/corruption and failure-recovery checks.
- Verify actual Piper/Mana models, optional English Kitten, Gemini Cloud WAV playback, microphone continuity during speech, repeated barge-in, device hot-plug and absence of stale audio/trailing silence on Windows hardware.
- Record cold/warm first-audio latency and P50/P95/P99, underruns, dropped frames and queue metrics. No build, test, CI, model load, audio-device or latency benchmark was run by this agent.

**Acceptance criteria**
- Local Piper synthesis and playback use the Rust-owned output stream; Kitten and cloud WAV compatibility routes share the same Rust output owner.
- No stale audio plays after a successful barge-in; microphone capture remains active.
- Piper/host/device failures surface as actionable typed errors; no silent-success/no-audio state.
- Synthesis and playback queues remain bounded and report underruns/overflows.
- Owner records cold/warm first-audio latency, cache-hit verification and no trailing-silence artifacts.

## Voice Task 6A — Gemini Live on the Shared Device Owner

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD / LIVE RECONNECT / WINDOWS HARDWARE / ROUTE-HANDOFF ACCEPTANCE PENDING.

**Depends on:** Voice Task 1 and Voice Task 2; integrate Task 3 framing where appropriate.

**Scope**
- Gemini Live uses the Rust device owner and playback mixer; the existing Python Google GenAI session remains the transport.
- Python exchanges only 40 ms PCM packets (input 640 frames @ 16 kHz int16; output 960 frames @ 24 kHz int16) with bounded Rust rings (input ≈ 12 packets, output ≈ 60, drop-oldest). No Python DSP, gain/clip or device callbacks. This is the documented exception to "Python does not touch PCM".
- Preserve video frames (JPEG ≤ 128 KB, ≤ 1 fps), input/output transcripts, proactive audio, interruption (`interrupted` ⇒ epoch flush), model/voice settings and Local fallback (`voice_local_fallback`).
- Route switching Local↔Live never opens competing streams.

**Acceptance criteria**
- Gemini Live and Local Voice cannot open competing device streams.
- Input/output packet boundaries are sample-aligned and bounded.
- Network failure/reconnect does not deadlock or stop microphone capture.
- Barge-in cancels stale playback while capture remains active.
**Dependency register**
- Reuses the local kira-voice-runtime workspace crate and CPAL device/DSP implementation; adds no audio backend.
- Adds serde_json 1.0 (MIT OR Apache-2.0) for host-API-aware microphone selection tokens and optional pyo3 0.30.1 (MIT OR Apache-2.0) for the PyO3 bridge.
- Uses a process-scoped named Windows semaphore via Kernel32 FFI so separate PyO3 extension DLLs cannot own audio devices simultaneously.

**Implementation record (2026-12-02)**
- Added kira_voice_live_bridge. A Rust worker owns full-duplex capture/playback, downmix/gain/resampling, 16 kHz/640-sample input packets and 24 kHz/960-sample output packets.
- Added bounded 12/60-packet queues (drop-oldest), device/error events, level/drop metrics and stale-input clearing. Output packets carry their submission epoch and share the Device Owner playback epoch, so interruption flush reaches the device callback immediately and stale racing frames are rejected. Device callbacks stay in Rust; Python exchanges complete PCM packets only.
- Added optional LiveAudioRuntime PyO3 API and scripts/build_rust_live_bridge.bat. KIRA_GEMINI_LIVE_RUST=1 enables it; sounddevice remains the default rollback.
- Google GenAI transport, video, transcripts, proactive-audio configuration and Local fallback remain in Python. Native mode keeps the Rust device runtime open across bounded exponential-backoff reconnects; device failures remain fatal.
- Added Local-to-Live handoff: stop current speech and close native TTS output before opening Live. Cross-extension device ownership is guarded by the named semaphore.
- Added Python tests for opt-in, 40 ms packet buffering/padding, interruption, closed receive stream and TTS route handoff; Rust tests cover queue overflow and packet validation.
- Static review only. No tests, Cargo build, Clippy, PyO3 import, Windows hardware run, Live session/reconnect, benchmark or latency measurement was executed. rust/Cargo.lock remains for owner Cargo resolution.

## Voice Task 6B — Native Gemini Live Transport (OPTIONAL, GATED)

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD / LIVE PARITY / TLS / WINDOWS ACCEPTANCE PENDING.

**Gate:** Start only if 6A measurements show a transport-level problem or the owner requests it. First deliverable is a protocol spike document: setup, realtime audio/video, interruption, input/output transcription, `go_away`, session resumption, proactive audio, reconnect and API-key handling (no official Rust SDK is assumed).
**Implementation record (2026-12-02)**
- Owner explicitly requested Task 6B. Added `rust/GEMINI_LIVE_PROTOCOL_SPIKE.md` after inspecting Kira's current `GeminiLiveWorker`, the Task 6A Rust audio bridge, workspace manifests and current official Gemini Live API documentation.
- Decision: direct Gemini Developer API v1beta JSON-over-WebSocket transport in Rust/Tokio; no official Rust SDK assumed. Keep Google GenAI Python SDK as default rollback until parity and Windows acceptance.
- Documented setup parity, 16 kHz/24 kHz PCM framing, JPEG video constraints, interruption epochs, independently ordered transcription events, proactive audio model gating, GoAway/session-resumption handling, reconnect/error policy, API-key redaction, Rust boundary, candidate dependencies and owner acceptance probes.
- Added `GeminiLiveTransport` in `rust/kira_voice_live_bridge/src/transport.rs` and exposed it through PyO3. It owns the existing Rust audio runtime and Tokio WebSocket worker; Python receives events and video-frame handoff only, not PCM packets.
- Added raw `v1beta` JSON WebSocket setup/auth, SDK-derived camelCase setup serialization, 16 kHz/640-sample input pacing, PCM reassembly into 24 kHz/960-sample packets with regression coverage, bounded JPEG handoff, transcript aggregation, interruption epoch control, context-window compression, session resumption, GoAway handling, jittered reconnect/watchdog, cancellation deadlines and fatal device-error propagation.
- Added opt-in `KIRA_GEMINI_LIVE_TRANSPORT_RUST=1`; Python SDK remains the default. Windows build script now import-smoke-checks `GeminiLiveTransport` and `LiveAudioRuntime`.
- Added candidate dependencies: base64 0.22, futures-util 0.3, tokio 1, tokio-tungstenite 0.26 (rustls native roots), url 2.5. Exact resolved versions/transitive licenses and `rust/Cargo.lock` remain owner review items.
- Added Rust regression coverage for PCM reassembly/padding, URL encoding, API-key redaction, setup/resumption and retry policy, plus Python opt-in/setup serialization tests; none were executed. No Cargo build, Clippy, Cargo.lock generation, PyO3 import, TLS/network session, reconnect simulation, Windows hardware run or benchmark was executed. Native mode remains opt-in and is not production-accepted.
- Static acceptance hardening: stop cancels silent established WebSocket sessions; the WebSocket reader enforces 8 MiB message/frame limits; output packets are rejected when their playback epoch is stale; nested and top-level transcript payloads are supported; interrupted frames cannot enqueue old model audio. Added regression coverage for stale-epoch rejection and transcript envelope compatibility; tests remain owner-run and unexecuted.

**Scope**
- Move Gemini Live WebSocket/session audio transport, PCM framing, input pacing, output buffering and cancellation into Rust/Tokio.
- Preserve Gemini Live's native duplex interaction; do not route its audio through local ASR or Piper.
- Preserve model/configuration settings, reconnect behavior, errors and user interruption semantics.
- Keep network work on async worker tasks, never on device callbacks.

**Acceptance criteria**
- Behavior parity with the Python SDK transport on the cases in the spike document.
- Input/output frame boundaries are sample-aligned and bounded; reconnect does not stop capture.
- Task 6A exception for Python PCM exchange is removed only after this task is accepted.

## Voice Task 7 — Routing, PyO3 Cutover & Legacy Retirement

**Status:** [ ] IN_PROGRESS — @Hana; ROUTE POLICY / V1 SETTINGS SNAPSHOT / INITIAL TYPED FACADE INTEGRATION IMPLEMENTED; FULL CUTOVER AND OWNER ACCEPTANCE PENDING.

**Depends on:** Voice Tasks 4, 5 and 6A (6B optional). Dependency implementations are complete; their owner build/hardware acceptance remains separately pending.

**Progress (2026-12-03)**
- Added `rust/kira_voice_runtime/src/routing.rs`: explicit Local/Gemini Live route types, capability-based route resolution, Local fallback only when `voice_local_fallback` is enabled, and a bounded v1 settings snapshot allow-list. The snapshot excludes character profiles, unrelated application settings and secrets; payloads are capped at 64 KiB / 64 keys.
- Exported route resolution and v1 snapshot validation through the TTS PyO3 extension. Both new entry points use `catch_unwind` and convert policy/validation failures to Python exceptions.
- Added `kira/voice_backend/routing.py` as the legacy-settings translation/rollback layer. It uses the native route policy when the extension is present and falls back to the same deterministic Python policy when it is unavailable.
- Extended the typed `VoiceBackend` contract and `LegacyVoiceBackend` with lifecycle, speak, stream, file playback, character-profile and versioned settings snapshot commands. Local fallback after a failed Live route is now explicit and opt-in; typed `RouteFallback` / `Error` events are emitted.
- Routed the existing UI's selected Local/Live route and Local fallback state through the typed backend facade. The UI stops the local listener and releases Local output before opening the full-duplex Live runtime; existing Python/Qt and Gemini SDK paths remain intact as rollback.
- Added bounded performance diagnostics to the backend's diagnostic snapshot. The snapshot can expose legacy Python timing windows, Ezafe inference quantiles, Rust text-stage metrics and native TTS metrics when those runtimes are present.
- Added Rust/Python regression tests for route readiness/fallback, snapshot allow-list/version/size behavior, character-profile isolation, typed facade commands, route failure handling and the new bounded timing collector. Tests were authored but **not executed**.

**Still open — do not mark DONE**
- The unified Local PyO3 runtime facade is not complete. The current native full-duplex device owner is wired to Gemini Live; Local ASR still uses the Python Listener/application path and Local playback still retains the Python/Qt path. A shared native Local capture → ASR → TTS → playback session and its lifecycle API are still required.
- Move the application controllers to typed commands/events end-to-end, including Gemini Live startup/reconnect/stop and Local↔Live handoff. The current UI delegates capture lifecycle and Live start/stop commands but still handles several worker signals and Local fallback transitions directly.
- Apply panic/error containment consistently to every facade operation and verify that an engine panic/timeout cannot terminate capture.
- Compare native and legacy behavior under the controlled feature switch. Keep rollback available until owner verification passes.
- Remove Python real-time capture/PCM/playback loops only after native Local runtime, UI, parity and Windows hardware acceptance. Do not remove rollback code before that gate.
- Owner must build/import all PyO3 extensions on Windows x64/MSVC, regenerate `rust/Cargo.lock`, run tests and fault-injection probes, and verify device hot-plug, Live reconnect, barge-in, capture continuity and route handoff. No build, test, CI or hardware verification was run by this agent.

**Acceptance criteria**
- Python no longer captures, transforms, buffers, schedules or plays PCM in production mode, except Gemini Live packet exchange under Task 6A while Task 6B is not accepted.
- Local and Gemini Live both use the Rust device/runtime owner.
- Existing UI controls, settings, per-character voices and conversation behavior remain functional.
- Injected engine timeout/panic leaves capture running and surfaces a typed error.
- Rollback to the previous path is possible until owner acceptance.
- Legacy real-time code is removed only after call-site and runtime verification.

## Voice Task 8 — Performance, Soak & Windows Acceptance

**Status:** [ ] BLOCKED — TASK 7 CUTOVER AND OWNER WINDOWS ACCEPTANCE PENDING; TELEMETRY INSTRUMENTATION IMPLEMENTED, BENCHMARK RESULTS NOT MEASURED.

**Depends on:** Voice Task 7.

**Implementation progress (2026-12-03)**
- Added a fixed-capacity atomic diagnostic ring in `kira_voice_runtime`, including P50/P95/P99/max snapshots. The callback writer records to atomics; no allocator/lock measurement has yet been performed on Windows.
- Instrumented all CPAL input/output callback formats, capture/playback queue age, queue depth/high-water, drops and underruns, Live resampling/DSP processing, TTS synthesis, ASR inference, first-audio latency, barge-in cancellation latency and level-tap latency.
- First-audio latency is measured for Local TTS from request submission to output callback dequeue, and for Gemini Live from the first decoded output packet's arrival to output callback dequeue.
- Exposed native TTS, ASR and Live metrics and raw ring samples through JSON-compatible PyO3 dictionaries. The Rust text extension now reports bounded timings for Persian normalization, TTS normalization, number expansion, speech cleanup, transcript cleanup, sentence/clause splitting, prosody, pitch PCM/WAV processing and WAV assembly/silence.
- Added bounded Ezafe inference samples/quantiles to `persian_ezafe.status()`.
- Added a bounded Python baseline collector for legacy Piper/Kitten synthesis, per-sentence post-processing, WAV join/silence, ffmpeg pitch processing and ASR/ASR-file inference. `LegacyVoiceBackend.diagnostics()` includes the available Python, Ezafe, Rust text, native ASR and native TTS snapshots.
- Added tests for fixed-window retention, percentile calculation and JSON serialization. Tests were authored but **not executed**.

**Scope**
- Runtime instrumentation and JSON-compatible diagnostic snapshots are implemented as recorded above; review and owner verification remain required.
- Benchmark P50/P95/P99 on the owner's Windows machine under Local and Gemini Live workloads; compare native values against the newly instrumented Python baseline.
- Run long-duration capture+playback soak tests, device hot-plug tests, route-switch tests, repeated barge-in tests and injected-fault tests.
- Compare against Task 0 baseline and investigate regressions before cutover is declared complete.

**Initial engineering targets (not measured results)**
- Audio frame duration: 10–20 ms where supported by the device/provider.
- Audio callback: zero heap allocations and no blocking operations.
- Internal queue age: target under 60 ms during normal operation.
- Barge-in: target under 100 ms from accepted interruption signal to stale playback cancellation.
- Continuous capture during playback: no intentional pause or device reopen.
- Soak: at least 30 minutes for each supported route, plus device reconnect scenarios.

**Still pending**
- No Cargo build, PyO3 import, Python test, Windows hardware benchmark, soak, hot-plug, route-switch or fault-injection run was performed by this agent. Per tracker policy, tests/build/CI were left for the owner; Windows-only measurements cannot be claimed from repository edits.
- The Python baseline collector records measurements when the legacy path is exercised; no baseline samples or native-vs-Python comparison have yet been collected.

**Acceptance criteria**
- Owner-run build/import/tests and Windows hardware verification are recorded accurately.
- No unexplained audio drops, deadlocks, stale playback or device ownership conflicts remain.
- Performance results include environment, workload and P50/P95/P99; targets are not reported as achieved without measurements.
- Only after owner approval is the Python real-time audio path considered retired.

---

## Global Definition of Done

- All Voice Tasks 0–8 (including 0B, 1B, 1C, 6A; 6B only if approved) are implementation-complete and reviewed in dependency order.
- Rust owns all production real-time audio I/O and processing; Python is a control/application layer only.
- Local ASR/TTS and Gemini Live both operate through the shared runtime without competing device ownership.
- Microphone stays active while Kira speaks; user can interrupt Kira without stopping capture.
- Existing settings, character voice profiles and UI behavior are preserved.
- Parity corpora pass; the default voice path no longer requires `ffmpeg` or `transformers`.
- Voice Task 0B decisions are recorded; fault-containment behavior is verified.
- Owner build/import, tests, real Windows audio verification, soak and performance measurements are explicitly recorded.
- No GitHub Actions workflow is run unless the owner explicitly changes the rule.
