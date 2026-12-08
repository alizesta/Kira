# KRP-014 Custom Loop Migration Audit — 2026-12-09

**Branch:** new-main  
**Status:** Source audit only; Plan and Kode still use Python-owned loop logic.  
**Scope:** KRP-014 remaining callers. This audit does not modify Plan, Kode, Hana-owned work, user data or runtime dependencies.

## Executive finding

The common Chat and Background path can select RustHarnessRuntimeAdapter when the PyO3 extension exports HarnessEngine. That is a real adapter path in source, but it does not mean every Harness caller has migrated.

Two custom flows still run their own Python loops. Their existing profile modules only record Run transitions around those loops; neither delegates its model/action loop to the Rust Engine. The current Rust PyO3 API is generic enough for a later strategy adapter, but migrating them requires preserving their domain-specific safety invariants. Wrapping a whole Python loop inside one ActionPort call would merely hide a second loop and would not satisfy the single-loop architecture.

## 1. Planned task / PlanLoop

### Current call path

- kira/tools/agent.py selects run_planned_turn(self, lambda: self.run_planned(...), runs) for complex planned turns.
- kira/harness/plan_profile.py::run_planned_turn creates a Run row directly in the Rust RunStore, writes a short sequence of states around the Python callable, binds a Dispatcher in a ContextVar, and associates the resulting TaskPlan with that Run ID.
- kira/harness/plan_loop.py::PlanLoop.run_planned owns the actual plan/review/replan loop. It calls router.chat_stream via _call, parses and validates plan drafts, loads/resumes TaskPlan, tracks taint, executes steps, handles dependencies, verifies results, settles step/plan states, retries and replans.
- TaskPlan and its step state are persisted by the existing Python TaskStore in kira/tools/tasks.py; that state is not currently a Rust Engine checkpoint.
- Step dispatch is routed through step_executor and the per-Run Dispatcher, but the loop itself remains in Python.

### Why the profile wrapper is not a Rust migration

The Run profile only records coarse transitions before/after turn(). All intermediate model rounds, plan validation, step retries, per-step state, replan decisions, cancellation/pause polling and postcondition/review rules execute inside the Python PlanLoop. A Rust Run row is therefore present, but Rust is not the transition/loop authority for the plan's internal turns and actions.

### Required migration boundary

A correct adapter must make each plan model request and each single step action visible to the one Rust Engine while keeping the canonical TaskPlan owner explicit until its data migration is approved. It must preserve:

- validated plan drafts, explicit missing-information/ask path and no execution after invalid plan;
- step dependency ordering, bounded attempts, repeat/failure signatures and safe replan limits;
- per-character/session TaskPlan scope and resume identity;
- taint carried across plan resume and every external-content read;
- dispatcher/ACI authorization and exact approval binding for side effects;
- step postcondition checks, evidence quoting and final goal verification;
- pause, cancellation, timeout, RunStore failure and restart semantics.

Do not move this state into a second scheduler or create a separate plan Run engine. TaskPlan's data-owner migration belongs with the related task/persistence work; the Harness Engine must remain the sole Run lifecycle.

## 2. Kode / autonomous coding mission

### Current call path

- kira/auto_agent.py::KodeAutonomousEngine owns workspace-copy preparation, baseline snapshots, sensitive-file exclusion, bounded file operations, command validation, subprocess policy, checkpoints, action history, fingerprints, plan/check/review gates and final deliverable packaging.
- kira/harness/kode_loop.py::run_loop owns the actual model/action loop. Each iteration calls engine._ask_model, parses one action, applies invalid-response and repeated-cycle guards, executes one selected tool_* method, feeds the result back to the model, persists a checkpoint and evaluates finish gates.
- kira/harness/kode_profile.py::run_mission creates a durable Run and installs the Python _Mission recorder on the agent. The recorder observes turn, begin, end, _exec and approve; the mission loop itself remains in kode_loop.py.
- KodeAutonomousEngine.mission defaults to NullMission; the profile replaces it with a Python RunRecorder decorator. This does not call the PyO3 HarnessEngine.

### Why the mission recorder is not a Rust migration

The recorder observes state changes while the Python loop decides what to do. It does not own model/action sequencing, tool allowlists, retry limits, repeated action/cycle detection, finish gates, checkpoint/recovery or cancellation. The current source therefore still has a separate Python loop.

### Required migration boundary

The Kode strategy must be integrated with the common Rust Run Engine, while the domain capability migration is staged under KRP-025 and the single broker/ACI work under KRP-019. Preserve:

- isolated mission workspace and workspace revision identity; original project must remain untouched;
- path policy, sensitive-file exclusions, read-before-write evidence, bounded file input/output and safe ZIP generation;
- restricted run command grammar, shell/destructive approval, scrubbed environment, timeout, process-tree termination and output caps;
- action allowlist and readonly mode; every tool must pass the single authorization/execution broker;
- action-cycle and consecutive-error guards, model invalid-response budget and maximum step budget;
- plan/check/review fingerprints and gate invalidation after every mutation or external workspace drift;
- durable mission checkpoints, restart restore, stop behavior and no fabricated deliverable when the finish gate fails.

Do not wrap the full run_loop() in one opaque action and claim the Run loop moved to Rust. The model/action turns and their exact results must be visible to the Rust Engine; Kode's safety-specific state should be explicit typed strategy/ports and retain one persistent owner.

## 3. KRP-014 acceptance boundary

| Caller | Current source owner | Rust path status |
|---|---|---|
| Interactive Chat | RustHarnessRuntimeAdapter selected when extension exists; explicit legacy fallback otherwise | Adapter implemented in source; build/import and runtime verification pending |
| Background | Same factory/adapter with explicit free-capability allowlist | Adapter implemented in source; build/import and runtime verification pending |
| Planned task | Python PlanLoop; plan_profile records coarse Run states | Not migrated |
| Kode mission | Python kode_loop; kode_profile records mission transitions | Not migrated |

The legacy kira/harness/runtime.py must not be deleted while Plan/Kode and extension acceptance remain open. The temporary fallback is not the target architecture and must be removed after the migrated paths have passed parity gates.

## 4. Validation status

This is a source-only ownership audit. No Cargo/Rust build, PyO3 import, Python test, Plan/Kode runtime test, Windows test or GitHub Actions run was performed. The current runner lacks Cargo/rustc and has no local Kira checkout.

**Conclusion:** KRP-014 remains IN PROGRESS. The Chat/Background adapter is implemented in source, but custom Plan and Kode loop migration and all executable acceptance gates remain open.
