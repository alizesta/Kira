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

## 2. Completed implementation tasks — 10

The ten original implementation tasks are closed as source-delivery milestones. This does **not** mean runtime/release gates passed; the remaining engineering and acceptance work is consolidated into the five stages below.

| Task | One-line result | Status |
|---|---|---|
| **1 — KR-01/02A** | Established the Rust engine foundation, typed character scope, pure transitions and thin PyO3 boundary. | DONE — source |
| **2 — KR-02B** | Implemented Python-mapped emotion transitions, signal handling, decay, relationship and absence behavior; parity evidence is authored. | DONE — source |
| **3 — KR-03** | Implemented character-scoped emotional memory, lifecycle, serialization, migration and live adapter mirroring. | DONE — source |
| **4 — KR-04** | Implemented schema-v4 aggregate snapshots, monotonic-time validation and atomic restore wiring. | DONE — source |
| **5 — KR-05/06** | Implemented scoped self-model/introspection contracts and the opt-in turn evidence, error and reflection observer. | DONE — base source |
| **6 — KR-07/08/09** | Unified learning ownership in CharacterState and connected aggregate persistence, facade and rollout scaffolding. | DONE — source |
| **7 — KR-10** | Routed canonical emotion inputs and transitions through the Rust shadow with confidence, deduplication and profile-aware initiative. | DONE — source |
| **8 — KR-11** | Routed typed feedback and confidence-aware adaptive learning through the per-character Rust aggregate. | DONE — source |
| **9 — KR-12** | Integrated emotional memory and relationship lifecycle with aggregate state, legacy migration and live typed events. | DONE — source |
| **10 — KR-13** | Added production read projection, per-character acceptance gates and guarded Rust-only mutation paths. | DONE — foundation |

## 3. Remaining roadmap — five stages

These stages supersede the old per-task open-implementation list. Complete them in order; keep Python authoritative until the final acceptance gates pass.

### Stage 1 — Close remaining implementation gaps
- [x] Added inferred capability/limit feeds for tool outcomes plus a separate trusted user-confirmation API for verified evidence and optional correction counting. Tool summaries cannot elevate their own trust level. — SOURCE COMPLETE; verification deferred.
- [x] Replaced observer access to private `_feedback_shadows` with a public, character-scoped integration/facade API. — SOURCE COMPLETE; verification deferred.
- [x] Added atomic dual-slot aggregate sidecars with primary-to-backup recovery and durable self-model observer saves. — SOURCE COMPLETE; verification deferred.
- [x] Added a durable pre-cutover checkpoint, loss report, full Rust aggregate restore and Python runtime reconciliation; authority can be disabled only after reconciliation succeeds. — SOURCE COMPLETE; verification deferred.
- [x] Audited all emotional mutations, semantic reads and persistence owners in the Stage 1 ownership matrix in `ARCHITECTURE.md`. — SOURCE COMPLETE; verification deferred.

**Stage 1 status:** all five implementation gaps have source-level implementations. No runtime/build/parity/Windows/PyO3 gate has been executed; Rust production authority remains disabled.

### Stage 2 — Behavioral and data correctness
- [ ] Compare Python and Rust behavior for signals, model proposals, replies, feedback, decay, relationship, absence and memory.
- [ ] Verify snapshot round-trips, legacy migration, restart recovery and corruption handling.
- [ ] Verify confidence, hysteresis, momentum, initiative and timestamp edge cases.

### Stage 3 — Character isolation and concurrency — [IN_PROGRESS] Agent: Hana
- [ ] Verify Kira, Ren and Mika under concurrent operations.
- [x] Static defect fixed: Reset event now clears self-model along with emotion, learning and emotional memory.
- [ ] Prove strict isolation of emotion, identity, relationship, memory, self-model and learning state.
- [ ] Verify failure and recovery for one character cannot mutate or disable another.

### Stage 4 — Native platform acceptance

**Preflight — Agent: Hana [PRE-FLIGHT COMPLETE; ACCEPTANCE BLOCKED]:** Confirmed the existing Windows build path (`scripts/build_rust_extension.bat`), Maturin/PyO3 package configuration, three required module exports and runtime smoke test. Added the reproducible command/environment/evidence runbook at `docs/STAGE4_ACCEPTANCE.md` and declared pytest in `requirements-dev.txt` for the observer acceptance suite. **No Stage 4 build, test, fmt, Clippy, import or parity command was executed.** Stage 3 remains `IN_PROGRESS`; the owner verification waiver still prohibits local execution; the available execution host is Linux x86_64 with Python 3.13.5 and no Rust toolchain, not the supported Windows/MSVC host. Stage 4 remains blocked and all acceptance checkboxes stay open.

- [ ] Build and import the supported Windows/Python PyO3 package.
- [ ] Run Rust formatting, compilation, unit/integration tests and Clippy.
- [ ] Run Python integration and full parity regression suites.
- [ ] Record exact commands, environments and results; do not infer PASS from source review.

### Stage 5 — Production authority cutover and release
- [ ] Satisfy all six KR-13 gates: Windows native build, PyO3 import, full parity, persistence restart, concurrency isolation and character rollback.
- [ ] Enable Rust authority independently per character only after explicit acceptance.
- [ ] Verify production mood/avatar/prompt reads and mutations use Rust without unsafe Python fallback.
- [ ] Verify rollback, restart and end-to-end behavior for Kira, Ren and Mika.
- [ ] Record final owner acceptance; keep authority disabled if any gate fails.

**Current truth:** The ten source-delivery milestones and all five Stage 1 source gaps are implemented. Stage 1 runtime verification is deferred under the owner waiver; Stages 2–5 remain acceptance/release work. Python remains authoritative; Rust production authority is **NOT ACCEPTED**.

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

### 2026-11-30 — Stage 3 — Agent: GPT-6 [IN_PROGRESS]
- **Static correction:** Reset event previously reset engine, learning and emotional memories but retained self-model capability/evidence/reflection data. Reset now stages and resets self-model for the same character ID, and commits all four aggregate domains together. Commit: `3d9c744ad5bd2466`.
- **Scope:** Static review and corrections for character-private state isolation, concurrent access, persistence namespace boundaries and per-character failure/rollback independence across Kira, Ren and Mika.
- **Acceptance:** Fix confirmed source defects and document remaining unverified runtime gates. No tests/builds or hosted Actions under owner waiver.
- **Status:** Claimed; source review in progress.



### 2026-11-30 — Stage 1 closure — Agent: Hana [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Added inferred capability/limit evidence feeds for tool outcomes and a separate trusted user-confirmation API for verified capability/limit evidence and optional correction counting; tool summaries cannot forge verification. Removed observer dependence on private facade storage; added durable primary/backup aggregate sidecars; added pre-cutover Python+Rust checkpoint and loss-aware full-character rollback with persisted Python reconciliation; documented the complete mutation/read/persistence ownership matrix.
- **Files:** `rust/ARCHITECTURE.md`, `kira/emotion/rust_self_model_observer.py`, `kira/emotion/rust_self_awareness_shadow.py`, `kira/emotion/rust_runtime_integration.py`, `kira/mood.py`, `tests/test_rust_self_model_observer.py`, `tests/test_rust_self_awareness_shadow.py`.
- **API:** `RustSelfAwarenessShadow.snapshot_json/restore_snapshot_json/replace_self_model_json/record_error_json/publish_reflection_json/record_user_confirmed_capability`; `RustMoodShadowIntegration.observe_self_model_turn/record_user_confirmed_capability/rollback_authoritative_character`; `mood.record_rust_user_confirmed_capability/rollback_rust_authority`.
- **Safety:** Authority activation remains hard-disabled. Cutover now requires a live Python runtime and a durable pre-cutover checkpoint; rollback restores both aggregate and Python state and verifies the Python file before authority is disabled. Verified capability status is not downgraded by weaker inferred observations.
- **Checks:** GitHub fetch-back and static source inspection only. **Not run:** tests, builds, fmt, Clippy, PyO3, parity, restart, Windows, concurrency or GitHub Actions under owner waiver.
- **Status:** Stage 1 source implementation complete; runtime behavior remains unverified. **Next:** Stage 2 behavioral/data correctness, followed by Stage 3–5 acceptance after the owner lifts the verification waiver.


### 2026-11-30 — Task 10 (KR-13) — Agent: GPT-6 [PARTIAL — CUTOVER LOCKED]
- **Result:** Added aggregate-only production snapshot projection for mood, avatar and prompt context; explicit per-character acceptance gates; Rust-only canonical event/feedback/memory paths behind authority mode. Python remains default. Activation is hard-blocked until restart recovery and full character rollback are implemented.
- **Files:** `rust_authority.py`, `rust_runtime_integration.py`, `rust_self_awareness_shadow.py`, `rust_shadow.py`, `mood.py`, authority/read-projection tests.
- **API:** `mood.set_rust_authority_enabled`, `mood.rust_authority_enabled`, `RustSelfAwarenessShadow.production_snapshot`, `RustMoodShadowIntegration.authoritative_snapshot`.
- **Safety:** Shadow rollout alone cannot activate authority. Rust read failures do not fall back to Python after acceptance; deactivation is blocked after Rust mutations until rollback reconciliation. Authority flags are process-local and default off after restart.
- **Checks:** GitHub fetch-back/static review only. **Not run:** tests, native build/import, full parity, restart, Windows/PyO3, concurrency or rollback gates under owner waiver.
- **Status:** PARTIAL — no production cutover enabled. **Next:** implement durable restart recovery and loss-aware full-state rollback, then execute all KR-13 gates after the owner lifts the verification waiver.

### 2026-11-30 — Task 5 (KR-05/06) — Agent: Claude 1 [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Finished-turn observation records tool evidence/errors, inferred capability estimates/limits and bounded reflections. Tool summaries are never trusted as user confirmation. A separate scoped facade API records verified capability/limit evidence and optionally increments verified-correction counts only after an explicit trusted user-confirmation call. Evidence retention protects capability/limit/reflection references; verified capability status is not downgraded by inferred observations. Observer access is routed through the public character-scoped integration/facade API.
- **Files:** `kira/emotion/rust_self_model_observer.py`, `kira/emotion/rust_self_awareness_shadow.py`, `kira/emotion/rust_runtime_integration.py`, `tests/test_rust_self_model_observer.py`.
- **API:** `observe_turn(facade, character_id, tools, hint, now)`, `RustMoodShadowIntegration.observe_self_model_turn(...)`, and scoped facade methods for snapshot, self-model replacement, errors, trusted verified capability evidence/corrections and reflection. Observer updates are transactional: a persistence failure restores the previous aggregate before returning an error.
- **Deps:** None. **Checks:** GitHub fetch-back and static source review only. **Not run:** tests, `py_compile`, native/PyO3 or runtime checks under owner waiver.
- **Status:** SOURCE COMPLETE; all requested self-model evidence feeds and public facade access are implemented. **Next:** execute observer, self-model validation, persistence/restart and PyO3 integration tests after waiver.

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
