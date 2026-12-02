# Kira Native Voice Runtime — Implementation Tracker

> **Active Branch:** `new-main`
> **Last Updated:** 2026-12-02
> **Scope:** Move Kira's complete real-time audio infrastructure out of Python and into one independent Rust Voice Runtime. Python remains responsible for Qt/UI, conversation orchestration, personality, memory, tools and application-level decisions. Rust owns audio devices, capture/playback, buffering, DSP, VAD, audio routing, streaming transports and voice-engine integration.
> **Architecture:** `VOICE_RUST_ARCHITECTURE_FA.md` (standalone design reference; repository integration is tracked by the tasks below).
> **Naming:** Tasks are ordered by dependency. Do not start a later task until its dependencies are implemented and reviewed.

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
14. **Microphone and Barge-in Contract:** Microphone capture stays active while Kira speaks. Do not add automatic mic muting or echo suppression. User speech must be able to interrupt current playback/TTS without stopping capture. Any optional AEC/noise processing requires separate explicit approval.
15. **No False Performance Claims:** Latency and throughput targets are design goals until measured on the owner's Windows hardware. Record P50/P95/P99 and dropped-frame/queue metrics; do not claim improvements without measurements.

---

## Voice Runtime Agent Brief

### Target ownership boundary

**Rust owns**
- Audio device discovery, opening, capture, playback, hot-plug and recovery.
- PCM format conversion, channel mixing, resampling, framing and buffer lifecycle.
- Real-time-safe queues, buffer pools, VAD, endpointing and segmentation.
- Optional noise reduction/filtering (disabled or conservative by default).
- Local ASR/TTS native-engine adapters and streaming orchestration.
- Gemini Live audio transport, framing, cancellation and provider session lifecycle.
- Local/Live routing, playback scheduling, mixing, interruption and telemetry.
- PyO3 command/event boundary.

**Python retains**
- Qt/UI and user settings presentation.
- Conversation/LLM orchestration, personality, memory and tools.
- Application policy and high-level provider choice where not inherently audio-real-time.
- A thin facade that issues commands and drains typed events; no per-frame PCM processing.

### Non-negotiable runtime contracts

- One application-wide device owner; Local and Gemini Live never open competing streams.
- Capture remains live during playback; barge-in cancels the old turn and flushes stale output without stopping microphone capture.
- No Python callback or GIL dependency from audio/device callback threads.
- No blocking, allocation, disk/network I/O or synchronous logging in the device callback.
- Native inference libraries may remain C/C++/ONNX behind Rust FFI; rewriting model inference in Rust is not a requirement.
- Gemini Live retains its native duplex semantics; it must not be forced through local ASR/TTS.
- Preserve existing settings and provider behavior through migration.

### Candidate crate layout

```text
rust/kira_voice_runtime/
  Cargo.toml
  src/
    lib.rs
    config/       runtime settings and typed audio profiles
    runtime/      engine, session, lifecycle, recovery
    devices/      capture, playback, discovery, hotplug
    buffers/      SPSC ring buffers, pools, bounded queues
    dsp/          format, resampler, channel mixer, filters, noise reduction
    vad/          detector, endpointing, segmentation
    asr/          engine traits and native adapters
    tts/          engine traits, Piper/Kitten adapters, streaming
    providers/    Gemini Live transport and session
    routing/      Local, Live and fallback routing
    playback/     mixer, scheduler, interruption
    telemetry/    latency, counters, diagnostics
    python/       PyO3 bridge
```

Crate/module names are a starting proposal, not permission to duplicate an existing workspace crate. Task 1 must inspect the current Cargo workspace and reuse existing infrastructure where appropriate.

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

## Voice Task 2 — Native Device I/O & Single Hardware Ownership

**Status:** [ ] BLOCKED — AFTER TASK 1

**Depends on:** Voice Task 1.

**Scope**
- Implement microphone capture and speaker playback through the selected Windows audio backend (evaluate CPAL/WASAPI against current device requirements).
- Centralize device discovery, default-device selection, explicit device selection, hot-plug and recovery.
- Keep device callbacks bounded and allocation-free; callbacks only move samples to/from preallocated ring buffers.
- Support simultaneous capture and playback from one runtime.
- Expose device status and actionable errors to Python through the event queue.

**Acceptance criteria**
- Only one runtime owns each device stream.
- Capture continues while playback is active.
- Device disconnect/reconnect and invalid-device errors recover or fail explicitly without hanging the UI.
- Existing device settings remain compatible or have a documented migration.
- No Python code executes on audio callback threads.

## Voice Task 3 — DSP, Resampling, VAD & Endpointing

**Status:** [ ] BLOCKED — AFTER TASK 2

**Depends on:** Voice Task 2.

**Scope**
- Move PCM format conversion, sample normalization, channel mixing, resampling and framing into Rust.
- Select and benchmark resampling algorithms for the actual device rates and target ASR/Live formats; Rubato is a candidate, not a predetermined dependency.
- Implement VAD and endpointing with configurable pre-roll, hangover and short-utterance handling.
- Add conservative optional noise filtering/reduction; do not silently gate quiet speech or introduce echo suppression.
- Keep all buffers reusable and all processing outside device callbacks.

**Acceptance criteria**
- Input/output sample counts and timestamps remain correct across supported sample-rate/channel combinations.
- No unbounded queue or per-frame heap allocation in the real-time path.
- Speech onset/end and short-utterance behavior preserve current Kira behavior or improve it with measured evidence.
- Noise processing can be disabled independently.

## Voice Task 4 — Local ASR Native Integration

**Status:** [ ] BLOCKED — AFTER TASK 3

**Depends on:** Voice Task 3.

**Scope**
- Integrate the current Sherpa-ONNX/Shenava model path through a supported native API/FFI.
- Verify whether the configured model supports genuine streaming recognition; do not simulate partials by repeatedly decoding the full utterance on the capture thread.
- Move recognition scheduling, audio handoff, partial/final transcript events and cancellation into Rust.
- Preserve language/model settings and provide explicit model-load/runtime errors.

**Acceptance criteria**
- Microphone capture never waits for ASR inference.
- Partial transcripts are emitted only when supported by a real streaming recognizer.
- Final transcript, endpoint and cancellation behavior are deterministic.
- Python receives typed transcript events, not audio frames.

## Voice Task 5 — TTS, Streaming Playback & Barge-in

**Status:** [ ] BLOCKED — AFTER TASK 2; INTEGRATES WITH TASK 1

**Depends on:** Voice Task 1 and Voice Task 2. DSP integration from Task 3 must be used where required.

**Scope**
- Integrate Piper through its native runtime and preserve Kitten support through a compatible native adapter where feasible.
- Move synthesis scheduling, sentence/chunk buffering, format conversion, playback queueing and completion events into Rust.
- Support per-character voice profiles for Kira, Ren and Mika without cross-character configuration leakage.
- Implement turn-epoch cancellation: a new user utterance invalidates old synthesis and queued playback.
- Keep microphone capture active throughout TTS playback; do not add echo suppression or mic muting.

**Acceptance criteria**
- Local TTS audio is actually synthesized and played through the Rust-owned output stream.
- No stale audio plays after a successful barge-in.
- Piper failures surface as actionable errors; no silent-success/no-audio state.
- Playback queue remains bounded and reports underruns/overflows.

## Voice Task 6 — Gemini Live Native Audio Transport

**Status:** [ ] BLOCKED — AFTER TASK 2

**Depends on:** Voice Task 1 and Voice Task 2; integrate Task 3 framing where appropriate.

**Scope**
- Move Gemini Live WebSocket/session audio transport, PCM framing, input pacing, output buffering and cancellation into Rust/Tokio.
- Reuse the shared device owner and common capture/playback infrastructure.
- Preserve Gemini Live's native duplex interaction; do not route its audio through local ASR or Piper.
- Preserve model/configuration settings, reconnect behavior, errors and user interruption semantics.
- Keep network work on async worker tasks, never on device callbacks.

**Acceptance criteria**
- Gemini Live and Local Voice cannot open competing device streams.
- Input/output frame boundaries are sample-aligned and bounded.
- Network failure/reconnect does not deadlock or stop microphone capture.
- Barge-in cancels stale playback while capture remains active.

## Voice Task 7 — Routing, PyO3 Cutover & Legacy Retirement

**Status:** [ ] BLOCKED — AFTER TASKS 4, 5 AND 6

**Depends on:** Voice Tasks 4, 5 and 6.

**Scope**
- Implement application-wide Local/Live route selection and explicit fallback policy in Rust.
- Expose a thin PyO3 facade for start/stop, route selection, device selection, interruption, settings updates, event draining and telemetry.
- Adapt Python application/UI controllers to commands and typed events only.
- Keep a controlled compatibility switch during rollout; compare old and new paths before changing the default.
- Remove Python real-time audio loops and duplicate device ownership only after the replacement path is verified. Retain Python UI and conversation logic.

**Acceptance criteria**
- Python no longer captures, transforms, buffers, schedules or plays PCM in production mode.
- Local and Gemini Live both use the Rust device/runtime owner.
- Existing UI controls, settings, per-character voices and conversation behavior remain functional.
- Rollback to the previous path is possible until owner acceptance.
- Legacy real-time code is removed only after call-site and runtime verification.

## Voice Task 8 — Performance, Soak & Windows Acceptance

**Status:** [ ] BLOCKED — AFTER TASK 7

**Depends on:** Voice Task 7.

**Scope**
- Add runtime metrics for callback duration, queue age/depth, dropped frames, underruns, resampling/DSP time, ASR/TTS timings, first-audio latency and barge-in latency.
- Benchmark P50/P95/P99 on the owner's Windows machine under Local and Gemini Live workloads.
- Run long-duration capture+playback soak tests, device hot-plug tests, route-switch tests and repeated barge-in tests.
- Compare against Task 0 baseline and investigate regressions before cutover is declared complete.

**Initial engineering targets (not measured results)**
- Audio frame duration: 10–20 ms where supported by the device/provider.
- Audio callback: zero heap allocations and no blocking operations.
- Internal queue age: target under 60 ms during normal operation.
- Barge-in: target under 100 ms from accepted interruption signal to stale playback cancellation.
- Continuous capture during playback: no intentional pause or device reopen.
- Soak: at least 30 minutes for each supported route, plus device reconnect scenarios.

**Acceptance criteria**
- Owner-run build/import/tests and Windows hardware verification are recorded accurately.
- No unexplained audio drops, deadlocks, stale playback or device ownership conflicts remain.
- Performance results include environment, workload and P50/P95/P99; targets are not reported as achieved without measurements.
- Only after owner approval is the Python real-time audio path considered retired.

---

## Global Definition of Done

- All Voice Tasks 0–8 are implementation-complete and reviewed in dependency order.
- Rust owns all production real-time audio I/O and processing; Python is a control/application layer only.
- Local ASR/TTS and Gemini Live both operate through the shared runtime without competing device ownership.
- Microphone stays active while Kira speaks; user can interrupt Kira without stopping capture.
- Existing settings, character voice profiles and UI behavior are preserved.
- Owner build/import, tests, real Windows audio verification, soak and performance measurements are explicitly recorded.
- No GitHub Actions workflow is run unless the owner explicitly changes the rule.
