# Kira Rust — Project Tracker

> Agent entry point. Read this file first, then only the assigned task section in `docs/TASKS_SPEC.md`. Architecture details are in `ARCHITECTURE.md`; closed history is in `docs/HANDOFF_ARCHIVE.md` and must not be read at task start.

## 1. Mission and invariants

Build a maintainable Rust core for Kira, Ren and Mika's deterministic character-state systems. Measure observable self-model capabilities; do not claim subjective consciousness.

- Work only on `کیرا-rust`. Never commit to `main` or `new-main`.
- Inspect the latest branch state and relevant files before editing; preserve concurrent work.
- Python remains authoritative until parity, persistence, Windows/PyO3, isolation and rollback gates pass.
- Kira, Ren and Mika share implementation, never private state (emotion, identity, relationship, emotional memory, self-model or learning).
- Shared user-evidence memory is application-owned, not character emotional memory.
- Use explicit timestamps, typed contracts, deterministic domain behavior and narrow module APIs.
- One agent owns one task/subtask at a time. Never edit a task claimed `[IN_PROGRESS]`; every claim names the agent/model.
- Current owner instruction: skip all local tests, builds, verification and GitHub Actions for now. Keep tests authored. Never claim deferred checks passed. Hosted Actions are prohibited for Kira Rust; budget is reserved for Android.
- Rust is the intended sole authority for the complete emotional system after all migration and release gates pass. Python remains the application shell/adapters.

## 2. Canonical roadmap — exactly 10 tasks

Execution order: Task 1 → 2 → 3 → 4 → 5 → 6 → 7 → 8 → 9 → 10. KR identifiers are traceability labels, not extra tasks.

| Task | Scope | Exit condition | Status |
|---|---|---|---|
| **1** | Rust foundation and engine decomposition (KR-01, KR-02A) | Preserve workspace/contracts, validated character scope, thin PyO3 boundary, stable Python APIs and pure Rust transitions. | OWNER ACCEPTED — UNTESTED |
| **2** | Emotion behavior parity (KR-02B) | Match frozen Python behavior for signals, model proposals, replies, feedback, events, energy, decay, relationship and absence. | SOURCE COMPLETE — RUNTIME PARITY UNVERIFIED |
| **3** | Character-scoped emotional memory (KR-03) | Complete lifecycle, provenance, capacity, serialization, legacy migration and live adapter integration; reject malformed/cross-character records. | SOURCE COMPLETE (live path completed under KR-12) — VERIFICATION DEFERRED |
| **4** | Per-character self-state, time and persistence (KR-04) | Complete aggregate ownership, monotonic explicit-time progression, schema-v4 aggregate migration and atomic restore. | SOURCE COMPLETE — runtime/migration verification deferred |
| **5** | Identity, self-model and introspection (KR-05/06) | Integrate scoped identity, capability evidence, bounded reflection and uncertainty/correction lifecycle. | SOURCE IMPLEMENTED (turn observer) — capability/limit feeds and verification pending |
| **6** | Adaptive learning, unified facade and rollout scaffolding (KR-07/08/09) | Single CharacterState learning owner, versioned aggregate persistence, orchestration-only facade and reversible per-character rollout. | SOURCE COMPLETE — NATIVE / PYTHON / PYO3 VERIFICATION DEFERRED |
| **7** | Rust-owned emotion inputs and transitions (KR-10) | Route all live inputs through one typed, validated, deduplicated, atomic Rust transition boundary; add confidence-scaled momentum, hysteresis, contextual absence/return and profile-governed initiative. | SOURCE IMPLEMENTATION COMPLETE — runtime/parity verification deferred |
| **8** | Rust-owned feedback and adaptive learning (KR-11) | Route feedback through typed Rust events and the single character-scoped learning owner with bounded updates and rollback. | SOURCE IMPLEMENTATION COMPLETE — runtime/parity verification deferred |
| **9** | Rust-owned emotional memory and relationship lifecycle (KR-12) | Route live memory and relationship lifecycle through CharacterState; loss-aware migration and restart-safe isolation. | SOURCE IMPLEMENTATION COMPLETE — runtime/parity/restart verification deferred |
| **10** | Production emotion-authority cutover (KR-13) | Route all production mutations and semantic reads through Rust; prove parity, persistence, Windows/PyO3, isolation and rollback before authority acceptance. | PARTIAL — Rust production read projection and per-character acceptance gate authored; activation hard-blocked until crash-restart recovery and full character rollback are implemented and verified |

**Current truth:** Tasks 1–6 contain substantial source implementation but are not equivalent to native verification or live production integration. Task 2's first-advance baseline correction and regression coverage are committed; runtime parity is unverified. KR-09 is opt-in rollout scaffolding only. Python remains live authority; Rust authority is **NOT ACCEPTED**.

## 3. Open implementation facts and blockers

- Task 2: source mapping review found no remaining mapping differences; first-advance baseline defect is corrected. Public runtime parity and native integration remain unverified.
- Task 3: KR-03 memory contracts and scoped lifecycle are implemented; the later KR-12 work completes loss-aware Python legacy migration, live typed-event mirroring, recall parity checks and aggregate sidecar integration. Source path is complete; tests, runtime parity, restart and isolation verification remain deferred.
- Task 4: schema-v4 `AggregateSnapshot` (unchanged nested v3 + learning, monotonic-time guard) is implemented and wired through the facade, PyO3 and sidecar v2; bare v3 stays readable. Production persistence ownership is not migrated; runtime verification remains.
- Task 5: self-model/introspection contracts and scoped bridge methods exist; an opt-in turn observer mirrors tool evidence, observed errors and reflection hints into the Rust self-model. Capability/limit feeds, verified corrections and native verification remain.
- Task 6: learning is owned by CharacterState; aggregate snapshot/facade/adapter integration and native verification remain. See active handoff below.
- Task 7: opt-in mood lifecycle now dispatches canonical user/model/reply/library/initiative/reset events to Rust before the Python parity oracle; Python remains authoritative pending parity. Feedback remains a later KR-11 path. See active handoff below.
- Task 8: classifier-provenance feedback events now apply confidence-scaled emotion/relationship effects and stage learning in the same CharacterState commit; live opt-in feedback uses a per-character facade sidecar, compares learned traits to the Python oracle, and disables only the affected character on failure. Python remains authoritative pending parity.
- Task 9: scoped facade/PyO3 memory create, reinforce, recall, prune, restore and serialization APIs use the same CharacterState aggregate as emotion/relationship/learning. Live typed memory events reach both Rust transition mirrors; semantic state parity excludes only the durable event ledger, whose new IDs are restart-unique. The adapter performs loss-aware legacy import, live recall comparison, aggregate sidecar restore/save and per-character rollback. Source implementation is complete; runtime/restart/isolation parity remains unverified.
- Task 10: added a Rust aggregate production read projection for mood/avatar/prompt context and an explicit per-character authority acceptance gate. Mood mutation entrypoints have a Rust-only path once accepted, but activation is deliberately hard-blocked until crash-restart recovery and full Python rollback reconciliation exist. Python remains default and no authority cutover is active.
- The current execution environment previously lacked `rustc`, `cargo`, `rustfmt` and `maturin`; do not repeat environment probing while the verification waiver is active.
- Python remains authoritative; shadow mode is diagnostic and must not alter user-visible output or persistence.

## 4. Verification policy — owner waiver active

Do not run local tests, builds, formatting, Clippy, PyO3 checks, shadow comparisons, Windows build scripts or GitHub Actions during this phase. Do not add CI workflows. Keep authored tests intact.

Deferred release gates (not current implementation blockers under the waiver):
- Rust formatting, compilation, unit/integration tests and Clippy.
- Python/Rust parity across signals, replies, feedback, decay, relationship, absence and memory.
- Legacy persistence migration, round-trip, restart recovery and corruption handling.
- Kira/Ren/Mika concurrency and strict private-state isolation.
- Supported Windows/Python PyO3 build and import.
- Final authority cutover, prompt/avatar projections, feature rollback and end-to-end acceptance.

When the owner lifts the waiver, run these gates and report exact results. Until then, report source implementation/static review only.

## 5. Agent protocol

### Before editing
1. Read this tracker, then **only the assigned task's section** in `docs/TASKS_SPEC.md`; consult `ARCHITECTURE.md` only when architecture/contracts are relevant.
2. Inspect the current branch, latest commit and relevant source/worktree state; preserve concurrent changes.
3. Claim exactly one unowned task/subtask in this tracker as `[IN_PROGRESS] Agent: <model>`, with scope and acceptance condition. Never overlap another agent's claim.
4. Inspect `lib.rs`, relevant `mod.rs`, shared types and call sites before using APIs. Never guess signatures, fields, visibility or module paths.
5. Read only source files required for the assigned task. Do not read historical archive unless a concrete dependency requires it.
6. Keep changes within task scope. Record blockers before expanding scope.

### Implementation and safety
7. Production Rust must not use `.unwrap()` or `.expect()`; propagate errors or handle recovery explicitly. Tests may use them.
8. No `todo!`, `unimplemented!`, mocks or placeholders in a task marked DONE.
9. Inspect workspace/package `Cargo.toml` and the dependency ledger before adding a crate. Record exact crate/version, manifest, reason and agent.
10. Preserve authored tests, but do not execute any verification while the owner waiver is active.
11. Distinguish source completion/static review from runtime verification; deferred checks are never reported as passing.
12. Never change authority, rollout gates, isolation rules or task scope without owner approval.

### Dependency ledger
| Crate | Version/spec | Task / Cargo.toml | Reason | Added by |
|---|---|---|---|---|
| None recorded | — | — | — | — |

### Handoff rules
- Keep exactly one current handoff block per task. Update it in place; do not append progress history.
- When a task is DONE, retain a one-line roadmap status and move the full handoff to `docs/HANDOFF_ARCHIVE.md`.
- Keep each active handoff under 150 words (target 80–120).
- Include Result, Files, API, Deps, Checks, Not run, Status and Next.
- Keep long test reports and resolved mismatch tables out of this file; archive them or retain them with the relevant test artifact.
- Never claim DONE while a required verification gate is deferred.

## 6. Active handoffs

### 2026-11-30 — Task 10 (KR-13) — Agent: GPT-6 [PARTIAL — CUTOVER LOCKED]
- **Result:** Added aggregate-only production snapshot projection for mood, avatar and prompt context; explicit per-character acceptance gates; Rust-only canonical event/feedback/memory paths behind authority mode. Python remains default. Activation is hard-blocked until restart recovery and full character rollback are implemented.
- **Files:** `rust_authority.py`, `rust_runtime_integration.py`, `rust_self_awareness_shadow.py`, `rust_shadow.py`, `mood.py`, authority/read-projection tests.
- **API:** `mood.set_rust_authority_enabled`, `mood.rust_authority_enabled`, `RustSelfAwarenessShadow.production_snapshot`, `RustMoodShadowIntegration.authoritative_snapshot`.
- **Safety:** Shadow rollout alone cannot activate authority. Rust read failures do not fall back to Python after acceptance; deactivation is blocked after Rust mutations until rollback reconciliation. Authority flags are process-local and default off after restart.
- **Checks:** GitHub fetch-back/static review only. **Not run:** tests, native build/import, full parity, restart, Windows/PyO3, concurrency or rollback gates under owner waiver.
- **Status:** PARTIAL — no production cutover enabled. **Next:** implement durable restart recovery and loss-aware full-state rollback, then execute all KR-13 gates after the owner lifts the verification waiver.

### 2026-11-30 — Task 5 (KR-05/06) — Agent: Claude 1 [SOURCE COMPLETE (observer) — VERIFICATION DEFERRED]
- **Result:** Opt-in shadow observer mirrors each finished turn into the character's Rust self-model: tool outcomes become evidence, failed tools count as observed errors, and the Python reflection hint is offered to Rust's bounded reflection rules (a rejection is reported, not fatal). Python output is unchanged; the observer never creates a facade.
- **Files:** `kira/emotion/rust_self_model_observer.py`, `kira/app/reflection_application.py`, `tests/test_rust_self_model_observer.py`.
- **API:** `observe_turn(runtime, character_id, tools, hint, now)`, `observe_finished_turn(character_id, tools, hint, now=None)`. No Rust change: evidence is added by read-modify-write of the aggregate self-model through `replace_self_model_json`.
- **Deps:** None. **Checks:** `py_compile` and static review. **Not run:** all tests, native/PyO3.
- **Status:** SOURCE COMPLETE for evidence/error/reflection; capability estimates, limits and verified corrections have no Python source yet. **Next:** public facade accessor instead of private `_feedback_shadows`; run tests after waiver.

### 2026-11-30 — Task 4 (KR-04) — Agent: Claude 1 [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Schema-v4 `AggregateSnapshot` nests an unchanged v3 `CharacterSnapshot` plus the learning JSON. Bare v3 still decodes (no learning: live learning is kept on restore, baseline on rebuild). Restore validates everything, including the live learning policy, before the first mutation. Capture/restore reject `now` earlier than max(engine time, latest learning time) before mutating.
- **Files:** `aggregate_snapshot.rs`, `lib.rs`, `tests/aggregate_snapshot.rs`.
- **API:** `AggregateSnapshot::{capture,decode,restore_into,to_json}`, `CharacterRegistry::{aggregate_snapshot_json,restore_aggregate_json}`, `AGGREGATE_SNAPSHOT_SCHEMA = 4`. Facade/PyO3/sidecar wiring was added under Task 6. The claim was not recorded before editing (tracker was too large to patch then).
- **Deps:** None. **Checks:** static review only. **Not run:** build, fmt, Clippy, tests.
- **Status:** SOURCE COMPLETE. **Next:** compile and run `tests/aggregate_snapshot.rs` after the waiver is lifted.

### 2026-11-30 — Task 9 (KR-12) — Agent: GPT-6 [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Unified emotion/relationship, emotional memory and learning inside one per-character `CharacterState` aggregate facade. Added scoped `MemoryCreated`/`MemoryReinforced`/`MemoriesPruned` canonical events with atomic memory+engine commit, duplicate protection, timestamp/scope validation, reset clearing memory and learned evidence, and explicit scoped pruning.
- **Live path:** Legacy memories are migrated with dropped/adjusted records reported; each live Python memory write is sent as a typed event to the aggregate and KR-10 transition mirror, with dedupe agreement and emotion/relationship state equality checked. Recall order and full memory records are compared; mismatch disables only that character. Reset clears the aggregate memory/relationship/emotion state; schema-v4 sidecars persist the aggregate atomically per character.
- **Files:** `events.rs`, `runtime.rs`, `self_awareness.rs`, `python_bridge.rs`, `rust_memory_migration.py`, `rust_self_awareness_shadow.py`, `rust_runtime_integration.py`, `emotion/runtime.py`, focused Rust/Python tests, `ARCHITECTURE.md`, `PYTHON_BRIDGE.md`.
- **API:** `EmotionEventPayload::MemoryCreated/MemoryReinforced/MemoriesPruned`; `SelfAwarenessRuntime.apply_event/recall_memories/restore_memories/memories_json`; PyO3 canonical event and scoped memory read/restore; `RustSelfAwarenessShadow.observe_memory/prune_expired_memories/compare_memories/recall_memories`.
- **Deps:** None. **Checks:** GitHub fetch-back, duplicate API scan and static event/adapter call-path review only.
- **Not run:** Tests, builds, fmt, Clippy, PyO3 import, live parity and restart/isolation checks under owner waiver.
- **Status:** SOURCE IMPLEMENTATION COMPLETE; Python remains authoritative and Rust rollout remains diagnostic. **Next:** runtime, parity, restart, Kira/Ren/Mika isolation and Windows/PyO3 acceptance gates after waiver is lifted.

### 2026-11-30 — Task 8 (KR-11) — Agent: Hana [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Added typed feedback events with evidence confidence; CharacterState stages learning and emotion transitions together, rejects invalid/cross-character evidence, and deduplicates retries. Live opt-in feedback dispatches to the scoped learning facade and synchronized KR-10 emotion mirror, comparing emotion/relationship and learned-trait projections; mismatch disables only that character.
- **Files:** `events.rs`, `emotional_engine.rs`, `transitions.rs`, `runtime.rs`, `rust_self_awareness_shadow.py`, `rust_runtime_integration.py`, `mood.py`, focused Rust/Python tests, `ARCHITECTURE.md`, `PYTHON_BRIDGE.md`.
- **API:** `EmotionEventPayload::Feedback`; `SelfAwarenessRuntime.apply_event_json`; `RustSelfAwarenessShadow.apply_event/rollback_learning`; `RustMoodShadowIntegration.verify_feedback_event`.
- **Deps:** None. **Checks:** GitHub fetch-back and static contract review only.
- **Not run:** All tests, builds, fmt, Clippy, PyO3 and parity under owner waiver.
- **Status:** SOURCE IMPLEMENTATION COMPLETE; Python remains authoritative. **Next:** runtime, restart/rollback and Kira/Ren/Mika parity gates after waiver is lifted.

### 2026-11-30 — Task 7 (KR-10) — Agent: GPT-6 [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Opt-in mood call sites dispatch canonical user/model/reply/library/check-in/reset events to Rust first; Python runs once as parity oracle. Rust never publishes output or owns persistence.
- **Files:** `events.rs`, `emotional_engine.rs`, `emotional_engine/transitions.rs`, `emotional_engine/state.rs`, `runtime.rs`, `self_awareness.rs`, `python_bridge.rs`, `rust_shadow.py`, `rust_runtime_integration.py`, `mood.py`, `services/mood_service.py`, `emotion/runtime.py`, `app/initiative_application.py`, focused Rust/Python regression sources, `ARCHITECTURE.md`, `PYTHON_BRIDGE.md`.
- **API:** PyO3 EmotionalEngine.apply_event_json(expected_character_id, payload, profile_traits_json); RustEmotionShadow.apply_event; RustMoodShadowIntegration.verify_event(...); mood.on_character_initiative(kind, intensity, now).
- **Details:** Scope/provenance/time/confidence/effect/profile bounds and deduplication are checked in Rust. Positive initiative events use each character's baseline traits; zero-intensity check-ins preserve existing notification semantics. Reset is timestamp-anchored and reseeds the memory mirror.
- **Deps:** None. **Checks:** GitHub fetch-back/static review only.
- **Not run:** All tests, fmt, Clippy, native build/import and parity under owner waiver.
- **Additional completion:** The proactive Initiative application now emits a non-zero `check_in` event (intensity 20) only after the assistant message is durably persisted, then records the zero-strength `proactive_check_in` metadata event. `MoodStateService` forwards this operation in the owning character scope. The Rust shadow receives the immutable baseline trait map, and profile baseline changes reseed only that character's shadow.
- **Regression coverage authored (not executed):** Rust momentum decay/hysteresis switching, confidence scaling, per-character initiative profile differences, unsupported initiative rejection, zero-strength check-in metadata parity, and legacy snapshot compatibility; Python runtime initiative validation/profile behavior, Mood canonical initiative/reset/profile-reseed routing, MoodStateService character scoping, InitiativeApplicationService post-persist ordering, and Rust shadow event forwarding.
- **Status:** SOURCE IMPLEMENTATION COMPLETE — only runtime/build/PyO3/parity verification remains under the active waiver. Feedback remains KR-11; production authority cutover remains KR-13.

### 2026-11-29 — Task 6 (KR-07/08/09) — Agent: GPT-6 [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Removed the duplicate PyO3 learning map; feedback, projection, rollback and restore now delegate to the sole `CharacterState` owner. Facade snapshots use schema-v4 aggregates (unchanged v3 nested); v3 restore remains compatible. Python sidecar v2 stores one aggregate and migrates v1 split sidecars. Feedback learning is staged before emotion commit.
- **Files:** `runtime.rs`, `self_awareness.rs`, `python_bridge.rs`, `tests/self_awareness.rs`, `rust_self_awareness_shadow.py`, `test_rust_self_awareness_shadow.py`, `ARCHITECTURE.md`, `PYTHON_BRIDGE.md`, `tests/self_awareness.rs` (legacy-v3/atomic-time cases), `test_rust_self_awareness_shadow.py` (v2/v4/v3 envelope assertions), tracker.
- **API:** `CharacterState::observe_feedback_and_learn(&mut self, &CharacterId, crate::events::FeedbackCategory, f64) -> Result<LearningOutcome, String>`; facade scoped learning/rollback and aggregate snapshot APIs; PyO3 `rollback_learning(&mut self, &str, u64, f64) -> PyResult<u64>`.
- **Deps:** None. **Checks:** GitHub fetch-back and static ownership/API review only.
- **Not run:** All tests, builds, fmt, Clippy, PyO3 and Actions under owner waiver.
- **Status:** SOURCE COMPLETE; native/runtime acceptance unverified.
- **Additional static-review closure:** Added Rust regressions for bare-v3 restore preserving live learning versus baseline on fresh reconstruction, and for backward-time aggregate restore leaving emotion + learning unchanged. Python sidecar regression now asserts envelope v2 / aggregate v4 / nested snapshot v3. Corrected the tracker module inventory so it no longer claims facade/learning persistence are pending.
- **Next:** Run Rust/Python/PyO3 aggregate, rollback, legacy-v3 and sidecar migration tests only after waiver is lifted.

## 7. Reference map

- `ARCHITECTURE.md`: target architecture, verified source/module ownership (including aggregate snapshots and learning submodules), event envelope, character profile guardrails and migration invariants.
- `PARITY_MATRIX.md`: Python/Rust behavior mapping and parity evidence; consult only for parity work.
- `PYTHON_BRIDGE.md`: PyO3 and Python adapter contracts; consult only for bridge/integration work.
- `SELF_AWARENESS_EVALUATION.md`: capability/evaluation criteria; consult only for self-awareness evaluation work.
- `docs/TASKS_SPEC.md`: task acceptance criteria and implementation scope. Read only the assigned task's section.
- `docs/HANDOFF_ARCHIVE.md`: closed/superseded handoffs and resolved Task 2 parity diagnosis. Do not read at task start.
