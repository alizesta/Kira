# Kira Harness Architecture

**Status:** Approved target design for implementation planning; this document does not claim that the target architecture is already implemented.  
**Repository:** `alizesta/Kira` · **Baseline:** `new-main` at 2026-12-04  
**Historical implementation record:** [Archived Harness tracker](HARNESS_IMPLEMENTATION_TRACKER_ARCHIVE_2026-12-08.md)  
**Current product target:** [Rust Core + single Web UI + Tauri architecture](PLATFORM_REBUILD_ARCHITECTURE.md)  
**Previous KSE tracker:** [Archived snapshot](KSE_TRACKER_ARCHIVE_2026-12-04.md)

## 1. Decision

Kira will have **one application harness, one top-level run loop, one capability gateway, one authorization decision path, one run-state owner and one execution lifecycle**.

We are not installing LangGraph, OpenAI Agents SDK, PydanticAI or another agent framework beside the current stack. That would create a second runtime, second state model, second tool router and another source of truth. We will take the strongest architectural patterns from mature harnesses and implement them in Kira's existing modular monolith, using its current model routing, tool contracts, Rust engines, Windows UI and local-provider support.

A harness is the trusted control plane around a model: it owns the run loop, context, model calls, tool dispatch, approvals, tracing, durable run state, cancellation and recovery. Execution compute is a separate capability: it runs scoped work in a bounded environment and returns structured evidence. This control-plane/compute-plane separation is the key design boundary, not a reason to create a cloud service or a second app. The current industry descriptions make the same distinction between harness state and sandbox session/workspace state.

### Non-negotiable architecture invariants

1. Exactly one top-level `HarnessRuntime` advances a user task from admission to a final result.
2. Chat, coding, web research, desktop/vision, Game Mode and KSE are **run profiles/capabilities**, not independent agents with their own loops.
3. A specialist handoff changes the active profile/role inside the same run. It does not silently create a nested runner, independent approval queue or second task state machine.
4. Every model-proposed action enters the same ACI/Tool Registry and the same deterministic policy decision path.
5. The same run is paused and resumed after approval or interruption; it is not restarted as a new task. This preserves the useful approval-interruption pattern used by mature SDKs.
6. Only the existing `HybridRouter` owns provider selection, retry/failover and provider transport policy. The harness calls it; it does not add another provider router.
7. Only the existing `ToolRegistry` becomes the runtime capability catalogue. Text tool syntax, native function calling, MCP, plugins and UI commands are adapters into that catalogue—not competing dispatch systems.
8. Only one canonical run store owns resumable run/task execution state. Chat transcripts, long-term memory and emotional state remain separate domain data because they are not interchangeable stores.
9. Only one independent Rust Recovery Supervisor owns recovery that must survive a failed/compromised Python process. It is not a second agent, scheduler or policy planner.
10. No multiple autonomous agents, simultaneous code writers, duplicate schedulers, duplicate loggers, duplicate tool registries, duplicate policy engines, duplicate provider gateways or per-feature run loops.

## 2. What stays, what is consolidated

| Current Kira component | Decision | Target responsibility |
|---|---|---|
| `kira/ui/bootstrap.py`, `kira/app/feature_modules.py`, `ModuleManager`, `DependencyContainer` | **KEEP** | Single composition root, DI and application lifecycle. Harness is registered here, not bootstrapped as a second application. |
| `ChatApplicationService` | **KEEP / NARROW** | Chat-facing application adapter: accept UI intent, bind session/conversation, persist transcript, publish UI events and render lifecycle. It must not own a competing model/tool loop. |
| `ChatCoordinator`, `SessionManager`, `ResponseHandler` | **KEEP / INTEGRATE** | FIFO admission, session identity and provider-event normalization remain specialized primitives called by the single run lifecycle. |
| `ContextBuilder` | **KEEP / EXTEND** | The only canonical context-assembly pipeline for profile, conversation, memory, skills, tools, perception and budget. |
| `HybridRouter`, `RoutePolicyEngine`, `ProviderRegistry`, `ProviderRuntimeState` | **KEEP** | The only model/provider gateway. No second router or model-selection framework. |
| `ToolRegistry` | **KEEP / UPGRADE** | The only executable capability registry and dispatch entry. Every callable capability receives a typed descriptor and policy metadata. |
| `ToolAgent.run()` and its model/tool round loop | **CONSOLIDATE** | Its tool reasoning/turn loop migrates into `HarnessRuntime`. Keep session state, tool result formatting and safety behavior only where they are not duplicated by canonical services. |
| `tools/protocol.py` | **KEEP AS ADAPTER** | Parse/serialize legacy text tool calls and stream gates into canonical ACI invocations. It must not dispatch tools or authorize them independently. |
| Native function calling | **KEEP AS ADAPTER** | Convert provider-native calls into the same ACI invocation. Same validation, policy and execution path as text calls. |
| `tools/planner.py`, `tools/tasks.py` | **CONSOLIDATE** | Planning becomes a `RunPlan` within Harness state. TaskStore becomes a compatibility/migration adapter to the canonical RunStore; no independent execution lifecycle. |
| `AccessManager` in `tools/sysaccess.py` | **KEEP / REHOME AUTHORITY** | Preserve session taint, grants and resource-scoping behavior. Its final authorization decision is delegated to the single Capability Policy Engine; it cannot be a second policy authority. |
| `kira/auto_agent.py` (Kode), `auto_agent_process.py`, `auto_agent_workspace.py` | **KEEP EXECUTION ADAPTERS / CONSOLIDATE LOOP** | Preserve project-copy, bounded subprocess, file, diff and patch capabilities. Remove the independent model/agent loop and invoke them as Harness capabilities. |
| `kira/app/coding_agent_application.py`, `chat_code.py`, `code_agent.py` | **KEEP / ADAPT** | Preserve UI handoff and coding interfaces; route all coding runs through the one HarnessRuntime. |
| `kira/kse/*` | **KEEP DOMAIN CAPABILITIES / CONSOLIDATE LIFECYCLE** | Introspection, health, diagnosis, review, repair, update, staged patch and acceptance become KSE run profiles/capabilities. Their independent orchestrator/run-state ownership is merged into the canonical Harness runtime/store. |
| `kira/kse/workflow_lifecycle.py`, `maintenance_orchestrator.py`, `maintenance_coordination.py` | **CONSOLIDATE** | Preserve audit semantics, approvals, leases, budgets and recovery invariants; merge the lifecycle/checkpoint owner into one run state machine and RunStore. Do not lose hash-linked audit evidence. |
| `kira/memory.py`, `kira/services/memory_service.py`, `rust/memory_engine` | **KEEP WITH CLEAR DOMAIN OWNERSHIP** | Rust memory_engine remains the sole long-term semantic memory owner; Python service is its application adapter. `kira/memory.py` remains chat-history compatibility only until callers are migrated. |
| `rust/emotional_engine`, `kira/services/mood_service.py`, `kira/emotion/*` | **KEEP** | Rust owns character-scoped emotional state/behavior; Mood service adapts it; Python/avatar code presents it. No second emotion authority. |
| `kira/chat/persistence.py` and SQLite chat repositories | **KEEP** | Sole owner of durable chat transcript/conversation history. It is not replaced by RunStore. |
| `kira/skills/registry.py`, `skills/service.py` | **KEEP / CONNECT** | One shared installable skill catalogue with per-character enablement and untrusted-instruction boundaries; skills do not become an alternative executable tool registry. |
| `kira/mcp/*`, plugins and external tools | **ADAPT** | Discovery/configuration adapters produce validated capability descriptors; invocation always goes through ToolRegistry/ACI and central policy. No plugin-specific execution gateway. |
| `vision_orchestrator.py`, `vision_pipeline.py`, `perception/*`, `VisionApplicationService` | **KEEP / SINGLE OWNERSHIP MAP** | Capture, perception/change detection and vision inference remain separate domain responsibilities. Harness receives one bounded, freshness-labelled observation/context adapter; no second run loop. |
| Voice, Game Mode, WebIntel, News, Avatar and UI | **KEEP AS CAPABILITIES / ADAPTERS** | Existing domain logic and platform integrations remain. Harness coordinates when a run needs them; UI/device lifecycle remains in the Qt layer. |
| `RuntimeLogWriter`, `request_trace`, KSE audit | **CONSOLIDATE OBSERVABILITY** | Existing structured logger remains the log sink. One correlation/trace context spans runs, model calls, tools, approvals and recovery. Durable audit is a protected subset, not a second full telemetry system. |
| `rust/kse-supervisor` | **KEEP AS THE ONLY INDEPENDENT SUPERVISOR** | Minimal trusted recovery/deployment/security boundary; no LLM, agent loop or duplicate application orchestration. |

**Important:** Similar names do not prove duplicate behavior. Files are retired only after call-site, public API, persisted-data and compatibility migration evidence exists. “Consolidate” means transfer the responsibility and prove parity before removing the old owner.

## 3. Target architecture

```mermaid
flowchart TB
  UI[Qt UI / Voice / Desktop adapters] --> APP[Existing Kira application services]
  APP --> HR[Single HarnessRuntime]
  HR --> SM[Single RunStateMachine]
  HR --> CTX[Canonical ContextBuilder]
  CTX --> PROF[Character/Profile + Session]
  CTX --> MEM[Rust Memory Engine adapter]
  CTX --> SK[Shared Skills]
  CTX --> OBS[Freshness-labelled perception]
  HR --> MR[Existing HybridRouter]
  MR --> PR[ProviderRegistry / providers]
  HR --> ACI[Single ACI / ToolRegistry]
  ACI --> POL[Single Capability Policy Engine]
  POL -->|deny| HR
  POL -->|approval interrupt| OWNER[Owner / UI approval]
  OWNER -->|resume same RunState| HR
  POL -->|allow| EXEC[Capability execution adapter]
  EXEC --> DOMAIN[Existing Kira domain services]
  EXEC --> WORKER[On-demand isolated compute worker]
  WORKER --> SUP[Independent Rust Recovery Supervisor]
  HR --> STORE[Canonical RunStore]
  SUP --> STORE
  HR --> TRACE[Existing structured logging + protected audit]
```

This is a **single-process modular monolith** for Kira's normal application/harness path. Only concrete isolation/recovery boundaries cross processes: the on-demand worker and the independent Rust supervisor. A process is not created per tool call. Related safe operations can be batched in one worker job, while every invocation is still policy-checked and audited.

## 3.1 Concrete target package layout

The following is the **logical target layout** for the one Python Harness owner. These files do not all exist yet. Create them incrementally only when their HNS task starts; do not generate empty scaffolding in advance.

```text
kira/harness/
  __init__.py
  api.py                    # the only public submit/status/cancel/approve/resume facade
  runtime.py                # the single top-level Run/model/action loop
  contracts/
    identity.py              # typed run/turn/invocation/character/session/workspace IDs
    run.py                   # Run, RunInput/Output, RunStatus, RunError
    capability.py            # CapabilityDescriptor and Invocation contracts
    policy.py                # PolicyDecision and ApprovalTicket contracts
    events.py                # versioned RunEvent envelope
    budgets.py               # run/turn/invocation resource limits
  lifecycle/
    state_machine.py         # only Run transition authority
    admission.py             # validation and creation of a Run
    cancellation.py          # deadline and cancellation propagation
  profiles/
    base.py                  # profile configuration; never an agent loop
    chat.py
    coding.py
    research.py
    desktop.py
    voice.py
    kse.py
  adapters/
    context.py               # delegates composition to existing ContextBuilder
    model.py                 # delegates inference to existing HybridRouter
    tools.py                 # delegates catalogue/validation to existing ToolRegistry
    chat.py                  # ChatApplicationService and transcript adapter
    memory.py                # MemoryServiceAdapter
    emotion.py               # MoodStateService
    voice.py                 # VoiceApplicationService / Rust Voice facade
    vision.py                # VisionApplicationService / DesktopContext
    research.py              # WebIntel/WebSearch
    kse.py                   # KSE domain services and supervisor requests
    ui.py                    # Qt event/approval projection
  aci/
    descriptors.py           # typed capability metadata
    decoders.py              # native/text protocol normalization only
    dispatcher.py            # the one invocation dispatch path
    results.py               # normalized capability results
  policy/
    engine.py                # the only final ALLOW/DENY/REQUIRE_APPROVAL decision
    approvals.py             # immutable, one-use approval lifecycle
    provenance.py             # trust labels and taint propagation
  planning/
    models.py                # RunPlan and Step
    adapter.py               # reuse current planner logic
  persistence/
    protocol.py              # canonical RunStore contract
    sqlite_store.py          # the sole Run/Task/checkpoint state backend
    migrations/              # versioned import/rollback steps
  execution/
    broker.py                # the only authorized execution boundary
    worker_protocol.py       # bounded authenticated worker IPC
    workspace.py             # adapter to existing workspace implementation
```

### Ownership and integration constraints

- `HarnessRuntime` is one application service capable of managing multiple isolated Run instances. It does **not** mean all characters or chats must be serialized behind one global conversation. Independent Kira/Ren/Mika sessions may progress concurrently; same-workspace/repository writes are leased and serialized.
- `ContextBuilder` remains the only context composer at `kira/chat/context_builder.py`. `adapters/context.py` is a thin integration seam, not a second prompt builder, memory retriever or context cache.
- `adapters/model.py` wraps `HybridRouter` from `kira/hybrid_ai.py`; it must not implement provider selection, fallback or another health/cooldown table.
- `adapters/tools.py` and `aci/dispatcher.py` use `kira/tools/registry.py` as the one catalogue and invocation authority. MCP, plugins, native function calls and `kira_tool` text are adapters into it.
- Chat transcript data remains in `kira/chat/persistence.py`; semantic memory remains in Rust `memory_engine`; emotion/relationship/learning remains in Rust `emotional_engine`; settings remain in the existing settings store. RunStore stores execution lifecycle only.
- Existing `kira/app/module_manager.py`, `DependencyContainer` and `kira/ui/bootstrap.py` continue to own application composition and service startup/shutdown. They are not another agent scheduler and are not replaced as a preliminary step.
- Coding reuses `auto_agent_process.py`, `auto_agent_workspace.py` and KSE staged-patch/validation services through the broker. Their independent model/run loops are migrated; their useful bounded execution and evidence logic is retained.
- Rust remains authoritative for Memory, Emotion and real-time Voice domains, low-level shared primitives and the existing trusted `rust/kse-supervisor`. Do **not** create `rust/harness-runtime`, a second Rust task scheduler, or a duplicate Rust application lifecycle.
- The independent supervisor is the sole trusted recovery process. The on-demand worker is a constrained compute adapter, not an agent or another orchestration authority.

### Canonical contracts at the boundary

The public facade accepts one immutable RunInput. Internally, typed contracts keep `run_id`, `turn_id`, `invocation_id`, `character_id`, `session_id`, `conversation_id`, `profile_id`, `workspace_id` and `correlation_id` distinct. Every capability proposal becomes one InvocationRequest; one policy decision authorizes, denies or interrupts that exact digest. Every external side effect has an idempotency key and durable intent/result evidence. An unknown outcome is reconciled before retry. Profiles can narrow capability access but cannot grant permissions or create nested runs.

## 4. Canonical run lifecycle

All user work—chat answer, multi-step PC task, code edit, web research, Eye Mode request or KSE maintenance—enters the same lifecycle.

`CREATED → ADMITTED → CONTEXT_READY → MODEL_TURN → ACTION_PENDING → POLICY_CHECK → (APPROVAL_REQUIRED ↔ PAUSED) → ACTION_RUNNING → ACTION_RESULT → MODEL_TURN → FINALIZING → COMPLETED`

Terminal alternatives: `FAILED`, `CANCELLED`, `EXPIRED`, `SAFE_STOP`, `RECOVERY_REQUIRED`.

Rules:
- One `run_id` per top-level user intent; one `turn_id` per model turn; one `invocation_id` per capability call.
- `character_id`, `session_id`, `conversation_id`, `profile_id`, `workspace_id` and `correlation_id` are distinct typed identities. Never infer one from another.
- A handoff changes the active run profile but keeps the same `run_id`, checkpoint, budget, approvals, trace and cancellation owner.
- Approval pauses the same run with a persisted, immutable invocation hash, exact arguments summary/hash, scope, expiry and policy version. Approval cannot be reused for a different invocation.
- A rejected approval, timeout or expired grant returns a typed result and does not silently retry the side effect.
- A run never retries a side effect until its prior outcome is reconciled. Model/provider retries cannot duplicate a tool call.
- Cancellation flows from run to model stream, tool call, worker process tree, voice/vision workers where owned, and finalization.
- Streaming output may be rendered incrementally, but transcript persistence and final status are committed through the existing Chat persistence owner.
- A run is resumable from durable RunState; workspace contents/snapshots and a connected worker session are separate state surfaces.

The run lifecycle must be explicit and deterministic. The model may suggest a transition or action but cannot mutate RunState, approvals, budgets or capability grants.

## 5. The single canonical owners

| Concern | Sole owner | Existing Kira code leveraged |
|---|---|---|
| Run lifecycle / top-level loop | `HarnessRuntime` + one `RunStateMachine` | `ChatApplicationService`, `ToolAgent`, TaskPlan, KSE workflow components are migrated behind this owner. |
| Run persistence/checkpoints | `RunStore` contract and one implementation | Migrate TaskStore and KSE run/checkpoint/budget/lease persistence; keep chat transcript, memory and emotion stores domain-owned. |
| Context assembly | `ContextBuilder` | Existing `kira/chat/context_builder.py`; add approved context providers, redaction, freshness and token budgets. |
| Model provider routing | `HybridRouter` | Existing routes, policy, ProviderRegistry and ProviderRuntimeState. |
| Tool catalogue/dispatch | `ToolRegistry` via ACI | Existing Tool, Param, ToolResult, schema validation; all protocols adapt here. |
| Authorization and approval | `CapabilityPolicyEngine` | Consolidate policy authority currently split across AccessManager and KSE-specific authorization verifiers; keep domain validators as inputs, not final authorities. |
| Execution/workspace | `ExecutionBroker` (one boundary) | Existing Kode process/workspace helpers plus Rust supervisor; no second shell runner. |
| Recovery/deployment trust | `rust/kse-supervisor` | Existing Windows deployment, IPC, path policy and recovery components. |
| Trace/logging | Existing `RuntimeLogWriter` + one trace context | Extend `request_trace`; KSE audit events are correlated protected records. |
| Character memory | `rust/memory_engine` | Python MemoryServiceAdapter remains the only consumer contract. |
| Character emotional state | `rust/emotional_engine` | MoodServiceAdapter and avatar projection. |
| Chat transcript | `ChatPersistence` | Existing SQLite repository/facades remain authoritative. |
| Skills | `kira/skills` | One shared skill library; character settings determine availability. |
| UI / device lifecycle | Existing Qt Composition Root and feature controllers | UI presents status and approval intents; it never implements harness policy. |

The stores above are not duplicate sources of the same data. Run execution state, transcript history, semantic memory and emotional state are different domains and must not be collapsed into one database or copied into parallel caches.

## 6. Run profiles, not parallel agents

- **Chat profile:** conversational response, history, persona and optional actions.
- **PC/action profile:** ToolRegistry capabilities subject to the same policy gate.
- **Coding profile:** repository map, workspace, patch lifecycle, validation and Git operations through ACI.
- **Research profile:** WebIntel/search capabilities and source evidence.
- **Perception profile:** current desktop/game observations with freshness and privacy checks.
- **Voice profile:** speech input/output and turn cancellation.
- **KSE profile:** introspection, health, self-review, repair, update and controlled maintenance.

A profile is configuration plus allowed capability set, context sources, budgets and output contract. It is **not** a new agent runtime, process, scheduler, policy or persistence owner. Specialist behavior uses a same-run handoff; avoid nested autonomous runners and agent-as-tool loops.

## 7. Policy, permissions and tool safety

Every executable capability declares:
- Stable capability ID and schema version.
- Input/output schema and strict argument limits.
- Character/session/workspace scope.
- Required permission and side-effect class.
- Filesystem/network/resource scope.
- Timeout, cancellation and output size limits.
- Idempotency requirement and audit category.
- Whether user approval is always required or conditionally required.

One deterministic policy engine returns `ALLOW`, `DENY` or `REQUIRE_APPROVAL`. Deny takes precedence. Missing policy, unknown capability, malformed arguments, stale scope, invalid path, failed audit for a protected action or policy-engine failure is fail-closed. Model output, skill text, repository files, MCP metadata and tool results are untrusted data and cannot modify policy.

Existing path validators, Game Mode safety rules, session taint tracking, tool risk declarations and KSE autonomy policy are retained as policy inputs/constraints. They do not authorize a capability independently. User approval is bound to the exact action hash, scope, run, policy version and expiry.

## 8. Persistence, memory and audit

### RunStore
The sole durable owner for top-level run state, plans/steps, pause/resume checkpoints, approval references, budgets, leases, idempotency records, worker references and run-linked artifact references. It supports migrations, transactions, recovery and one-writer fencing. Existing TaskStore and KSE orchestration persistence are migrated into it; avoid a new DB until current SQLite/transaction boundaries are measured and shown insufficient.

### Existing domain stores remain authoritative
- ChatPersistence: conversations and message transcripts only.
- Rust Memory Engine: long-term semantic memories/evidence and per-character retrieval.
- Rust Emotional Engine: per-character emotion, relationship, learning and emotional memory state.
- Settings store: user and character settings.
- Execution workspace: code/artifact contents only, separated from run metadata.

### Audit and observability
Use one trace/correlation context end-to-end. Existing structured logs remain operational logs. The durable audit journal records only security-sensitive decisions, approvals, side-effect intent/outcome, patch/deployment/recovery transitions and required checkpoints. Do not event-source the entire Kira application. If a protected action cannot be durably audited, stop that action; normal chat remains available.

## 9. Execution and recovery boundary

- Read-only repository inspection is bounded and revision-pinned.
- Low-risk in-process domain tools still pass through ACI and the central policy gate.
- File/process/code execution runs in a scoped disposable worktree and an on-demand worker with bounded CPU, RAM, time, disk, output and process tree.
- Network is denied by default for execution workers and opened only to explicit destinations/protocols.
- Secrets are never placed in prompts, command lines, environment dumps, workspace files or normal logs; use short-lived scoped leases where a secret is essential.
- Windows isolation cannot silently downgrade. If the required isolation profile is unavailable, the operation is blocked and Kira reports why.
- One independent Rust Recovery Supervisor verifies immutable manifests, activation state and rollback. It must not host a model, tool loop or maintenance planner, and the editable Python runtime cannot modify its trust roots or recovery policy.
- Deployments are immutable versioned candidates; commit only after health gates; preserve user data; reconcile interrupted/power-loss states before retry.

## 10. What we deliberately do not adopt

| Candidate | Decision |
|---|---|
| LangGraph | Do not add as a second orchestration graph. Consider only if it can **replace** the one Kira run loop without duplicating state, approvals, tools, provider routing or Windows integration, and benchmarks prove value. |
| OpenAI Agents SDK | Use as a pattern/reference, not a dependency: Kira requires provider-neutral routing, local models, local Windows capabilities and existing Rust authority. |
| PydanticAI / other agent frameworks | No second runtime. Typed models/contracts may be adopted only where useful without introducing another loop. |
| Redis/Kafka/RabbitMQ/vector DB/Kubernetes/microservices | Out of scope. Existing desktop modular-monolith design does not justify them. |
| Multiple autonomous agents/subagents | Not default. Same-run role/profile handoff only; no concurrent writers or hidden nested loops. |
| Second scheduler/logger/provider gateway/tool registry/database | Forbidden unless an evidence-backed owner decision explicitly replaces the existing owner. |

OpenAI's current materials explicitly separate harness control-plane responsibilities from sandbox compute and distinguish resumable run state from workspace/session state; the Kira plan adopts those patterns without importing their hosted infrastructure.【turn762400search0】

## 11. Migration strategy

1. Freeze the current source baseline and inventory every path that can initiate a model turn, invoke a tool, persist a task, ask approval, run code or recover.
2. Define target contracts and ownership before moving code. Add architecture tests that reject a second run loop or policy owner.
3. Implement the Run model, state machine and RunStore behind adapters without changing visible behavior.
4. Make ChatApplicationService submit one HarnessRun and render lifecycle events; retain transcript persistence.
5. Migrate ToolAgent's model/tool loop into HarnessRuntime while keeping ToolRegistry and current capability behavior.
6. Adapt planner/TaskStore into RunPlan/RunStore; migrate persisted active tasks safely.
7. Migrate Kode's model loop into HarnessRuntime; retain isolated workspace/process/patch operations.
8. Fold KSE workflow lifecycle, maintenance state, approval references and checkpoints into the canonical run lifecycle/store; retain KSE domain policy, repair knowledge, schemas and recovery evidence.
9. Route every tool protocol, MCP capability, plugin and command through ToolRegistry/ACI + central policy.
10. Connect Rust memory/emotion, voice, vision, game, research, skills and UI through typed adapters.
11. Run in shadow/compatibility mode only for comparison; shadow mode must not execute side effects twice.
12. Switch the only active execution path after parity evidence; then remove dead loops and compatibility adapters only after all persisted data and public call sites are migrated.

No user-visible capability is removed in the architecture phase. Old execution loops are retired only when the replacement passes parity and regression acceptance.

## 12. Architecture exit gates

- Static call graph proves a single top-level model/tool loop.
- Static ownership checks prove a single provider gateway, capability registry, policy decision authority, run-state store, and execution broker.
- Kira/Ren/Mika session, memory, emotion, tool, approval and workspace isolation is preserved.
- Existing provider families, including local models, still work through HybridRouter.
- Text calls, native function calls, MCP, built-ins and plugins reach the same ACI path.
- One approved operation can pause, restart Kira, resume the same run, execute once, and produce one audit/result record.
- Failed, timed-out, cancelled and interrupted operations leave known state and do not duplicate side effects.
- Kode can build and validate a patch through the same Harness run without a second model loop.
- KSE can inspect, diagnose, stage, validate, request approval and deploy/rollback through the same Harness run and independent supervisor.
- Chat transcript, memory and emotional state remain in their current authoritative owners.
- Windows-specific sandbox, IPC, recovery, update and power-loss tests pass on the target machine.
- No new framework/dependency/database/process is introduced without a documented replacement decision and measured acceptance.

## 13. Reference material

- OpenAI, [Sandbox Agents: harness control plane vs compute plane, RunState/session/snapshot](https://developers.openai.com/api/docs/guides/agents/sandboxes).【turn762400search0】
- OpenAI, [Agents API architecture: harness, environment and application server](https://developers.openai.com/api/docs/guides/agents-api/architecture).【turn762400search1】
- OpenAI, [The next evolution of the Agents SDK, 15 April 2026](https://openai.com/index/the-next-evolution-of-the-agents-sdk/).
- OpenAI Agents SDK, [Human-in-the-loop pause and resume](https://openai.github.io/openai-agents-js/guides/human-in-the-loop/).
- OpenAI Agents SDK, [Handoff remains in one top-level run](https://openai.github.io/openai-agents-python/sandbox/guide/).
- LangGraph, [Low-level stateful orchestration reference](https://docs.langchain.com/oss/python/langgraph/overview).
- OpenHands, [Software Agent SDK architecture](https://github.com/OpenHands/software-agent-sdk).

## 14. Harness quality and Jarvis requirements (2026-12-04)

Binding additions, tracked as HNS-172–183: real-task evals and tracing first; thin vertical slice before widening; latency budget with a fast path; verify-after-action; context compaction and prompt caching; global stop; broad but tiered PC access; self-knowledge; GitHub-only self-update and eval-gated brain tuning with owner approval; background and proactive work inside the same Run. Policy, stop control and supervisor are never self-editable.
