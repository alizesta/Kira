# OPT-058 — Gemini Live Tool-Loop Guards Audit

**Date:** 2026-12-17  
**Scope:** `rust/kira_voice_live_bridge/src/transport.rs` + `rust/kira_host/src/vision_live.rs`  
**Purpose:** Verify which guards exist, which are missing, and close the ones already present with pointers.

---

## Candidate Guards (from tracker) vs Reality

| # | Guard | Status | Evidence / Location |
|---|-------|--------|---------------------|
| 1 | **Return fresh frame with tool response** | ❌ MISSING | `transport.rs` emits `tool_call` event (line 698) but `vision_live.rs` never attaches the frame that triggered it. No correlation ID bridges them. |
| 2 | **Ignore repeated identical action batch / call ID** | ❌ MISSING | No deduplication logic in either file. `transport.rs` events queue (line 86, 106-111) is unbounded by content. |
| 3 | **Cap tool rounds per turn + turn deadline** | ⚠️ PARTIAL | `transport.rs` has `TURN_RESPONSE_TIMEOUT = 45s` (line 57) and `pending_response_since` (line 492) that triggers reconnect on timeout. **No per-turn round counter.** |
| 4 | **Bound upload backlog + fail fast on stall** | ✅ EXISTS | `transport.rs` `EVENT_CAPACITY = 64` (line 52), `MAX_SERVER_MESSAGE_BYTES = 8 MiB` (line 51), `SEND_TIMEOUT = 2s` (line 55). Backpressure via `send_message` timeout. |
| 5 | **Keep session-resume handle across reconnects** | ✅ EXISTS | `transport.rs` lines 268, 281, 302-309, 388-390, 582-589: `resume_handle` persisted in `run_transport` loop, sent in `sessionResumption` on reconnect. |
| 6 | **User barge-in cancels pending actions** | ✅ EXISTS | `transport.rs` lines 614-624: `interrupted` flag clears output assembler, calls `control.interrupt()`, emits `playback_interrupted`. `lib.rs` lines 198-216: `interrupt()` advances `turn_epoch`, clears output queue. |
| 7 | **Zero audio/frame bytes before consent** | ✅ EXISTS (OPT-051) | `vision_live.rs` lines 221-224: consent granted only after IPC `vision.start_live` with `user_confirmed=true`. `transport.rs` only sends video via `control.take_video()` which is gated by `queue_video` (line 117) that checks `stopped` flag. |

---

## Detailed Findings

### Already Implemented (Close with Pointer)

**Guard 5 — Session-resume handle across reconnects**
- **Location:** `transport.rs:268` (`resume_handle: Option<String>`), `281` (`setup_with_resumption`), `302-309` (persisted on reconnect), `388-390` (stored from `sessionResumptionUpdate`), `582-589` (parsed from server).
- **Test coverage:** `setup_always_enables_resumption_and_uses_only_the_latest_handle` (line 907-919).

**Guard 6 — User barge-in cancels pending actions**
- **Location:** `transport.rs:614-624` (server `interrupted` → `control.interrupt()`), `lib.rs:198-216` (`LiveAudioRuntime::interrupt` advances epoch + clears queue).
- **Test coverage:** `interrupted_turn_discards_only_the_partial_assistant_transcript` (line 944-973).

**Guard 7 — Zero bytes before consent (OPT-051 dependency)**
- **Location:** `vision_live.rs:221-224` (grants only after IPC consent), `transport.rs:117` (`queue_video` checks `stopped` flag).
- **Note:** `vision_live.rs` line 293 sends frame only after `vision.submit` returns `Route::Live` admission.

---

### Missing — Must Implement

**Guard 1 — Fresh frame with tool response**
- **Gap:** `transport.rs` emits `tool_call` event (line 698) but there is no mechanism to attach the `VideoFrame` that was current when the tool was invoked. `vision_live.rs` submits frames asynchronously (line 293) with no correlation to tool calls.
- **Fix:** Add a `current_frame_id` / `frame_timestamp` to `TransportControl`, include in `tool_call` event, and have `vision_live.rs` pass the frame ID when sending video.

**Guard 2 — Deduplicate identical action batch / call ID**
- **Gap:** No tracking of recent `toolCall` IDs or action signatures. A repeated `toolCall` from the model would be re-executed.
- **Fix:** Maintain a small LRU (e.g., last 8) of seen `toolCall.id` + action hash in `TransportControl`. Skip dispatch if duplicate within same turn epoch.

**Guard 3 — Cap tool rounds per turn**
- **Gap:** `TURN_RESPONSE_TIMEOUT` exists but no counter for "how many tool rounds this turn". Model could loop indefinitely within 45s.
- **Fix:** Add `tool_rounds_this_turn: AtomicU32` in `TransportControl`, increment on each `tool_call` event, reset on `turn_complete` (line 690). Configurable limit (default 8). Exceeding → `SessionExit::Reconnect("tool round limit exceeded")`.

---

### Acceptance Criteria (from tracker)

| Criterion | Status |
|-----------|--------|
| Fake-transport tests per guard | ❌ Only guards 5, 6, 7 have tests |
| Windows Live run recorded | ❌ Blocked on OPT-051 (consent gating) |

---

## Next Steps (Priority Order)

1. **Implement Guard 3 (tool round cap)** — Smallest change, uses existing `TURN_RESPONSE_TIMEOUT` infrastructure.
2. **Implement Guard 2 (deduplication)** — Requires `toolCall.id` parsing; `transport.rs` already has the event at line 697-702.
3. **Implement Guard 1 (frame correlation)** — Requires cross-file change (`vision_live.rs` → `transport.rs` correlation ID).

All three need fake-transport tests in `transport.rs` test module.

---

**Dependencies:** OPT-051 (consent gating) must land first for Guard 7 to be meaningful end-to-end. Guards 1-3 can be built and unit-tested independently.