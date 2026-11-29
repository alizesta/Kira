# Kira Rust — Architecture and Migration Contract

## Goal

Move deterministic character-state logic from Python to Rust without changing the user-visible behavior of Kira, Ren, or Mika. Python remains the application/composition layer during migration. The Rust domain core must not depend on Qt, providers, network clients, UI, or application globals.

## Final target — complete emotional system in Rust

The product goal is not merely to call Rust from Python or mirror Python state. **All deterministic emotional behavior and all persistent character emotional state must be owned by Rust** for Kira, Ren and Mika. Python may continue to own the desktop shell and presentation, but must become a thin adapter.

### Final runtime architecture

```text
USER / MODEL / APP EVENT
          |
          v
Python application shell
(UI, LLM/audio/provider integration; no emotion calculations)
          |
          v
PyO3 boundary adapter
(typed DTO conversion, timestamps, error mapping only)
          |
          v
Rust CharacterApplication / SelfAwarenessRuntime
(event validation + orchestration; no domain policy duplication)
          |
          v
CharacterRegistry
   |              |              |
 KiraState       RenState       MikaState
   |              |              |
   +--------------+--------------+
                  |
           CharacterState
                  |
  +---------------+----------------+----------------+
  |               |                |                |
 Emotion       Behavior        Relationship      Identity
  |               |                |                |
 signals,       delivery,       trust/comfort,    immutable
 transitions,   priority,       drift/recovery    profile
 decay, energy  suppression
  |               |                |
  +---------------+----------------+
                  |
      Emotional Memory + Learning
                  |
       SelfModel + Introspection
                  |
       Versioned Snapshot / Restore
                  |
       Rust Persistence Contract
                  |
       Storage adapter (file I/O only)

Rust read-only projections:
  -> prompt context for the LLM
  -> semantic avatar expression/state
  -> diagnostics and telemetry

Python avatar/UI layer:
  -> renders/animates the expression selected by Rust
  -> cannot invent, select, or mutate emotional state
```

### Runtime event lifecycle

1. The application receives a user message, model-proposed signal, assistant reply, feedback, event, absence/return or initiative event.
2. The adapter converts it to a typed event with `character_id` and explicit timestamp. LLM-generated tags are proposals, never trusted state.
3. Rust validates scope, vocabulary, numeric bounds, provenance and event ordering.
4. The Rust facade dispatches to the owning `CharacterState`; domain modules apply emotion, behavior, relationship, memory and learning transitions.
5. Rust commits the resulting aggregate through a versioned snapshot/persistence contract. A failed validation or persistence operation is surfaced; it must not silently mutate a Python shadow as a substitute.
6. Rust returns immutable projections for prompt construction and avatar rendering. The UI only renders the returned semantic expression.
7. Kira, Ren and Mika share code and policy definitions, never their private runtime state, memories, relationships, identity or learned traits.

### Emotion continuity and character-specific initiative

- Emotion level remains the canonical bounded score. Each emotion also tracks a signed impulse-momentum value that decays with the emotion half-life; momentum is descriptive continuity, not an extra unbounded source of score.
- The read-only `active_emotion` projection uses hysteresis: a new leader must exceed the current leader by 8 points, and an empty leader requires a score of at least 8. This prevents near-tie oscillation while allowing strong new evidence to switch the lead.
- Initiative payloads are closed to `check_in`, `comfort`, `celebrate`, `playful_prompt`, `curiosity_prompt` and `protect`. Rust maps each to bounded emotion/behavior impulses.
- Initiative strength is scaled by immutable, validated per-character profile dimensions (`warmth`, `supportiveness`, `enthusiasm`, `playfulness`, `curiosity`, `protectiveness`). Missing dimensions use a neutral factor; profile values remain constrained to [0,1]. Kira, Ren and Mika therefore share transition code without sharing their character-specific initiative response.
- New momentum/hysteresis snapshot fields have serde defaults so pre-KR-10 emotional snapshots remain readable.

### Ownership rules

- **Rust owns:** signal validation, emotion/behavior calculations, decay, energy, feedback effects, learning policy, relationship lifecycle, emotional-memory lifecycle, identity/self-model state, reflection limits, event ordering, snapshots, restore validation and authoritative state version.
- **Python owns:** GUI, chat layout, LLM/provider calls, audio I/O, OS integration, filesystem operations only through the persistence port, and visual animation/rendering of Rust-selected output.
- **LLM owns no state:** it may propose typed observations/signals and generate language, but cannot directly write character state or override Rust validation.
- **Persistence boundary:** Rust defines schema, versioning, validation, migration decisions and serialized snapshot. A Python storage adapter may read/write bytes/files if required, but must not interpret or mutate emotional data.
- **No dual authority:** after cutover there is one authoritative Rust aggregate per character. Python caches may be disposable projections only; no Python-first mutation, reseeding, hidden fallback or split-brain state.
- **Failure behavior:** before cutover, legacy Python can remain a deliberate migration/reference path. After KR-13 cutover, Rust errors must be visible and handled explicitly; never silently fall back to Python and pretend the Rust transition succeeded.

### Migration phases

- KR-10: migrate all live event inputs and emotion/behavior transitions.
- KR-11: migrate feedback classification/application and adaptive learning.
- KR-12: migrate emotional memory and relationship lifecycle plus legacy data migration.
- KR-13: switch all mutations, persistence and semantic reads to Rust; remove duplicate Python domain rules. UI animation remains Python presentation.

## Verified Python source owners on the migration baseline

- `kira/emotion/runtime.py`: canonical emotional state, emotion/behavior decay, energy recovery, relationship values, emotional memories, recent events, user signals, reply carry-over, personality traits, feedback evidence, and initiative timestamps.
- `kira/mood.py`: active-character selection/context, user-state detection and delivery guidance, prompt block/avatar hint, legacy mood compatibility, and per-character runtime cache/migration.
- `kira/character/traits.py` and `kira/character/learning.py`: trait baselines, bounded learning rules, direct feedback detection, threshold and cooldown.
- `kira/character/relationship.py`: relationship drift policy.
- `kira/brain.py`: per-character bounded reflection hints, rule-based checks, optional model reflection, rate limits, and memory-writer scheduling.
- `kira/personality.py` and `kira/characters/*.py`: shared capability policy plus distinct character identity and expression profiles.
- `kira/evidence_memory*.py`: shared evidence-oriented user memory. This is not the same data domain as a character's emotional memories and must not be merged into it.

## Target Rust modules

| Module | Owns | Must not own |
|---|---|---|
| `identity` | stable character IDs, immutable profile identity, baseline trait validation | prompt construction, user facts |
| `events` | canonical event envelopes, typed payloads, provenance, bounded confidence/intensity, allowlisted runtime effects and per-character event identity | language-model interpretation or adapter-owned state mutation |
| `emotion` | deterministic emotional state transitions and decay | response wording |
| `behavior` | delivery dispositions, suppression and priority resolution | factual answer content |
| `relationship` | per-character relationship state and bounded drift | shared user memory |
| `memory` | character-owned emotional/interaction memories, retention and reinforcement | evidence facts about the user |
| `introspection` | bounded self-state assessment, uncertainty and evidence-linked reflection | claims of sentience or hidden chain-of-thought |
| `runtime` | per-character aggregate and registry; isolation boundary | UI, provider, filesystem policy |
| Python adapter | timestamp conversion, persistence adapter, prompt/avatar projections, feature flag and fallback | duplicate domain rules |

## Ownership and isolation invariants

1. Kira, Ren and Mika have separate runtime instances and separate state namespaces. Every character-owned state, memory, reflection, self-model and learning record carries a validated `character_id`; storage keys and scoped lookups include that ID (for example, `(character_id, record_id)`). Unscoped character-private reads or mutations are forbidden.
2. Shared user facts/evidence memory remain application-owned and are never copied into character-private emotional memory without an explicit policy.
3. Character profile identity and baseline traits are distinct from transient emotion and learned trait deltas.
4. Learned traits are clamped to the existing Python policy: baseline offsets in [-0.12, +0.12], direct feedback only, threshold 2, cooldown 8 hours. Rust learning policy must additionally declare and test a maximum per-update delta; changes to these baseline limits require explicit parity evidence and owner approval.
5. Each character's learned profile is versioned/snapshot-capable. Rollback restores that character's prior learning profile only, without modifying other characters or requiring an application downgrade.
6. The existing emotion and behavior half-lives remain 22 and 55 minutes; energy recovery remains 0.0032 points/second until parity evidence authorizes a change.
7. Emotional memories retain their current kinds and TTL policy (interaction 45 days, character-emotion 90 days), bounded by the current 120-memory cap.
8. Reflection output is a short, expiring, evidence-linked hint for a later turn. It is not a claim about private thought, consciousness, or a guaranteed correction.
9. Rust never invents user intent. It accepts typed signals produced by the existing Python detector until a separate classifier migration is approved.
10. Every state-changing API takes an explicit timestamp or injected clock. Tests must not depend on wall-clock sleeps.
11. No legacy Python state is deleted or rewritten during shadow mode.

## Historical migration sequence and release gates (superseded by KR-10–KR-13 above)

1. **Foundation (this prebuild):** workspace, module contracts, character isolation, typed events, memory/reflection contracts, test strategy.
2. **Behavior inventory and fixtures:** export representative Python state/event fixtures for all 16 user signals, reply emotion mappings, feedback learning, decay, relationship drift, emotional-memory retention, and away-time behavior.
3. **Rust parity core:** implement each deterministic policy against fixtures; compare normalized snapshots with Python.
4. **Persistence compatibility:** versioned schema migration and round-trip tests; preserve the current Python files until a successful restore is demonstrated.
5. **Python bridge:** build the PyO3 wheel on supported Windows/Python versions; add a feature flag and fallback to Python on import/runtime failure.
6. **Shadow mode:** run Rust and Python on the same events, compare outputs, log bounded mismatch diagnostics, and do not let Rust affect prompts or avatar state.
7. **Character rollout:** enable Rust per character only after parity thresholds pass; keep per-character rollback.
8. **Self-model and reflection:** add evidence-backed capability/uncertainty tracking and bounded reflection after the emotional parity rollout.
9. **Default migration:** Rust becomes authoritative only after Windows packaging, persistence recovery, and regression acceptance.

## Acceptance gates

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass.
- Python parity suite passes against frozen fixtures; no unexplained mismatch in state, timing, retention, or trait learning.
- PyO3 import and round-trip work on the target Windows build.
- Character isolation tests prove no cross-character state leakage.
- Existing Python implementation remains the fallback until the Rust path is explicitly accepted.
- Self-awareness is evaluated as observable engineering capabilities (self-state accuracy, uncertainty calibration, memory provenance, self-correction and identity consistency), not as proof of subjective consciousness.


## Modular Self-Awareness Architecture (owner-approved design)

### Architectural style

Use a **modular monolith with hexagonal boundaries**, not microservices. The Rust crate is the deterministic domain core; Python remains the application/composition adapter until parity and rollout gates pass. Modules communicate through typed domain data and narrow APIs. A module must not reach into another module's private state.

The dependency direction is:

```text
Python application / UI / providers
              |
       Python adapter
              |
    SelfAwarenessRuntime (planned facade)
              |
       CharacterRegistry
              |
      CharacterState (one per character)
       /      |       \
 Emotion  Identity  SelfModel
    |        |          |
Behavior  Relationship Introspection
    |        |          |
Signal    Emotional   Learning
Policy     Memory     (bounded)
       \      |       /
        typed events + snapshots
```

The facade coordinates modules; it does not implement their policies. No module may depend on the UI, provider clients, filesystem globals, or another character's state.

### Module ownership and implementation status

| Module | Responsibility | Status |
|---|---|---|
| `emotional_engine::signal_effects` | Signal vocabulary and signal-to-emotion/behavior impulses | Implemented; extracted from the engine |
| `emotional_engine::state` | Serializable emotion state, recent events, state decoding, clamp and decay primitives | Implemented; pure Rust, no PyO3 dependency |
| `emotional_engine::config` | Validated runtime policy and relationship-delta configuration | Implemented; pure Rust validation, no PyO3 dependency |
| `emotional_engine::transitions` | Pure deterministic state transitions, relationship updates, away-time effects and event retention | Implemented; no PyO3 dependency; reached through boundary wrappers |
| `emotional_engine` | Backward-compatible PyO3 API, error conversion, snapshot projection and generic `trigger_event` bridge | Implemented as a thin compatibility boundary delegating domain changes to `transitions` |
| `events` | Typed user signals, reply emotions, feedback categories and finite-validated runtime event effects | Implemented; public typed signal inputs available to native orchestration |
| `relationship` | Character-owned relationship state and bounded drift | Implemented |
| `identity` | Stable character identity and profile validation | Contract implemented; richer identity policy pending |
| `memory` | Character-owned emotional memories, typed provenance, scoped lifecycle and recall | Implemented; Python adapter and legacy migration pending |
| `introspection` | Self-model, evidence status, capability estimates and expiring reflection hints | Contract implemented; assessment lifecycle pending |
| `runtime` | Per-character aggregate, explicit-time progression and scoped snapshot recovery | Implemented; Python sidecar adapter is opt-in/shadow-only |
| `snapshot` | Versioned, validated per-character domain-state checkpoints including runtime policy | Implemented; legacy schema v3 |
| `aggregate_snapshot` | Complete schema-v4 character aggregate: nested v3 snapshot plus validated learning payload | Implemented; v3 compatibility retained |
| `python_bridge` | Thin PyO3 wrapper for per-character snapshot and persistence contracts | Implemented; opt-in, no production wiring |
| `behavior` | Delivery disposition, suppression and priority resolution | Planned; currently represented inside emotion transitions |
| `self_awareness` | Public facade coordinating identity, state, emotion, memory, introspection and learning | Rust facade + scoped learning APIs + aggregate snapshot integration authored; native/PyO3 verification pending |
| `learning` | Character-scoped explicit-feedback trait updates, thresholds, cooldown, delta cap and versioned rollback | Solely owned by `CharacterState`; facade/PyO3 delegate; schema-v4 persistence and rollback bridge authored; verification pending |
| Python adapter | Per-character Rust snapshot sidecar, timestamps, projections and shadow-only persistence | Implemented as opt-in adapter; no production wiring or authority change |




### Emotion parity fixtures and generic event bridge

- `rust/emotional_engine/tests/fixtures/python_emotion_runtime.json` freezes 16 `USER_EFFECTS` maps, 20 `REPLY_BEHAVIORS` maps, six feedback emotion maps, 17 `emotion_library/events.json` runtime-effect definitions, default timing/energy policy and Python decimal-rounding examples.
- `tests/parity.rs` exercises single, batched and model-inferred signals; all reply tags; feedback emotion/relationship effects; user/reply energy; decay half-lives; absence thresholds; event maps; invalid trigger payloads; and backwards timestamps. The tests are authored but not accepted until run locally on Rust 1.85+.
- `RuntimeEventEffects` is a validated data contract for the two numeric maps. `EmotionalEngine::trigger_event(event, now, effects_json, detail)` delegates to a pure transition that applies existing emotion/behavior allowlists and records a bounded event. Rust does not load the emotion library or execute avatar/UI flags.
- Native consumers can call `EmotionalEngine::observe_typed_user_message(&[UserSignal], now)` and `EmotionalEngine::observe_typed_model_signals(&[UserSignal], now, weight)` to avoid string reparsing. Python-compatible PyO3 methods remain unchanged.
- Reply state and relationship continuity intentionally remain separate operations: call `observe_reply` and then `observe_relationship_reply` once for the same accepted tags. Do not duplicate the relationship delta inside the reply transition.
- `kira/emotion/rust_shadow.py` is an explicit opt-in bridge helper only; it is not wired into production chat. Python remains authoritative and alone controls persistence, prompts, avatar output and fallback.

### Emotional memory lifecycle

- Each `CharacterState` owns a private `EmotionalMemoryStore` pinned to its validated `CharacterId`. Each serialized `EmotionalMemory` also carries that ID and typed provenance (`UserInteraction` with an optional typed signal, or `CharacterReply`).
- Create, reinforce, recall, expiry, count, enumeration and JSON restore/export APIs all require the matching `CharacterId`. A mismatched scope or foreign record is rejected; callers receive owned copies rather than mutable access to the internal collection.
- Repeated identical experiences (same kind, provenance and text) reinforce the existing record by +4 impact, capped at 100. Explicit reinforcement is also finite, non-negative and capped.
- Interaction memories are excluded from recall after 45 days; character-emotion memories after 90 days, using the Python baseline's strict `age > TTL` boundary. Expired records remain in storage, snapshots and counts until explicit pruning or FIFO capacity eviction, matching Python's persistence behavior. The store retains at most 120 most recently inserted records.
- Recall preserves the Python score policy: impact × 0.22, 14-day recency half-life, +5 for selected high-signal memories, +24 per query-token overlap, and a strict score threshold above 8. Persian character/number normalization and the baseline synonym/trigram expansion are implemented without new dependencies.
- The Rust JSON representation is character-stamped and rejects cross-character restore. The Python persistence adapter and legacy-state migration remain separate migration work; Python remains authoritative.

### KR-04 self-state snapshots and progression

- `CharacterState::advance(&CharacterId, f64)` is the explicit-time progression boundary for one character. It advances the emotional/relationship engine and expires reflection hints; expired memories remain persisted and are filtered by recall until an explicit prune/capacity eviction. Scope mismatch, negative time and backwards engine time are rejected.
- Version-3 `CharacterSnapshot` captures the validated profile/character ID, sub-second `f64` capture timestamp, serialized emotional domain state, complete validated runtime policy, self-model and live emotional-memory records. Memory/reflection records retain integer-second timestamps and are evaluated against the exact fractional capture time. Unknown fields, future capability evidence/reflection timestamps, unsupported schema, invalid config, capture/engine timestamp drift, future timestamps, invalid memory payloads and capacity overflow are rejected.
- `CharacterRegistry::snapshot_json` and `restore_snapshot_json` operate on one validated `CharacterId`; restore is assembled and validated before replacing an existing aggregate. Runtime policy is part of the snapshot, so restoring into a new aggregate preserves half-lives, thresholds, event limits and relationship deltas. The aggregate's own schema version remains independent from the snapshot envelope version.
- `python_bridge.rs` exposes the aggregate through a narrow PyO3 `CharacterState` class. `rust_policy.py` projects the validated Python runtime policy; `rust_persistence.py` writes a versioned per-character sidecar with fsync + atomic replace and rejects stale/cross-character/corrupt restores.
- Sidecar persistence is opt-in shadow infrastructure only. It does not touch the authoritative Python emotional-state file or production wiring. Python remains authoritative until all migration gates pass.

### KR-05 identity and evidence-backed self-model

- A live `SelfModel` is bound to exactly one validated `CharacterId`. Its owner field is private; `CharacterState` keeps the model private and exposes only a scope-checked immutable read plus an atomic validated replacement. Do not expose mutable self-model references or unscoped lookup APIs.
- Capability estimates and capability limits are separate records. Both carry an explicit `EvidenceStatus`; `Verified` requires timestamped references to existing evidence records, `Inferred` remains distinct from verification, and `Unknown` carries no confidence or verification timestamp. Status queries take the caller's current time so future-dated evidence cannot appear verified.
- Evidence records identify their source (`DirectObservation`, `ToolResult`, or `UserConfirmation`), stable evidence ID and observation timestamp. IDs are unique per self-model; dangling, duplicate, malformed and future-dated evidence is rejected. Collection and reference counts are bounded.
- Legacy snapshots that contain only an `evidence_count` but no evidence IDs are accepted for migration only after the estimate is downgraded to `Unknown`; a counter alone is never proof. Snapshot restore binds an unowned legacy self-model to the already-validated enclosing character ID before the aggregate becomes live.
- Immutable profile identity and baseline traits remain separate from mutable capability estimates and limits. PyO3 may replace a self-model only through the same scoped, timestamp-validated `CharacterState` API; it must not write the model field directly.

### Adaptive learning (KR-07)

- `learning` owns one `LearningState` per `CharacterState`, bound to its `CharacterId`. Callers mutate it only through scoped `CharacterState` wrappers (`record_trait_feedback`, `rollback_learning`, `restore_learning`); a mismatched ID is rejected without change.
- Policy (`LearningPolicy`) is explicit and validated. Defaults reproduce the Python baseline: ±0.12 band around the profile baseline, threshold 2, 8-hour cooldown (strictly `<`), plus Rust-only guards: per-update delta cap 0.012, 0.8 minimum evidence confidence (direct explicit feedback carries 1.0) and 16 history versions.
- Evidence is typed (`FeedbackCategory` + confidence); free text is never stored. Time is explicit and may not move backwards relative to recorded state.
- Every adjustment creates a new version and keeps the previous profile in a bounded history with its cause. Rollback restores traits and evidence of an earlier version as a new, higher version; the pre-rollback profile is kept so a rollback can be undone. Other characters are never touched.
- JSON export is character-stamped. Restore validates scope, schema, trait bands, evidence shape, timestamps and version ordering first and replaces state atomically.
- The legacy `CharacterSnapshot` schema v3 remains unchanged for compatibility. `aggregate_snapshot` schema v4 wraps the v3 snapshot and the character's validated `learning_json`; facade/PyO3 `snapshot_json` and `restore_snapshot_json` now use this complete aggregate. A bare v3 payload remains accepted: restoring into an existing character preserves its live learning, while rebuilding a missing character starts learning at baseline.
- The PyO3 facade has no parallel `LearningState` map. Feedback learning and emotion effects are staged through the single `CharacterState` owner; view, rollback and restore delegate to scoped runtime APIs. The Python shadow sidecar schema v2 persists one aggregate; schema-v1 split sidecars are explicitly migrated through the atomic aggregate restore path.

### Character state boundaries

- One shared implementation serves Kira, Ren and Mika; each receives a distinct `CharacterState` instance.
- Identity, emotional state, relationship, emotional memories, self-model and learning state are character-owned and must never be shared between registry entries.
- Shared user evidence memory remains application-owned and outside this crate.
- Cross-module communication uses explicit input/output structs or typed events; it must not pass mutable references to another module's internal maps.
- LLM output is untrusted input. It may propose typed signals or reflection evidence, but only validated Rust APIs may mutate deterministic state.

### Code organization rules

- Keep production modules focused on one domain responsibility. Aim for 150–300 lines per production module; above 400 lines requires a documented reason and a split plan.
- Keep unit tests beside their owning module only when small; larger behavioral suites belong in dedicated `tests.rs` or integration-test files.
- Keep public exports centralized in `lib.rs`; implementation modules and mutable fields stay private by default.
- Prefer structs for cohesive policy/configuration groups and typed enums over stringly-typed internal state.
- Avoid circular dependencies. Shared contracts belong in `events` or small domain types, not in the runtime coordinator.
- The runtime/facade may orchestrate transitions but must not own emotion tables, memory retention algorithms, identity rules or learning thresholds.
- Do not split code into tiny files solely to satisfy line counts; each file must have a meaningful responsibility and stable boundary.

### Migration and compatibility rules

- Preserve the existing Python extension import name and public method signatures during structural refactors.
- Structural extraction must not change constants, transition ordering, serialization schema, error behavior or Python-visible snapshots.
- `emotional_engine.rs` is the compatibility boundary: it owns PyO3 signatures, Python error conversion and snapshot projection. Pure state transitions live in `emotional_engine::transitions`; policy validation lives in `config`; state decoding/decay primitives live in `state`. These domain modules must not import PyO3. Preserve Python-visible signatures, serialization schema, transition ordering and snapshot keys during future changes.
- Python remains authoritative. No Rust activation, Python behavior deletion or production rollout is permitted until all parity, persistence, Windows build/import, isolation and rollback gates pass.


### KR-08 facade shadow integration

The facade is exposed as an opt-in PyO3 `SelfAwarenessRuntime`; the wrapper scopes operations by validated character ID and delegates learning reads, feedback, rollback and restore to the one `CharacterState` owner. The Python `RustSelfAwarenessShadow` adapter stores an atomic, character-specific schema-v4 aggregate sidecar. Schema-v1 split sidecars remain readable through an explicit compatibility migration. This is not production wiring and does not change Python authority. Native and PyO3 acceptance remain outstanding.

## Normative refinements extracted from the project tracker (2026-11-30)

> These requirements extend the architecture above. Where older wording conflicts, these refinements govern. Keep the existing architecture diagrams and module ownership tables as the primary overview.

### Natural emotional behavior invariants




