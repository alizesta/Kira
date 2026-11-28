# Python ↔ Rust bridge contract

## Current state

The crate declares a PyO3 extension module named `kira_emotional_engine`. The current extension exposes the first `EmotionalEngine` API. The new identity, event, memory, reflection and registry modules are Rust domain contracts; they are not yet exposed as Python classes and are not yet called by `kira/mood.py`.

## Required adapter behavior

1. Python selects the active character profile and supplies its stable ID (`kira`, `ren`, or `mika`).
2. The adapter obtains exactly one runtime for that ID. It must not use a process-global shared emotional state.
3. Python continues to own text classification initially and passes one of the 16 explicit `UserSignal` values. Rust must reject unknown values.
4. Python passes validated reply emotion tags and explicit timestamps. Rust must not infer user intent from raw text during the first migration.
5. The adapter maps Rust snapshots to the existing prompt and avatar projection without changing their public shape.
6. Persistence is injected by Python. The Rust domain crate must not choose `DATA_DIR`, open application databases, or access Qt.
7. Import, schema, or runtime errors trigger the existing Python implementation and are observable in diagnostics; they must never break chat.
8. Shadow mode runs both implementations on the same input, compares normalized snapshots, and allows only Python output to affect the user-visible application.
9. Per-character feature flags permit rollback without changing another character's runtime.
10. No legacy mood/emotional state file is deleted until backup, migration, restore, and rollback tests pass.

## Compatibility and schema policy

- Keep the existing Python schema-2 emotional runtime readable during the first Rust rollout.
- Define explicit versioned Rust serialization before enabling Rust persistence.
- Unknown fields may be ignored only when the schema version permits it; invalid numeric values, unknown emotion names, and impossible timestamps must be rejected or quarantined.
- Never silently replace a corrupted persisted state with a new default without recording a recovery diagnostic.
- Keep shared evidence memory separate from character emotional memories.
