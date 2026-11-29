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
| **3** | Character-scoped emotional memory (KR-03) | Complete lifecycle, provenance, capacity, serialization, legacy migration and live adapter integration; reject malformed/cross-character records. | CODING COMPLETE — TESTS NOT RUN |
| **4** | Per-character self-state, time and persistence (KR-04) | Complete aggregate ownership, monotonic explicit-time progression, schema-v4 aggregate migration and atomic restore. | IMPLEMENTED — INTEGRATION / MIGRATION PENDING |
| **5** | Identity, self-model and introspection (KR-05/06) | Integrate scoped identity, capability evidence, bounded reflection and uncertainty/correction lifecycle. | IMPLEMENTED — INTEGRATION INCOMPLETE / UNVERIFIED |
| **6** | Adaptive learning, unified facade and rollout scaffolding (KR-07/08/09) | Single CharacterState learning owner, versioned aggregate persistence, orchestration-only facade and reversible per-character rollout. | SOURCE COMPLETE — NATIVE / PYTHON / PYO3 VERIFICATION DEFERRED |
| **7** | Rust-owned emotion inputs and transitions (KR-10) | Route all live inputs through one typed, validated, deduplicated, atomic Rust transition boundary; production routing remains gated by parity. | PARTIAL — production chat routing pending |
| **8** | Rust-owned feedback and adaptive learning (KR-11) | Route feedback through typed Rust events and the single character-scoped learning owner with bounded updates and rollback. | NOT STARTED |
| **9** | Rust-owned emotional memory and relationship lifecycle (KR-12) | Route live memory and relationship lifecycle through CharacterState; loss-aware migration and restart-safe isolation. | NOT STARTED |
| **10** | Production emotion-authority cutover (KR-13) | Route all production mutations and semantic reads through Rust; prove parity, persistence, Windows/PyO3, isolation and rollback before authority acceptance. | NOT STARTED |

**Current truth:** Tasks 1–6 contain substantial source implementation but are not equivalent to native verification or live production integration. Task 2's first-advance baseline correction and regression coverage are committed; runtime parity is unverified. KR-09 is opt-in rollout scaffolding only. Python remains live authority; Rust authority is **NOT ACCEPTED**.

## 3. Open implementation facts and blockers

- Task 2: source mapping review found no remaining mapping differences; first-advance baseline defect is corrected. Public runtime parity and native integration remain unverified.
- Task 3: Rust memory contracts exist; Python legacy migration and live adapter integration remain.
- Task 4: schema-v3 snapshots exist; learning must be included through explicit backward-compatible schema-v4 migration. Production persistence ownership is not migrated.
- Task 5: self-model/introspection contracts and scoped bridge methods exist; live application integration and native verification remain.
- Task 6: learning is owned by CharacterState; aggregate snapshot/facade/adapter integration and native verification remain. See active handoff below.
- Task 7: typed transition contract/facade adapter is partial; production chat routing remains pending. See active handoff below.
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

### 2026-11-30 — Task 7 (KR-10) — Agent: GPT-6 [PARTIAL]
- **Result:** Wired the opt-in production mood shadow call sites for classified user messages, model-inferred signals, assistant replies, emotion-library/application events and proactive check-in events through one canonical EmotionEvent envelope. Python still executes first and remains authoritative; Rust is used only for shadow comparison and cannot publish output.
- **Implementation:** Added PyO3 EmotionalEngine.apply_event_json(expected_character_id, payload), character binding in RustEmotionShadow, event construction in kira/mood.py, and strict allowlist filtering for event effects to match Python's ignored-unknown-key behavior. User-message events also reproduce absence/reunion effects from the Rust last-interaction clock.
- **Files:** emotional_engine.rs, events.rs, rust_shadow.py, rust_runtime_integration.py, rust_policy.py, mood.py, tests/test_rust_emotion_shadow.py, tests/test_rust_runtime_integration.py, PYTHON_BRIDGE.md, tracker.
- **Regression coverage authored:** Scoped event forwarding, duplicate delivery, cross-character rejection, and updated shadow factory contract. Existing parity/transition coverage remains in place.
- **Not routed through canonical event yet:** Explicit reset still reseeds the disposable Rust mirror from Python; feedback remains Python-owned and reseeds after applying feedback. Explicit absence/return are represented by the next user-message transition's elapsed-time/reunion handling rather than duplicate separate events.
- **Checks:** GitHub fetch-back/static API review only. **Not run:** Rust/Python tests, formatting, Clippy, PyO3 build/import or parity, per owner waiver.
- **Status:** PARTIAL — core live shadow event paths wired; reset/feedback lifecycle, initiative-specific profile behavior, profile momentum/hysteresis policy and all runtime verification remain.

### 2026-11-30 — Task 7 (KR-10) — Agent: GPT-6 [SUPERSEDED — SEE LATEST PARTIAL HANDOFF]
- **Scope:** Introduce the canonical character-scoped event envelope and validated Rust application boundary for user turns, model proposals, replies and application events. Preserve Python authority and the existing KR-01–KR-09 contracts; do not modify Claude 2's KR-07 learning policy or start KR-11–KR-13 work.
- **Acceptance:** Validate event ID, character scope, event type/payload, timestamp, confidence and provenance before mutation; deduplicate event delivery; reject invalid/out-of-order events atomically; expose the typed boundary through PyO3 and the opt-in shadow adapter.
- **Status:** IN_PROGRESS. Tests/builds/formatting/PyO3 checks remain prohibited by the active owner waiver.
- **Additional implementation (GPT-6):** Added exported typed EmotionEvent / EmotionEventPayload / EventProvenance contracts; validation now checks event identity/scope shape, provenance-to-payload match, confidence [0,1], supported signal/reply vocabulary, payload size, reply intensity [0,100], model weight [0,1], and allowlisted library-effect keys/magnitudes [-100,100]. Transition entry now rejects out-of-order timestamps before mutation. Added regression cases for malformed, unknown, out-of-range and stale inputs. Commits: 9c25e9a, 64fa107, 875fb0c, 475b922, 9041295, c312a77, 6ff903f.
- **Additional implementation (GPT-6):** Completed the dispatch path through EmotionalEngine → CharacterState → SelfAwarenessRuntime and both PyO3 facades; Python shadow adapter now forwards typed envelopes. The per-character last-256 event-ID ledger lives in serialized emotional state and survives aggregate snapshot/restore. User classifier, model, reply, library and initiative strengths use validated confidence; explicit absence/return/initiative/reset payloads are dispatched. Reset preserves the dedupe ledger. Added facade regressions for confidence scaling, duplicate delivery, cross-character ID isolation, aggregate restore, stale retry, absence/return and reset. Added Python adapter forwarding coverage.
- **Files:** events.rs, emotional_engine.rs, emotional_engine/state.rs, emotional_engine/transitions.rs, runtime.rs, self_awareness.rs, python_bridge.rs, lib.rs, tests/parity.rs, tests/self_awareness.rs, rust_self_awareness_shadow.py, test_rust_self_awareness_shadow.py, ARCHITECTURE.md, PYTHON_BRIDGE.md.
- **Remaining:** Initiative currently records a typed lifecycle event but does not yet apply character-specific initiative behavior. Momentum/hysteresis and owner-approved profile policy remain. Live application wiring remains a later integration gate; Python stays authoritative. Runtime/build verification is deferred by the active waiver.
- **Latest implementation commits:** fd62e1e, 0ffab9b, ed2c571, 957f687, d55d7fe, 8602a2d, 4fee164, c9f129b, 99c1b63, a6888c1, a153620, 6b47492, c999e55, 170e726, 594e3bc, 654a70f, 1498e72, 0134b23, bda0a77.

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

- `ARCHITECTURE.md`: target architecture, module ownership, event envelope, character profile guardrails and migration invariants.
- `docs/TASKS_SPEC.md`: task-specific DoD and implementation scope. Read only the assigned task's section.
- `docs/HANDOFF_ARCHIVE.md`: closed/superseded handoffs and resolved Task 2 parity diagnosis. Do not read at task start.
