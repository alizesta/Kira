# Emotional-engine backward-time test failures: source-only triage

**Agent:** Claude 3 · **Branch:** new-main · **Date:** 2026-12-09 · **Scope:** analysis only, no source or test edited.
**Inputs:** `docs/REGRESSION_BASELINE_LINUX_SUPPLEMENT_2026-12-08.md` (11 failures: `aggregate_snapshot.rs` 3, `contracts.rs` 4, `self_awareness.rs` 4), `rust/emotional_engine/src/aggregate_snapshot.rs`, `rust/emotional_engine/tests/aggregate_snapshot.rs`.
**Not verified:** nothing was compiled or run (no Cargo on this runner). `contracts.rs` and `self_awareness.rs` were NOT read; their 8 failures are only presumed to share the cause below.

## Root cause (confirmed by reading the code for `aggregate_snapshot.rs`)

The aggregate snapshot code no longer rejects a backward time; it clamps it forward and repairs future timestamps. The integration tests still assert the old rejecting contract. Two contracts disagree; this is not a random bug.

Source behaviour now:
- `AggregateSnapshot::capture` and `restore_into` compute `effective_now = now.max(progression_reference(...))`. A `now` earlier than the engine/learning progression reference is silently raised, so `InvalidTimestamp` is no longer returned for it. Only non-finite or negative `now` still errors.
- `decode` / `decode_v5` call `repair_future_timestamps(now)`, which clamps `captured_at` and nested timestamps to `now` instead of rejecting a skewed or future capture time.
- The in-crate unit tests (`future_snapshot_capture_and_engine_timestamps_are_repaired_on_decode`, `restore_preserves_only_bounded_sub_millisecond_clock_skew`) assert this repair behaviour, so it is deliberate.

Tests that still expect rejection (`tests/aggregate_snapshot.rs`), and why each fails under the current source:
1. `restore_rejects_a_time_earlier_than_the_progression_reference_before_mutating`: restore at `T0+50` after `advance` to `T0+100` now runs with `effective_now = T0+100` and returns `Ok`, test expects `Err(InvalidTimestamp)`.
2. `capture_rejects_a_time_earlier_than_recorded_learning_before_mutating`: capture at `T0+100` after feedback at `T0+500` now runs with `effective_now = T0+500` and returns `Ok`, test expects `Err(InvalidTimestamp)`. (The `f64::NAN` assertion in the same test still holds.)
3. `aggregate_decode_rejects_bad_schema_unknown_fields_and_wrong_scope`: most likely the `skewed_time` case (`captured_at = T0+11` decoded at `T0+20`), which `repair_future_timestamps` now accepts, while the test asserts `is_err()`. Not confirmed which assertion fails without a run.

## Decision needed (owner / emotional-engine task owner)

Choose the authoritative contract, then make source and tests agree:
- **A. Keep clamp/repair (current source).** Safer for restoring a user's saved state after a clock change (a rejected restore could leave a character unrestorable). Then rewrite the 11 tests to assert the clamped semantics: call returns `Ok`, resulting timestamps are `>=` the progression reference, nothing regresses, and non-finite/negative input still errors.
- **B. Restore strict rejection.** Make `capture`/`restore_into` return `InvalidTimestamp` when `now < progression_reference` and stop repairing skewed `captured_at` in `decode_v5`; then update the in-crate repair tests instead.
- Check `PARITY_MATRIX.md` / the Python behaviour to see which contract the Python side had; parity should break the tie.

My recommendation: **A**, because the source and its own unit tests already agree on it and it avoids bricking saved characters, but only if the owner confirms the Python parity.

## Next steps

1. Owner picks A or B (one writer on `rust/emotional_engine`, per tracker rule 1).
2. Read `tests/contracts.rs` and `tests/self_awareness.rs` to list the 8 remaining failing tests and confirm they share this cause.
3. Run `cargo test -p kira-emotional-engine` (Windows/Linux) after the change; record counts in KRP-082.
