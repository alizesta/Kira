# Kira Rust — Project Charter, Progress & Agent Handoff Log

> **Single source of truth:** Every coding agent working on Kira Rust MUST read and update this file. Keep the history; append handoff entries instead of deleting previous results.

## 1. Why this project exists

Kira Rust exists to migrate Kira's deterministic character-state systems from Python to a reliable, testable Rust core while preserving current behavior.

The goals are to:
- Build a maintainable Rust foundation for emotional state, behavior, relationships, emotional memory, identity and bounded introspection.
- Keep Kira, Ren and Mika isolated from one another while sharing the same engine implementation.
- Improve determinism, performance, type safety and testability without changing the user-visible personality unexpectedly.
- Establish evidence-based self-model capabilities: accurate state reporting, known limitations, traceable memories, error detection and bounded self-correction.
- Keep Python as the application/composition layer and authoritative fallback until parity, persistence, Windows packaging and rollout gates are proven.

**Important boundary:** This project measures observable engineering capabilities. It does not claim that software has subjective feelings or consciousness. The Rust engine models emotional state computationally.

## 2. Non-negotiable engineering rules

1. Work only on branch `کیرا-rust` unless the project owner explicitly changes the target.
2. Never commit directly to `main` or `new-main`; do not merge or rebase shared branches without explicit approval.
3. Before editing, inspect the current branch, latest commit, working-tree changes and the exact files involved. Preserve other agents' work.
4. Read this tracker and the relevant architecture/parity documents before choosing work.
5. Python remains authoritative. Do not activate Rust in the application or remove/replace Python behavior before acceptance gates pass.
6. Do not use stubs, silent fallbacks, skipped tests or hard-coded values to disguise missing behavior. Record genuine limitations.
7. Use deterministic clocks/timestamps in tests; do not rely on sleeps or wall-clock timing.
8. Preserve per-character isolation: Kira, Ren and Mika must never share private emotional state, relationship state or emotional memories.
9. Shared user evidence memory is a separate application-owned domain; do not merge it with character-owned emotional memory.
10. Run relevant formatting, compilation, tests and parity checks locally when the environment supports them. If a toolchain or environment is missing, report that explicitly; never mark an unexecuted check as passing.
11. **GitHub Actions are explicitly excluded from the project's progress and acceptance workflow.** Do not trigger, wait for, or require GitHub Actions results to continue. Use local tests and checks instead; record any unavailable local toolchain honestly. This does not remove the requirement to run relevant local checks when supported.
12. Keep changes scoped to the selected task. Do not start another task unless the owner or the handoff explicitly authorizes it.
13. Update this file at task start and task completion. A task is not complete until its result and verification status are recorded here.

## 3. Mandatory agent work protocol

### Before starting any work
Every agent MUST:
1. Read this entire file and inspect the latest repository state.
2. Select exactly one task (or one explicitly identified subtask).
3. Add a new entry under **Agent Work Log**, setting status to `IN_PROGRESS`, before changing code.
4. State the task ID, exact scope, intended files/modules, and acceptance criteria.
5. Check the previous agent's handoff and avoid repeating or overwriting completed work.

If the selected task is already owned and marked `IN_PROGRESS`, do not work on it concurrently. Select another unblocked task or report the blocker.

### At the end of the task
The same agent MUST update its work-log entry with:
- Actual files and behavior changed.
- Implementation details and important decisions.
- Tests/checks actually executed, with exact commands and outcomes.
- Checks not run and the concrete reason.
- Known gaps, risks and follow-up work.
- Final status: `DONE`, `PARTIAL`, `BLOCKED` or `FAILED`.
- A concise handoff telling the next agent exactly what to inspect/do next.

Never write `DONE` if compilation, tests or required acceptance evidence are missing. Use `PARTIAL` where code exists but verification is incomplete.

### Agent handoff rule
The next agent MUST read the previous entry, verify the repository state independently, then add its own task-selection entry before editing. The tracker is a handoff record, not a substitute for source-code inspection.

## 4. Roadmap and current progress

Percentages below are **rough implementation estimates**, not test pass rates or production readiness. A task can contain implemented code and still remain unaccepted until its verification gates pass.

| ID | Task | Scope / completion criteria | Status | Est. |
|---|---|---|---|---:|
| KR-01 | Rust Foundation & Contracts | Workspace/crate, module boundaries, PyO3 bridge contract, architecture, isolation invariants, parity matrix and evaluation rubric. Build and packaging gates must still be verified. | PARTIAL — foundation files exist; native verification pending | 70% |
| KR-02 | Deterministic Emotional Engine | Port emotion/behavior state, all user signals, reply carry-over, decay, energy, feedback effects and relationship transitions with Python parity fixtures. | IN_PROGRESS — configurable timing/energy policy and batched user-message semantics implemented; source tests authored but not executed; away/memory/event and full parity coverage remain | 40% |
| KR-03 | Emotional Memory | Implement character-scoped emotional memories: creation, provenance, reinforcement, recall, expiry, capacity limits, serialization and isolation. | NOT_STARTED — contract/data types only | 0% |
| KR-04 | Self-State Model | Implement reliable per-character current-state model, energy/behavior/state snapshots, time progression, away-time behavior and persistence-safe projections. | NOT_STARTED | 0% |
| KR-05 | Self-Model & Identity | Implement stable character identity, capability/limitation awareness, evidence states (verified/inferred/unknown) and separation of identity from transient mood. | NOT_STARTED — initial identity contract exists | 0% |
| KR-06 | Introspection & Reflection | Implement bounded, evidence-linked reflection for errors, contradictions, failed tools and uncertainty; enforce TTL/rate limits and no hidden chain-of-thought storage. | NOT_STARTED — initial contract exists | 0% |
| KR-07 | Adaptive Learning | Implement explicit-feedback trait learning, thresholds, cooldowns, bounded deltas, correction provenance and resistance to noisy/repeated feedback. | NOT_STARTED | 0% |
| KR-08 | Unified Self-Awareness & Production Rollout | Integrate the modules, Python adapter, persistence compatibility, shadow mode, parity evaluation, Windows packaging, per-character rollout and rollback. | NOT_STARTED | 0% |

### Progress snapshot

- Roadmap tasks: **8**
- Fully accepted tasks: **0**
- In progress: **1** (KR-02)
- Partial foundation: **1** (KR-01)
- Not started: **6**
- Overall implementation estimate: **about 14%** (simple average of the eight rough task estimates: (70% + 40%) / 8; not a quality score).
- Production readiness: **NOT ACCEPTED**. Python remains authoritative.

## 5. Known implementation state at tracker creation

The following is the handoff baseline, not a claim that the Rust crate has compiled:

### Present in the branch
- Workspace and `emotional_engine` crate.
- Typed identity, event, memory, relationship, introspection and runtime modules.
- Per-character runtime registry contract.
- PyO3 bridge/build documentation and migration/rollback contract.
- Architecture, parity matrix and self-awareness evaluation rubric.
- Initial Rust implementation for user signal effects, reply emotion carry-over, emotion/behavior decay, feedback effects and relationship integration.
- Runtime policy configuration now supports emotion/behavior half-lives, energy recovery, per-user-message and per-reply energy costs, and relationship tension recovery/day; defaults retain the Python constants.
- `observe_user_message` accepts a complete signal list, de-duplicates it, validates before mutation, applies one energy charge and one relationship message count, and preserves `observe_signal` as a single-signal wrapper.
- `from_json_with_config` restores state while retaining the active runtime policy.
- Rust unit tests have been authored for representative signal, reply, decay, feedback and isolation behavior, plus configured-policy/batched-message and invalid-input cases.

### Known gaps / unverified items
- Rust compilation, formatting, Clippy and tests have **not** been executed in the current environment because `cargo` and `rustc` are unavailable. The exact local Cargo commands were attempted and each exited 127 with `cargo: command not found`. GitHub Actions are intentionally excluded by owner decision and were not used.
- Windows PyO3 build/import and Python round-trip are unverified.
- KR-02 still needs executed local tests, a complete 16-signal multi-signal fixture matrix, away-time behavior, emotional-memory/event lifecycle, feedback learning/cooldown, configurable relationship-delta parity and timestamp/rounding edge cases.
- The Python adapter remains unimplemented. It must map `library.rules["emotional_runtime"]` into `with_config`, restore with `from_json_with_config`, call `observe_user_message` once per user message, and advance relationship tension with `advance_relationship(elapsed_seconds)`.
- Emotional-memory lifecycle, complete persistence compatibility, Python adapter, shadow mode and production rollout remain incomplete.
- No production Rust authority switch is permitted until all required gates pass.

## 6. Global acceptance gates

The project is not production-ready until all applicable gates below have objective evidence:

- [ ] `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`
- [ ] `cargo test --manifest-path rust/Cargo.toml --workspace`
- [ ] `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`
- [ ] Python-vs-Rust parity fixtures cover every supported signal, reply, feedback, decay, relationship, memory and away-time rule.
- [ ] Persistence schema migration and round-trip/recovery tests pass without deleting legacy Python data.
- [ ] Kira/Ren/Mika interleaving, restart and persistence tests prove strict isolation.
- [ ] PyO3 builds and imports on the supported Windows/Python environment.
- [ ] Shadow mode compares Rust and Python on the same events without allowing Rust to affect user-visible output.
- [ ] Per-character feature flag, fallback and rollback are verified.
- [ ] Evaluation scores are backed by reproducible tests; no score is inferred from code presence or model self-report.

If a command cannot run, leave its checkbox unchecked and document the environment limitation in the current agent log.

**CI policy:** GitHub Actions / hosted CI runs are intentionally not used as a gate for this project. Agents must not wait for Actions results; perform and report local validation directly.

## 7. Agent Work Log

Append new entries at the top of this section. Do not erase or rewrite previous agents' completed history.

#### 2026-11-29 — Coding agent — KR-02 (away-time transitions and bounded event history)
- **Selection:** Continue the existing KR-02 handoff. The prior task is marked PARTIAL and no other task is owned. Cargo/rustc were checked locally and are absent, so record the toolchain blocker and continue with a source-scoped parity implementation rather than waiting on hosted CI.
- **Status at start:** IN_PROGRESS
- **Scope:** Port the Python emotional runtime's deterministic absence ladder into the Rust engine: 45-minute waiting/bored effect, 6-hour reunion/affectionate+lonely+clingy effects, 24-hour nostalgic effect. Add per-engine last-interaction timestamp, last user signal snapshot and bounded recent event history for user/reunion events. Preserve the existing Python-compatible defaults and persist these fields in Rust JSON state with defaults for older schema-1 payloads. Do not implement emotional-memory lifecycle, trait learning, generic event reaction rules, Python production adapter or rollout in this subtask.
- **Files/modules expected:** `rust/emotional_engine/src/emotional_engine.rs`, `rust/PARITY_MATRIX.md`, `rust/PYTHON_BRIDGE.md`, and this tracker.
- **Acceptance criteria:** deterministic exact-boundary tests for wait/away/very-long-away thresholds; no away effect on the first interaction; correct emotion/behavior impulses and event names/details; event history respects configurable 1..80 cap and snapshots expose only the latest 12; old serialized payloads without new fields still deserialize; tests use injected timestamps only.
- **Repository baseline:** Branch `کیرا-rust`, starting commit `7ba5bfe3f162c3dfe3d66db1fecadd746fd55154`; 66 commits ahead and 0 behind `new-main`. Previous task entry is PARTIAL. No concurrent IN_PROGRESS entry and no branch changes made before this start record.
- **Work performed:** Re-read the complete tracker, previous handoff, parity matrix, bridge contract, Rust engine/runtime modules and Python `EmotionalRuntime`. Verified exact Python absence thresholds/effects and event behavior. Checked local toolchain availability: `cargo` and `rustc` are not installed; no source validation is claimed yet.
- **Files changed:** `rust/PROJECT_TRACKER.md` (this task-start entry only).
- **Tests/checks executed:** Verified branch head and compared against `new-main`; inspected Python source and existing Rust APIs. Toolchain probes: `command -v cargo`, `command -v rustc`, `cargo --version`, and `rustc --version` confirmed both tools missing.
- **Not executed:** Cargo formatting/build/test/Clippy because both `cargo` and `rustc` are unavailable locally. GitHub Actions remain explicitly excluded.
- **Known gaps/risks:** The Python source event list supports generic trigger events and memory lifecycle beyond the planned user/reunion records; those remain out of scope. Rust code must remain unaccepted until local compilation and tests run in an environment with Rust 1.85+.
- **Final status:** IN_PROGRESS
- **Next-agent handoff:** This entry will be completed after the source and documentation updates. Continue KR-02 only; do not activate Rust or start KR-03.


#### 2026-11-29 — Coding agent — KR-02 (configured runtime policy and batched user signals)
- **Selection:** Continue KR-02, the only active implementation task and the explicit previous-agent handoff. The highest-value bounded parity gap is configurable runtime timing/energy policy plus the Python user-message contract for processing multiple classified signals with one message energy charge.
- **Status at start:** IN_PROGRESS
- **Scope:** Preserve the existing one-signal API while adding a validated configurable constructor path and an atomic multi-signal user-message operation. A single user message must advance time and charge its configured energy cost once, apply all signal effects, and update relationship message familiarity once. Do not implement emotional-memory lifecycle, away-time behavior, trait learning, Python production wiring or rollout in this subtask.
- **Files/modules expected:** `rust/emotional_engine/src/emotional_engine.rs`, `rust/PARITY_MATRIX.md`, and this tracker.
- **Acceptance criteria:** Defaults match Python constants; custom half-lives and energy recovery/user/reply costs are applied; invalid config or unknown signal inputs fail without partial state mutation; multiple signals are applied deterministically with one user-message energy charge and one relationship message count; existing public constructor remains compatible; tests/checks are run locally where the toolchain permits.
- **Repository baseline:** Branch `کیرا-rust`, starting commit `81bfca2c66db0e06dd57fe09fbc0bfbbbeea1e85`; 60 commits ahead and 0 behind `new-main`. No shared branch or default-branch changes made.
- **Work performed:** Added `RuntimeConfig` with validation and Python-compatible defaults; exposed `with_config` and `from_json_with_config`; parameterized emotion/behavior decay, energy recovery, user-message/reply energy costs and relationship tension recovery. Added `observe_user_message` to de-duplicate and pre-validate the full signal list, charge energy once, apply all signal effects and update relationship message count once. Kept `new(now)` and `observe_signal` available. Added a configurable tension-recovery method and updated the Python bridge contract, parity matrix and local-only validation policy.
- **Files changed:** `rust/emotional_engine/src/emotional_engine.rs`, `rust/emotional_engine/src/relationship.rs`, `rust/PARITY_MATRIX.md`, `rust/PYTHON_BRIDGE.md`, `rust/PROJECT_TRACKER.md`.
- **Tests/checks executed:** Inspected the committed source and bridge contract. Static consistency checks confirmed all 16 unique user-signal mapping cases, the existing constructor, the new batch/config/restore APIs, and 14 engine tests plus 3 relationship tests in source. These are source inspections, not executed Rust tests. Compared the final branch against `new-main`: 65 commits ahead, 0 behind.
- **Not executed:** `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`, `cargo test --manifest-path rust/Cargo.toml --workspace`, and `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` were each attempted locally and could not start because `cargo` is not installed (exit 127). `rustc` is also unavailable. GitHub Actions were not triggered or used, per the owner's explicit project policy.
- **Known gaps/risks:** Rust code is committed but not compiled or executed in this environment. Python production wiring is not implemented. `advance_relationship(elapsed_seconds)` remains a separate adapter call. Away-time behavior, emotional memory/event lifecycle, trait learning/cooldown, configurable individual relationship deltas, complete reply/feedback parity and full fixture coverage remain outstanding. Python remains authoritative; no production switch was made.
- **Final status:** PARTIAL — implementation and source tests committed; compilation/test evidence is blocked by the missing local Rust toolchain.
- **Next-agent handoff:** Read this entry and verify the current `کیرا-rust` head first. Continue KR-02 only. When a local Rust 1.85+ toolchain is available, run the three Cargo commands above (do not wait for or use GitHub Actions), fix any compile/format/test failures, then complete the 16-signal and reply parity matrices and the away-time/memory/event/feedback gaps. Implement Python adapter wiring only after the core API and parity are locally verified; do not activate Rust authority or begin KR-03 while KR-02 is still incomplete.


### Entry template — copy for every task

#### [DATE/TIME UTC] — [AGENT NAME] — [TASK ID]
- **Selection:** I select [KR-XX] because ...
- **Status at start:** IN_PROGRESS
- **Scope:** ...
- **Files/modules expected:** ...
- **Acceptance criteria:** ...
- **Repository baseline:** branch, starting commit, and any pre-existing modifications.
- **Work performed:** (complete this before handoff)
- **Files changed:** ...
- **Tests/checks executed:** exact commands and actual outcomes.
- **Not executed:** checks and reasons.
- **Known gaps/risks:** ...
- **Final status:** DONE / PARTIAL / BLOCKED / FAILED
- **Next-agent handoff:** exact next action and files to inspect.

### Initial tracker entry
#### 2026-11-29 — Project setup — KR-01/KR-02 baseline
- **Selection:** Establish the project charter, roadmap, progress snapshot and mandatory agent handoff protocol.
- **Status at start:** IN_PROGRESS
- **Scope:** Documentation only; no source-code changes.
- **Repository baseline:** `کیرا-rust`, compared against `new-main`; branch was 59 commits ahead and 0 behind at inspection time.
- **Work performed:** Created this tracker to centralize purpose, eight-task roadmap, known implementation state, acceptance gates and agent accountability.
- **Files changed:** `rust/PROJECT_TRACKER.md` (this file).
- **Tests/checks executed:** Confirmed the branch comparison and read the current Rust README, architecture, parity matrix and evaluation rubric.
- **Not executed:** Rust build/tests; this documentation-only change does not establish compile or runtime validity, and the previous environment lacked Cargo/Rustc.
- **Known gaps/risks:** KR-02 parity implementation is incomplete and uncompiled. Progress estimates are provisional.
- **Final status:** DONE — tracker documentation established; project tasks remain subject to their own acceptance criteria.
- **Next-agent handoff:** Resume KR-02. Inspect current Rust source and Python reference implementations, close parity gaps with deterministic fixtures, and do not claim tests pass until they have actually run.

---
**Owner decision required for scope changes:** Any change to roadmap order, production authority, character isolation, or acceptance gates must be recorded explicitly here before implementation.
