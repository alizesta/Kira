# Emotional-engine backward-time test failures: source-only triage

**Agent:** Claude 3 · **Branch:** new-main · **Date:** 2026-12-09 · **Scope:** analysis only, no source or test edited.
**Inputs:** `docs/REGRESSION_BASELINE_LINUX_SUPPLEMENT_2026-12-08.md` (11 failures: `aggregate_snapshot.rs` 3, `contracts.rs` 4, `self_awareness.rs` 4), `src/aggregate_snapshot.rs`, `src/runtime/character_state/{core,events,snapshot,introspection}.rs`, `tests/aggregate_snapshot.rs`, `tests/contracts.rs`.
**Not verified:** nothing was compiled or run (no Cargo on this runner). `tests/self_awareness.rs`, `src/snapshot.rs` and the engine's `validate_advance_time` were NOT read. Which exact 11 tests fail is not known from names; the list below is inferred.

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

## Refinement for `contracts.rs` (read, still unrun)

`CharacterState::advance` is still strict (finite, non-negative, then `validate_advance_time`), and in-crate tests still reject stale events (`occurred_at` earlier than the last). So these `contracts.rs` tests are probably NOT affected: `character_state_progression_rejects_wrong_scope_and_backwards_time`, `rejected_backwards_progression_does_not_expire_self_model_state`.

The likely conflict is in the character-snapshot path, where `restore_snapshot` / `from_snapshot` call `snapshot.repair_invalid_self_model(expected_id)` before `validate_for`:
- `character_snapshot_rejects_future_self_model_evidence_and_reflection` expects `from_json` to fail for future evidence / future hint; a repair step may now drop them instead.
- `character_snapshot_round_trips_full_state_and_keeps_registry_scopes_isolated` asserts `restore_snapshot_json` fails for `captured_at = 500.25` restored at `300.75`; fails if `validate_for` now repairs instead of rejecting.
- `character_snapshot_rejects_engine_state_older_than_capture_time` is a third candidate.
Confirm by reading `src/snapshot.rs` (`validate_for`, `repair_invalid_self_model`) and `tests/self_awareness.rs`.

## Decision needed (owner / emotional-engine task owner)

Choose the authoritative contract, then make source and tests agree:
- **A. Keep clamp/repair (current source).** Safer for restoring a user's saved state after a clock change. Then rewrite the failing tests to assert the repaired semantics (call returns `Ok`, timestamps are `>=` the reference, nothing regresses; non-finite/negative input and wrong scope still error).
- **B. Restore strict rejection.** Make `capture`/`restore_into` return `InvalidTimestamp` when `now < progression_reference`, stop repairing skewed/future data on decode and restore, and update the in-crate repair tests.
- Check `PARITY_MATRIX.md` / the Python behaviour; parity should break the tie.

My recommendation: **A**, but only after Python parity is confirmed.

## Next steps

1. Owner picks A or B (one writer on `rust/emotional_engine`, per tracker rule 1).
2. Run `cargo test -p kira-emotional-engine --tests 2>&1 | grep -E "FAILED|failed"` and record the 11 exact names here; then edit only those assertions.
3. Record the post-change counts in KRP-082.

## Resolution (2026-12-12)

Option A applied. All 11 failures were run and fixed: 10 stale test functions rewritten to the clamp/repair contract, plus two real source defects found along the way (`expires_at` clamped by `clamp_future_timestamp_fields`, resetting the self-model; restore decode regressing learning timestamps). Final: `cargo test -p kira-emotional-engine --tests` all green, `cargo test -p kse-supervisor` 66 passed. The KRP-082 tracker line in `rust/PROJECT_TRACKER.md` still needs this result recorded.
