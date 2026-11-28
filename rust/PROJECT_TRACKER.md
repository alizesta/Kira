# Kira Rust — Project Tracker

> **Single source of truth.** Read this summary, the selected task's handoff, and only the source/docs needed for that task. Do not read the full historical log unless a specific detail is required.

## 1. Mission and invariants

Build a maintainable Rust core for Kira, Ren and Mika's deterministic character-state systems. Measure observable self-model capabilities; do not claim subjective consciousness.

- Work only on `کیرا-rust`. Never commit to `main` or `new-main`.
- Inspect latest branch/commit and relevant files before editing; preserve concurrent work.
- Python remains authoritative until parity, persistence, Windows/PyO3, isolation and rollback gates pass.
- Kira, Ren and Mika share implementation, **never private state** (emotion, identity, relationship, emotional memory, self-model or learning).
- Shared user-evidence memory is application-owned; it is not character emotional memory.
- Use explicit timestamps, typed contracts, deterministic tests and narrow module APIs.
- No stubs, hidden fallbacks, skipped tests or claims of unrun checks.
- Do not use GitHub Actions/hosted CI; validate locally and report unavailable tooling honestly.
- One agent owns one task/subtask at a time. Never edit a task already claimed as `[IN_PROGRESS]`; every claim must name the agent/model.

## 2. Target architecture — required design

**Style: modular monolith with hexagonal boundaries.** Do not create microservices. Rust owns deterministic domain rules; Python is the adapter/composition layer until migration is accepted.

```text
Python UI / providers / persistence
              |
        Python adapter
              |
   SelfAwarenessRuntime (facade)
              |
       CharacterRegistry
              |
 CharacterState [Kira | Ren | Mika]
   |       |        |       |
 Emotion Identity Memory Relationship
   |       |        |       |
 Behavior SelfModel Introspection Learning
              |
     typed events / snapshots
```

The facade only coordinates. It must not duplicate domain rules or own emotion tables, memory policies, identity rules or learning thresholds.

| Module | Owns | Current status |
|---|---|---|
| `emotional_engine::signal_effects` | Signal vocabulary and deterministic emotion/behavior impulses | Extracted |
| `emotional_engine::state` | Serializable emotional state, event history, decay/clamp primitives | Extracted |
| `emotional_engine::config` | Validated runtime policy and relationship deltas | Extracted |
| `emotional_engine` | Existing transitions and backward-compatible PyO3 surface | Exists; still needs internal split |
| `events` | Typed user/reply/feedback events | Implemented |
| `relationship` | Per-character relationship state and drift | Implemented |
| `identity` | Stable identity/profile contracts | Initial contract |
| `memory` | Character-owned emotional memories and retention | Data contract/primitives; lifecycle pending |
| `introspection` | Evidence status, capability estimates, bounded reflection | Initial contract |
| `runtime` | Character aggregate, registry and isolation | Initial aggregate |
| `behavior` | Delivery disposition, suppression and priority policy | Planned; partly embedded in engine |
| `self_awareness` | Public facade coordinating all self-awareness domains | Planned |
| `learning` | Explicit-feedback learning, bounds, cooldown and provenance | Planned |
| Python adapter | Persistence, timestamps, projections, feature flag, shadow/fallback | Planned |

### Dependency and code rules

1. Dependencies point inward: UI/provider/Python adapters may call the Rust facade; domain modules never depend on UI, providers, filesystem globals or Python application objects.
2. Modules communicate through typed inputs/outputs and events. No direct mutation of another module's private maps/state; no circular dependencies.
3. Keep mutable implementation details private; expose intentional APIs through `lib.rs`.
4. Each production module has one responsibility. Target 150–300 lines; over 400 requires a documented reason and split plan. Do not create meaningless tiny files.
5. Keep PyO3 wrappers at the boundary. Pure domain transitions must not depend on PyO3; preserve Python-visible names, serialization and behavior during extraction.
6. LLM output is untrusted: it may propose typed signals/evidence, but validated Rust APIs alone mutate state.
7. Identity is stable; emotion is transient; learned traits are bounded and evidence-backed.
8. No hidden chain-of-thought storage. Reflection stores only short, expiring, evidence-linked outcomes.

## 3. Roadmap

Architecture is a constraint across all tasks, not a separate feature to postpone. Percentages are rough implementation estimates, not test or acceptance scores.

| ID | Task | Scope / exit condition | Status |
|---|---|---|---|
| KR-01 | Rust foundation | Workspace, contracts, PyO3/build docs, isolation and evaluation gates; native build verified | PARTIAL — foundation exists; native verification pending |
| KR-02A | Modular engine decomposition | Split signal policy, state, config, tests and pure transitions from PyO3; stable API and behavior | PARTIAL — first extraction done; further split + native checks pending |
| KR-02B | Emotion engine parity | Complete signal/reply/feedback/decay/energy/relationship/absence parity and Python fixtures | IN_PROGRESS — major policies implemented; remaining fixtures/trigger events and native validation |
| KR-03 | Emotional memory | Character-scoped create/provenance/reinforce/recall/expiry/capacity/serialization/isolation | NOT STARTED — contract only |
| KR-04 | Self-state model | Reliable per-character state snapshots, time progression, projections and persistence | NOT STARTED |
| KR-05 | Identity & self-model | Stable identity, capabilities/limits, verified/inferred/unknown evidence, trait separation | NOT STARTED — initial identity contract |
| KR-06 | Introspection & reflection | Bounded evidence-linked error/uncertainty reflection, TTL/rate limits | NOT STARTED — initial contract |
| KR-07 | Adaptive learning | Explicit-feedback updates, thresholds, cooldown, bounded deltas and provenance | NOT STARTED |
| KR-08 | Unified Self-Awareness | Facade, typed orchestration, Python adapter, persistence compatibility and shadow mode | NOT STARTED |
| KR-09 | Production rollout | Windows/PyO3 packaging, parity acceptance, per-character rollout, feature flags and rollback | NOT STARTED |

**Progress:** 9 roadmap items; 0 accepted. KR-01 partial; KR-02A partial; KR-02B in progress; KR-03..09 not started. Overall progress is intentionally not estimated until task weights and evidence are defined. Production readiness: **NOT ACCEPTED**. Python remains authoritative.

## 4. Current implementation facts and blockers

- The engine was mechanically split into `config.rs`, `signal_effects.rs`, `state.rs` and `tests.rs`; `emotional_engine.rs` reduced from about 1,191 to 480 lines.
- Authored tests present: 30 engine tests and 5 relationship tests. They have **not** been compiled or run.
- Existing KR-02 behavior includes configurable runtime policy and all 14 relationship deltas, automatic relationship-time recovery, batched/model signals, 45-minute/6-hour/24-hour absence effects, bounded event history and backward-compatible state defaults.
- Remaining KR-02 work includes full 16-signal combination and 20-reply fixtures, exact timestamp/rounding edges, generic configured trigger-event reactions, Python adapter and executed native checks.
- `emotional_engine.rs` still combines PyO3 surface and transition orchestration. Next structural step: separate pure domain transitions from PyO3 wrappers without changing signatures or serialized/Python-visible behavior.
- Last recorded environment limitation: `cargo`, `rustc` and `rustfmt` unavailable. Do not mark formatting, compilation, tests or Clippy as passing until run on a Rust 1.85+ environment.
- Windows PyO3 build/import, Python round-trip, persistence recovery and Kira/Ren/Mika interleaving/restart isolation remain unverified.

## 5. Acceptance gates

Keep each unchecked until evidence exists:

- [ ] `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`
- [ ] `cargo test --manifest-path rust/Cargo.toml --workspace`
- [ ] `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`
- [ ] Python/Rust fixtures cover supported signals, replies, feedback, decay, relationship, absence and memory rules.
- [ ] Persistence migration and round-trip/recovery preserve legacy Python data.
- [ ] Kira/Ren/Mika interleaving, restart and persistence prove strict isolation.
- [ ] PyO3 builds/imports and round-trips on supported Windows/Python.
- [ ] Shadow mode compares identical events without Rust affecting user-visible output.
- [ ] Per-character feature flag, fallback and rollback are verified.
- [ ] Evaluation results are reproducible; code presence/model self-report is not evidence.

GitHub Actions/hosted CI are excluded by owner decision. Run local checks whenever tooling is available.

## 6. Agent protocol — compact handoffs are mandatory

### STRICT AGENT RULES — MANDATORY

**Before editing**
1. Read this entire tracker, then the latest relevant handoff and only the source files required for the selected task.
2. Inspect the current branch, latest commit and relevant source/worktree state; preserve concurrent changes.
3. Claim exactly one unowned task/subtask. Before touching implementation files, add or update its tracker entry as `[IN_PROGRESS] Agent: <model name>`, with scope and acceptance condition. Never overlap another agent's claim.
4. Inspect existing `mod.rs`, `lib.rs`, shared types and call sites before using any API. Never guess function signatures, struct fields or module paths.
5. Scope changes strictly to files required by the claimed task. No unrelated refactors or behavior changes.

**Implementation and safety**
6. Production Rust code must not use `.unwrap()` or `.expect()`; propagate errors with `Result` and `?`, or handle them explicitly where recovery is appropriate. Tests may use them when suitable.
7. Never leave `todo!()`, `unimplemented!()`, mocks or placeholder logic in a task marked DONE.
8. Any new crate added to a `Cargo.toml` must be recorded in the dependency ledger below with a one-line reason. Check the ledger first to avoid duplicate libraries.

**Verification gate**
9. A task cannot be marked DONE until `cargo check --manifest-path rust/Cargo.toml --workspace` passes with zero errors and, when tests exist, `cargo test --manifest-path rust/Cargo.toml --workspace` passes. Run relevant formatting/Clippy checks when available.
10. If the Rust toolchain or environment is unavailable, report the exact blocker and mark PARTIAL/BLOCKED; never imply compilation or tests passed.

### Dependency ledger
| Crate | Task / Cargo.toml | Reason |
|---|---|---|
| *(no additions recorded)* | — | — |

### At completion
Update the same task entry. **Keep the complete handoff to 150 words maximum** (target 80–120). Include these fields:
- `Result:` what changed.
- `Files:` modified/created paths.
- `API:` public structs/functions exposed, with exact signatures; write `None` if no public API changed.
- `Deps:` new crates and one-line reasons, or `None`.
- `Checks:` exact commands and outcomes; distinguish executed checks from static inspection.
- `Not run:` checks not executed and the concrete reason.
- `Status:` DONE / PARTIAL / BLOCKED / FAILED.
- `Next:` one precise next action or blocker.

Do not paste code, long explanations, full test output, repeated project background or copied tracker sections. Put durable design decisions in `ARCHITECTURE.md`; put detailed test output in the relevant test artifact or concise command result, not this tracker. Update roadmap status only when evidence supports it. Never claim DONE if a required verification gate is missing.


## Active task claim

### KR-02A — Pure transition/domain extraction — [IN_PROGRESS] Agent: GPT-6
- **Scope:** Move deterministic state transitions, event/bump helpers and state payload validation out of the PyO3-facing `emotional_engine.rs` into a pure Rust module. Remove PyO3 from runtime-policy validation; keep Python conversion and snapshot projection at the boundary.
- **Files:** `emotional_engine.rs`, `emotional_engine/transitions.rs`, `emotional_engine/config.rs`, `emotional_engine/state.rs`, `emotional_engine/tests.rs`, `ARCHITECTURE.md`.
- **Acceptance:** Existing PyO3 and public Rust method names/signatures remain unchanged; serialized schema and snapshot keys remain unchanged; pure transitions/config/state compile without PyO3 imports; no duplicated domain rules; deterministic tests preserved and added for boundary error mapping/transition delegation.
- **Verification:** Native `cargo check`, tests, fmt and Clippy are required for DONE. If Rust tooling is unavailable, statically verify module dependencies, call sites and API and mark PARTIAL.
- **Baseline:** Branch `کیرا-rust`, head `e4e7713b7772f1ae504e05611b4a5663008f8964`; tracker and latest KR-02A handoff read; no existing named active claim found. Local environment has no `cargo`, `rustc` or repository checkout.
 
## 7. Latest handoff

### 2026-11-29 — KR-02A — modular engine extraction
- **Result:** Extracted signal effects, emotional state, runtime config and 30 engine tests into focused modules; documented modular-monolith boundaries. Main engine file reduced from ~1,191 to ~480 lines.
- **Files:** `emotional_engine.rs`, `emotional_engine/{config,state,signal_effects,tests}.rs`, `ARCHITECTURE.md`, `README.md`.
- **Checks:** Re-fetched modules/docs; confirmed 30 engine tests and 5 relationship tests remain authored, PyO3 surface/module paths remain, and architecture docs are present. Static inspection only.
- **Not run:** Cargo fmt/test/Clippy; Rust toolchain unavailable in that environment.
- **Status:** PARTIAL — not compiler-verified; further PyO3/domain split pending.
- **Next:** Run native checks on Rust 1.85+, fix failures, then separate pure transitions from PyO3 wrappers.

### Previous KR-02 handoffs — compact archive
- Configurable relationship deltas: all 14 Python values/defaults, partial JSON overrides and time recovery implemented; native checks unavailable.
- Model-inferred signals: reduced-weight path, deduplication and no-extra-message/energy semantics implemented; five tests authored.
- Absence/event history: 45m/6h/24h thresholds, configurable bounded history and backward-compatible defaults implemented.
- Historical handoff detail remains in Git history; consult it only if a specific implementation decision is unclear.

---
**Owner approval required** for changes to authority, rollout gates, character isolation or roadmap scope.
