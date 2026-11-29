# Python ↔ Rust bridge contract

## Current state

The crate declares a PyO3 extension module named `kira_emotional_engine`. It exposes `EmotionalEngine` plus a boundary-only `CharacterState` Python class backed by the pure-Rust per-character aggregate. The bridge supports validated profile construction, typed signal application, self-model replacement, scoped emotional-memory operations, versioned snapshot capture and atomic snapshot restore. Native domain modules remain PyO3-free; only `python_bridge.rs` owns the additional Python wrapper. The bridge is opt-in and is not wired into `kira/mood.py` or production chat.


## Optional shadow adapter utility

- `rust_policy.py` owns canonical policy/state projection helpers. `rust_shadow.py` owns the in-memory emotion mirror. `rust_persistence.py` owns the explicit character-state factory and sidecar persistence.
- `create_rust_character_state(character_id, display_name, library, now, ...)` creates one Rust `CharacterState` bridge with the exact validated Python runtime policy. The bridge exposes `snapshot_json(now)`, `restore_snapshot_json(payload, now)`, typed signal input, validated self-model JSON and scoped emotional-memory JSON.
- `RustCharacterStatePersistence(directory, character_id)` stores a versioned sidecar at `<directory>/<character_id>.snapshot.json`. It validates the character scope/schema/time, rejects stale overwrites, writes through fsync + atomic replace, and restores only into a bridge with the same ID/profile. Kira, Ren and Mika use separate files.
- Snapshot schema v3 includes both engine state and the complete validated runtime policy, preserving sub-second Unix timestamps end-to-end. Memory and reflection records keep integer-second fields but validate against the exact fractional capture time. New-aggregate recovery no longer silently falls back to default half-lives, thresholds, event limits or relationship deltas.
- This sidecar is diagnostic/shadow persistence only. It is separate from the authoritative Python emotional-state file, does not migrate or overwrite it, and does not activate Rust in the production runtime.

- Native Rust callers such as the future Self-Awareness facade should prefer `EmotionalEngine::observe_typed_user_message(&[UserSignal], now) -> Result<(), String>` and `EmotionalEngine::observe_typed_model_signals(&[UserSignal], now, weight) -> Result<(), String>`. The PyO3 adapter uses the string-compatible Python methods; typed native entry points use the closed `UserSignal` enum.
- `RustEmotionShadow.create(library, now, python_state=None)` imports `kira_emotional_engine` only when explicitly called and constructs one engine with the full `emotional_runtime` policy and partial `relationship_deltas` mapping. When `python_state` is supplied, `build_rust_state_json` projects only shared Rust-owned fields and `from_json_with_config` restores them while retaining the active policy. Memories, learned traits and feedback evidence remain Python-owned. Import/config errors are raised; there is no silent fallback or activation. The bridge normalizes the 14 supported relationship deltas and event impulses to finite numeric values before JSON/PyO3 transfer; unknown Python-ignored delta keys and non-string effect keys are excluded.
- Mirror each accepted Python operation using the corresponding method: batched `observe_user_message`; optional `on_model_signals`; reply `observe_reply` followed once by `observe_relationship_reply`; feedback `observe_feedback`; `advance`; and `trigger`.
- `trigger` serializes only `runtime_emotions` and `runtime_behaviors` from the selected `library.events[event]` rule and calls `trigger_event(event, now, effects_json, detail)`. UI flags, avatar reactions, releases and animation data remain Python-owned.
- `compare_snapshots` checks shared emotion/behavior/energy/relationship, age, user-state and recent-event projections. Feedback event history may be excluded while trait learning remains Python-owned (`compare_events=False`).
- `RustEmotionShadow` remains an explicit in-memory mirror. `RustCharacterStatePersistence` is a separate opt-in sidecar for the Rust `CharacterState` bridge; neither utility mutates the authoritative Python runtime, changes prompts/avatar output, nor enables Rust authority.

## Required adapter behavior

1. Python selects the active character profile and supplies its stable ID (`kira`, `ren`, or `mika`).
2. The adapter obtains exactly one runtime for that ID. It must not use a process-global shared emotional state.
3. Python continues to own text classification initially and passes the complete, de-duplicated tag list to `observe_user_message` once per `on_user_message` call. Rust applies effects only for recognized `UserSignal` values and ignores unknown tags exactly like `EmotionalRuntime`; it still records the original de-duplicated tags, charges energy once, updates interaction time and counts one relationship message. Do not loop over `observe_signal` for one multi-signal message and do not also call `observe_relationship_signals` for that same message; the batched method applies relationship signal effects and message familiarity itself. `observe_signal` remains a one-signal compatibility wrapper.
4. Python passes validated reply emotion tags and explicit timestamps to `observe_reply`, then calls `observe_relationship_reply` once for the same accepted tags because Rust deliberately separates reply emotion carry-over from relationship continuity. The relationship path uses the configured reply delta. Rust must not infer user intent from raw text during the first migration.
5. The adapter must map `library.rules["emotional_runtime"]` into `with_config` using the matching keys: `emotion_half_life_s`, `behavior_half_life_s`, `energy_recovery_per_second`, `user_message_energy_cost`, `reply_energy_cost`, `relationship_tension_recovery_per_day`, `wait_after_s`, `away_after_s`, `very_long_away_s`, and `event_limit`. Defaults are 1,320s, 3,300s, 0.0032, 0.7, 0.35, 2.0/day, 2,700s, 21,600s, 86,400s, and 80 events. Map `relationship_deltas` to a JSON string in the final `relationship_deltas_json` argument. Rust merges partial objects over the 14 Python relationship defaults, ignores unknown keys like Python, and rejects malformed or non-finite numeric values. Tension recovery remains configured by `relationship_tension_recovery_per_day`. The constructor and `from_json_with_config` expose the same complete policy argument list; restore must pass every active value again rather than silently reverting to defaults. The Rust engine validates ordered finite absence thresholds and clamps event capacity to 1..80. `advance(now)` also recovers relationship tension using its actual non-negative elapsed interval and the configured daily rate, matching Python's `_advance`. Do not call `advance_relationship(elapsed_seconds)` for the same interval; that method remains only for callers that manage relationship progression separately.
6. After `observe_user_message`, the adapter may call `on_model_signals(signals, now, weight=0.6)` for additional user signals inferred by the model. Rust de-duplicates input, ignores unsupported tags and any signals already applied to the current message, and applies the remaining emotion/behavior impulses at the requested weight. This path does not charge message energy, increment message familiarity, or create verbatim-text memories; it applies relationship signal effects without counting another message and records a bounded `model_user_signal` event only when at least one new supported signal is accepted.
7. A call to `observe_user_message` updates `last_interaction`, `user_states`, and recent event history. It records `user_message` and, after an absence of at least `away_after_s`, `reunion_after_absence` (hour gap as one-decimal detail). Snapshot fields include `last_interaction`, `user_states`, and the latest 12 `recent_events`. The first interaction establishes the timestamp and does not apply absence effects.
8. The adapter maps Rust snapshots to the existing prompt and avatar projection without changing their public shape.
9. Persistence is injected by Python. The Rust domain crate must not choose `DATA_DIR`, open application databases, or access Qt.
10. Import, schema, or runtime errors trigger the existing Python implementation and are observable in diagnostics; they must never break chat.
11. Shadow mode runs both implementations on the same input, compares normalized snapshots, and allows only Python output to affect the user-visible application.
12. Per-character feature flags permit rollback without changing another character's runtime.
13. No legacy mood/emotional state file is deleted until backup, migration, restore, and rollback tests pass.
14. For a Python emotion-library event, pass only its numeric `runtime_emotions` and `runtime_behaviors` maps to `trigger_event(event, now, effects_json, detail)`. Rust validates finite numeric values, applies allowlisted emotion/behavior impulses, and records the event. Python remains responsible for event lookup, face/reaction, pulse, listening/speaking flags, releases, and animation.

## Real shadow parity harness

After installing a local Rust 1.85+ toolchain and building the extension with `maturin develop --features python-extension`, run the real integration suite from the repository root:

```powershell
python -m unittest discover -s tests -p "test_rust_emotion_shadow_integration.py"
python -m unittest discover -s tests -p "test_rust_emotion_shadow.py"
```

The integration suite imports the actual `kira_emotional_engine` extension; it does not skip when the extension is missing. It runs both real runtimes against the same timestamped operations: all 16 user signals, batched and model-inferred signals, all 20 reply tags, all 6 feedback categories, all 17 configured library events, decay/energy/absence boundaries, non-default policy and restore from a loaded Python state. It compares only shared domain projections; Python-owned memory, learning evidence and feedback event history are excluded by design. A persisted-restart scenario reloads the Python state file, restores Rust from that loaded state, continues user/model/reply/feedback/event transitions, and verifies that shadow calls do not mutate Python memory state or its persistence file. Model-signal `user_states` are compared as a set because the Python baseline merges them through an unordered set.

This harness is diagnostic only. It does not modify production wiring or make Rust authoritative. Record the exact command result and any per-field mismatch before changing the parity status.

## Compatibility and schema policy

- Keep the existing Python schema-2 emotional runtime readable during the first Rust rollout.
- Rust `CharacterSnapshot` schema v3 is explicit and includes validated runtime policy; the Python sidecar envelope has its own schema version. Legacy Python schema-2 files remain untouched.
- Unknown fields may be ignored only when the schema version permits it; invalid numeric values, unknown emotion names, and impossible timestamps must be rejected or quarantined.
- Never silently replace a corrupted persisted state with a new default without recording a recovery diagnostic.
- Keep shared evidence memory separate from character emotional memories.


## KR-08 facade shadow adapter (opt-in)

- The extension exposes `SelfAwarenessRuntime` through the `PySelfAwarenessRuntime` wrapper. It accepts profile registration, typed JSON user-turn/reply/feedback calls, per-character view and snapshot recovery.
- KR-07 `LearningState` is owned separately per character inside the bridge and updated only from typed explicit-feedback categories. Its validated version history is serialized separately from the facade snapshot. When a library is supplied, adapter registration passes the validated runtime config generated by the existing `EmotionalEngine.with_config` policy projection.
- `kira/emotion/rust_self_awareness_shadow.py` is an explicit diagnostic adapter. It never activates production chat. It saves one atomic sidecar per character containing facade snapshot plus learning JSON and rejects malformed/future envelope timestamps.
- Regression coverage is in `tests/test_rust_self_awareness_shadow.py`. Native Python/PyO3 execution remains required before this adapter is accepted.


## KR-09 rollout routing scaffold

`kira/emotion/rust_rollout.py` provides an explicit opt-in `RustRollout` policy. Without an injected settings path, flags are in-memory and default to Python. An injected `settings_path` enables a strict schema-v1, per-character JSON intent store with thread/process locking, fsync and atomic replacement; absent flags remain false and corrupt settings are rejected. Persisted `true` is never activated automatically after process restart: callers must use `activate_persisted(character_id, preflight)`, and only literal boolean `True` from the startup preflight activates that character in memory. This closes the stale-enabled-flag restart hazard even when a prior durable rollback write failed. A failed preflight disables the current process and attempts to persist false. Explicit `set_enabled(..., True)` remains a process-local activation after its intent is durably written. `dispatch(character_id, python_call, rust_call, rust_validator)` requires a validator before Rust is invoked; only literal boolean `True` accepts a result. False, non-boolean, missing or raised validation, and Rust exceptions disable only that character, attempt durable rollback and execute Python fallback. Diagnostics are best-effort; Python fallback errors propagate. Per-character locks isolate transitions. This controller is still not wired to production chat. The Python runtime remains authoritative; Rust state must be seeded from Python and may be discarded/rebuilt from Python persistence on restart, so Rust sidecar rollback is not an authority migration. Actual chat shadow wiring, Windows/PyO3 build/import and real parity execution remain KR-09 integration/verification gates. Tests are authored but not executed.
