# Python ↔ Rust bridge contract

## Current production architecture (2026-11-30)

The native Rust crate is the sole owner of deterministic emotional-domain policy and persistent character emotional state for Kira, Ren and Mika after first-access migration. The PyO3 extension exposes the per-character `SelfAwarenessRuntime` aggregate. Native domain modules remain PyO3-free; only `python_bridge.rs` owns Python wrappers.

The current source-of-truth audit is [Rust Emotion Migration — Source Audit](../docs/RUST_EMOTION_MIGRATION_AUDIT.md).

### Rust owns

- User-signal and explicit-feedback classification, reply-emotion normalization and weak reply-keyword classification.
- Emotion/behavior transitions, intensity, energy, decay, momentum, active-emotion hysteresis and relationship progression.
- Behavior/delivery decisions, sensitive-context overrides, secondary tendencies and initiative normalization.
- Emotional-memory candidate selection, eligibility, creation, reinforcement, recall, pruning and retention.
- Feedback learning, learned traits, self-model validation/storage, capability status, reflection policy and per-character state. The Python application observer only assembles candidate tool-result evidence and optional reflection text before Rust validates and commits them.
- Character identity validation, event provenance/deduplication, snapshot schema validation, restore and aggregate consistency.

### Python owns only application-boundary work

- Character selection/context binding and application lifecycle.
- Parsing model-emitted metadata syntax and removing those tags from visible text. Parsed tags remain untrusted input; Rust validates them.
- Loading the external emotion library and serializing explicit configuration or numeric event-effect data for Rust validation.
- Prompt wording/DTO formatting and avatar face, pose, animation and UI rendering from Rust projections.
- Filesystem operations for legacy import inputs, versioned Rust aggregate sidecars, recovery journals and atomic writes.

Python does not maintain a second live emotional runtime, score map, decay engine, relationship engine, memory policy or behavior-decision fallback.

## Production event flow

1. Python selects a stable `character_id` and supplies typed/canonical input with an explicit timestamp.
2. PyO3 forwards the request to the registered Rust `CharacterState`.
3. Rust validates character scope, provenance, vocabulary, confidence, finite numeric values, timestamps and event idempotency before committing.
4. Rust returns a validated projection or error.
5. Python persists the Rust-owned versioned envelope and formats prompt/avatar output. A Rust failure after cutover propagates; it is not replaced by a Python emotional calculation.

## Character isolation

Each character has a distinct Rust aggregate and durable sidecar. Every state, memory, relationship, learning record, self-model, reflection and event ledger is scoped by the same validated `CharacterId`. Kira, Ren and Mika share implementation, never mutable emotional state.

## Persistence and migration

- Historical Python JSON files are read-only migration inputs. They are not a live fallback or a second source of truth.
- The Rust aggregate snapshot contains the versioned emotional state, runtime policy, character identity, relationship, memories, learning and introspection state.
- Python owns filesystem mechanics only: path selection, atomic write/read, fsync, recovery journal and legacy-file handoff.
- No legacy source file should be deleted until explicit backup/restore acceptance has passed.

## Authority activation and verification

The owner-approved first-access cutover is present in source. The adapter currently uses the explicit owner-approved unverified activation path; this does not fabricate the six acceptance gates and must not be reported as proof that they passed.

Required release gates:
1. Supported Windows native build.
2. PyO3 extension import in the target virtual environment.
3. Full parity against the frozen Python-era fixtures.
4. Persistence and restart recovery.
5. Concurrent Kira/Ren/Mika isolation.
6. Per-character rollback/recovery acceptance.

The source cutover is implemented but remains runtime-unverified until those gates are executed. See the audit document for the current status and exact ownership split.

## Retired shadow-mode contract

Earlier KR-09/KR-12 documents described Rust as a diagnostic mirror while Python remained authoritative. That was an intermediate migration stage. It is superseded by the KR-13 owner-approved production source cutover described above. The old shadow adapter naming is retained for compatibility; it does not mean that the production aggregate is currently a diagnostic-only mirror.
