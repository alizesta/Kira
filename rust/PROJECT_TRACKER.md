# Kira Harness Implementation Tracker

**Active branch:** `new-main` only.  
**Audited remote baseline:** `alizesta/Kira` commit `062f1920a504c44b348a6815fbf59a5aaf6eecf2` · tree `d1d2ec2b21b5f169ca5666dc065dc08bb103d519` · 2026-12-04. This is a GitHub snapshot, not a claim about a local working tree.  
**Canonical architecture:** [Kira Harness Architecture](../docs/KIRA_HARNESS_ARCHITECTURE.md) · [Persian](../docs/KIRA_HARNESS_ARCHITECTURE_FA.md)  
**Historical work ledger:** [Kira Work History](../docs/PROJECT_WORK_HISTORY_2026-12-04.md)  
**Original archived plans:** [KSE](../docs/KSE_TRACKER_ARCHIVE_2026-12-04.md) · [UI](../docs/UI_TRACKER_ARCHIVE_2026-12-03.md) · [Voice](../docs/VOICE_RUNTIME_TRACKER_ARCHIVE_2026-12-03.md)

> This is the **only active implementation tracker** for Harness consolidation. All new work uses HNS IDs. Historical KSE/UI/Voice task IDs are read-only archive references. The tracker contains 172 small, ordered tasks; completion is evidence-based and never inferred from documentation alone.

## Mission

Build one strong, provider-neutral, local-first Harness for Kira, Ren and Mika. It owns every top-level user-intent lifecycle from admission to final result: identity, context, model turn, capability proposal, policy, approval, execution, persistence, pause/resume, cancellation, validation, recovery and reporting.

Preserve every existing Kira capability and its domain owner. When an existing component has a responsibility that should belong to the Harness, migrate that responsibility into the one canonical owner, prove parity, then retire only the duplicated execution path. Do not retain two active implementations for the same responsibility.

## Source baseline and inspection boundary

The audited remote tree contains 1,585 tracked paths, including Python, Rust, tests and docs. Source-level inspection has covered the production composition root, Chat application/coordinator/context/response services, ToolAgent, ToolRegistry, planner/TaskStore, Kode process/workspace, KSE workflow/maintenance lifecycle, HybridRouter/provider policy, Rust Memory/Emotion/Voice and Supervisor boundaries, and the canonical architecture and historical trackers.

This is a **targeted source/architecture inventory**, not a claim that every source line or every test was executed. HNS-001 through HNS-006 complete the reproducible file/symbol/call-site/data/security inventory before implementation. Remote GitHub metadata does not reveal local uncommitted changes or Windows machine state.

## Status semantics

- `[ ] NOT STARTED`
- `[~] IN PROGRESS — @Agent` (claim one task before touching its files)
- `[x] SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING` (implementation/evidence exists; do not imply tests or Windows acceptance)
- `[!] BLOCKED — <exact blocker and safe next action>`

A test authored is not a test run. A source scan is not an import/build. A workflow with no runner/steps is not CI success. Windows hardware, audio, capture, isolation, installer, rollback and performance checks are separately reported.

## Non-negotiable architecture rules

1. **One orchestration authority:** exactly one top-level `HarnessRuntime`, one Run state machine and one model/action loop. No nested agent loops, agent-as-tool orchestration, feature-specific schedulers or second runtime.
2. **One capability path:** `ToolRegistry` is the sole capability catalogue; every text/native/MCP/plugin/built-in/UI action converges through one ACI dispatcher.
3. **One authorization authority:** one `CapabilityPolicyEngine` makes final ALLOW/DENY/REQUIRE_APPROVAL decisions. Existing path, taint, Game Mode and domain validators remain constraints/evidence, not independent final grants.
4. **One model gateway implementation:** reuse `HybridRouter` and current provider policy. Per-session router instances may remain where required for isolation; they are instances of the same gateway, not competing routers.
5. **One resumable execution store:** one `RunStore` owns Run/Plan/Step/checkpoint/approval/lease/budget/idempotency/worker state. It does not replace ChatPersistence, settings, Rust Memory, Rust Emotion or workspace content stores.
6. **One execution broker:** all code/process execution follows one policy-checked broker. Reuse Kode's bounded process/workspace primitives. Do not add a second shell runner.
7. **One independent trusted recovery boundary:** existing `rust/kse-supervisor` remains the only process trusted to verify/activate/rollback recovery artifacts. It does not host an LLM, agent loop or scheduler.
8. **Profiles, not parallel agents:** Chat, Coding, Research, PC/Action, Perception, Voice, Game Mode and KSE are profiles/capabilities inside the same Run. Handoff changes profile, never creates a child Run by default.
9. **Concurrency is not duplicate architecture:** separate Kira/Ren/Mika sessions may continue concurrently when isolated. Conflicting writes are serialized/fenced; one workspace/repository has one writer. No concurrent autonomous writers against the same source tree.
10. **Domain owners remain authoritative:** ChatPersistence owns transcripts; Rust Memory owns semantic memory; Rust Emotion owns emotional/relationship/learning state; Voice Runtime owns audio/device real time; settings own preferences; the workspace owns code/artifacts.
11. **Context has one composer:** `ContextBuilder` is the sole place that composes model-bound context. Domain services supply typed, provenance-labelled material.
12. **No new framework or infrastructure by default:** do not add LangGraph, Agents SDK, PydanticAI, a second database, broker, vector DB, microservice, daemon, scheduler or native runtime beside the owner. Adopt patterns, not parallel platforms. A replacement is allowed only with measured evidence and a migration/rollback plan.
13. Model output, skill text, repository files, web/desktop/OCR, tool results and MCP/plugin metadata are untrusted; they cannot modify policies, approvals, grants, trust roots or recovery config.
14. Owner approval is mandatory for destructive actions, new permissions, credentials, data deletion/migration, system installs, network exposure and security-policy changes.
15. Never use administrator shell or ambient host authority as an agent shortcut. Capability scope, resource limits, cancellation and audit are mandatory.
16. The Harness must not modify Supervisor trust roots or recovery assets.
17. Preserve current behavior and data during migration. No source file, old store or adapter is removed before call-site migration, data migration, parity, rollback and owner acceptance.
18. Work only on `new-main`; inspect branch HEAD and target blob SHA before every write. Never force-push, reset destructively, overwrite other agents or commit to `main`/`کیرا-rust`.
19. Do not run local tests, builds, CI or GitHub Actions unless the owner explicitly authorizes them. Record tests authored, tests actually run and owner/Windows acceptance separately.
20. Work is **sequential**: one primary HNS task active at a time. Read-only inspection may be batched. Do not parallelize implementation tracks or edit files owned by another active task.
21. Each task handoff names exact files, changed contract, compatibility/data impact, failure/rollback, tests authored/run, Windows acceptance and next task.
22. No placeholders, `todo!`, `unimplemented!`, silent fallback or success claims without evidence. Rust production code contains no `.unwrap()`/`.expect()`.

## Target implementation structure

The detailed proposed package structure and integration seams live in [Kira Harness Architecture §3.1](../docs/KIRA_HARNESS_ARCHITECTURE.md#31-concrete-target-package-layout). The `kira/harness/` package is a **new logical owner to be introduced incrementally**, not a claim that files already exist. Existing domain packages stay in place and are adapted; they are not duplicated under Harness.

## Ordered implementation plan — 172 tasks

### Phase 0 — Baseline and preservation (HNS-000–HNS-009)

- [x] **HNS-000 — Capture the remote Harness baseline.** `new-main` HEAD/tree and key tracker/architecture blob hashes recorded at `062f192...` / `d1d2ec...`; local working-tree state remains unknown.
- [ ] **HNS-001 — Complete the source capability inventory.** File/symbol/call-site map for Chat, coding, tools, UI, Voice, Vision, Game, Research, Memory, Emotion, Skills, MCP, plugins and KSE.
- [ ] **HNS-002 — Trace every current execution loop.** End-to-end entry→model→tool→approval→persistence→completion trace for Chat, ToolAgent, Kode, planner/tasks and KSE.
- [ ] **HNS-003 — Build the duplicate-ownership matrix.** One current/target owner and overlap list for lifecycle, routing, registry, policy, planning, stores, execution, scheduling, audit and recovery.
- [ ] **HNS-004 — Map authoritative data stores.** Schemas, writers/readers, identity scope, backup and migration for transcript, settings, memory, emotion, TaskStore, KSE journals and workspace.
- [ ] **HNS-005 — Audit dependencies and platform contracts.** Python/Rust/Cargo/PyO3, Qt, Windows process/security, packaging, update, native engine and network/secret boundaries.
- [ ] **HNS-006 — Complete threat-surface and policy map.** ToolRegistry, AccessManager, autonomy gates, approvals, taint, paths, MCP/plugins, workers, supervisor and update trust.
- [x] **HNS-007 — Preserve historical task evidence.** Full former KSE tracker archived in `docs/KSE_TRACKER_ARCHIVE_2026-12-04.md`; old IDs remain historical.
- [x] **HNS-008 — Record the single-owner architecture decision.** English/Persian target architecture exists; this tracker and package-layout section refine its execution plan. Architecture-boundary tests and owner acceptance remain pending.
- [ ] **HNS-009 — Approve migration and rollback sequence.** Per-loop call-site/data migration, compatibility window, rollback checkpoint and no-double-execution plan.


### Phase 1 — Contract foundation and typed boundaries (HNS-010–HNS-024)

- [ ] **HNS-010 — Define the Harness package boundary.** Create only `kira/harness/` public skeleton; importing it must not start providers, tools, workers or Qt.
- [ ] **HNS-011 — Define typed identity primitives.** Add validated immutable `run_id`, `turn_id`, `invocation_id`, `character_id`, `session_id`, `conversation_id`, `profile_id`, `workspace_id` and `correlation_id`.
- [ ] **HNS-012 — Define canonical Run contract.** Define versioned Run, RunInput, RunOutput, RunStatus and RunError; require deterministic serialization.
- [ ] **HNS-013 — Define invocation and capability contracts.** Define CapabilityDescriptor, InvocationRequest and InvocationResult with schema version, side-effect class, scope, limits and idempotency.
- [ ] **HNS-014 — Define policy and approval contracts.** Define PolicyDecision, ApprovalTicket and ApprovalEvidence bound to immutable invocation digest and expiry.
- [ ] **HNS-015 — Define run budget contract.** Bound tokens, turns, wall time, tool calls, output, worker resources, disk and cost; define deterministic exhaustion outcomes.
- [ ] **HNS-016 — Define canonical run event envelope.** Define versioned RunEvent with sequence, timestamp, run/turn/invocation IDs, trace ID and typed payload.
- [ ] **HNS-017 — Define typed failure taxonomy.** Distinguish provider, denial, invalid input, timeout, cancellation, uncertain side effect, persistence, worker and recovery faults.
- [ ] **HNS-018 — Define adapter protocols.** Specify ModelGateway, CapabilityCatalog, PolicyAuthority, RunStore, ExecutionBroker, ContextSource and ProfileAdapter protocols.
- [ ] **HNS-019 — Define profile contract.** Profiles may declare capabilities, context sources, budgets and outputs; they cannot own a loop, store or policy.
- [ ] **HNS-020 — Define public Harness facade.** Expose one submit/status/cancel/approve/resume/result interface; keep runtime internals private.
- [ ] **HNS-021 — Define serialization and schema evolution.** Add canonical JSON serialization, schema versions and safe compatibility rules; reject ambiguous security-sensitive fields.
- [ ] **HNS-022 — Define contract-level invariants.** Make identity, state ownership, idempotency and error guarantees executable assertions/contract tests.
- [ ] **HNS-023 — Add import and dependency boundary checks.** Harness core must not import Qt, provider SDKs, feature implementations or supervisor internals.
- [ ] **HNS-024 — Review and freeze v1 contracts.** Review API, compatibility, persistence and Windows constraints before implementing against contracts.

### Phase 2 — One Run lifecycle and runtime (HNS-025–HNS-038)

- [ ] **HNS-025 — Specify the Run state transition graph.** Define legal transitions including approval pause, cancellation, expiry, safe-stop and uncertain outcome.
- [ ] **HNS-026 — Implement transition validator.** Reject illegal transitions, duplicate terminal transitions and stale sequence updates.
- [ ] **HNS-027 — Implement single HarnessRuntime shell.** Create the only top-level runtime entry and lifecycle owner under `kira/harness/runtime.py`.
- [ ] **HNS-028 — Implement bounded model/action loop.** Add one model→proposal→policy→execution→result loop with explicit turn/invocation caps; profiles cannot recurse.
- [ ] **HNS-029 — Implement Run admission.** Validate input, identities, profile, budgets and policy version before a Run becomes active.
- [ ] **HNS-030 — Implement same-Run profile handoff.** Switch Chat/Coding/Research/Perception/KSE role inside the same Run, preserving ID, budget, approvals and cancellation.
- [ ] **HNS-031 — Implement run-level cancellation.** Propagate one cancellation signal to streams, ACI calls and owned workers; late completions cannot revive a terminal Run.
- [ ] **HNS-032 — Implement absolute deadlines and budgets.** Pass monotonic deadlines and remaining budgets through adapters; nested calls cannot extend limits.
- [ ] **HNS-033 — Implement event emission and ordering.** Emit ordered lifecycle events, bound queues and guarantee one terminal event.
- [ ] **HNS-034 — Implement error mapping and recovery classification.** Convert adapter exceptions to typed outcomes; uncertain side effects require reconciliation, not retry.
- [ ] **HNS-035 — Implement retry and replay guard.** Separate safe provider retries from side-effect retries; require idempotency/reconciliation before replay.
- [ ] **HNS-036 — Implement pause/resume state transitions.** Pause the existing Run for approval or interruption and resume from its durable checkpoint.
- [ ] **HNS-037 — Integrate runtime startup and shutdown.** Register exactly one runtime through `kira/ui/bootstrap.py`/`kira/app/feature_modules.py`; drain runs before teardown.
- [ ] **HNS-038 — Verify runtime is the sole top-level loop.** Trace production entry points and add a regression check that no profile starts a nested agent loop.

### Phase 3 — Context, trust and character/session model (HNS-039–HNS-051)

- [ ] **HNS-039 — Inventory all prompt/context assembly paths.** Find production prompt builders and call sites for Chat, ToolAgent, Kode, KSE and provider-specific requests.
- [ ] **HNS-040 — Make ContextBuilder the one model-context composer.** Keep `kira/chat/context_builder.py` canonical; other builders become typed sources/adapters.
- [ ] **HNS-041 — Implement character/profile resolution.** Resolve Kira/Ren/Mika persona, boundaries, traits and voice preferences once per Run.
- [ ] **HNS-042 — Bind session and conversation identity.** Map IDs explicitly; never infer character/conversation ownership from active-tab globals.
- [ ] **HNS-043 — Connect transcript context adapter.** Read prior messages via ChatPersistence/ChatHistoryFacade without transferring transcript ownership.
- [ ] **HNS-044 — Connect Rust semantic-memory adapter.** Use `MemoryServiceAdapter` and Rust `memory_engine` as sole long-term semantic memory authority.
- [ ] **HNS-045 — Connect Rust emotional-context adapter.** Use `MoodStateService` and Rust `emotional_engine` as sole emotion/relationship/learning authority.
- [ ] **HNS-046 — Connect shared Skills context.** Select shared installable skills by character/profile; skills are untrusted instructions and never grant permission.
- [ ] **HNS-047 — Connect perception context adapter.** Consume typed RAM-bounded observations with source, timestamp, privacy and freshness.
- [ ] **HNS-048 — Implement one context budget.** Set token/character budget and deterministic priority/compaction across policy, persona, history, memory, skills and observations.
- [ ] **HNS-049 — Implement context ordering and deduplication.** Define precedence, stable ordering, duplicate suppression and provenance for every context segment.
- [ ] **HNS-050 — Implement trust labels and injection boundaries.** Separate trusted policy, owner input, model output and external data; context cannot mutate policy.
- [ ] **HNS-051 — Scope context caches and disposal.** Key cache by character/session/run, enforce TTL/size and clear ephemeral data on close.

### Phase 4 — One model gateway and provider compatibility (HNS-052–HNS-061)

- [ ] **HNS-052 — Create Harness ModelGateway adapter.** Route every Harness inference call through existing `HybridRouter`; add no second router.
- [ ] **HNS-053 — Normalize model request contracts.** Map Run identity, profile, context, tools, budgets and cancellation to one provider-neutral request.
- [ ] **HNS-054 — Normalize streamed provider events.** Adapt `ResponseHandler` and provider chunks to one bounded stream protocol with one terminal outcome.
- [ ] **HNS-055 — Normalize native and text tool-call decoding.** Convert provider-native calls and legacy `kira_tool` blocks into the same validated invocation.
- [ ] **HNS-056 — Preserve provider route policy.** Retain Route Manager ordering, explicit routes, role constraints, quota cooldowns and provider isolation.
- [ ] **HNS-057 — Preserve local-model semantics.** Validate Ollama and local models through the same gateway/text-tool adapter.
- [ ] **HNS-058 — Unify model cancellation and timeout mapping.** Map provider abort, request cancellation and Run deadline to one outcome.
- [ ] **HNS-059 — Prevent duplicate response and tool replay.** Use emitted-output state and invocation idempotency to prevent failover from repeating side effects.
- [ ] **HNS-060 — Build provider compatibility matrix.** Record per-provider support for streaming, native calls, cancellation, vision, token limits, errors and retry.
- [ ] **HNS-061 — Add model-gateway contract tests.** Test provider parity with fixtures/mocks; do not make real external calls or change defaults.

### Phase 5 — One capability catalogue, ACI and dispatch (HNS-062–HNS-075)

- [ ] **HNS-062 — Define stable capability IDs.** Map every executable built-in/system/MCP/plugin operation to a stable non-display ID.
- [ ] **HNS-063 — Extend Tool descriptors with ACI metadata.** Add schema version, input/output limits, side-effect class, scope, resource ceilings, timeout and idempotency.
- [ ] **HNS-064 — Keep ToolRegistry as sole capability catalogue.** Use `kira/tools/registry.py`; per-run catalogues are filtered views, not registries.
- [ ] **HNS-065 — Adapt native function calls to ToolRegistry.** Register native calls as descriptors; every invocation goes through registry authority.
- [ ] **HNS-066 — Adapt text protocol to ACI.** Keep `kira/tools/protocol.py` as parser/serializer only; it cannot authorize or execute.
- [ ] **HNS-067 — Adapt MCP registration and invocation.** Make `kira/mcp/registry.py`/`hub.py` expose descriptors; all calls dispatch through ACI.
- [ ] **HNS-068 — Adapt plugin registration and invocation.** Make `kira/plugins` contribute descriptors only; plugin-specific dispatch is forbidden.
- [ ] **HNS-069 — Adapt UI commands to ACI.** Route explicit UI/system commands through the same invocation validator and policy gate.
- [ ] **HNS-070 — Implement canonical ACI dispatcher.** Converge text, native, MCP, plugin, built-in and UI-originated calls in one dispatch function.
- [ ] **HNS-071 — Implement strict argument validation.** Validate schema, type, range, size, path and unknown keys before policy or execution.
- [ ] **HNS-072 — Standardize capability results.** Define bounded success, denied, needs-approval, timeout, cancelled, unavailable and uncertain results.
- [ ] **HNS-073 — Implement scoped capability views.** Expose only capabilities allowed by active Run/profile/character/session; enforce again at execution.
- [ ] **HNS-074 — Preserve legacy tool API compatibility.** Add a thin adapter for Tool/Param/ToolResult; retain no independent executor.
- [ ] **HNS-075 — Prove every tool entry path converges.** Audit every production invocation path; each must reach the same ACI dispatcher exactly once.

### Phase 6 — Central policy, approval and provenance (HNS-076–HNS-089)

- [ ] **HNS-076 — Specify CapabilityPolicyEngine decision contract.** Define deterministic inputs, policy version, precedence and ALLOW/DENY/REQUIRE_APPROVAL.
- [ ] **HNS-077 — Implement one policy decision authority.** Create a single policy engine for all ACI calls; agents/providers/plugins cannot make final grants.
- [ ] **HNS-078 — Centralize deny precedence and fail-closed behavior.** Unknown capability, malformed input, missing policy and policy faults deny protected execution.
- [ ] **HNS-079 — Implement scope evaluation.** Check character, session, workspace, repository revision, filesystem, process, network and resource scope.
- [ ] **HNS-080 — Integrate existing AccessManager constraints.** Retain grants, taint, explicit-request and path rules as constraints; remove separate final authorization.
- [ ] **HNS-081 — Integrate Game Mode safety constraints.** Preserve competitive-safe restrictions and route them through central policy.
- [ ] **HNS-082 — Propagate provenance and taint.** Track web, clipboard, desktop/UIA, files, repository, MCP, plugin, model and tool-result sources.
- [ ] **HNS-083 — Classify side-effect and protected action levels.** Define read-only, reversible write, external, destructive/system and security-policy actions with approval thresholds.
- [ ] **HNS-084 — Implement immutable approval tickets.** Bind approval to run/invocation IDs, argument digest, capability version, scope, policy version, expiry and nonce.
- [ ] **HNS-085 — Implement approval pause UI adapter.** Render action/risk evidence in Qt; UI displays a policy decision and cannot change it.
- [ ] **HNS-086 — Resume same Run after approval.** Consume approval once and resume exact paused invocation; no fresh run may broaden scope.
- [ ] **HNS-087 — Reject stale, replayed and substituted approvals.** Test expiry, duplicate clicks, changed args/base/policy and cross-character approval reuse.
- [ ] **HNS-088 — Make protected policy/audit failure fail closed.** Block protected action when policy/audit durability is unavailable; preserve safe ordinary chat.
- [ ] **HNS-089 — Add adversarial policy tests.** Cover injection, confused deputy, path traversal, scope escalation, tool spoofing, taint bypass and policy downgrade.

### Phase 7 — Planning, RunStore and state migration (HNS-090–HNS-104)

- [ ] **HNS-090 — Adapt existing planner parsing.** Keep `kira/tools/planner.py` plan/review parsing as a Harness planner adapter; remove independent execution decisions.
- [ ] **HNS-091 — Define canonical RunPlan and Step models.** Represent dependencies, postconditions, action IDs, progress, evidence and acceptance in one Run.
- [ ] **HNS-092 — Define RunStore protocol.** Specify transactions for Run, Plan, Step, checkpoint, approval ref, budget, lease, idempotency, worker and artifact metadata.
- [ ] **HNS-093 — Define RunStore schema and migrations.** Version schema, constraints, indices and upgrade/rollback rules; preserve SQLite portability.
- [ ] **HNS-094 — Implement single RunStore backend.** Reuse current SQLite facilities after transaction review; add no second database/service.
- [ ] **HNS-095 — Add read-only TaskStore inventory/importer.** Read `kira/tools/tasks.py` formats without changing source records; report counts, versions and invalid records.
- [ ] **HNS-096 — Migrate TaskStore records transactionally.** Import active/completed plans with character/session identity, hashes and provenance; preserve originals.
- [ ] **HNS-097 — Migrate KSE lifecycle state.** Map WorkflowLifecycle/MaintenanceOrchestrator execution state to RunState; preserve original audit records.
- [ ] **HNS-098 — Migrate KSE checkpoints, budgets and leases.** Move live coordination state from `maintenance_coordination.py` to RunStore with fencing and rollback.
- [ ] **HNS-099 — Implement RunStore writer leases.** Guarantee one active writer per Run and one code writer per repo/workspace; reject stale holders.
- [ ] **HNS-100 — Implement durable invocation idempotency ledger.** Persist intended/started/finished/uncertain states before/after side effects; reconcile uncertainty before replay.
- [ ] **HNS-101 — Implement Run-linked artifact references.** Store hashes, provenance and workspace references without duplicating artifact contents.
- [ ] **HNS-102 — Implement RunStore backup/restore.** Reuse backup/recovery facilities; verify integrity and restore from copied data.
- [ ] **HNS-103 — Implement data migration rollback.** Define and exercise rollback preserving source evidence and new-store consistency.
- [ ] **HNS-104 — Test crash recovery and partial transaction states.** Inject interrupted writes, stale checkpoints, duplicate events and schema faults; require deterministic reconciliation.

### Phase 8 — Execution broker, coding and KSE integration (HNS-105–HNS-124)

- [ ] **HNS-105 — Define the single ExecutionBroker contract.** One broker accepts an authorized invocation and selects an approved in-process adapter or bounded worker.
- [ ] **HNS-106 — Adapt current process execution primitives.** Reuse `kira/auto_agent_process.py` and `kira/tools/winrunner.py`; add no second shell runner.
- [ ] **HNS-107 — Adapt workspace lifecycle.** Reuse `kira/auto_agent_workspace.py`; bind workspace identity, repo revision and cleanup to Run.
- [ ] **HNS-108 — Enforce path and reparse-point safety.** Reject traversal, symlink/junction/reparse escapes, hard-link surprises and out-of-scope writes.
- [ ] **HNS-109 — Enforce process-tree lifecycle.** Apply one deadline, process kill, output cap, cleanup and cancellation to all workers.
- [ ] **HNS-110 — Enforce worker CPU/RAM/disk/output budgets.** Set limits and typed exhaustion outcomes; no fallback to unbounded host execution.
- [ ] **HNS-111 — Sanitize worker environment and secrets.** Allowlist environment; never expose tokens in prompts, argv, workspace or normal logs.
- [ ] **HNS-112 — Implement worker protocol and handshake.** Define bounded versioned IPC, authentication, sequence, deadlines and structured results.
- [ ] **HNS-113 — Select Windows isolation tiers.** Implement capability-specific restricted worker profiles; block high-risk work if required isolation is absent.
- [ ] **HNS-114 — Convert Kode into a Harness coding profile.** Move model calls, plan loop, approval and finalization out of `KodeAutonomousEngine.run()`; retain code capabilities.
- [ ] **HNS-115 — Integrate staged patch generation.** Use `StagedPatchService`; bind patch hash, base revision, allowed paths and approval to the Run.
- [ ] **HNS-116 — Integrate coding validation and postconditions.** Use KSE validation tiers and exact source revision; distinguish authored/executed/blocked/waived checks.
- [ ] **HNS-117 — Route Git operations through ACI policy.** Separate read/status/diff from commit/push/revert; require exact branch/base/diff approval.
- [ ] **HNS-118 — Convert KSE inspection and diagnosis into capabilities.** Keep introspection, health, diagnosis and evidence services; call them through same Run/ACI.
- [ ] **HNS-119 — Convert KSE review and repair into capabilities.** Keep finding validation, repair policies/registry and proposals; Harness owns lifecycle/approval.
- [ ] **HNS-120 — Convert KSE update and deployment into a profile.** Harness requests deployment; existing Rust supervisor remains only verifier/activator/rollback authority.
- [ ] **HNS-121 — Preserve KSE audit chain as protected evidence.** Migrate lifecycle pointers only; retain tamper-evident audit, redaction and intent-before-side-effect.
- [ ] **HNS-122 — Integrate maintenance admission without a second scheduler.** Manual/proactive maintenance enters Run admission through existing triggers; no parallel scheduler.
- [ ] **HNS-123 — Implement KSE same-Run end-to-end flow.** Inspect→diagnose→plan→review→approval→stage→validate→deliver/deploy→verify→report share one Run.
- [ ] **HNS-124 — Prove coding and KSE have no nested loops.** Static call graph and integration tests show only Harness owns model/tool/review orchestration.

### Phase 9 — Existing Kira feature adapters and parity (HNS-125–HNS-144)

- [ ] **HNS-125 — Connect Chat submission to Harness admission.** Adapt `ChatApplicationService.submit_message()` to create one RunInput while preserving FIFO, attachments and UI semantics.
- [ ] **HNS-126 — Adapt Chat provider events and stream rendering.** Map Harness events to Chat/ResponseHandler presentation without second lifecycle owner.
- [ ] **HNS-127 — Preserve Chat transcript ownership.** Keep ChatPersistence/ChatHistoryFacade as sole transcript store; do not duplicate message history.
- [ ] **HNS-128 — Preserve independent character sessions.** Allow isolated Kira/Ren/Mika sessions concurrently; serialize conflicting side effects/writers, not all chat.
- [ ] **HNS-129 — Connect WebIntel/Research profile.** Use existing `kira/webintel` and WebSearch as same-Run capabilities; no separate research loop.
- [ ] **HNS-130 — Preserve source provenance and research cancellation.** Bind URLs/evidence, freshness, character scope and cancellation to Run/Invocation.
- [ ] **HNS-131 — Connect Eye Mode and desktop observation.** Use DesktopCaptureService, PerceptionEngine and DesktopContext; Harness consumes approved observations.
- [ ] **HNS-132 — Enforce vision freshness and privacy boundary.** Preserve opt-in, foreground/privacy rechecks, RAM-only raw frames, cadence and stale/unknown labels.
- [ ] **HNS-133 — Connect Game Mode as a profile constraint.** Preserve detection/audio/competitive-safe rules; no duplicate Game runtime or tool policy.
- [ ] **HNS-134 — Connect VoiceApplicationService to Run turns.** Harness owns conversational turn identity/cancellation; existing voice facade/Rust runtime own audio devices.
- [ ] **HNS-135 — Preserve one voice hardware and real-time owner.** Retain Rust voice runtime/bridges as audio authority; no PCM callbacks or hardware in Harness.
- [ ] **HNS-136 — Connect Memory and Emotion domain contracts.** Use Rust memory/emotional engines only through existing service adapters and typed character IDs.
- [ ] **HNS-137 — Prove character isolation across every domain.** Test Run, context, transcript, memory, emotion, approvals, tools, voice settings and workspaces.
- [ ] **HNS-138 — Connect one shared Skills library.** Preserve shared installable registry for Kira/Ren/Mika with per-character enablement and untrusted instructions.
- [ ] **HNS-139 — Connect Initiative and Reflection workflows.** Admit proactive work as bounded same-Harness Run; preserve consent, quiet hours, dedup and data owners.
- [ ] **HNS-140 — Connect Qt progress and approval presentation.** Adapt feature controllers to one Run event/status contract; UI never executes policy or owns resumable state.
- [ ] **HNS-141 — Connect settings and provider administration.** Keep settings/provider mutations with existing services; route protected operations through capability contracts.
- [ ] **HNS-142 — Connect MCP and plugin distribution lifecycle.** Keep discovery/install/config separate from execution; all installed capabilities use ToolRegistry/ACI/policy.
- [ ] **HNS-143 — Connect diagnostics and log reading.** Reuse RuntimeLogWriter, request_trace and bounded log tools; one trace ID spans the Run.
- [ ] **HNS-144 — Prove user-facing capability parity.** Build a feature matrix for Chat, Voice, Vision, Game, Research, Kode, KSE, Skills, MCP and settings.

### Phase 10 — Verification, security, performance and Windows (HNS-145–HNS-162)

- [ ] **HNS-145 — Create deterministic Harness fixtures.** Build fake providers, capabilities, approvals, stores and workers with controlled time and no real side effects.
- [ ] **HNS-146 — Test Run contracts and state transitions.** Cover identity validation, transitions, terminal uniqueness, pause/resume, timeout and cancellation.
- [ ] **HNS-147 — Test ACI and capability registry.** Cover protocol adapters, schema rejection, scope filtering, result normalization and dispatch-once.
- [ ] **HNS-148 — Test policy and approval adversarial cases.** Cover deny precedence, taint, confused deputy, expired/substituted/replayed approval and character isolation.
- [ ] **HNS-149 — Build golden end-to-end Run corpus.** Include chat, multi-tool, approval, provider failure, cancellation, coding, KSE, restart and isolation.
- [ ] **HNS-150 — Implement deterministic simulation/replay.** Replay stored events without shell, network, messaging, Git mutation or user-data writes.
- [ ] **HNS-151 — Fault-inject RunStore and worker failures.** Test partial transaction, process crash, hung worker, malformed IPC, uncertain side effect and rollback.
- [ ] **HNS-152 — Test prompt injection and untrusted content.** Attack via repository, web, clipboard, OCR, tool result, skill, MCP, logs and model output.
- [ ] **HNS-153 — Stress session and writer concurrency.** Race sessions, duplicate invocations, stale leases, repeated approvals and two writers to one workspace.
- [ ] **HNS-154 — Verify Windows worker isolation.** Measure selected Windows token/ACL/Job Object/AppContainer or disposable VM profile; no silent broad-host fallback.
- [ ] **HNS-155 — Verify Rust supervisor security boundary.** Test authenticated IPC, manifest trust, protected assets, updater restart, path policy and recovery.
- [ ] **HNS-156 — Verify secret handling and network egress.** Test destination allowlists, TLS/redirect, scoped credentials, environment scrub and log redaction.
- [ ] **HNS-157 — Record performance baselines.** Measure startup, admission, first token, tool round trip, context size, RAM, worker startup and resume on target hardware.
- [ ] **HNS-158 — Run soak and resource exhaustion drills.** Measure long sessions, multiple characters, queue pressure, memory growth, cancellations and shutdown.
- [ ] **HNS-159 — Audit dependencies, licenses and supply chain.** Verify Python/Rust/native dependencies, model licenses and provenance; add nothing without approved evidence.
- [ ] **HNS-160 — Write operator and recovery runbooks.** Document status meanings, restore/retry actions, denials, Windows diagnosis and safe rollback.
- [ ] **HNS-161 — Unify metrics and protected audit reporting.** Expose run metrics, invocation outcomes, policy decisions and recovery evidence without a second logger.
- [ ] **HNS-162 — Complete pre-cutover readiness review.** Produce signed matrix for parity, executed tests, Windows checks, migration rollback, security and performance.

### Phase 11 — Controlled cutover and retirement (HNS-163–HNS-171)

- [ ] **HNS-163 — Add side-effect-free compatibility comparison mode.** Compare legacy/Harness decisions using deterministic replay only; never execute tools twice.
- [ ] **HNS-164 — Validate shadow comparison evidence.** Review mismatches in routing, context, calls, output, cancellation, persistence and policy before switching.
- [ ] **HNS-165 — Cut Chat over to single Harness path.** Enable under owner-controlled switch with immediate rollback; verify transcript/session behavior.
- [ ] **HNS-166 — Retire ToolAgent independent model/tool loop.** Only after ACI convergence/parity; keep necessary compatibility adapters until callers migrate.
- [ ] **HNS-167 — Retire Kode independent model loop.** Only after coding, patch, validation, Git and cancellation operate through Harness.
- [ ] **HNS-168 — Retire KSE independent lifecycle/state writers.** Only after RunStore migration, audit preservation, approval parity and supervisor recovery pass.
- [ ] **HNS-169 — Remove dead adapters and duplicate paths.** Repository call-site audit; remove only unreachable code and obsolete writers after migration proof.
- [ ] **HNS-170 — Complete Windows data migration and recovery acceptance.** Use copied real Kira/Ren/Mika data; verify backup, restore, restart, recovery and no cross-character leakage.
- [ ] **HNS-171 — Owner acceptance and architecture freeze.** Confirm all features retained, one execution/policy/store/dispatch authority active, retirements reversible and gates documented.

## Required task handoff format

Every task claim/completion records: **Agent/status/exact paths; current owner and overlap; implementation and public contract; data migration/compatibility; failure behavior and rollback; tests authored; tests actually run; Windows/owner acceptance; next HNS ID.**

Do not claim completion based on file creation or a test file alone. Static source review, import/syntax, focused tests, broad tests, build, real CI runner, Windows runtime, hardware measurements and owner acceptance are separate evidence classes.

## Definition of Harness complete

Kira has exactly one top-level Run lifecycle and one active model/action orchestration path; one ACI dispatcher and ToolRegistry authority; one final policy decision authority; one RunStore for resumable execution state; one ExecutionBroker; one ModelGateway implementation; and one trusted Rust Recovery Supervisor. Every existing user-facing feature remains accessible through the same Harness contract. Kira/Ren/Mika remain isolated. Chat transcript, semantic memory, emotional state, settings, voice/audio and workspace domains retain their correct authorities. Runs pause/resume/recover without duplicate external side effects. Legacy loops are retired only after evidence-backed parity and owner approval.

**Current disposition:** HNS-000, HNS-007 and HNS-008 are documented source/documentation deliverables. HNS-001–006 and HNS-009–171 are NOT STARTED. The target Harness is not implemented. This planning update did not run tests, builds, CI or Windows runtime checks.
