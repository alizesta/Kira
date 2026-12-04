# Kira Harness Implementation Tracker

**Active branch:** `new-main`  
**Repository baseline:** `alizesta/Kira` at 2026-12-04 HEAD `485910120f97e4f90f3ca6d68dde3b33b536f80a`  
**Canonical architecture:** [Kira Harness Architecture](../docs/KIRA_HARNESS_ARCHITECTURE.md)  
**Previous tracker:** [Archived KSE tracker, full snapshot](../docs/KSE_TRACKER_ARCHIVE_2026-12-04.md)  
**Purpose:** Replace every independent agent/run/task workflow with one Kira Harness while preserving every existing user-facing capability.

> This tracker is the **only active implementation plan** for agent/harness/runtime consolidation. The old KSE task numbering is historical and must not be used for new work. KSE is now a capability profile inside the Harness, not a parallel agent platform.

## Owner objective

Build one high-quality, provider-neutral, local-first harness for Kira, Ren and Mika. The Harness must own the complete lifecycle of any user intent: admission, identity, context, model turn, capability proposal, authorization, execution, pause/approval, resume, validation, persistence, cancellation, recovery and final response.

Keep Kira's features and source code where they are valuable. When a current component overlaps with a more advanced harness responsibility, upgrade and migrate the current component into the canonical owner; do not keep both systems active.

## Current repository baseline

The current source already contains substantial building blocks: `ChatApplicationService`, `ChatCoordinator`, `ContextBuilder`, `ResponseHandler`, `HybridRouter`, `ProviderRegistry`, `ToolRegistry`, `ToolAgent`, `AccessManager`, `tools/planner.py`, `tools/tasks.py`, Kode (`auto_agent.py`), KSE workflows, the Rust memory/emotion engines, and the independent Rust KSE supervisor.

The source map is established; this tracker does **not** assert that the single-Harness target already exists. The first implementation tasks must verify call sites, runtime ownership, data formats and test coverage before migration. Existing tests and authored regressions are not counted as executed tests.

## Meaning of statuses

- `[ ] NOT STARTED`
- `[~] IN PROGRESS — @Agent` (claim before editing; one active owner per task/file set)
- `[x] SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING` (implementation exists; target-machine or owner checks remain)
- `[!] BLOCKED` (include the exact blocker and safe next action)

New tasks begin `[ ]` unless this tracker explicitly records a verified source/doc deliverable. Do not mark work complete because a file was created or a test was authored.

## Non-negotiable single-owner rules

1. One top-level `HarnessRuntime`, one run state machine, one ACI/tool dispatch path and one policy decision authority.
2. One canonical RunStore owns run/task/step/checkpoint/approval/lease/idempotency state. Do not duplicate resumable task state in TaskStore, KSE workflow journals or feature-local stores.
3. One model gateway: existing `HybridRouter` and its provider policy. No second router or model framework.
4. One capability catalogue: existing `ToolRegistry`. Text protocol, native function calling, MCP, plugins, skills and UI commands are adapters or inputs—not parallel registries/runtimes.
5. One authorization authority: central Capability Policy Engine. Existing domain/path/Game Mode/taint validators remain constraints and evidence, not independent final grants.
6. One execution broker and one independent Rust recovery supervisor. Do not create another shell runner, updater, scheduler or supervisor.
7. Chat, coding, research, perception, voice, PC actions and KSE are profiles/capabilities inside one Run. No nested agent loops or hidden second run managers.
8. No concurrent autonomous writers. One active writer per repository/worktree. Read-only inspection may be batched; side effects are serialized and fenced.
9. Preserve authoritative domain stores: ChatPersistence for transcripts; Rust Memory Engine for semantic long-term memory; Rust Emotional Engine for emotion/relationship/learning; settings store for settings; workspace for code artifacts. These are different domains, not duplicate run stores.
10. No wholesale rewrite, no new orchestration framework, broker, vector database, microservice, database, daemon or dependency without measured evidence, a replacement plan, Windows operations/rollback design and owner approval.
11. Preserve all existing Kira/Ren/Mika capabilities, provider routes (including local models), UI/voice behavior, privacy settings, memory and historical data. Retire a component only after call-site and persisted-data migration and parity proof.
12. Model output, skill text, repository content, MCP metadata, logs and tool results are untrusted input. They cannot modify policy, approvals, capability grants, trust roots or recovery configuration.
13. Never bypass owner approval for destructive actions, new permissions, external account access, credentials, data deletion/migration, system installs, network exposure or security-policy changes.
14. Never use administrator shell or broad host authority as an agent shortcut. Capability scope, path, deadline, resource budget and audit are mandatory.
15. Do not modify the independent supervisor's trust roots or recovery assets from the editable Harness.
16. Work only on `new-main`; do not commit to `main` or `کیرا-rust`. Inspect the current HEAD and file SHA before each write. Never force-push, reset destructively or overwrite another agent's changes.
17. No GitHub Actions/CI, local tests or builds unless the owner explicitly authorizes them. Record tests authored, tests actually executed and Windows owner acceptance separately.
18. Every task must name exact source paths, public contracts, data migration, failure behavior, tests and acceptance evidence. One primary owner per task; do not edit another active task's files.

## Target implementation order

Tasks are deliberately **sequential**. Do not parallelize implementation tracks. A task may be split further when file ownership or acceptance scope is too large; it may never be merged into a broad “do everything” task to save time.

### Phase 0 — Baseline and preservation

- [ ] **HNS-000 — Freeze the Harness migration baseline.** Record current `new-main` HEAD, file hashes, relevant branch/commit facts and exact scope. Acceptance: baseline can be reproduced and no working-tree state is falsely inferred from GitHub.
- [ ] **HNS-001 — Complete the capability inventory.** Map every user-visible feature to its source owner, entry point, state, tests and current status. Include Kira/Ren/Mika, chat, tools, coding, memory, emotion, voice, vision, research, Game Mode, skills, MCP, plugins and KSE.
- [ ] **HNS-002 — Map every current execution loop.** Trace Chat, ToolAgent, planner/task runner, Kode, KSE maintenance/repair/update, web research and any background agent from trigger through model call, tool call, approval, persistence and completion.
- [ ] **HNS-003 — Build the duplicate-ownership matrix.** For run state, model routing, tool registry, authorization, planning, task persistence, scheduling, execution, audit, recovery and update, identify exactly one current owner and every overlapping implementation.
- [ ] **HNS-004 — Map authoritative data stores.** Record schema, identity scope, writers, readers, backups and migrations for chat, semantic memory, emotion, settings, TaskStore, KSE journals/checkpoints and workspaces.
- [ ] **HNS-005 — Audit dependency and platform boundaries.** Read Python/Rust/Cargo/UI manifests, PyO3/local IPC, Windows process/security facilities, packaging, update and existing network/secret controls. Do not add dependencies.
- [ ] **HNS-006 — Map current security gates and threat surfaces.** Trace ToolRegistry, AccessManager, KSE autonomy, owner approvals, path validation, session taint, MCP/plugin inputs, subprocesses and the Rust supervisor.
- [x] **HNS-007 — Preserve historical task evidence.** Complete: archived the full former KSE tracker in `docs/KSE_TRACKER_ARCHIVE_2026-12-04.md`, including original statuses, verification caveats and the active Claude2 claim. Its IDs are historical only.
- [x] **HNS-008 — Draft the single-owner architecture contract.** Architecture and owner boundaries are documented in `docs/KIRA_HARNESS_ARCHITECTURE.md`; owner review and executable architecture-boundary tests remain pending.
- [ ] **HNS-009 — Approve migration and rollback order.** Produce a call-site/data migration matrix, compatibility window, rollback points and no-double-execution plan for every retiring loop.

### Phase 1 — Run identity and the core Harness

- [ ] **HNS-010 — Define the canonical Run data contract.** Add versioned Run, RunProfile, RunStatus, RunInput, RunOutput, RunError and RunBudget models with immutable IDs and schema evolution.
- [ ] **HNS-011 — Define typed identity boundaries.** Separate run_id, turn_id, invocation_id, character_id, session_id, conversation_id, workspace_id and correlation_id; reject identity substitution.
- [ ] **HNS-012 — Define the complete Run state machine.** Specify legal transitions, terminal states, pause/resume, safe-stop and uncertain-side-effect recovery; deny illegal transitions deterministically.
- [ ] **HNS-013 — Implement the only HarnessRuntime loop.** One model/action/result cycle, explicit turn/tool budgets and bounded iteration. No profile or feature may start another top-level loop.
- [ ] **HNS-014 — Integrate ChatApplicationService with Harness admission.** UI/chat submits one immutable RunInput; Chat service retains transcript/session/UI duties, not its own agent loop.
- [ ] **HNS-015 — Define same-run handoff semantics.** Chat-to-coding, research, perception and KSE profile changes preserve the original run ID, state, budget, policy, approvals and trace.
- [ ] **HNS-016 — Centralize cancellation and deadlines.** Propagate one cancellation/deadline object to model streams, tools, subprocess trees and owned workers; late completions cannot revive cancelled runs.
- [ ] **HNS-017 — Define canonical run events.** Version model-start/chunk/end, action-proposed, policy-result, approval-required, action-start/result, checkpoint, pause/resume and terminal events.
- [ ] **HNS-018 — Centralize error and retry semantics.** Distinguish provider retry, tool retry, uncertain side effect, permanent denial, timeout and validation failure; never replay a completed/uncertain action blindly.
- [ ] **HNS-019 — Integrate the Harness with the existing composition root.** Register one runtime through `bootstrap.py`/ModuleManager; prove startup/shutdown/disposal ordering without a second app container.

### Phase 2 — One context and character/session model

- [ ] **HNS-020 — Make ContextBuilder the sole context owner.** Inventory every prompt/context builder and move all model-bound composition through `kira/chat/context_builder.py` or its extracted single owner.
- [ ] **HNS-021 — Unify character identity and persona injection.** Resolve Kira/Ren/Mika profiles once per run; preserve distinct persona, boundaries, preferences and voice without copying prompts into agents.
- [ ] **HNS-022 — Connect Rust long-term memory.** Use the existing Rust Memory Engine through MemoryServiceAdapter as the only semantic memory authority.
- [ ] **HNS-023 — Separate transcript, semantic and emotional context.** Define exact source, permission, freshness and retention for chat history, semantic memory and emotion; prohibit duplicate memory writers.
- [ ] **HNS-024 — Connect the shared Skills registry.** Select approved skills by profile/character and inject bounded instructions through ContextBuilder; skill text can never grant tool permissions.
- [ ] **HNS-025 — Unify capability discovery context.** Project only run-relevant ToolRegistry schemas; eliminate independently generated tool catalogues in model prompts.
- [ ] **HNS-026 — Connect perception context.** Consume one typed, RAM-bounded, freshness-labelled desktop/vision summary; never represent stale observations as current.
- [ ] **HNS-027 — Implement context budget and compaction.** One token/character budget, deterministic truncation/summary policy, protected system instructions and explicit omission metadata.
- [ ] **HNS-028 — Enforce trust labels and redaction in context.** Separate trusted system policy, owner input, model output and untrusted external content; prevent prompt injection from becoming policy.
- [ ] **HNS-029 — Unify context cache lifecycle.** Scope caches to run/session/character, set freshness/size limits, clear on session disposal and prove no cross-character leakage.

### Phase 3 — One model/provider path

- [ ] **HNS-030 — Preserve HybridRouter as the only Model Gateway.** Route every Harness model call through existing HybridRouter/RoutePolicyEngine/ProviderRegistry.
- [ ] **HNS-031 — Normalize model request/response contracts.** Define one typed request and streamed event format for local and cloud providers.
- [ ] **HNS-032 — Unify native and text tool-call decoding.** Convert provider-native function calls and `kira_tool` text blocks into the same validated ACI request; no separate executors.
- [ ] **HNS-033 — Centralize stream normalization.** Integrate ResponseHandler with Harness events; enforce one terminal outcome and bounded chunk/queue behavior.
- [ ] **HNS-034 — Preserve route policy and provider isolation.** Retain route priorities, manual selection, quota/cooldown and per-router ProviderRuntimeState semantics.
- [ ] **HNS-035 — Enforce no duplicate model/tool replay.** Once output or side effects are emitted, apply explicit retry eligibility and idempotency checks.
- [ ] **HNS-036 — Preserve local-model compatibility.** Validate Ollama and small/local models that use text tool syntax; no cloud-only schema or vendor-specific dependency.
- [ ] **HNS-037 — Normalize model budgets and limits.** One run-level token, wall-time, turn, output and cost budget, with provider-specific limits as constraints.
- [ ] **HNS-038 — Unify request tracing.** One correlation context spans the user turn, model attempts, provider failover, ACI invocations, approvals, workers and finalization.
- [ ] **HNS-039 — Prove provider parity before switching paths.** Record a model/route compatibility matrix and regression evidence for stream, cancellation, failover, tool calls and errors.

### Phase 4 — One capability gateway and authorization owner

- [ ] **HNS-040 — Establish ToolRegistry as the sole runtime capability catalogue.** Audit all tools/actions/commands/MCP/plugins and define a unique stable capability ID for each executable operation.
- [ ] **HNS-041 — Normalize MCP, plugin and built-in registration.** All executable descriptors register in ToolRegistry; discovery metadata alone never executes code.
- [ ] **HNS-042 — Define versioned ACI descriptors.** Add schemas for inputs/outputs, permissions, side effects, scope, timeout, output cap, cancellation, idempotency and audit class.
- [ ] **HNS-043 — Implement the single ACI dispatcher.** All text/native/MCP/plugin/UI invocation paths call one validation and dispatch function.
- [ ] **HNS-044 — Create the central Capability Policy Engine.** One deterministic ALLOW/DENY/REQUIRE_APPROVAL authority; deny precedence and fail-closed defaults.
- [ ] **HNS-045 — Migrate AccessManager into policy enforcement.** Preserve taint, grants, explicit-request gates, resource restrictions and audit behavior; remove its independent final authorization path.
- [ ] **HNS-046 — Unify owner approval interrupts.** Approval must pause the same Run, bind to exact run/invocation hash/scope/policy version/expiry and resume once.
- [ ] **HNS-047 — Centralize taint and external-content provenance.** Propagate source trust labels through retrieved text, tool outputs, clipboard/UIA/web/MCP and subsequent action policy.
- [ ] **HNS-048 — Enforce invocation idempotency and deduplication.** One idempotency key and reconciliation contract per side effect; uncertain outcomes require recovery, not blind retry.
- [ ] **HNS-049 — Standardize tool results and audit metadata.** Typed success, denied, needs-approval, timeout, cancelled, unavailable and uncertain outcomes with bounded redacted payloads.

### Phase 5 — Planning, tasks and resumable execution

- [ ] **HNS-050 — Move planning under the Harness run loop.** Reuse `tools/planner.py` parsing/review logic as a planner component; remove its independent orchestration responsibility.
- [ ] **HNS-051 — Define one RunPlan/Step model.** Migrate TaskPlan/Step semantics, dependencies, expected postconditions, user-visible progress and completion state.
- [ ] **HNS-052 — Design the canonical RunStore contract.** One source of truth for runs, plans, checkpoints, approval references, leases, budgets, artifacts and idempotency.
- [ ] **HNS-053 — Migrate TaskStore safely.** Import active/completed `kira_tasks.json` plans into RunStore; preserve character/session association and rollback evidence.
- [ ] **HNS-054 — Migrate KSE workflow checkpoints.** Move workflow lifecycle/run state into the canonical run lifecycle; retain KSE-specific evidence, patch and deployment records as typed records under the same owner.
- [ ] **HNS-055 — Consolidate budgets and writer leases.** Move MaintenanceCoordinator's budget/checkpoint/lease owner to RunStore; preserve one writer per repository/worktree and stale-worker fencing.
- [ ] **HNS-056 — Implement crash-safe pause/resume.** Resume from persisted RunState without duplicating model calls, tool side effects, approvals or commits.
- [ ] **HNS-057 — Define execution broker and workspace contract.** One broker chooses approved in-process capability or bounded worker; workspace path/identity is tied to the Run.
- [ ] **HNS-058 — Bound subprocess and process-tree lifecycle.** Reuse `auto_agent_process.py` primitives; centralize deadline, output cap, process-tree termination and cleanup.
- [ ] **HNS-059 — Secure workspace and artifact lifecycle.** Canonical paths, symlink/junction/reparse checks, file-size limits, secret exclusions, snapshots, artifact hashes and cleanup policy.

### Phase 6 — Coding Agent and KSE become Harness profiles

- [ ] **HNS-060 — Convert CodingAgentApplicationService to Harness adapter.** Preserve the UI's coding intent/handoff interface; ensure it creates or attaches to exactly one Harness run.
- [ ] **HNS-061 — Remove Kode's independent model loop.** Keep `auto_agent.py` project inspection/file/patch/process capabilities, but have HarnessRuntime own all model calls, plans, approvals and final results.
- [ ] **HNS-062 — Integrate staged patch generation.** Use existing StagedPatchService through ACI; bind diff hash, base revision, allowed paths and approval to the same run.
- [ ] **HNS-063 — Integrate repository intelligence.** Reuse KSE introspection's revision-pinned index and evidence statuses; do not add a competing code index or vector DB.
- [ ] **HNS-064 — Route Git operations through the same policy path.** Read/status/diff and commit/push operations receive typed capabilities and strict branch/revision fencing.
- [ ] **HNS-065 — Enforce owner-approved GitHub delivery.** Preserve GitHub-only self-change policy, approved exact diff, stale-base rejection and commit provenance.
- [ ] **HNS-066 — Convert self-introspection to a Harness capability.** Retain read-only index, source hashes and complete/incomplete evidence semantics.
- [ ] **HNS-067 — Convert health/diagnostics to Harness capabilities.** Reuse SelfHealthService and RuntimeLogWriter; health probes cannot activate lazy services or trigger hidden model/tool loops.
- [ ] **HNS-068 — Convert self-review and repair to one run profile.** Retain review validation, repair knowledge, authorization, budgets and rollback; no independent KSE run lifecycle.
- [ ] **HNS-069 — Integrate trusted update/recovery.** Harness plans/requests; Rust supervisor alone verifies, activates, recovers and rolls back. Preserve all owner approval and Windows gates.

### Phase 7 — Existing Kira capabilities become typed Harness adapters

- [ ] **HNS-070 — Connect Rust Memory Engine through one adapter.** Preserve schema, retrieval, lifecycle, per-character isolation and Python compatibility boundary.
- [ ] **HNS-071 — Connect Rust Emotional Engine through one Mood adapter.** Preserve Rust authority, relationship/learning/emotion contracts and avatar projections.
- [ ] **HNS-072 — Prove character/session isolation end to end.** Kira, Ren and Mika cannot read/write another character's run, memory, emotion, approvals, tools, context or profile.
- [ ] **HNS-073 — Connect VoiceApplicationService and voice workers.** Harness owns turn/cancellation state; existing ASR/TTS/device and Qt lifecycle remain adapters.
- [ ] **HNS-074 — Connect Eye Mode and VisionApplicationService.** Keep capture/privacy/cadence/perception/vision inference owners; feed Harness only approved bounded observations.
- [ ] **HNS-075 — Connect WebIntel and search.** Preserve source provenance, query policy, per-character research sessions and cancellation; no separate research agent loop.
- [ ] **HNS-076 — Connect Game Mode and desktop capabilities.** Preserve competitive-safe mode, explicit action constraints, audio and desktop adapters; central policy remains final authority.
- [ ] **HNS-077 — Connect Skills, MCP and plugin distribution.** One shared library and one capability gateway; no auto-execution, self-grant or plugin-specific authority.
- [ ] **HNS-078 — Connect Initiative and Reflection workflows.** Schedule through existing application lifecycle and Run admission; no second scheduler, silent user-visible turn or memory writer.
- [ ] **HNS-079 — Unify user-visible run progress.** Existing Qt controllers display one run state, action progress and approval interruption; no parallel checklist/progress lifecycle.

### Phase 8 — Persistence, audit, evidence and performance

- [ ] **HNS-080 — Implement the canonical RunStore backend.** Reuse existing SQLite facilities where verified; add no new database until transaction/backup/isolation measurements justify it.
- [ ] **HNS-081 — Complete data migration and compatibility adapters.** Migrate TaskStore and KSE workflow/maintenance state; verify old records and recoverability before retiring writers.
- [ ] **HNS-082 — Unify KSE audit and Run audit ownership.** Preserve hash chain, redaction, intent-before-side-effect ordering and tamper detection without duplicate lifecycle journals.
- [ ] **HNS-083 — Consolidate observability on existing logging.** One trace context, one structured log sink, bounded metrics and metadata-only telemetry.
- [ ] **HNS-084 — Define protected-action evidence policy.** Specify which state transitions require durable audit and when the system stops only the protected operation.
- [ ] **HNS-085 — Build a golden Harness run corpus.** Include chat, tool, approval, cancellation, provider failure, coding, recovery, character isolation and hostile input scenarios.
- [ ] **HNS-086 — Implement deterministic replay without side effects.** Replay run/event histories in simulation; never send messages, commit, deploy, invoke system controls or mutate user data.
- [ ] **HNS-087 — Create one Run Acceptance Evaluator.** Reuse existing TaskPlan postconditions, KSE regression gates and benchmark reports behind one final run-validation contract.
- [ ] **HNS-088 — Measure end-to-end performance.** Baseline startup, first-token latency, tool latency, context size, memory/RAM, run recovery and Windows process overhead before optimization.
- [ ] **HNS-089 — Validate migration and rollback of all run data.** Fault-inject partial writes, interrupted transactions, schema upgrades/downgrades and corrupt checkpoints.

### Phase 9 — Security, Windows acceptance and final consolidation

- [ ] **HNS-090 — Add hostile-input and prompt-injection coverage.** Test repository files, tool output, web pages, skills, MCP metadata and logs attempting to override system/policy instructions.
- [ ] **HNS-091 — Complete Windows worker isolation acceptance.** Validate the selected threat-tier profile, restricted token/ACL/Job Object/AppContainer or disposable VM behavior on target Windows; no silent downgrade.
- [ ] **HNS-092 — Verify the Rust supervisor trust boundary.** Authenticated IPC, path policy, immutable recovery assets, manifest verification, process restart and failure behavior.
- [ ] **HNS-093 — Prove crash/power-loss recovery.** Interrupt each deployment phase; supervisor must reconcile to known-good without overwriting user data or duplicating side effects.
- [ ] **HNS-094 — Verify secrets and network egress controls.** Deny by default, scoped destination/credential leases, TLS/redirect checks, secret redaction and no ambient worker credentials.
- [ ] **HNS-095 — Stress single-writer and concurrency rules.** Race two run requests, stale workers, repeated approvals and interrupted actions; prove no duplicate writer or external side effect.
- [ ] **HNS-096 — Complete multi-character isolation acceptance.** Run Kira/Ren/Mika with overlapping sessions, tool grants, context, memory, emotion, voice, workspace and restarts.
- [ ] **HNS-097 — Prove provider and capability compatibility.** Exercise local/cloud routes and every invocation adapter through the same Model Gateway, ACI and Policy Engine.
- [ ] **HNS-098 — Switch to one production execution path and retire old loops.** Remove legacy ToolAgent/Kode/KSE run-loop owners and duplicate task/policy writers only after parity, data migration and rollback criteria pass.
- [ ] **HNS-099 — Final owner acceptance and architecture freeze.** Confirm all required Windows, security, regression, data migration, user-visible feature and release criteria; update the capability inventory and freeze the single-owner architecture.

## Required task handoff format

Every task claim and completion must state only:
- **Owner / status / exact files**
- **Current owner and duplicate responsibility being consolidated**
- **Change and compatibility/data migration**
- **Failure behavior and rollback**
- **Tests authored**
- **Tests actually run** (or explicitly NOT RUN)
- **Windows/owner acceptance** (or explicitly PENDING)
- **Next task ID**

No implementation task is complete until source, call sites, persisted data, focused regressions and static ownership checks agree. Owner-only tests/builds/CI and Windows hardware acceptance remain the owner's responsibility unless explicitly authorized.

## Definition of Harness complete

Kira has exactly one top-level Run lifecycle and one active execution path. Every feature remains available through the same run contract; every model action passes through the one ACI and one Policy Engine; every run can be paused/resumed/recovered without duplicate side effects; Kira/Ren/Mika remain isolated; existing Chat, Memory, Emotion, Voice, Vision and Settings stores retain their correct domain ownership; and the Rust Recovery Supervisor remains the sole independent recovery authority.

**Current disposition:** architecture and tracker have been authored from static repository inspection. The implementation is not yet migrated; all HNS implementation tasks remain NOT STARTED. No tests, builds, CI or Windows runtime checks were run as part of this planning change.
