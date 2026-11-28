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
| KR-02 | Deterministic Emotional Engine | Port emotion/behavior state, all user signals, reply carry-over, decay, energy, feedback effects and relationship transitions with Python parity fixtures. | IN_PROGRESS — configurable runtime policy, all relationship deltas, automatic relationship-time recovery, batched/model signals, absence ladder and bounded event history implemented; source tests authored but local Cargo validation remains blocked | 50% |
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
- Overall implementation estimate: **about 15%** (simple average of the eight rough task estimates: (70% + 50%) / 8 = 15%; not a quality score).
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
- All 14 Python interaction/reply/feedback relationship deltas are represented by typed Rust policy values. Partial `relationship_deltas_json` objects merge over the exact Python defaults, ignore unknown keys and reject malformed/non-finite values. User, model, explicit relationship-signal, reply and feedback paths all use this per-engine policy.
- `advance(now)` now applies relationship tension recovery with the same elapsed interval as emotion/behavior decay. The separate `advance_relationship` method is reserved for standalone time progression and must not be used for an interval already advanced.
- `observe_user_message` accepts a complete signal list, de-duplicates it, validates before mutation, applies one energy charge and one relationship message count, and preserves `observe_signal` as a single-signal wrapper.
- `from_json_with_config` restores state while retaining the complete active runtime policy, including all absence thresholds, event capacity and relationship-delta JSON. Its PyO3 signature and Rust parameters now agree; a prior mismatch that omitted trailing restore parameters is fixed.
- The 45-minute wait, 6-hour reunion and 24-hour very-long-away effects are ported with configurable thresholds; user/reunion events are stored per engine with configurable 1..80 retention, while snapshots expose the latest 12 entries.
- `on_model_signals` now ports the Python reduced-weight inference path: default weight 0.6, stable de-duplication, skip of signals already applied to the message, unknown-tag ignore, no additional energy/message charge or text memory, relationship update without message counting, and a bounded `model_user_signal` event.
- Rust state serialization defaults the new last-interaction, last-user-signal and event-history fields when reading earlier schema-1 payloads.
- The engine now contains 30 authored unit tests (including five model-signal and five configurable-relationship cases); the relationship module contains 5 authored tests. None have been executed locally.

### Known gaps / unverified items
- Rust compilation, formatting, Clippy and tests have **not** been executed in the current environment because `cargo` and `rustc` are unavailable. The exact local Cargo commands were attempted and each exited 127 with `cargo: command not found`. GitHub Actions are intentionally excluded by owner decision and were not used.
- Windows PyO3 build/import and Python round-trip are unverified.
- KR-02 still needs executed local tests, a complete 16-signal combination fixture matrix, full 20-tag reply fixtures, exact timestamp/rounding edge cases, and generic configured trigger-event reactions. The 30 engine tests and 5 relationship tests are authored but not executed.
- Emotional-memory lifecycle remains a contract only and belongs to KR-03. Repeated-feedback trait learning/cooldown belongs to KR-07.
- The Python adapter remains unimplemented. It must map `library.rules["emotional_runtime"]` into both `with_config` and `from_json_with_config`, pass `relationship_deltas` as JSON in `relationship_deltas_json`, call `observe_user_message` once per user message, and use `advance(now)` for emotion/behavior/energy/relationship time progression. It must not also call `advance_relationship` for that same interval.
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

#### 2026-11-29 — Coding agent — KR-02-MOD (owner-authorized modularization)
- **Selection:** The project owner explicitly requested a structural architecture refactor to prevent code concentration and preserve modular boundaries. This is a dedicated KR-02 subtask; it preserves the active configurable-relationship-delta implementation and does not change its behavior or acceptance scope.
- **Status at start:** IN_PROGRESS
- **Scope:** Extract emotional signal policy, state/serialization types, runtime configuration and unit tests from the oversized `emotional_engine.rs` into focused modules; retain the existing public Rust/PyO3 API and per-character isolation. Update architecture documentation with explicit ownership/dependency rules and module-size guidance.
- **Files changed:** `rust/emotional_engine/src/emotional_engine.rs`, `rust/emotional_engine/src/emotional_engine/config.rs`, `signal_effects.rs`, `state.rs`, `tests.rs`, `rust/ARCHITECTURE.md`, `rust/README.md`, and this tracker.
- **Acceptance criteria:** No behavior or default-policy changes; all existing tests remain present; no circular module dependencies; Python extension exports remain compatible; each extracted module has one clear responsibility; documentation distinguishes implemented modules from planned self-awareness modules.
- **Repository baseline:** Branch `کیرا-rust`; branch is 92 commits ahead and 0 behind `new-main`; current `emotional_engine.rs` is 1,191 lines including tests. Existing KR-02 relationship-delta work-log entry is retained; its implementation and tests are treated as protected behavior during this structural refactor.
- **Work performed:** Extracted signal vocabulary/effect tables, serializable emotional state and numeric helpers, and validated runtime policy into `signal_effects.rs`, `state.rs` and `config.rs`. Moved the full engine unit-test suite into `tests.rs`; retained the public `EmotionalEngine` type, PyO3 methods, module path and serialized state schema. Added explicit modular-monolith/hexagonal boundaries, ownership rules, dependency direction, isolation constraints and module-size guidance to `ARCHITECTURE.md`; documented the source layout and planned-vs-implemented status in `README.md`. The main engine file fell from 1,191 lines to about 480 lines.
- **Tests/checks executed:** Re-fetched all extracted modules and docs from the branch. Confirmed 30 engine `#[test]` cases remain in the dedicated test module; confirmed the engine retains its PyO3 class/module registration and module paths; confirmed `RuntimeConfig` and its fields/method are visible to the parent module; checked the state default literal has no invalid visibility modifiers; confirmed architecture and README sections exist. `command -v cargo` and `command -v rustc` returned no executable in the current environment.
- **Not executed:** `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`, `cargo test --manifest-path rust/Cargo.toml --workspace`, and `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` were not run in this environment because `cargo`, `rustc` and `rustfmt` are unavailable. No compile, test or runtime pass is claimed.
- **Known gaps/risks:** The extraction is source-reviewed but not compiler-verified. `emotional_engine.rs` remains roughly 480 lines because the current PyO3 API and transition orchestration still share one compatibility surface; the architecture document records a follow-up to separate pure operations from PyO3 wrappers after native validation. The broader `self_awareness` coordinator, dedicated behavior/learning modules and full memory lifecycle are planned, not implemented.
- **Final status:** PARTIAL — the first modular extraction and architecture documentation are committed; native validation and the next PyO3/domain-operation split remain outstanding.
- **Next-agent handoff:** First run Cargo fmt/test/Clippy on a Rust 1.85+ environment and resolve any compile/format failures. Then split pure transition operations from the PyO3 compatibility surface without changing signatures or Python-visible behavior; keep the facade orchestration-only and preserve the existing KR-02 parity work.


#### 2026-11-29 — Coding agent — KR-02 (configurable relationship-delta parity)
- **Selection:** Continued the previous KR-02 handoff; configurable relationship deltas were the next explicit uncompleted engine gap. No other task was selected or worked concurrently.
- **Status at start:** IN_PROGRESS
- **Scope:** Port Python relationship configuration into Rust for all interaction/reply/feedback transitions, preserve defaults and partial overrides, retain configuration across restore, and ensure relationship time progression stays in parity with the Python runtime.
- **Files/modules expected:** `rust/emotional_engine/src/relationship.rs`, `rust/emotional_engine/src/emotional_engine.rs`, `rust/emotional_engine/src/lib.rs`, `rust/PARITY_MATRIX.md`, `rust/PYTHON_BRIDGE.md`, and this tracker.
- **Acceptance criteria:** exact 14 Python interaction/reply/feedback delta names and defaults; separate configured daily tension recovery; partial JSON override/default merge; unknown-key behavior matches Python; malformed/non-finite policy rejected; message/model/explicit-signal/reply/feedback paths use configured values; complete constructor/restore policy; deterministic tests for defaults, overrides, validation and restore.
- **Repository baseline:** Branch `کیرا-rust`, starting commit `ea0d80f9f4087aaebb29f5738ea9a7440c052079`; tracker and previous handoff re-read; Python relationship/runtime and Rust engine/relationship sources inspected; no concurrent IN_PROGRESS entry; no local repository checkout or Rust toolchain.
- **Work performed:** Added typed `RelationshipDeltas` with all 14 interaction/reply/feedback values and exact Python defaults. Added partial JSON deserialization with default merging, unknown-key ignore and finite-value validation. Wired the policy through user messages, model signals, explicit relationship signals, reply and feedback. Kept `tension_recovery_per_day` on the existing `relationship_tension_recovery_per_day` setting and made `advance(now)` apply relationship recovery automatically with the same elapsed interval as emotion/behavior decay. Fixed the existing `from_json_with_config` PyO3 mismatch: its signature advertised the full policy, but its Rust function previously accepted only six values; it now accepts/restores all runtime arguments plus relationship-delta JSON. Exported the typed policy and updated bridge/parity docs. Added five engine-level relationship configuration/restore tests and five relationship-module tests covering defaults, every delta, partial overrides and invalid JSON. After a later branch refactor split the engine into `config.rs`, `state.rs`, `signal_effects.rs` and `tests.rs`, re-audited the moved implementation; caught and corrected invalid `pub(super)` modifiers in the `EmotionalState::default` struct literal, and clarified that manual `advance_relationship` must not repeat an interval already processed by `advance(now)`.
- **Final branch files touched by this task and subsequent module extraction:** `rust/emotional_engine/src/relationship.rs`, `rust/emotional_engine/src/emotional_engine.rs`, `rust/emotional_engine/src/emotional_engine/config.rs`, `rust/emotional_engine/src/emotional_engine/state.rs`, `rust/emotional_engine/src/emotional_engine/signal_effects.rs`, `rust/emotional_engine/src/emotional_engine/tests.rs`, `rust/emotional_engine/src/lib.rs`, `rust/PARITY_MATRIX.md`, `rust/PYTHON_BRIDGE.md`, `rust/PROJECT_TRACKER.md`.
- **Tests/checks executed:** Re-fetched and reviewed the refactored engine plus `config.rs`, `state.rs`, `signal_effects.rs`, `tests.rs`, relationship module, library exports and bridge/parity docs. Static parity compared all 14 Python delta names/defaults against Rust: no missing, extra or mismatched values. Checked both PyO3 constructor signatures against their Rust argument lists, all 15 configured-constructor call sites (12 arguments each), and all relationship method call sites. Confirmed 30 engine tests and 5 relationship tests remain present after extraction; the default-state literal no longer contains visibility modifiers; edited Rust files have balanced delimiters; `advance(now)` performs relationship recovery exactly once per non-negative elapsed interval; documentation prohibits double advancement.
- **Not executed:** After the refactor and corrective state-literal fix, `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`, `cargo test --manifest-path rust/Cargo.toml --workspace`, and `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` were each re-attempted; each exited 127 with `cargo: command not found`. `rustc`, `rustfmt` and `rust-analyzer` are also unavailable. No Rust test was compiled or run. GitHub Actions were not used.
- **Known gaps/risks:** Source-level parity is reviewed but not compiler/runtime verified. Complete 16-signal combination and 20-reply fixtures, generic configured trigger-event reactions, exact timestamp/rounding edge cases, Windows PyO3 import and the Python adapter remain incomplete. The extraction refactor was statically checked but not compiled; local native verification is still required. Python remains authoritative.
- **Final status:** PARTIAL — relationship-delta policy and automatic relationship time progression are implemented, documented and statically cross-checked; local native validation is blocked by the absent Rust toolchain.
- **Next-agent handoff:** Continue KR-02 only. Inspect the Python event-library schema and port generic configured trigger-event emotion/behavior impulses without hardcoding event reactions; then finish full 16-signal and 20-reply fixture matrices and exact timestamp/rounding checks. Run local Cargo fmt/test/Clippy when Rust tooling is available. Keep Python authoritative; do not begin KR-03 or enable Rust until acceptance evidence is complete.

#### 2026-11-29 — Coding agent — KR-02 (deduplicated model-inferred user signals)
- **Selection:** Continued KR-02 from the explicit prior handoff. The preceding away-time subtask was PARTIAL and no active work-log entry existed.
- **Status at start:** IN_PROGRESS
- **Scope:** Port Python `EmotionalRuntime.on_model_signals` into the Rust core, preserving reduced-weight effects, last-message de-duplication, no-extra-energy/no-extra-message-count/no-text-memory semantics, event recording and relationship continuity.
- **Files/modules expected:** `rust/emotional_engine/src/emotional_engine.rs`, `rust/PARITY_MATRIX.md`, `rust/PYTHON_BRIDGE.md`, and this tracker.
- **Acceptance criteria:** deterministic coverage for default/custom weights, duplicate and previously-applied signals, unsupported tags, event detail, zero-weight behavior, unchanged message familiarity/energy, and invalid timestamp atomicity.
- **Repository baseline:** Branch `کیرا-rust`, starting commit `e98aac31a807e5e70f2ac1cbb0bbc055f3043d86`; full tracker and previous handoff re-read; no concurrent active entry found. No local repository checkout or Rust toolchain is present.
- **Work performed:** Added the PyO3-exposed `on_model_signals(signals, now, weight=0.6)` method. It advances deterministic time first, filters unsupported and repeated signals, skips signals already applied to the current user message, applies the existing 16 signal tables at the requested weight, keeps relationship effects without incrementing message familiarity, and records only newly accepted signals as a bounded `model_user_signal` event. It does not charge message energy or write verbatim-text memory. Behavior additions now use Python-compatible three-decimal rounding; suppression impulses retain Python's direct clamp semantics. Added five deterministic unit tests for weighting, no double-application, unknown/duplicate inputs, zero weight, and invalid timestamps. Updated the parity matrix and bridge contract.
- **Files changed:** `rust/emotional_engine/src/emotional_engine.rs`, `rust/PARITY_MATRIX.md`, `rust/PYTHON_BRIDGE.md`, `rust/PROJECT_TRACKER.md`.
- **Tests/checks executed:** Re-fetched the committed source and docs. Static checks confirmed exactly one exposed `on_model_signals` method with the 0.6 PyO3 default, all five new test functions present, 25 engine tests and 3 relationship tests authored, behavior-rounding and separate suppression helpers present, bounded model-event recording wired, balanced Rust delimiters, and parity/bridge documentation updated. Branch comparison immediately before this final work-log update: 80 commits ahead and 0 behind `new-main`.
- **Not executed:** `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`, `cargo test --manifest-path rust/Cargo.toml --workspace`, and `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` were each attempted; each exited 127 with `cargo: command not found`. `rustc` and `rustfmt` are also absent. The five authored tests have therefore not been compiled or run. GitHub Actions were not used.
- **Known gaps/risks:** The change is source-reviewed but not compiler/test verified. Relationship deltas are still Rust defaults rather than the configurable Python `relationship_deltas` map. Full signal-combination and 20-reply fixtures, generic configured trigger-event reactions, exact timestamp/rounding parity and the Python adapter remain incomplete. Python remains authoritative.
- **Final status:** PARTIAL — implementation, tests and bridge/parity documentation are committed; local Rust validation is blocked by the missing toolchain.
- **Next-agent handoff:** Continue KR-02 only. Prioritize configurable relationship-delta parity by inspecting `kira/character/relationship.py`, `RuntimeConfig` and `rust/emotional_engine/src/relationship.rs`; then port generic configured trigger-event reactions and complete the full signal/reply fixtures. Run local Cargo fmt/test/Clippy when a Rust toolchain is available. Do not start KR-03 or enable Rust authority before KR-02 acceptance evidence is complete.

#### 2026-11-29 — Coding agent — KR-02 (away-time transitions and bounded event history)
- **Selection:** Continued KR-02 from the previous explicit handoff. No other task was owned. Cargo/rustc were checked locally and are absent, so the task proceeded as a bounded source parity implementation without using hosted CI.
- **Status at start:** IN_PROGRESS
- **Scope:** Port the Python emotional runtime's deterministic absence ladder: 45-minute waiting/bored effect, 6-hour reunion effects (affectionate, lonely, clingy), and 24-hour nostalgic effect. Add per-engine last-interaction timestamp, last user signals and bounded user/reunion event history. Preserve Python defaults and keep new persisted fields backward-compatible with earlier schema-1 Rust payloads.
- **Files/modules expected:** `rust/emotional_engine/src/emotional_engine.rs`, `rust/PARITY_MATRIX.md`, `rust/PYTHON_BRIDGE.md`, and this tracker.
- **Acceptance criteria:** deterministic threshold tests; no absence effect on the first interaction; correct emotion/behavior/event data; configurable 1..80 event retention and latest-12 snapshot projection; older payloads without new state fields remain readable; no wall-clock sleeps.
- **Repository baseline:** Branch `کیرا-rust`, starting commit `7ba5bfe3f162c3dfe3d66db1fecadd746fd55154`; 66 commits ahead and 0 behind `new-main`. Previous task entry was PARTIAL. No concurrent IN_PROGRESS entry existed.
- **Work performed:** Added `last_interaction`, `last_user_signals` and `recent_events` to emotional state, with serde defaults for old schema-1 payloads. Added configurable `wait_after_s`, `away_after_s`, `very_long_away_s` and `event_limit` to `RuntimeConfig`; thresholds are finite, non-negative and ordered, and event capacity is clamped to 1..80. Ported Python's wait/reunion/very-long-away impulses and event names/details into `observe_user_message`. Added bounded event insertion and snapshot fields for the last interaction, last user signals and latest 12 recent events. Updated parity and Python bridge contracts.
- **Files changed:** `rust/emotional_engine/src/emotional_engine.rs`, `rust/PARITY_MATRIX.md`, `rust/PYTHON_BRIDGE.md`, `rust/PROJECT_TRACKER.md`.
- **Tests/checks executed:** Re-fetched and inspected the committed source and docs. Static source checks confirmed 16 unique signal mapping cases, 20 authored engine tests, 3 authored relationship tests, both configurable constructor/restore signatures, serde defaults for new fields, 45-minute/6-hour/24-hour effects, event capacity enforcement and latest-12 snapshot projection. Compared branch state at task start: 66 commits ahead and 0 behind `new-main`.
- **Not executed:** `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`, `cargo test --manifest-path rust/Cargo.toml --workspace`, and `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` were each attempted locally; all exited 127 with `cargo: command not found`. `rustc` is also absent. GitHub Actions were not triggered or used, per the owner's explicit policy.
- **Known gaps/risks:** The Rust implementation and authored tests have not been compiled or executed. Away-time exact parity and restart continuity are not test-proven. Generic configured trigger-event reactions, emotional-memory lifecycle, complete reply and multi-signal fixture matrices, configurable individual relationship deltas, and Python production adapter remain outstanding. Python remains authoritative.
- **Final status:** PARTIAL — away behavior and bounded event history were implemented and source-reviewed, but Rust compilation/test validation is blocked by the missing local toolchain.
- **Next-agent handoff:** Continue KR-02 only. On a machine with local Rust 1.85+ tooling, run the three Cargo commands above (do not use GitHub Actions), fix any compiler/format/test failures, then finish the 16-signal and 20-reply parity matrices plus generic trigger-event/relationship edge cases. After core tests pass, implement and test the Python adapter. Do not begin KR-03 or enable Rust authority until KR-02 acceptance evidence is complete.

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
