# Harness Consolidation Preflight — KRP-014

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-014 implementation is not started. KRP-005, KRP-011, KRP-012 and the single Runtime/composition boundary in KRP-013 are prerequisites.
**Execution:** Source inspection only; no code, manifest, dependency or lockfile changes; no tests, Cargo commands, Python imports or GitHub Actions.

## 1. Current execution ownership

The Harness is not yet a single Rust-owned application runtime. The production chat path constructs a Python HarnessRuntime per turn through kira/harness/adapters_chat.py. The Python HarnessRuntime owns admission, model/action turns, dispatcher orchestration, approval pause/resume, handoff, cancellation, active-time timers, checkpoint creation/restoration, status events and finalization. It calls Rust primitives and the Rust RunStore, but does not delegate the complete Run loop to Rust.

Current Python ownership includes:
- kira/harness/runtime.py: RunState and HarnessRuntime; submit, restore, handoff, resume, cancel, transition guards, active-time budget/timer, model/action loop, tool execution, checkpoint and pending approval persistence.
- kira/harness/adapters_chat.py: ChatHarnessTurn constructs ModelGateway, capability adapter and a new HarnessRuntime for each chat turn; background_runtime constructs another HarnessRuntime using the same Rust RunStore.
- kira/harness/dispatcher.py: one Dispatcher per Run; delegates to Python ToolRegistry/AccessManager for permission and execution, while using Rust RepeatGuard for repeat prevention.
- kira/harness/gateway.py: provider-neutral ModelGateway wrapper around the existing HybridRouter; all model inference still enters Python router.chat_stream.
- kira/harness/plan_loop.py and kira/harness/plan_profile.py: planned task orchestration remains in Python ToolAgent/TaskPlan. plan_profile records a Run around the Python turn but does not move the full plan loop into Rust.
- kira/harness/kode_loop.py: Kode mission model/action/finish-gate loop remains Python, with a mission adapter recording the Run.
- kira/harness/background.py: BackgroundQueue schedules unattended Runs in Python.
- kira/harness/broker.py and worker modules: process admission/bounded execution and worker protocol are still coordinated by Python.
- kira/harness/store.py: RunStorePending adapts durable approvals through the Rust RunStore; a JSON PendingStore fallback also exists.

These are current owners, not a proposal to preserve separate runtimes. Chat, background, planned tasks and Kode must converge on one Rust Run admission/state/loop/lifecycle authority, with profile-specific strategy and adapters rather than separate schedulers or Run engines.

## 2. Existing Rust Harness capabilities

Workspace member: rust/kira_harness_core (package kira-harness-core, Rust 1.85, crate types cdylib + rlib). Default feature enables SQLite RunStore; python-extension is optional and exposes PyO3 compatibility functions/classes.

Current Rust public capabilities in rust/kira_harness_core/src/lib.rs:
- Status enum and legal transition table; transition checks expected sequence and rejects stale/illegal state changes.
- Permission confirmation_reason helper.
- RepeatGuard for repeated/failed action prevention.
- One-shot expiring Grants bound to a digest.
- Budget for turn count and active-time accounting; approval wait can pause active-time consumption.
- Path-policy module for sensitive names, roots and blocked paths.
- Optional Python extension wrappers for transition, RepeatGuard, Grants, Budget, path policy and RunStore.

Current Rust durable store in rust/kira_harness_core/src/store.rs:
- SQLite RunStore is already the durable Run-state writer; preserve it rather than creating a second RunStore.
- Schema version 3 contains runs, pending approvals, steps, resource leases, idempotency records and named documents.
- APIs include create/get/apply/stop_all, put_doc/get_doc, set_step/steps, acquire_lease/release_lease, claim_idempotent/record_idempotent/idempotent_result, save_pending/pending_all/take_pending.
- Startup recovery marks interrupted live Runs as recovery_required; a paused Run with a persisted pending approval is preserved for an explicit owner decision. Nothing executes automatically on load.
- Store errors and record identity/status are currently string-oriented; SQLite errors are formatted into StoreError::Db.

The current Rust crate is a strong Run-state/persistence foundation, not the complete Harness execution engine.

## 3. Durable data and compatibility boundaries

Existing durable Run database: kira_harness_runs.db. Preserve its schema history, transactional behavior, recovery semantics and owner-scoped pending approvals. Do not copy Run rows into Chat history, Memory, Emotion or a second task database.

Important existing semantics to preserve:
- Every Run has explicit character, session, conversation and profile identity; the Python contract has distinct CharacterId, SessionId, ConversationId, ProfileId and RunId wrappers.
- Run transitions use a monotonic sequence; stale concurrent updates fail.
- Approval tickets bind Run ID, exact tool/arguments, policy version, expiry, nonce and capability contract digest. Tickets are one-shot and revalidated on resume.
- Restored paused Runs do not execute during load. They require a new explicit owner decision and must not regain already-consumed turn/time budget.
- Active-time budget pauses while waiting for owner approval.
- Repeated actions, side-effect replay, taint/provenance, capability scope, verification, process budgets, output bounds and isolation tiers are part of existing behavior, not optional enhancements.
- Checkpoints are bounded (256 KB) and fail closed when oversized or invalid.
- RunStore recovery must preserve unknown outcomes; do not blindly resume or replay a live action after a crash.
- Background execution is more restrictive than interactive execution: only allowed free/read-only capabilities may be admitted unattended; side effects must wait for owner approval.

TaskPlan/Kode project state and task artifacts have their own persistence semantics. KRP-015 owns their safe migration into RunStore documents/checkpoints or a separately justified domain store. Do not merge unrelated Chat transcript, Memory, Emotion or Settings state into RunStore.

## 4. Target single-runtime boundary

One Rust Runtime owns the complete Run lifecycle and one execution loop. It should accept a typed RunRequest, validate character/session/conversation/profile scope, reserve idempotency, create or recover durable Run state, execute bounded model/action turns through explicit ports, pause for approvals, resume only after revalidation, propagate cancellation, checkpoint progress and finalize exactly once.

Proposed ports/adapters (placement and traits are finalized by KRP-011/012):
- ModelGateway port: provider-neutral request/stream/cancel; existing HybridRouter becomes a temporary adapter until KRP-018 migrates routing.
- CapabilityRegistry/Execution port: typed capability metadata and invocation; existing ToolRegistry/AccessManager is a temporary adapter until KRP-019 owns the canonical catalogue and authorization.
- ProcessExecution port: bounded isolated worker/process adapter; no second shell runner and no arbitrary shell access from Tauri.
- RunRepository port: current Rust SQLite RunStore is the first adapter and remains the only Run writer.
- ProfilePolicy port/catalogue: preserve profile budgets, categories, verifiers and approval policy; no duplicated profile defaults in Chat, Kode and background loops.
- Event/stream/cancellation ports: use the KRP-004 IPC semantics and shared Kernel clock/deadline/correlation contracts.
- Approval port: explicit user decision, one-shot ticket consumption, expiry/capability/policy revalidation and audit.

Chat, background, planned task and Kode are entry modes/profile strategies into this one Runtime. They may supply distinct prompt/context builders, capability scopes, budgets and finish criteria, but they must not instantiate a second HarnessRuntime, loop, scheduler, approval store or dispatcher authority.

## 5. Migration sequence after prerequisites

1. Freeze the shared IDs, clock/deadline, error and event envelope in KRP-011; finalize domain/application ports and safe error mapping in KRP-012.
2. Establish the one Runtime composition root and startup/shutdown ownership in KRP-013.
3. Extend the existing kira_harness_core crate in place. Keep current RunStore schema and transition authority; add typed request/profile/action/result/checkpoint/approval contracts without breaking current database rows or Python extension callers.
4. Move Run admission and state transitions into Rust, then model-turn streaming and action dispatch, then approval pauses/resume/handoff, then cancellation/deadlines/checkpoint/recovery/finalization.
5. Adapt ChatHarnessTurn, background_runtime, PlanLoop/plan_profile and kode_loop to submit work to the same Runtime. Remove their Python-owned model/action loops only after behavior parity is proven.
6. Move capability authorization/dispatch to KRP-019's single catalogue and broker. Do not duplicate permission policy during the Harness loop migration.
7. Move BackgroundQueue scheduling into the one Runtime lifecycle only when its schedule/persistence semantics are covered; no second scheduler.
8. Remove Python HarnessRuntime, legacy PendingStore fallback, PyO3 runtime bridge and old loop call sites in the same migration slices after parity and recovery tests pass. Retain Rust native crate APIs.

## 6. Required parity and failure matrix

The repository contains a broad Harness test suite (80 paths under tests/ when including evaluation/golden files). Preserve and map the existing focused tests before changing behavior. Minimum acceptance includes:
- admission: empty/invalid input, policy version, character/session/conversation mismatch, invalid profile, budget validation and idempotent retry;
- model: streamed chunks, provider failure, timeout, interruption, oversized output, malformed tool call and route failover;
- actions: capability allow/deny, scope/taint/provenance, sensitive/excluded operations, bounded process execution, verifier failure, repeated action/cycle, partial side effect and no blind replay;
- approvals: exact ticket digest, expiry, policy/capability change, one-shot consumption, concurrent resume, reject/approve, approval wait excluded from active budget;
- lifecycle: cancellation during model/action/worker, deadline, shutdown while active, exactly one terminal result and no post-terminal events;
- recovery: interrupted active Run becomes recovery_required; paused Run with valid pending ticket remains paused; corrupt/oversized/mismatched checkpoint fails closed; restart does not auto-execute or restore consumed budget;
- persistence: schema v1/v2/v3 compatibility, transaction rollback, steps/leases/idempotency/doc consistency, backup/restore and migration interruption;
- identity: cross-character/session isolation for Kira, Ren and Mika; background restrictions; plan/Kode resume scope;
- single-owner assertions: one RunStore, one scheduler, one execution loop, one capability/authorization authority and one cancellation tree.

Run focused Rust and Python parity suites plus workspace gates only after KRP-005's executable baseline is captured. Record exact test commands/counts; do not claim a green baseline from source inspection.

## 7. Verification boundary and open risks

No implementation or test was run for this preflight. The source inspection does not prove all current Harness paths are exercised in production. The old JSON pending store, plan task persistence, Kode workspace/checkpoint files, background scheduling and KSE integration need caller-level tracing before migration.

Specific risks: current Python runtime creates per-turn HarnessRuntime objects; the legacy dispatcher still executes through Python ToolRegistry; plan/Kode loops remain Python-owned; the Rust StoreError exposes formatted backend details; RunStore identity/status fields are strings; and the current startup Harness shutdown callback may run after ModuleManager has disposed the registered module. These must be resolved without a second Run owner or silent loss of active work.

**No source code, database schema, dependencies, lockfile or test files were changed.**