# Kira Rust — Architecture and Migration Contract

## Goal

Move deterministic character-state logic from Python to Rust without changing the user-visible behavior of Kira, Ren, or Mika. Python remains the application/composition layer; the owner has authorized an unverified per-character production cutover, with runtime acceptance deferred. The Rust domain core must not depend on Qt, providers, network clients, UI, or application globals.

## Final target — complete emotional system in Rust

The product goal is not merely to call Rust from Python or mirror Python state. **All deterministic emotional behavior and all persistent character emotional state must be owned by Rust** for Kira, Ren and Mika. Python may continue to own the desktop shell and rendering, but must remain a thin adapter. Raw user-state and explicit-feedback classification also belong to Rust.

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
- Initiative strength is scaled by immutable, validated per-character profile dimensions (`warmth`, `empathy`, `confidence`, `playfulness`, `curiosity`, `assertiveness`). Missing dimensions use a neutral factor; profile values remain constrained to [0,1]. Kira, Ren and Mika therefore share transition code without sharing their character-specific initiative response.
- New momentum/hysteresis snapshot fields have serde defaults so pre-KR-10 emotional snapshots remain readable.

### Ownership rules

- **Rust owns:** signal validation, emotion/behavior calculations, decay, energy, feedback effects, learning policy, relationship lifecycle, emotional-memory lifecycle, identity/self-model state, reflection limits, event ordering, snapshots, restore validation and authoritative state version.
- **Python owns:** GUI/chat layout, LLM/provider/audio calls, OS/application lifecycle, raw tool-result collection, transport-wrapper cleanup, timestamp supply, and visual animation/rendering of Rust-selected output. Python supplies the data-directory path and validated character identifier to the native persistence API; it does not read or write emotional snapshot bytes.
- **LLM owns no state:** it may propose typed observations/signals and generate language, but cannot directly write character state or override Rust validation.
- **Persistence boundary:** Rust owns the emotional snapshot schema, versioning, validation, migration decisions, serialization, sidecar file I/O, recovery candidate selection, rollback and authority markers. Python does not deserialize, interpret, mutate or persist emotional state.
- **No dual authority:** after cutover there is one authoritative Rust aggregate per character. Python caches may be disposable projections only; no Python-first mutation, reseeding, hidden fallback or split-brain state.
- **Failure behavior:** before cutover, legacy Python can remain a deliberate migration/reference path. After KR-13 cutover, Rust errors must be visible and handled explicitly; never silently fall back to Python and pretend the Rust transition succeeded.

### Migration phases

- KR-10: migrate all live event inputs and emotion/behavior transitions.
- KR-11: migrate feedback classification/application and adaptive learning.
- KR-12: migrate emotional memory and relationship lifecycle plus legacy data migration.
- KR-13: switch all mutations, persistence and semantic reads to Rust; remove duplicate Python domain rules. UI animation remains Python presentation.

## Legacy Python source inventory and current ownership

- `kira/emotion/runtime.py` (retired): its canonical state and deterministic transitions have been migrated to the Rust aggregate; no Python runtime fallback remains.
- `kira/mood.py`: active-character selection/context, Rust event orchestration, profile-default projection, prompt wording/avatar hints, legacy file-path migration adapter and per-character context. It does not classify signals, normalize reply metadata, select delivery behavior or decide emotional-memory eligibility.
- `kira/character/traits.py`: stable profile baseline constants only. Bounded learning rules, feedback categories, thresholds and cooldown are owned by Rust.
- `kira/emotion/parser.py`: parses model-emitted metadata syntax and strips it from visible text; keyword-based reply emotion fallback delegates to the Rust classifier.
- `kira/emotion/lifecycle.py`: gates observations on message role and completed-stream status. This is transport/session lifecycle orchestration; Rust still validates and owns every resulting state transition.
- `kira/emotion/rust_policy.py`: serializes explicit library overrides only. Runtime defaults, allowlists and semantic validation are owned by Rust.
- Relationship drift policy is owned by `relationship` and `emotional_engine` Rust modules; no active Python relationship engine remains.
- `kira/brain.py`: per-character bounded reflection hints, rule-based checks, optional model reflection, rate limits, and memory-writer scheduling.
- `kira/personality.py` and `kira/characters/*.py`: shared capability policy plus distinct character identity and expression profiles.
- `kira/evidence_memory*.py`: shared evidence-oriented user memory. This is not the same data domain as a character's emotional memories and must not be merged into it.

## Target Rust modules

| Module | Owns | Must not own |
|---|---|---|
| `identity` | stable character IDs, immutable profile identity, baseline trait validation | prompt construction, user facts |
| `events` | canonical event envelopes, typed payloads, provenance, bounded confidence/intensity, allowlisted runtime effects and per-character event identity | language-model interpretation or adapter-owned state mutation |
| `emotion` | deterministic emotional state transitions and decay | response wording |
| `classifier` | user-state, explicit-feedback and data-driven reply-keyword classification | UI parsing, avatar metadata and prompt wording |
| `behavior` | deterministic delivery scoring, sensitive-context overrides, secondary tendencies, initiative normalization and stable priority resolution | factual answer content and prompt wording |
| `relationship` | per-character relationship state and bounded drift | shared user memory |
| `memory` | character-owned emotional/interaction memories, retention, reinforcement, candidate selection, create/reinforce decisions, impact calculation and reply-memory eligibility | evidence facts about the user |
| `introspection` | bounded self-state assessment, uncertainty and evidence-linked reflection | claims of sentience or hidden chain-of-thought |
| `runtime` | per-character aggregate and registry; isolation boundary | UI, provider, filesystem policy |
| Python adapter | raw legacy file paths, timestamp conversion, explicit config-override and raw event-effect serialization, durable Rust-aggregate sidecar I/O, model-tag syntax parsing, typed DTOs, prompt wording and avatar rendering | emotion decisions/classification/normalization, model-signal deduplication, memory eligibility/create-reinforce decisions, legacy JSON parsing, Python-owned rollback state or silent production fallback |

## Ownership and isolation invariants

1. Kira, Ren and Mika have separate runtime instances and separate state namespaces. Every character-owned state, memory, reflection, self-model and learning record carries a validated `character_id`; storage keys and scoped lookups include that ID (for example, `(character_id, record_id)`). Unscoped character-private reads or mutations are forbidden.
2. Shared user facts/evidence memory remain application-owned and are never copied into character-private emotional memory without an explicit policy.
3. Character profile identity and baseline traits are distinct from transient emotion and learned trait deltas.
4. Learned traits are owned by Rust: baseline offsets in [-0.12, +0.12], direct feedback only, threshold 2 and cooldown 8 hours. Rust learning policy must additionally declare and test a maximum per-update delta; changes to these baseline limits require explicit parity evidence and owner approval.
5. Each character's learned profile is versioned/snapshot-capable. Rollback restores that character's prior learning profile only, without modifying other characters or requiring an application downgrade.
6. Base emotion and behavior half-lives remain 22 and 55 minutes; Rust applies each character's validated decay rate (Kira 0.8, Ren 1.0, Mika 1.4) to effective half-lives and momentum decay. Energy recovery remains 0.0032 points/second.
7. Emotional memories retain their current kinds and TTL policy (interaction 45 days, character-emotion 90 days), bounded by the current 120-memory cap.
8. Reflection output is a short, expiring, evidence-linked hint for a later turn. It is not a claim about private thought, consciousness, or a guaranteed correction.
9. Rust never invents user intent. Raw user text, explicit style feedback and weak reply-keyword emotion hints are classified by the native Rust classifier; model-emitted emotion tags are only parsed as structured adapter input. Rust owns model-signal vocabulary, deduplication/caps, reply normalization, emotional-memory selection and per-character decay-rate validation/application; typed events are validated again at the event boundary.
10. Every state-changing API takes an explicit timestamp or injected clock. Tests must not depend on wall-clock sleeps.
11. No legacy Python state is deleted or rewritten during shadow mode.

## Historical migration sequence and release gates (superseded by KR-10–KR-13 above)

1. **Foundation (this prebuild):** workspace, module contracts, character isolation, typed events, memory/reflection contracts, test strategy.
2. **Behavior inventory and fixtures:** export representative Python state/event fixtures for all 16 user signals, reply emotion mappings, feedback learning, decay, relationship drift, emotional-memory retention, and away-time behavior.
3. **Rust parity core:** implement each deterministic policy against fixtures; compare normalized snapshots with Python.
4. **Persistence compatibility:** versioned schema migration and round-trip tests; preserve the current Python files until a successful restore is demonstrated.
5. **Python bridge:** build the PyO3 wheel on supported Windows/Python versions; use explicit owner-authorized cutover and full character rollback rather than silent runtime fallback.
6. **Shadow mode:** run Rust and Python on the same events, compare outputs, log bounded mismatch diagnostics, and do not let Rust affect prompts or avatar state.
7. **Character rollout:** enable Rust per character only after parity thresholds pass; keep per-character rollback.
8. **Self-model and reflection:** add evidence-backed capability/uncertainty tracking and bounded reflection after the emotional parity rollout.
9. **Default migration:** owner-approved source cutover is implemented; Windows packaging, persistence recovery and regression acceptance remain runtime release gates.

## Acceptance gates

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass.
- Python parity suite passes against frozen fixtures; no unexplained mismatch in state, timing, retention, or trait learning.
- PyO3 import and round-trip work on the target Windows build.
- Character isolation tests prove no cross-character state leakage.
- The legacy Python runtime has been removed. Rust reads and imports historical JSON files directly on first access; Python exposes only file paths. Rollback to Python emotion authority is disabled.
- Self-awareness is evaluated as observable engineering capabilities (self-state accuracy, uncertainty calibration, memory provenance, self-correction and identity consistency), not as proof of subjective consciousness.


## Modular Self-Awareness Architecture (owner-approved design)

### Architectural style

Use a **modular monolith with hexagonal boundaries**, not microservices. The Rust crate is the deterministic domain core; Python is the application/composition adapter. The owner has authorized an unverified source cutover; runtime parity and platform acceptance remain pending. Modules communicate through typed domain data and narrow APIs. A module must not reach into another module's private state.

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
| `emotional_engine::config` | Validated runtime policy, relationship deltas and per-character decay-rate configuration | Implemented; Rust owns defaults, bounds and effective half-life calculation |
| `emotional_engine::transitions` | Pure deterministic state transitions, relationship updates, away-time effects and event retention | Implemented; no PyO3 dependency; reached through boundary wrappers |
| `emotional_engine` | Backward-compatible PyO3 API, error conversion, snapshot projection and generic `trigger_event` bridge | Implemented as a thin compatibility boundary delegating domain changes to `transitions` |
| `events` | Typed user signals, reply emotions, feedback categories and finite-validated runtime event effects | Implemented; public typed signal inputs available to native orchestration |
| `relationship` | Character-owned relationship state and bounded drift | Implemented |
| `identity` | Stable character identity and profile validation | Contract implemented; richer identity policy pending |
| `memory` | Character-owned emotional memories, typed provenance, scoped lifecycle, candidate selection and reply-memory eligibility | Implemented; Python adapter only submits/persists typed records; native verification pending |
| `introspection` | Self-model, evidence status, capability estimates and expiring reflection hints | Contract implemented; assessment lifecycle pending |
| `runtime` | Per-character aggregate, explicit-time progression and scoped snapshot recovery | Implemented; Python sidecar adapter supports production authority and durable restart recovery |
| `snapshot` | Versioned, validated per-character domain-state checkpoints including runtime policy | Implemented; legacy schema v3 |
| `aggregate_snapshot` | Complete schema-v4 character aggregate: nested v3 snapshot plus validated learning payload | Implemented; v3 compatibility retained; exported by `lib.rs` |
| `learning` | Character-scoped feedback learning policy and public learning contracts | Implemented; owned by `CharacterState`; split into the following focused submodules |
| `learning::codec` (`learning/codec.rs`) | Versioned serialization/deserialization and validation of learning payloads | Implemented; private submodule of `learning` |
| `learning::profile` (`learning/profile.rs`) | Character learning state, bounded profile updates, revision history and rollback | Implemented; private submodule of `learning` |
| `python_bridge` | Thin PyO3 wrapper for per-character state, classification, behavior decisions, reply normalization, memory policy and persistence contracts | Implemented; production aggregate API is wired, native verification pending |
| `behavior` | Delivery scoring, sensitive-context overrides, compatible secondary tendencies, initiative normalization and deterministic tie-breaking | Implemented in pure Rust and exposed through the character-scoped PyO3 facade; authored regression tests remain unexecuted |
| `self_awareness` | Public facade coordinating identity, state, emotion, memory, introspection and learning | Rust facade + scoped learning APIs + aggregate snapshot integration authored; native/PyO3 verification pending |
| Python adapter | Per-character Rust aggregate sidecar, timestamps, explicit config/event serialization, prompt projections and restart resume | Source implemented; native/runtime acceptance pending |




### Emotion parity fixtures and generic event bridge

- `rust/emotional_engine/tests/fixtures/python_emotion_runtime.json` freezes 16 `USER_EFFECTS` maps, 20 `REPLY_BEHAVIORS` maps, six feedback emotion maps, 17 `emotion_library/events.json` runtime-effect definitions, default timing/energy policy and Python decimal-rounding examples.
- `tests/parity.rs` exercises single, batched and model-inferred signals; all reply tags; feedback emotion/relationship effects; user/reply energy; decay half-lives; absence thresholds; event maps; invalid trigger payloads; and backwards timestamps. The tests are authored but not accepted until run locally on Rust 1.85+.
- `RuntimeEventEffects` is a validated data contract for the two numeric maps. `EmotionalEngine::trigger_event(event, now, effects_json, detail)` delegates to a pure transition that applies existing emotion/behavior allowlists and records a bounded event. Rust does not load the emotion library or execute avatar/UI flags.
- Native consumers can call `EmotionalEngine::observe_typed_user_message(&[UserSignal], now)` and `EmotionalEngine::observe_typed_model_signals(&[UserSignal], now, weight)` to avoid string reparsing. Python-compatible PyO3 methods remain unchanged.
- Reply state and relationship continuity intentionally remain separate operations: call `observe_reply` and then `observe_relationship_reply` once for the same accepted tags. Do not duplicate the relationship delta inside the reply transition.
- `kira/emotion/rust_shadow.py` remains a diagnostic parity helper. Production chat uses the Rust aggregate through `rust_runtime_integration.py`; Python only supplies typed inputs and renders returned projections.

### Emotional memory lifecycle

- Each `CharacterState` owns a private `EmotionalMemoryStore` pinned to its validated `CharacterId`. Each serialized `EmotionalMemory` also carries that ID and typed provenance (`UserInteraction` with an optional typed signal, or `CharacterReply`).
- Create, reinforce, recall, expiry, count, enumeration and JSON restore/export APIs all require the matching `CharacterId`. A mismatched scope or foreign record is rejected; callers receive owned copies rather than mutable access to the internal collection.
- Repeated identical experiences (same kind, provenance and text) reinforce the existing record by +4 impact, capped at 100. Explicit reinforcement is also finite, non-negative and capped.
- Interaction memories are excluded from recall after 45 days; character-emotion memories after 90 days, using the Python baseline's strict `age > TTL` boundary. Expired records remain in storage, snapshots and counts until explicit pruning or FIFO capacity eviction, matching Python's persistence behavior. The store retains at most 120 most recently inserted records.
- Recall preserves the Python score policy: impact × 0.22, 14-day recency half-life, +5 for selected high-signal memories, +24 per query-token overlap, and a strict score threshold above 8. Persian character/number normalization and the baseline synonym/trigram expansion are implemented without new dependencies.
- The Rust JSON representation is character-stamped and rejects cross-character restore. Legacy emotion/relationship, memory and learned-profile migration are wired into first-access cutover; runtime data parity remains unverified.

### KR-04 self-state snapshots and progression

- `CharacterState::advance(&CharacterId, f64)` is the explicit-time progression boundary for one character. It advances the emotional/relationship engine and expires reflection hints; expired memories remain persisted and are filtered by recall until an explicit prune/capacity eviction. Scope mismatch, negative time and backwards engine time are rejected.
- Version-3 `CharacterSnapshot` captures the validated profile/character ID, sub-second `f64` capture timestamp, serialized emotional domain state, complete validated runtime policy, self-model and live emotional-memory records. Memory/reflection records retain integer-second timestamps and are evaluated against the exact fractional capture time. Unknown fields, future capability evidence/reflection timestamps, unsupported schema, invalid config, capture/engine timestamp drift, future timestamps, invalid memory payloads and capacity overflow are rejected.
- `CharacterRegistry::snapshot_json` and `restore_snapshot_json` operate on one validated `CharacterId`; restore is assembled and validated before replacing an existing aggregate. Runtime policy is part of the snapshot, so restoring into a new aggregate preserves half-lives, thresholds, event limits and relationship deltas. The aggregate's own schema version remains independent from the snapshot envelope version.
- `python_bridge.rs` exposes the aggregate through a narrow PyO3 `CharacterState` class. `rust_policy.py` projects the validated Python runtime policy; `rust_persistence.py` writes a versioned per-character sidecar with fsync + atomic replace and rejects stale/cross-character/corrupt restores.
- Sidecar persistence is the durable Rust aggregate store used by production authority after cutover. Historical Python state files are read-only migration inputs; no Python emotional-state projection is maintained.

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
- The PyO3 facade has no parallel `LearningState` map. Feedback learning and emotion effects are staged through the single `CharacterState` owner; view, rollback and restore delegate to scoped runtime APIs. The Python adapter persists one Rust-owned aggregate sidecar; schema-v1 split sidecars are explicitly migrated through the atomic aggregate restore path.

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
- The owner has explicitly authorized unverified Rust production cutover. Do not run tests/builds/Actions without separate authorization; do not claim parity or runtime gates passed. Keep the six-gate verified activation path blocked and preserve explicit per-character rollback.


### KR-08 facade shadow integration

The facade is exposed as a PyO3 `SelfAwarenessRuntime`; the wrapper scopes operations by validated character ID and delegates learning reads, feedback, rollback and restore to the one `CharacterState` owner. The Python `RustSelfAwarenessShadow` adapter stores an atomic, character-specific schema-v4 aggregate sidecar and imports legacy learning evidence. `RustMoodShadowIntegration` implements owner-approved per-character production cutover, durable active markers and latest-aggregate restart rehydration/resume. Python performs filesystem orchestration only; snapshot validation and restore execute through the Rust facade. The Python rollback entry point rejects any attempt to restore a Python emotion engine. Native/PyO3, parity, restart, isolation and rollback acceptance remain unverified.

## Normative refinements extracted from the project tracker (2026-11-30)

> These requirements extend the existing architecture above. Where older wording conflicts, these refinements govern.

### Natural emotional behavior invariants

9. Natural emotional behavior must emerge from bounded, explainable state transitions—not a pile of arbitrary rules, instant mood flips or hard-coded dialogue tricks.
10. Treat ambiguous user intent/emotion as uncertain evidence. Do not force a negative/positive label; preserve the prior state or apply only a small, low-confidence effect until evidence is sufficient.
11. Keep character-specific response dynamics in validated per-character profiles. Shared code is expected; shared emotional parameters/state are not. Never invent Kira/Ren/Mika traits from names—use explicit character profiles and owner-approved tuning.
12. Prefer a small, coherent set of interacting dimensions (for example energy, valence, arousal/tension, trust, intimacy and comfort) over a single dominant mood label. Avoid redundant variables that encode the same concept.
13. Time progression must be continuous and elapsed-time-aware. Emotion momentum and gradual decay should prevent abrupt jumps and instant resets; use bounded rates and explicit timestamps.
14. Use thresholds with hysteresis for consequential behavior/language changes. Small or noisy signals may update latent state without immediately switching the dominant expression or response policy.
15. Away-time effects must be contextual: elapsed time interacts with relationship strength, prior interaction pattern and each character's own profile. A short pause must not be treated like abandonment; return effects should be gradual and character-scoped.
16. Keep uncertainty explicit in typed inputs/state where useful (confidence, provenance, ambiguity). Confidence must influence whether and how strongly a signal is applied; low-confidence classification must not create a high-impact transition.
17. Do not tune numerical constants by intuition alone. Centralize validated parameters, document their semantics/defaults, and tune against representative interaction scenarios when verification is re-enabled. Do not add complex adaptive machinery without evidence it improves behavior.

### Dependency and code rules

1. Dependencies point inward: UI/provider/Python adapters may call the Rust facade; domain modules never depend on UI, providers, filesystem globals or Python application objects.
2. Modules communicate through typed inputs/outputs and events. No direct mutation of another module's private maps/state; no circular dependencies.
3. Keep mutable implementation details private; expose intentional APIs through `lib.rs`.
4. Each production module has one responsibility. Target 150–300 lines; over 400 requires a documented reason and split plan. Do not create meaningless tiny files.
5. Keep PyO3 wrappers at the boundary. Pure domain transitions must not depend on PyO3; preserve Python-visible names, serialization and behavior during extraction.
6. LLM output is untrusted: it may propose typed signals/evidence, but validated Rust APIs alone mutate state.
7. Identity is stable; emotion is transient; learned traits are bounded and evidence-backed.
8. No hidden chain-of-thought storage. Reflection stores only short, expiring, evidence-linked outcomes.

### 2A. Pre-KR-10 implementation guardrails

**Character baseline profiles — owner approval required**

Before implementing character-specific tuning, define and approve a versioned profile for each character. Until an owner-approved value exists, agents must preserve the current validated/default behavior and must not infer personality traits or numerical values from a character's name, role, artwork or narrative assumptions.

| Profile dimension | Kira | Ren | Mika | Rule |
|---|---|---|---|---|
| Reaction / response tempo | TBD — owner approval | TBD — owner approval | TBD — owner approval | No invented defaults or relative ranking |
| Sensitivity to absence / return | TBD — owner approval | TBD — owner approval | TBD — owner approval | Must be contextual and elapsed-time-aware |
| Ambiguity / low-confidence handling | TBD — owner approval | TBD — owner approval | TBD — owner approval | Follow invariant 10; profile may tune only bounded sensitivity |
| Emotional momentum / recovery | TBD — owner approval | TBD — owner approval | TBD — owner approval | Centralized, validated and documented |
| Expression / behavior hysteresis | TBD — owner approval | TBD — owner approval | TBD — owner approval | No abrupt switches from noisy evidence |

The profile schema must distinguish owner-approved values from system defaults and runtime state. Profiles may contain only stable character-specific response policy; transient emotions, relationships, memories and learned traits remain in each character's private runtime state. Any profile change requires an explicit owner-approved source and a versioned change record. Until these values are approved, KR-10 may build the typed profile contract and safe defaults, but must not claim that character differentiation is fully tuned.

**Preserve accepted task scope (KR-01–KR-09)**

KR-10–KR-13 must build on the existing KR-01–KR-09 contracts and implementations. Do not perform broad rewrites, renames, module reorganizations or stylistic refactors of those tasks merely for preference. Prefer narrow adapter/facade integration and additive, backward-compatible changes. Revisit an earlier implementation only when a concrete contradiction, correctness defect, unsafe ownership split or missing contract blocks the current task; document the exact evidence, affected API/state contract and smallest necessary correction in the handoff. Do not silently change previously accepted behavior or weaken existing safeguards. Owner-accepted-but-untested work remains unverified; preservation is not a claim that it is defect-free.

**Behavioral-naturalness acceptance scenarios — execute only when verification is reopened**

In addition to isolation, persistence/restart, invalid-input and parity coverage, the KR-10–KR-13 acceptance suite must include deterministic, timestamp-controlled scenarios proving:

- Ambiguous or low-confidence input does not cause a high-impact emotion, dominant-expression or behavior-policy flip; prior state is preserved or changes only within the documented low-confidence bound.
- A short absence produces no abandonment-like reaction; longer absence effects emerge gradually and vary only according to approved relationship/profile policy.
- Repeated small/noisy signals do not chatter across a dominant-expression or consequential behavior threshold; hysteresis stabilizes the output.
- Elapsed-time progression is continuous and bounded, including repeated advances and out-of-order timestamps; time cannot move the character's progression reference backward.
- Interleaved Kira/Ren/Mika events produce independent state, profile, relationship and memory outcomes.

These scenarios are acceptance criteria to author/preserve now, but **must not be run** while the owner's verification waiver is active. Record expected bounds and profile versions in fixtures; do not encode arbitrary personality assumptions as expected outcomes.


### 2B. KR-10 architecture preflight — single ownership and event contract

These safeguards consolidate the architecture review recommendations before KR-10. They complement invariants 9–17 and the owner/profile/preservation/behavioral guardrails in §2A; they do not change the KR-10 → KR-13 sequence.

**One canonical per-character aggregate**

- A single `CharacterState` owned by `CharacterRegistry` is the authoritative aggregate for that character's emotion engine, relationship, emotional memory, identity/self-model, introspection and adaptive learning.
- Do not maintain a second authoritative copy of any domain inside a PyO3 wrapper, facade, adapter or parallel map. In particular, resolve the current ownership overlap where `runtime::CharacterState` contains `LearningState` while `PySelfAwarenessRuntime` also keeps learning in a separate `HashMap<CharacterId, LearningState>`.
- KR-10–KR-13 must converge on one scoped mutation/read boundary. Adapters may cache immutable projections or persistence bytes only where explicitly justified; they must not independently mutate or become an alternative source of truth.
- Snapshot/restore must capture and validate the complete aggregate consistently. If adding learning to the aggregate snapshot requires a schema migration, version and migrate it explicitly; do not silently change the existing schema-v3 sidecar contract.
- Before changing accepted KR-01–KR-09 code, document the concrete ownership conflict, affected API/snapshot contract and smallest backward-compatible correction, following §2A's preservation rule.

**Canonical typed event envelope**

Every state-changing event entering the Rust runtime must carry, directly or through a validated enclosing context:

- `event_id`: stable unique identifier used for idempotency/deduplication;
- `character_id`: validated scope, never inferred from ambient/global state;
- `event_type`: typed event kind and typed payload (user signal, model proposal, reply, feedback, application event, absence/return, initiative or reset);
- `occurred_at`: explicit timestamp with documented monotonic/out-of-order handling;
- `confidence` / intensity: finite, range-validated values where applicable;
- `provenance` / source: distinguish direct user evidence, application observations and untrusted LLM proposals.

Rust must validate the event kind, payload vocabulary, numeric bounds, timestamp policy, character scope and duplicate ID before applying effects. LLM-produced content is only a proposal and must not supply trusted provenance or bypass validation. Duplicate delivery must not apply an effect twice. Rejected events must leave the aggregate unchanged and return a typed, diagnosable error.

**KR-12 emotional memory and relationship lifecycle**
- Emotional memory is part of the same `CharacterState` aggregate as emotion, relationship and learning; do not keep a second per-character memory owner in a PyO3 adapter or sidecar.
- `MemoryCreated`, `MemoryReinforced` and `MemoriesPruned` are scoped, timestamped, idempotent canonical events. Apply the event ledger, memory-store mutation and emotion progression against staged state, then commit atomically.
- Legacy Python memory migration must preserve provenance, counters, timestamps and ordering; every dropped or adjusted record is reported and prevents parity acceptance.
- Recall filters by kind-specific TTL without silently deleting stored data. Explicit pruning is destructive, scoped and must enter through the `MemoriesPruned` canonical event. Reset clears that character's emotional memory and learned feedback evidence together with its emotion/relationship state.
- User/reply/feedback/reset events update relationship state through the same engine transition boundary. Aggregate and transition mirrors must agree on relationship projection after every accepted event.
- Schema-v4 aggregate persistence includes emotional memories and learning within the unchanged schema-v3 nested character snapshot. Sidecars remain per-character, atomic, monotonic and diagnostic until KR-13.

**Natural behavior belongs to the Rust domain core**

- Implement the naturalness invariants (9–17) as deterministic, bounded Rust policy: confidence-scaled effects, gradual momentum/decay, contextual absence/return, hysteresis and character-approved profile parameters.
- Keep policy parameters centralized, validated and versioned; do not scatter thresholds or infer personality-specific values. Until owner-approved Kira/Ren/Mika profiles exist, use documented neutral/current-compatible defaults.
- Python transports raw input and renders returned state, but may not classify emotional intent, apply a semantic transition or choose the authoritative emotion/behavior/avatar expression.
- The behavioral acceptance scenarios in §2A remain mandatory when verification is reopened; this preflight does not authorize running tests during the current waiver.

**KR-10 entry checklist**

KR-10 implementation may begin with inventory/contracts and additive adapters, but must not claim migration completion until: (1) aggregate ownership is unambiguous, (2) the canonical event envelope and deduplication policy are defined, (3) profile/default provenance is explicit, and (4) live user/reply/event/absence/return/initiative/reset paths are routed through the same Rust transition boundary. Preserve the existing KR-10–KR-13 order and all current verification prohibitions.


## KR-12 live memory and relationship migration

The per-character `CharacterState` aggregate owns emotional memories alongside emotion/behavior, relationship, identity/self-model and learning. The unified `SelfAwarenessRuntime` exposes scoped memory creation, reinforcement, recall, loss-aware restore and serialization; PyO3 exposes only character-ID-bound JSON methods. Aggregate schema v4 continues to wrap the schema-v3 character snapshot and learning payload, so memory records remain part of the nested snapshot and survive restart with the same identity scope.

The Python adapter imports legacy memory records through `rust_memory_migration.py`, which preserves deterministic IDs and provenance and reports dropped/adjusted records rather than silently coercing them. In opt-in shadow mode, one aggregate facade is seeded from the same Python state as the KR-10 emotion mirror. Each canonical event is applied to both, and the aggregate emotion/relationship projection must match the narrow Rust mirror. Live memory create/reinforcement notifications emit typed `MemoryCreated`/`MemoryReinforced` envelopes to both Rust transition mirrors, keeping their event ledgers and progression clocks aligned; live recall is compared by ranked result order. Full collection restore is reserved for loss-aware legacy migration and reset. The aggregate sidecar is atomically persisted after successful parity. On restart, semantic comparison excludes only the aggregate's durable processed-event ledger because the narrow projection is rebuilt from Python; event IDs are UUID-backed to prevent collisions with that retained ledger. Any migration loss, scope violation or mismatch disables only the affected character.

Relationship lifecycle transitions are carried by the same canonical event stream: user signals, replies, feedback, elapsed-time recovery, absence/reunion, initiative, library/application events and reset. After first-access cutover, Rust is the sole production state and semantic-read authority. Python retains only filesystem orchestration for Rust snapshots; no Python emotion rollback target exists. Runtime parity remains unverified.

## Stage 2 — behavioral and data correctness source audit (2026-11-30)

The Rust behavior and data contracts now have source-level coverage for the requested Python parity surface:

- The native parity fixture and shadow harness cover the 16 classifier signals, batched/model-inferred signals, all reply emotion mappings, six immediate feedback categories, configured relationship deltas, gradual decay, energy recovery, and wait/reunion/long-absence boundaries.
- Character-owned emotional memory supports create, duplicate reinforcement, scoped restore, recall ranking, expiry, explicit prune and serialization. Ranking accounts for impact, recency, supported signal bonus and lexical overlap; Persian/Arabic normalization, synonym expansion and trigrams are included. The real PyO3 integration harness compares Python and Rust memory records, ordering and retention.
- Character-owned learning implements all six explicit feedback trait maps, the two-observation threshold, eight-hour category cooldown, profile-relative ±0.12 bounds, confidence floor, per-step cap, versioned history and rollback.
- Aggregate schema v4 preserves the v3 emotion snapshot while persisting learning. Regression coverage exercises v3 compatibility, full-domain restore into a fresh registry, corrupt nested emotion/memory payload rejection and no-partial-mutation behavior. The Python sidecar harness covers restart and corrupt-file refusal before overwrite.
- Canonical event coverage now includes classifier confidence scaling, hysteresis switching margin, momentum decay, profile-specific initiative and stale/non-finite timestamps.

**Verification status:** source audit and GitHub fetch-back only. No Rust/Python test, PyO3 parity, build, formatting or Clippy command was executed under the owner verification waiver. These cases are authored regression coverage, not runtime PASS; Rust cutover is source-implemented but not runtime-confirmed.

## Stage 3 — character isolation and concurrency source audit (2026-11-30)

The implementation now has explicit per-character synchronization and cleanup boundaries:

- Each character persistence path has its own re-entrant lock: runtime instances for the same file share that lock to serialize writes, while Kira, Ren and Mika paths use independent locks. State objects and relationship engines remain instance-local. The module-level legacy lock is retained only for the default Kira state path.
- `RustMoodShadowIntegration` validates canonical character IDs before creating per-character locks. Transition, observer, authority and rollback operations serialize on the matching character lock; unrelated characters retain independent locks.
- `RustAuthorityGate` synchronizes its enabled-character set. Authoritative mutation counters are updated while holding the corresponding integration character lock, including time-advancing semantic reads, trusted self-model writes, observer writes, memory writes and canonical event commits before durable save.
- A failed or disabled character mirror is discarded through a character-scoped cleanup path. Its emotion and aggregate mirrors and its runtime memory observers are removed without touching another character's maps or rollout flag.
- Reset is an atomic aggregate event for one character: emotion/relationship engine, learning evidence, emotional memories and self-model are staged and committed together. Character profile identity is retained; other registry entries are untouched.
- Aggregate snapshots and persistence retain the canonical `character_id` on profile, self-model, learning and every memory record. Rust APIs reject foreign scope on state, learning, self-model, memory and snapshot operations.

**Authored regression coverage:** concurrent Kira/Ren/Mika operations through one shared self-awareness registry cover distinct identity, emotion/relationship projection, memory, verified self-model evidence and learning baselines; Python runtime instances and integration locks are checked for independent state/locks; observer-disabled behavior and character-local reset/failure cleanup are covered. Existing tests also cover per-character parity failure, extension-creation failure, restart snapshots and stale-mirror recovery.

**Verification status:** source review and GitHub fetch-back only. The owner waiver remains active, so no Python/Rust tests, builds, concurrency runs, PyO3 checks or GitHub Actions have been executed. The authored coverage is not a passing isolation gate; Stage 3 runtime acceptance remains deferred.

## Stage 1 — production ownership boundary audit (2026-11-30)

The following matrix records the production boundary after owner-approved source cutover. Rust classifies raw inputs and owns deterministic state mutation and semantic projections; Python only transports inputs and renders output. Returning emotional authority to Python is prohibited; Rust failures remain fail-closed.

| Domain / operation | Input or mutation owner after cutover | Semantic read owner after cutover | Persistence owner after cutover | Rollback boundary |
|---|---|---|---|---|
| User signal classification | Python proposes typed signals; Rust validates and applies the canonical event | Rust projection | Rust aggregate sidecar | Python does not classify; Rust classifies and validates |
| Model-proposed signals | LLM proposes; Python transports; Rust validates and applies | Rust projection | Rust aggregate sidecar | LLM cannot write state |
| Reply, app/library event, initiative, absence/return, reset | Rust facade owns every deterministic transition | Rust projection | Rust aggregate sidecar | Full per-character checkpoint |
| Feedback and learning | Rust owns feedback effects, evidence counters, thresholds, cooldown and trait changes | Rust learning projection | Rust aggregate sidecar | Learning profile and full aggregate rollback |
| Relationship lifecycle | Rust aggregate owns all relationship changes and elapsed-time recovery | Rust projection | Rust aggregate sidecar | Full per-character checkpoint |
| Emotional memory create/reinforce/prune/recall | Rust aggregate owns memory lifecycle and typed provenance | Rust recall/projection | Rust aggregate sidecar | Full per-character checkpoint |
| Capability/limit evidence, errors, verified corrections, reflection | Rust self-model facade validates and owns character-scoped evidence | Rust self-model projection | Rust aggregate sidecar | Full per-character checkpoint |
| Prompt, mood and semantic avatar expression | Rust owns semantic state; Python only formats wording and renders | Rust projection | Rust aggregate sidecar | Python never owns the semantic projection |
| Native state snapshots and restore | Rust defines schemas and validates aggregate payloads; Python transports bytes | Rust projection | Rust aggregate sidecar; Python performs file I/O only | Latest-generation restart recovery |
| Rollback | Rust aggregate snapshot is restored through the Rust facade; Python only writes/reads the durable journal and disabled marker | Rust projection | Restored Rust aggregate sidecar + disabled marker | Character-local; disabled marker prevents automatic reactivation |

**Hard boundary:** production mood mutations and semantic reads use the Rust aggregate after first-access cutover; a Rust failure is never hidden by Python fallback. Rollback restores a character-scoped Rust aggregate through the PyO3 facade. Python only persists and reads the rollback journal, active marker and disabled marker; it cannot reconstruct or reactivate a Python emotion engine. On restart, the active marker requires the newest valid schema-v4 sidecar; native validation restores the complete aggregate and owner-approved authority resumes while the active marker remains. Explicit rollback writes a durable disabled marker, preventing automatic reactivation. These paths are authored but not runtime-verified.

## KR-13 owner-approved authority cutover (source implemented; runtime unverified)

Production reads can be projected from the Rust `CharacterState` aggregate through `production_snapshot`; the Mood facade routes current mood, avatar expression and prompt context through that projection only for an explicitly accepted character. Canonical mutations, feedback and high-signal memory events also have an aggregate-only path that skips the Python oracle once authority is accepted.

The verified activation path remains per-character and requires all six explicit gates: Windows native build, PyO3 import, full parity, persistence/restart, concurrency/isolation and character rollback. That path is process-local/default-off and remains blocked. Separately, the owner explicitly authorized an unverified source cutover: first mood access migrates each character and enables Rust without fabricating gate results. The Rust-only checkpoint path is exposed by RustSelfAwarenessShadow.capture_rollback_point and restore_snapshot_json; Python handles durable journal I/O and rejects rollback to a Python emotion runtime. Startup recovery restores the latest acknowledged aggregate and resumes owner-approved authority; explicit rollback writes a durable opt-out marker. These paths have not been runtime-verified. Rust failures after cutover propagate; Python fallback is not available.

## Native legacy-file import boundary (2026-11-30)

The first-access migration no longer parses or materializes legacy emotion JSON in Python. `kira/mood.py` exposes only the two per-character file paths and immutable profile/config inputs; the PyO3 bridge calls `legacy_import::convert_files`, which reads, validates, converts and imports both historical files inside Rust. Malformed or unreadable legacy files fail closed. Existing durable Rust aggregate snapshots take precedence and bypass legacy import entirely. Python retains only filesystem orchestration and durable aggregate-envelope I/O; it does not construct a Python emotion runtime or provide a Python rollback target.

The Rust importer now has authored regression cases for legacy-mood fallback, runtime-state precedence and malformed-file rejection. These tests have **not** been executed in this environment; Windows/PyO3 build and runtime acceptance remain unverified.


## Native character behavior decision boundary (2026-11-30)

`rust/emotional_engine/src/behavior.rs` now owns deterministic character delivery decisions: trait/emotion/behavior/memory/relationship scoring, serious-context detection, safety overrides, task/low-energy/tension adjustments, stable tie-breaking, compatible secondary tendencies and initiative normalization. The module receives a character-scoped Rust projection and does not maintain a second state store.

The PyO3 `SelfAwarenessRuntime.decide_behavior_json` method requires a registered `CharacterId`; the Python integration verifies that Rust authority is active for that same character and rejects mismatched scope. `kira/character/decision.py` now contains only behaviour-to-prompt wording and DTO formatting. `kira/mood.py` no longer catches decision errors to select a Python neutral fallback: after cutover, a native decision failure propagates.

The native implementation consumes the Rust projection's signed `emotion_momentum` map, falls back to emotion/secondary-emotion projections when momentum is absent, and reads interaction signal provenance from scoped emotional memories. Sensitive-term matching uses bounded phrases and Persian/Arabic orthographic normalization; it includes full-width ASCII normalization without adding a Cargo dependency.

Three Rust regression tests cover English/Persian sensitive-term boundaries, serious-context suppression of playful/flirty behavior, and deterministic output. **Tests, formatting, Clippy, PyO3 import and Windows runtime acceptance were not executed** under the active owner verification waiver. Source implementation is not a runtime PASS.


## Production integration and owner acceptance (2026-12-01)

The current production path is the owner-approved Rust source cutover, not the historical KR-09 diagnostic-shadow stage. First access performs per-character legacy import/recovery and activates the native aggregate under the owner's unverified-acceptance waiver. The waiver is not evidence that release gates passed.

- Startup/re-entry: the mood adapter checks the character's interrupted-authority marker and restores the newest valid acknowledged Rust generation before returning the character to production code.
- Mutation durability: canonical events are saved by the integration after native application; emotional-memory facade writes save their aggregate at the mutation boundary. Semantic snapshot reads save time-driven expiry/progression before returning.
- Shutdown: no single shutdown-only save is required for durability because accepted state changes are persisted as they occur. Application shutdown remains responsible for ordinary resource cleanup.
- Error handling: after cutover, native classification, decision, persistence, recovery and projection failures propagate. There is no Python emotional-engine fallback.
- Isolation: each operation, lock, aggregate, sidecar, recovery marker and rollback point is character-scoped. Kira, Ren and Mika share implementation, not mutable state.
- Presentation: Python may format prompt prose and render the Rust-selected avatar expression; it cannot select or mutate emotional state.

Runtime acceptance remains owner-managed. See [Python ↔ Rust bridge contract](PYTHON_BRIDGE.md) and [emotion source/acceptance matrix](PARITY_MATRIX.md). No build or test result is implied by this source audit.


## Long-term memory ownership and production integration

The long-term memory engine is a separate Rust/PyO3 domain, independent of the emotional-state engine. Its canonical crate is `rust/memory_engine` and its native module is `kira_memory_engine`.

- **Rust owns:** per-character SQLite storage and recovery, deterministic text processing/extraction, evidence validation and ingestion, retrieval/indexing/vector storage, prompt memory-block construction, summaries/consolidation, TTL/archive lifecycle and memory-window mutations.
- **Python owns only application integration:** `kira/services/memory_service.py` is the sole consumer-facing adapter; `kira/memory_migration.py` performs read-only legacy import; `kira/evidence_memory_embeddings.py` performs provider-only embedding calls; the model-writer prompt/call, chat-history access, route-specific prompt budget, style-probe flag and UI remain Python-owned.
- **Character isolation:** each `MemoryEngine` is bound to one validated `CharacterId` and one `memory_v2/<character_id>/memory.sqlite3` store. The adapter opens stores independently for Kira, Ren and Mika; it must not share engine handles or memory state across IDs.
- **Startup:** the Memory application service is registered by `register_application_modules()` through `ServiceModule` and injected through Bootstrap. Native engine construction is lazy per character; the first open validates and recovers the store and performs verified, read-only legacy import before it is cached.
- **Shutdown:** ModuleManager stops modules in reverse creation order, leaving Memory after its consumers. `MemoryServiceAdapter.stop()` prevents new background work, drains active observation/backfill/vector/provider workers within a bounded deadline, then calls the native `checkpoint_and_backup()` operation for every opened character. The Rust store truncates the WAL and creates a verified rotating online backup. A worker-drain timeout or backup failure is surfaced as a shutdown error; it is not reported as a successful checkpoint. The adapter releases engine handles during disposal.
- **Updater/package:** `update_kira.bat` marks all `rust/` changes and memory adapter/migration/embedding changes as requiring `scripts/build_rust_extension.bat`. The build script produces, installs and import-checks both independent PyO3 wheels, including `kira_memory_engine.MemoryEngine`; a native build/import failure aborts the update without a Python fallback.

The owner acceptance gates remain: Windows release build and import, frozen Python/Rust parity fixtures, concurrent Kira/Ren/Mika isolation, crash-injection and backup recovery, repeatable migration against real legacy data, and the synthetic 1k/10k/100k retrieval benchmark. Source integration is not runtime acceptance.
