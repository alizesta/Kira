# OPT-060 — Speculative ASR at the Pause, Steady-Noise Escape

**Date:** 2026-12-17  
**Scope:** `rust/kira_voice_runtime/src/{vad.rs, turn.rs, asr.rs}` + `kira_voice_asr_host`  
**Purpose:** Audit current state vs requirements, identify gaps.

---

## Current Architecture

| Component | Responsibility | Location |
|-----------|---------------|----------|
| `VadSegmenter` | Speech-band VAD, hysteretic endpointing, segment emission | `vad.rs` |
| `TurnHoldBuffer` | Merge ASR segments across pauses, grace intervals, 40s max hold | `turn.rs` |
| `SherpaAsrEngine` | Process-isolated CTC transcription (Shenava), worker thread | `asr.rs` |
| `SherpaAsrConfig` | Host path, model, tokens, threads, inference_timeout | `asr.rs` |

**Flow:** CPAL callback → `VadSegmenter.feed()` → `VadResult` (`SpeechStarted`/`SpeechOngoing`/`SpeechEnded`/`SpeechBargeIn`) → App collects audio → `SherpaAsrEngine.start_turn()` → `submit()` frames → `finish_turn()` → ASR worker transcribes → `RuntimeEvent::TranscriptFinal`.

---

## Requirements vs Reality

| Requirement | Status | Evidence / Gap |
|-------------|--------|----------------|
| **Speculative ASR at pause** | ❌ MISSING | ASR only runs on `finish_turn()` after `SpeechEnded`. No draft transcription during silence/pre-tail. |
| **Cancel draft on speech resume** | ❌ MISSING | No draft exists to cancel. Turn epoch exists (`VadSegmenter.active_turn_epoch`) but no speculative job. |
| **Draft never triggers tool/fast path** | ✅ N/A | No draft → no risk. Architecture isolates ASR from tool dispatch. |
| **Steady-noise escape** | ❌ MISSING | VAD has `min_voiced_ms` (300ms) and `max_segment_ms` (25s). No "steady sound well below speech level" forced endpoint. |
| **Settings with today's defaults** | ❌ MISSING | No settings for speculative ASR trigger, draft timeout, steady-noise threshold. |

---

## Detailed Gaps

### 1. Speculative ASR During Pause (Missing)

**Current:** `SherpaAsrEngine.finish_turn()` sends `WorkerCommand::Transcribe` to worker. Only runs when VAD emits `SpeechEnded` (after `tail_blocks` silence).

**Needed:** During VAD tail/silence (before `SpeechEnded`), if pause exceeds threshold (e.g., 500ms), start a **draft transcription** with current buffered audio. If speech resumes (VAD `SpeechStarted` or `SpeechOngoing`), cancel/discard draft using existing `turn_epoch`.

**Architecture constraint:** Must use existing `turn_epoch` + ASR worker cancellation channel — **no second cancel domain**.

### 2. Steady-Noise Escape (Missing)

**Current:** VAD silence detection uses `stay_threshold()` (adaptive) + `silence_blocks` (hysteresis). A constant low-level hum/noise below `start_threshold()` never triggers speech start, but if it somehow passes onset (e.g., 60Hz hum at 0.02 amplitude), it can extend segment indefinitely until `max_segment_ms` (25s).

**Needed:** Detect "steady sound well below speech level" — e.g., spectral flatness + low band energy persisting for N blocks — and force `SpeechEnded` with `RejectedNoise` after bounded time (configurable, default ~3s).

### 3. Settings Schema (Missing)

**Needed in `settings_schema_v12.json`:**
- `asr_speculative_enabled` (bool, default true)
- `asr_speculative_pause_ms` (int, default 500) — pause before draft starts
- `asr_speculative_draft_timeout_ms` (int, default 3000) — max time to wait for draft
- `asr_steady_noise_enabled` (bool, default true)
- `asr_steady_noise_threshold` (float, default 0.15) — relative to speech threshold
- `asr_steady_noise_duration_ms` (int, default 3000) — forced endpoint after this

---

## Acceptance Criteria (from tracker)

| Criterion | Status |
|-----------|--------|
| end-of-speech to final transcript p50/p95 before/after | ❌ No speculative → no baseline |
| early-cut-off count on recorded fixtures | ❌ No steady-noise escape |
| steady-noise fixture ends | ❌ Not implemented |
| resumed speech discards draft (test) | ❌ No draft to discard |

---

## Implementation Plan (Minimal Changes)

### Phase 1: VAD — Steady-Noise Detection (`vad.rs`)
- Add `steady_noise_blocks` counter in `VadSegmenter`
- Track spectral stability (low variance in band level across N blocks)
- When `speaking && steady_noise_blocks >= threshold_blocks` → force `finish()` with `RejectedNoise`
- Config via `VadConfig` additions

### Phase 2: ASR — Speculative Draft (`asr.rs`)
- Add `WorkerCommand::TranscribeDraft { job_id, turn_epoch, samples }` (lower priority)
- In `SherpaAsrEngine`: when VAD signals `SpeechOngoing` with silence > `speculative_pause_ms`, send draft job
- On speech resume (`SpeechStarted`/`SpeechOngoing` with new audio), send cancellation via existing `cancellations` channel for that `turn_epoch`
- Draft result → emit `RuntimeEvent::TranscriptDraft` (new event kind), **never** `TranscriptFinal`
- Draft timeout → auto-cancel via existing mechanism

### Phase 3: Settings Integration
- Add 6 settings to `settings_schema_v12.json`
- Wire through `SherpaAsrConfig` / `VadConfig` construction in Host bootstrap

### Phase 4: Tests
- Fake ASR host that records draft vs final calls
- Fixture: steady 60Hz hum for 5s → forced endpoint
- Fixture: pause 800ms → draft transcription → resume speech → draft cancelled

---

## Files to Modify

1. `kira_voice_runtime/src/vad.rs` — `VadConfig` + steady-noise logic in `feed()`
2. `kira_voice_runtime/src/asr.rs` — `WorkerCommand::TranscribeDraft`, draft logic in engine + worker
3. `kira_voice_runtime/src/contracts.rs` — Add `TranscriptDraft` to `RuntimeEvent` (if not in kira-core)
4. `kira_app/settings_schema_v12.json` — 6 new settings
5. `kira_host/src/device.rs` or bootstrap — wire settings to config construction
6. Tests in `vad.rs` and `asr.rs`