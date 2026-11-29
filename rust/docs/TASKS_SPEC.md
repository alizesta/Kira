## 3B. KR-level Definition of Done (DoD) — traceability criteria for the 10 canonical tasks

A task is DONE only when its task-specific criteria below and the global verification gate in Section 5 are satisfied. Tests must exercise public contracts and failure/invalid-input paths, not only internal happy paths.

| Task | Objective acceptance criteria |
|---|---|
| KR-01 — Rust Foundation | Workspace passes `cargo check`; typed PyO3 boundary and documented build procedure exist; foundational contracts use a validated `character_id`; native build limitations are recorded rather than waived. |
| KR-02A — Modular Engine Decomposition | Domain transitions are PyO3-free and tested natively; existing Python-visible API, serialization and snapshots remain compatible; no domain module imports Python/PyO3. |
| KR-02B — Emotion Engine Parity | Supported Python signals, replies, feedback, energy, relationship and absence behavior match frozen fixtures; mismatch-free parity is demonstrated; validated emotion/signal outputs are consumable by Self-Awareness. |
| KR-03 — Emotional Memory | Every operation is character-scoped; create, provenance, reinforce, recall, expiry, capacity and serialization are tested; cross-character reads/writes are proven impossible through public APIs. |
| KR-04 — Self-State Model | Character-scoped state transitions and snapshots use explicit time; persistence round-trip and restart recovery preserve the complete supported state; interleaved characters remain isolated. |
| KR-05 — Identity & Self-Model | Stable identity, capabilities/limits and verified/inferred/unknown evidence are represented per character; tests prove unknown or inferred facts are never exposed as verified facts. |
| KR-06 — Introspection & Reflection | Reflection is bounded, evidence-linked, traceable and expiring; rate/recursion guards prevent unbounded loops; uncertainty and error edge cases are tested. |
| KR-07 — Adaptive Learning | Updates require a valid character scope and qualifying evidence; per-step delta caps, confidence/repetition thresholds and cooldown are explicit policy; profile snapshots support data-level rollback; tests prove bounds, isolation and rollback. Preserve the existing Python baseline until parity evidence authorizes policy changes. |
| KR-08 — Unified Self-Awareness | KR-02B–KR-07 modules are coordinated through one typed facade without duplicated domain rules; Python integration and persistence compatibility pass; shadow mode proves parity. Rust becomes authoritative only after parity, persistence, isolation, Windows/PyO3 and rollback gates are accepted. |
| KR-09 — Production Rollout | Supported Windows/PyO3 build and import pass; character isolation and persistence recovery pass; per-character feature flags, fallback and data/profile rollback are exercised and documented. |
| KR-10 — Rust-owned Emotion Inputs & Transitions | Live user/reply/event/absence paths submit validated typed inputs to Rust; Rust alone calculates deterministic emotion/behavior changes, energy and decay; fixtures match the frozen Python baseline; invalid/unknown inputs fail safely. |
| KR-11 — Rust-owned Feedback & Learning | Feedback classification/application and learning are Rust-owned and character-scoped; evidence thresholds, confidence, repetition, cooldown, delta caps and rollback are enforced; Python parity fixtures and isolation tests pass. |
| KR-12 — Rust-owned Memory & Relationship | All live memory and relationship operations use the character-scoped Rust aggregate; provenance, reinforcement, recall, expiry, capacity, drift and recovery are covered; legacy migration is loss-aware and restart-safe; Kira/Ren/Mika cannot read or mutate each other's private state. |
| KR-13 — Production Emotion Authority Cutover | All production state mutations and semantic reads route through Rust; persisted snapshots restore atomically; prompt and avatar projections match Rust state; per-character rollback works; full parity and Windows/PyO3 gates pass; duplicate Python emotion-domain rules are removed only after acceptance. |

**Character-scope invariant:** Every character-owned memory entry, state snapshot, reflection record, identity/self-model object and learned adjustment must carry a validated `character_id`. Storage and lookup keys must include the character scope (for example, `(character_id, record_id)`); APIs must not expose unscoped bulk mutation or retrieval. Application-owned shared user-evidence memory is explicitly outside this rule and must remain distinct from character-private data.

**Learning-safety invariant:** Learning policy must declare and test its maximum per-update delta, confidence/evidence threshold, repetition threshold and cooldown. Learned values remain within the approved baseline bounds. Rollback restores a prior versioned character learning profile without rolling back unrelated characters or requiring a whole application downgrade.


## 3D. Detailed implementation scope for canonical Tasks 7–10 (KR-10 through KR-13)

These four tasks are the remaining end-to-end migration of Kira/Ren/Mika's live emotional system to Rust. They are separate from the existing Rust domain-module implementation: code existing in Rust does not count as migrated until the real application call path uses it.

### KR-10 — Rust-owned emotion inputs and transitions
- Inventory every live input path: user message, model-inferred user state, assistant reply, library/application event, absence/return, initiative and reset.
- Keep LLM output as proposed typed evidence only; validate vocabulary, bounds, timestamp and character scope in Rust.
- Move semantic signal application, emotion/behavior impulses, energy cost/recovery, decay and transition ordering into Rust.
- Replace Python-first mutation followed by shadow comparison with Rust transition results in shadow mode; Python remains the comparison oracle until parity is accepted.
- Exit: all supported paths have frozen fixtures and mismatch-free public-contract parity; no production path can mutate Python-owned emotion state as the source of truth.

### KR-11 — Rust-owned feedback and adaptive learning
- Move feedback detection/application and its emotion/behavior effects to typed Rust events.
- Connect the existing Rust learning policy to live feedback with evidence provenance, confidence/repetition thresholds, cooldown, per-update delta limits and versioned profile rollback.
- Remove the current Python-feedback-then-Rust-reseed pattern only after parity is demonstrated.
- Exit: feedback and learning work for each character independently, survive snapshot/restart, reject invalid evidence and support character-local rollback.

### KR-12 — Rust-owned emotional memory and relationship lifecycle
- Connect live memory creation, provenance, reinforcement, recall, expiry, pruning and capacity enforcement to the Rust CharacterState.
- Route relationship changes, absence/return drift and recovery through the same per-character event lifecycle.
- Migrate existing Python records with explicit schema/version handling; reject malformed or cross-character records rather than silently coercing them.
- Exit: memory and relationship state are fully Rust-owned, scoped, persisted and restored; interleaved Kira/Ren/Mika activity proves isolation and no data loss.

### KR-13 — Production emotion authority cutover
- Replace Python runtime reads for current emotion/behavior, relationship, emotional memories, prompt context and semantic avatar-expression choice with validated Rust projections. UI rendering/animation mechanics may remain in Python.
- Route all production mutations through the Rust facade and one per-character runtime; remove shadow-only wiring and prevent silent fallback from concealing Rust failures once authority is accepted.
- Verify Windows native build/PyO3 import, complete parity, persistence/restart, concurrency/isolation, feature-flag activation and character-local rollback.
- Delete duplicate Python emotion-domain tables/rules only after all acceptance gates pass; retain thin adapters and presentation code.
- Exit: Rust is the sole authority for persistent emotional state and deterministic emotion rules across Kira, Ren and Mika.

**Sequencing and safety:** KR-10 → KR-11 → KR-12 → KR-13. The owner has temporarily waived all tests and verification, so agents must implement and review source carefully but must not run local tests/builds or GitHub Actions. This waiver does not establish parity or runtime readiness. Keep migration reversible and preserve legacy data. Do not silently switch authority: final cutover is an explicit KR-13 implementation step, while runtime correctness remains unverified until the owner later authorizes verification.

## Task-specific implementation scope (Tasks 7–10)

## 3D. Detailed implementation scope for canonical Tasks 7–10 (KR-10 through KR-13)

These four tasks are the remaining end-to-end migration of Kira/Ren/Mika's live emotional system to Rust. They are separate from the existing Rust domain-module implementation: code existing in Rust does not count as migrated until the real application call path uses it.

### KR-10 — Rust-owned emotion inputs and transitions
- Inventory every live input path: user message, model-inferred user state, assistant reply, library/application event, absence/return, initiative and reset.
- Keep LLM output as proposed typed evidence only; validate vocabulary, bounds, timestamp and character scope in Rust.
- Move semantic signal application, emotion/behavior impulses, energy cost/recovery, decay and transition ordering into Rust.
- Replace Python-first mutation followed by shadow comparison with Rust transition results in shadow mode; Python remains the comparison oracle until parity is accepted.
- Exit: all supported paths have frozen fixtures and mismatch-free public-contract parity; no production path can mutate Python-owned emotion state as the source of truth.

### KR-11 — Rust-owned feedback and adaptive learning
- Move feedback detection/application and its emotion/behavior effects to typed Rust events.
- Connect the existing Rust learning policy to live feedback with evidence provenance, confidence/repetition thresholds, cooldown, per-update delta limits and versioned profile rollback.
- Remove the current Python-feedback-then-Rust-reseed pattern only after parity is demonstrated.
- Exit: feedback and learning work for each character independently, survive snapshot/restart, reject invalid evidence and support character-local rollback.

### KR-12 — Rust-owned emotional memory and relationship lifecycle
- Connect live memory creation, provenance, reinforcement, recall, expiry, pruning and capacity enforcement to the Rust CharacterState.
- Route relationship changes, absence/return drift and recovery through the same per-character event lifecycle.
- Migrate existing Python records with explicit schema/version handling; reject malformed or cross-character records rather than silently coercing them.
- Exit: memory and relationship state are fully Rust-owned, scoped, persisted and restored; interleaved Kira/Ren/Mika activity proves isolation and no data loss.

### KR-13 — Production emotion authority cutover
- Replace Python runtime reads for current emotion/behavior, relationship, emotional memories, prompt context and semantic avatar-expression choice with validated Rust projections. UI rendering/animation mechanics may remain in Python.
- Route all production mutations through the Rust facade and one per-character runtime; remove shadow-only wiring and prevent silent fallback from concealing Rust failures once authority is accepted.
- Verify Windows native build/PyO3 import, complete parity, persistence/restart, concurrency/isolation, feature-flag activation and character-local rollback.
- Delete duplicate Python emotion-domain tables/rules only after all acceptance gates pass; retain thin adapters and presentation code.
- Exit: Rust is the sole authority for persistent emotional state and deterministic emotion rules across Kira, Ren and Mika.

**Sequencing and safety:** KR-10 → KR-11 → KR-12 → KR-13. The owner has temporarily waived all tests and verification, so agents must implement and review source carefully but must not run local tests/builds or GitHub Actions. This waiver does not establish parity or runtime readiness. Keep migration reversible and preserve legacy data. Do not silently switch authority: final cutover is an explicit KR-13 implementation step, while runtime correctness remains unverified until the owner later authorizes verification.
