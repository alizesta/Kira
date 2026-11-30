# Kira Rust — Project Tracker

> Agent entry point. Read this file first, then only the assigned task's section in `docs/TASKS_SPEC.md`. Architecture details are in `ARCHITECTURE.md`; closed history is in `docs/HANDOFF_ARCHIVE.md` and must not be read at task start.

## 1. Mission and invariants

Build a maintainable Rust core for Kira, Ren and Mika's deterministic character-state systems. Measure observable self-model capabilities; do not claim subjective consciousness.

- Work only on `کیرا-rust`. Never commit to `main` or `new-main`.
- Inspect the latest branch state and relevant files before editing; preserve concurrent work.
- Owner explicitly authorized unverified Rust production cutover; runtime verification remains pending. Python is now a migration/rollback projection, not a silent fallback.
- Kira, Ren and Mika share implementation, never private state (emotion, identity, relationship, emotional memory, self-model or learning).
- Shared user-evidence memory is application-owned, not character emotional memory.
- Use explicit timestamps, typed contracts, deterministic domain behavior and narrow module APIs.
- One agent owns one task/subtask at a time. Never edit a task claimed `[IN_PROGRESS]`; every claim names the agent/model.
- Current owner instruction: skip all local tests, builds, verification and GitHub Actions for now. Keep tests authored. Never claim deferred checks passed. Hosted Actions are prohibited for Kira Rust; budget is reserved for Android.
- Rust is the production authority on first access per character. The owner waived pre-cutover runtime acceptance; no test/build/parity/Windows/PyO3 result is claimed. Python remains the application shell and explicit rollback projection.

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
| **10 — KR-13** | Added production projections, owner-approved per-character cutover, restart resume, explicit rollback persistence and Python fail-fast guards. | DONE — source cutover |

## 3. Remaining roadmap — five stages

These stages supersede the old per-task open-implementation list. Source cutover is now implemented under the owner's explicit unverified-deployment approval; runtime acceptance remains deferred.

### Stage 1 — Close remaining implementation gaps
- [x] Added inferred capability/limit feeds for tool outcomes plus a separate trusted user-confirmation API for verified evidence and optional correction counting. Tool summaries cannot elevate their own trust level. — SOURCE COMPLETE; verification deferred.
- [x] Replaced observer access to private `_feedback_shadows` with a public, character-scoped integration/facade API. — SOURCE COMPLETE; verification deferred.
- [x] Added atomic dual-slot aggregate sidecars with primary-to-backup recovery and durable self-model observer saves. — SOURCE COMPLETE; verification deferred.
- [x] Added a durable pre-cutover checkpoint, loss report, full Rust aggregate restore and Python runtime reconciliation; authority can be disabled only after reconciliation succeeds. — SOURCE COMPLETE; verification deferred.
- [x] Audited all emotional mutations, semantic reads and persistence owners in the Stage 1 ownership matrix in `ARCHITECTURE.md`. — SOURCE COMPLETE; verification deferred.

**Stage 1 status:** all five implementation gaps have source-level implementations. Full-character rollback is present (durable journal, aggregate restore, Python reconciliation/read-back and recovery on failure). Startup recovery now restores the latest acknowledged aggregate and resumes owner-approved Rust authority while preserving the active marker; explicit rollback writes a persistent per-character disable marker so it cannot silently reactivate on restart. These paths are source-reviewed only. No runtime/build/parity/Windows/PyO3 gate has been executed; actual native activation remains unverified.

### Stage 2 — Behavioral and data correctness — [SOURCE COMPLETE; VERIFICATION DEFERRED] Agent: Hana
- [x] Completed the Python/Rust source parity audit for signals, model proposals, replies, feedback, decay, relationship, absence, memory and adaptive trait learning; added live PyO3 memory parity coverage.
- [x] Covered aggregate schema-v4 round-trips, schema-v3 compatibility, full-domain restart into a fresh registry, malformed nested state/memory rejection and atomic restore; added sidecar corruption/no-overwrite coverage.
- [x] Added native edge cases for classifier confidence, 8-point emotion hysteresis, momentum decay, profile-specific initiative, and stale/non-finite timestamps.

**Stage 2 status:** implementation and regression coverage are source-complete. No tests/build/parity checks were executed under the owner waiver; runtime behavior is **NOT YET VERIFIED**.

### Stage 3 — Character isolation and concurrency — [SOURCE COMPLETE; VERIFICATION DEFERRED] Agent: Hana
- [x] Added concurrent Kira/Ren/Mika shared-registry regression coverage across identity, emotion/relationship, memory, self-model and learning; Python runtime state and locks are character-local.
- [x] Fixed reset to clear self-model, emotion/relationship, learning evidence and emotional memory atomically for the target character while preserving its identity and all other characters.
- [x] Synchronized authority state and mutation accounting; all shadow/observer failure cleanup is serialized and scoped to the affected character.
- [x] Added coverage for independent character locks, isolated Python runtimes, per-character failure/recovery, disabled observer behavior and full-domain reset.

**Stage 3 status:** all identified source-level isolation/concurrency defects are addressed and regression coverage is authored. No concurrency or regression test was executed under the owner waiver; strict runtime isolation is **NOT YET VERIFIED**.

### Stage 4 — Native platform acceptance

**Preflight — Agent: Hana [PREFLIGHT HARDENED; ACCEPTANCE BLOCKED]:** Confirmed the Windows Maturin/PyO3 package configuration, three module exports and smoke-test API. Added `maturin>=1.7,<2` to the development requirements because the batch script invokes `python -m maturin`. Hardened the Windows script to fail early unless both MSVC `cl.exe` and `link.exe` are available. Hardened the smoke test to reject a same-named Python source module and require an actual native extension suffix before exercising transitions, event dispatch and snapshot round-trip. Updated `docs/STAGE4_ACCEPTANCE.md` to record these preconditions and evidence. **No Stage 4 build, test, fmt, Clippy, import or parity command was executed.** Stages 2 and 3 runtime parity/isolation remain unverified under the owner waiver; the available host is Linux x86_64 without Rust, not Windows/MSVC. Stage 4 remains blocked and all acceptance checkboxes stay open.

- [ ] Build and import the supported Windows/Python PyO3 package.
- [ ] Run Rust formatting, compilation, unit/integration tests and Clippy.
- [ ] Run Python integration and full parity regression suites.
- [ ] Record exact commands, environments and results; do not infer PASS from source review.

### Stage 5 — Production authority cutover and release

**Status — SOURCE CUTOVER IMPLEMENTED; RUNTIME ACCEPTANCE DEFERRED.** On 2026-11-30 the owner explicitly authorized deploying Rust authority before the outstanding runtime gates, with remaining failures to be found during live execution. The application now migrates each character on first mood access: it imports legacy emotion/relationship state, emotional memories, learned traits and feedback evidence into the Rust aggregate; captures a durable pre-cutover checkpoint; then activates Rust without inventing six-gate acceptance booleans. All normal mood mutations and semantic reads are routed through the Rust aggregate. Python runtime mutators/readers fail fast after cutover; Python remains only the migration and explicit rollback projection. Avatar semantics use Rust's dominant emotion; Python only applies freshness and rendering.

Every acknowledged Rust event, memory/self-model mutation and semantic read persists the aggregate. The active marker survives restart; startup validates and restores the latest aggregate, reconciles the Python projection, then resumes Rust authority. Explicit rollback writes a durable disable marker to prevent automatic reactivation. Missing/corrupt native state fails closed. These are source implementations only; no runtime/build/parity/Windows/PyO3 gate is claimed PASS.

- [x] Implement per-character owner-approved source cutover and persistent restart resume. — SOURCE COMPLETE; runtime verification deferred.
- [x] Route production mood mutations and semantic reads through Rust; block silent Python fallback. — SOURCE COMPLETE; runtime verification deferred.
- [x] Preserve explicit character-local rollback and prevent automatic reactivation after rollback. — SOURCE COMPLETE; runtime verification deferred.
- [ ] Verify Windows native build, PyO3 import, full parity, crash/restart, concurrency isolation and destructive rollback when verification is authorized.
- [ ] Record actual runtime results independently for Kira, Ren and Mika.

**Stage 5 runbook:** `docs/STAGE5_ACCEPTANCE.md` records the owner-approved unverified cutover and the still-pending acceptance evidence. The verified six-gate activation path remains blocked by `_authority_activation_supported = False`; the separate explicit owner override is the only source path used for this deployment. Never fabricate gate booleans.

**Current truth:** Stages 1–3 are source-complete; Stage 4 native acceptance is unverified. Stage 5 source cutover is implemented for Kira/Ren/Mika on first access. Rust is configured as production authority, but actual native runtime activation has not been observed in this session. Python is rollback-only after cutover.

## 4. Verification policy — owner waiver active

Do not run local tests, builds, formatting, Clippy, PyO3 checks, shadow comparisons, Windows build scripts or GitHub Actions during this phase. Do not add CI workflows. Keep authored tests intact.

Deferred release gates (not current implementation blockers under the waiver):
- Rust formatting, compilation, unit/integration tests and Clippy.
- Python/Rust parity across signals, replies, feedback, decay, relationship, absence, memory and learned-profile migration.
- Legacy persistence migration, round-trip, startup recovery-marker replay from the latest acknowledged aggregate, native aggregate restart and corruption handling.
- Kira/Ren/Mika concurrency and strict private-state isolation.
- Supported Windows/Python PyO3 build and import.
- Runtime confirmation of the already implemented authority cutover, prompt/avatar projections, explicit rollback and end-to-end behavior.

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
- Keep exactly one current handoff block per active stage. Update it in place; do not append progress history.
- When a stage is DONE, move its handoff to `docs/HANDOFF_ARCHIVE.md`.
- Keep each active handoff under 150 words (target 80–120).

## 6. Active handoffs

### 2026-11-30 — Stage 2 — Agent: Hana [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Audited Python/Rust behavior and closed the stale memory/learning parity rows; added real PyO3 memory create/reinforce/ordered-recall/expiry comparison; added native confidence, hysteresis, momentum, initiative and timestamp edge cases; added full aggregate restart and corrupt nested snapshot atomicity coverage plus sidecar corruption/no-overwrite coverage.
- **Files:** `rust/emotional_engine/tests/behavioral_edge_cases.rs`, `rust/emotional_engine/tests/memory_contracts.rs`, `rust/emotional_engine/tests/aggregate_snapshot.rs`, `tests/test_rust_emotion_shadow_integration.py`, `rust/ARCHITECTURE.md`, `rust/PARITY_MATRIX.md`, `rust/PROJECT_TRACKER.md`.
- **Coverage:** Native parity and memory contracts; real Python/PyO3 memory comparison; schema-v4 aggregate restart of emotion/memory/self-model/learning; v3 compatibility; corrupt nested payload rejection without partial restore.
- **Checks:** GitHub fetch-back and static source review only. **Not run:** Cargo/Python tests, PyO3 integration, parity, build, fmt, Clippy, Windows or GitHub Actions under owner waiver.
- **Status:** SOURCE COMPLETE; runtime parity and persistence acceptance remain unverified. **Next:** Lift the owner waiver for Stage 2 runtime acceptance before Stage 4 release gates.

### 2026-11-30 — Stage 3 — Agent: Hana [SOURCE COMPLETE — VERIFICATION DEFERRED]
- **Result:** Fixed shared Python runtime locks; synchronized the authority gate and per-character mutation accounting; serialized memory/authority writes; made mirror/observer cleanup character-local and atomic; reset clears emotion/relationship, learning evidence, memories and self-model together while preserving identity and other registry entries.
- **Files:** `kira/emotion/runtime.py`, `kira/emotion/rust_authority.py`, `kira/emotion/rust_runtime_integration.py`, `rust/emotional_engine/src/runtime.rs`, `tests/test_rust_runtime_integration.py`, `tests/test_rust_emotion_shadow_integration.py`, `rust/ARCHITECTURE.md`.
- **API:** Per-instance `EmotionalRuntime._lock`; validated `RustMoodShadowIntegration._lock_for`; synchronized `RustAuthorityGate`; scoped `_discard_character_shadows`.
- **Coverage:** Added concurrent shared-registry Kira/Ren/Mika checks for identity, emotion/relationship, memory, verified self-model evidence and learning; Python runtime isolation; reset preservation; disabled observer and per-character failure/recovery cases.
- **Checks:** GitHub fetch-back and static source review only. **Not run:** Python/Rust tests, concurrency execution, build, fmt, Clippy, PyO3, Windows or GitHub Actions under owner waiver.
- **Status:** SOURCE COMPLETE; runtime isolation gate remains unverified. **Next:** Reopen Stage 2–5 runtime acceptance when the owner lifts the verification waiver.

### 2026-11-30 — Stage 4 — Agent: Hana [PREFLIGHT HARDENED — ACCEPTANCE BLOCKED]
- **Result:** Added the missing Maturin dev dependency; Windows build script now preflights both MSVC compiler/linker; smoke test requires a true native extension suffix and exercises transitions, event dispatch and snapshot round-trip. Runbook records the exact toolchain prerequisites and native-module evidence.
- **Files:** `requirements-dev.txt`, `scripts/build_rust_extension.bat`, `scripts/smoke_test_rust_extension.py`, `rust/docs/STAGE4_ACCEPTANCE.md`, `rust/PROJECT_TRACKER.md`.
- **Checks:** GitHub fetch-back and static source review only. No build, import, test, fmt, Clippy, parity or GitHub Actions run.
- **Blockers:** Owner verification waiver; Stage 2 runtime parity and Stage 3 runtime isolation gates; supported Windows/MSVC host required.
- **Next:** After owner lifts waiver and accepts Stages 2–3, execute the exact Windows acceptance runbook and record real evidence. No PASS is claimed.

### 2026-11-30 — Stage 5 — Agent: Hana [RUST AUTHORITY CUTOVER — SOURCE REVIEW ONLY]
- **Result:** Removed the Python EmotionEngine/EmotionDirector from the active GUI path; added RustEmotionDirector to read the Rust aggregate and project avatar face/pose output. Removed Python keyword emotion fallback. Moved user-state and explicit-feedback classification into the Rust crate/PyO3 bridge. Rewrote mood mutations and semantic reads to use Rust only; Python fallback and application rollback to Python are disabled.
- **Files:** `kira/emotion/rust_director.py`, `kira/emotion/parser.py`, `kira/emotion/rust_runtime_integration.py`, `kira/emotion/rust_self_awareness_shadow.py`, `kira/mood.py`, `kira/character/learning.py` (removed), `kira/ui/main_window_composition.py`, `kira/ui/main_window_runtime.py`, `rust/emotional_engine/src/classifier.rs`, `rust/emotional_engine/src/python_bridge.rs`.
- **Remaining boundary:** `kira/emotion/runtime.py` is now lazy-loaded only when a character has no recoverable Rust authority and needs first-time legacy import/cutover; the importer object is discarded after successful Rust activation. Restart recovery does not construct or project through Python. The first-time importer/cutover and dormant Python rollback-journal code still need removal before deleting the legacy runtime module.
- **Recovery follow-up:** Restart recovery now validates the per-character active marker and schema-v4 Rust sidecar, restores the aggregate through the native validator, and resumes authority without reading the rollback journal or constructing/reconciling a Python runtime projection. Static fetch-back only; native recovery remains unverified. The runtime is no longer eagerly constructed at module import; it is loaded only for first-time legacy import and discarded from the active cache after Rust cutover.
- **Checks:** GitHub fetch-back and static inspection only. No Python/Rust tests, build, import, parity, formatting, Clippy, Windows/PyO3 or GitHub Actions run under the owner waiver.
- **Status:** Source changes are on `new-main`; native compile/runtime behavior is NOT VERIFIED.

## 7. Reference map

- `ARCHITECTURE.md`: target architecture, verified source/module ownership (including aggregate snapshots and learning submodules), event envelope, character profile guardrails and migration invariants.
- `PARITY_MATRIX.md`: Python/Rust behavior mapping and parity evidence; consult only for parity work.
- `PYTHON_BRIDGE.md`: PyO3 and Python adapter contracts; consult only for bridge/integration work.
- `SELF_AWARENESS_EVALUATION.md`: capability/evaluation criteria; consult only for self-awareness evaluation work.
- `docs/TASKS_SPEC.md`: task acceptance criteria and implementation scope. Read only the assigned task's section.
- `docs/HANDOFF_ARCHIVE.md`: closed/superseded handoffs and resolved Task 2 parity diagnosis. Do not read at task start.
