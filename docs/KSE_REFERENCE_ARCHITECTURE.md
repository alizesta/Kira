# KSE Reference Architecture & Design Decisions

**Status:** Architecture baseline — implementation not implied  
**Reviewed:** 2026-12-03  
**Target branch:** new-main  
**Canonical architecture:** [KSE architecture](KIRA_SELF_EVOLVING_ARCHITECTURE.md) · [Persian](KIRA_SELF_EVOLVING_ARCHITECTURE_FA.md)  
**Execution plan:** [Project tracker](../rust/PROJECT_TRACKER.md), especially KSE-00.5 and KSE-01

## 1. Executive decision

No single reviewed project provides the complete KSE capability set. KSE should combine proven architectural patterns while preserving Kira's existing Python application and narrow Rust recovery boundary.

The central design rule is separation of **reasoning, authorization, execution and recovery**:
- Python agent workflows reason, inspect, plan and coordinate.
- A deterministic policy layer decides whether a requested action is allowed.
- A constrained Agent-Computer Interface (ACI) is the only route from agent to tools.
- Isolated workers execute bounded operations.
- An independent Recovery Supervisor validates and activates releases and owns rollback.
- A durable event/audit plane connects evidence across the lifecycle.

The model is never a security principal and cannot authorize its own actions.

**Delivery decision (2026-12-04):** self-changes reach the installation only as owner-approved commits to `new-main` followed by an update; a minimal startup guard (KSE-04A) precedes the full supervisor. This overrides local staging/activation wording below.

## 2. Reference project comparison

| Project | Relevant architecture | Adopt | Adapt / reject |
|---|---|---|---|
| [OpenHands Software Agent SDK](https://github.com/OpenHands/software-agent-sdk) and [OpenHands Automation](https://github.com/OpenHands/automation) | Agent SDK/runtime separated from automation, scheduling, run history and workspace lifecycle; API/event-oriented integration. | Separate agent runtime from maintenance scheduler and workspace lifecycle; explicit run records and operator control. | Adapt its service split to Kira's existing process model; do not introduce a second application platform or Kubernetes requirement. |
| [SWE-agent](https://github.com/SWE-agent/SWE-agent) and [SWE-ReX](https://github.com/SWE-agent/swe-rex) | Agent loop separated from execution backend; structured ACI commands; local/remote isolated execution environments. | ACI abstraction, bounded tool schemas, separation of reasoning from process execution, replaceable execution backend. | Reuse existing Kira tools and Python/Rust boundary; Windows-specific isolation must be designed and verified independently. |
| [Aider](https://github.com/Aider-AI/aider) | Repository map of symbols/references, context selection, Git-aware edits and iterative lint/test workflow. | Symbol-aware repository intelligence, evidence-linked context, narrow diff and Git provenance. | Do not copy its agent UX or make unrestricted shell/Git access part of KSE. |
| [AutoMaxFix](https://github.com/Noumenon-ai/AutoMaxFix) | Fault detection/reproduction, one scoped patch, approval, targeted/regression validation and reporting. | Conservative repair lifecycle, reproducible diagnosis, explicit approval and validation evidence. | Treat project maturity and security claims cautiously; KSE needs independent policy, sandbox and rollback guarantees. |
| [RepairAgent](https://github.com/sola-st/RepairAgent) | Research-oriented fault localization, patch generation and test/iterate loop. | Evidence-driven localization and patch/validation iteration. | Its benchmark/language scope is not a whole-application reliability architecture; do not equate benchmark success with production safety. |

These are architectural pattern references, not security certifications. Re-check upstream project state, license and dependency implications before adopting code or packages. No code or dependency is approved merely by appearing in this comparison.

## 3. Adopt / adapt / reject decisions

### Adopt
1. Separate agent reasoning from the execution/workspace lifecycle.
2. Expose tools through a typed ACI instead of raw shell or broad filesystem APIs.
3. Build repository context from symbols, imports, dependency edges and revision-pinned evidence.
4. Require a reproducible fault record, scoped patch, approval policy, targeted validation and explicit outcome.
5. Persist task/run state and support pause, cancellation, safe resume and operator inspection.
6. Keep execution backends replaceable so local Windows isolation can evolve without rewriting agent logic.

### Adapt
1. Use OpenHands-like control-plane separation without requiring a distributed deployment or Kubernetes.
2. Use SWE-ReX-like executor separation with Windows threat-tiered isolation and an independent Rust supervisor.
3. Use Aider-like repository maps but index only approved tracked source/metadata; exclude secrets, user data and generated/private content.
4. Use repair records as structured operational knowledge, not unconstrained model memory. Promotion requires repeated evidence and owner approval.
5. Use event-driven observability with an append-only journal and transactional outbox semantics, while keeping the main conversation path responsive during telemetry degradation.

### Reject
1. Direct, unrestricted host shell or administrator execution by an agent.
2. A model-generated approval, capability grant or policy modification.
3. Live in-place editing of the running installation.
4. Silent fallback to weaker isolation when the selected Windows sandbox is unavailable.
5. Automatic repair-rule promotion based on one successful patch.
6. Autonomous network access, ambient credential inheritance, secret exposure in prompts/logs, or unreviewed external side effects.
7. Treating static inspection, generated tests or a successful file write as proof of deployment health.

## 4. Target architecture and trust boundaries

```mermaid
flowchart TB
    U[Owner / Kira Runtime] --> APP[Existing Kira Application Integration]
    APP --> INT[Python Intelligence Plane]
    INT --> PLAN[Repository Intelligence / Planner / Repair / Orchestrator]
    PLAN --> POLICY[Deterministic Policy Engine]
    POLICY -->|ALLOW or approved grant| ACI[Versioned Agent-Computer Interface]
    POLICY -->|DENY / APPROVAL| OWNER[Owner Approval Boundary]
    OWNER --> POLICY
    ACI --> WORKER[Threat-tiered Isolated Worker]
    WORKER --> STAGE[Disposable Worktree / Staging]
    STAGE --> VALIDATE[Validation and Replay]
    VALIDATE --> SUP[Independent Rust Recovery Supervisor]
    SUP --> DEPLOY[Immutable Versioned Deployment]
    SUP --> ROLLBACK[Known-good Recovery Target]
    PLAN --> EVENTS[Durable Event Journal / Audit / Repair Knowledge]
    POLICY --> EVENTS
    ACI --> EVENTS
    WORKER --> EVENTS
    VALIDATE --> EVENTS
    SUP --> EVENTS
```

Trust domains:
- **Untrusted inputs:** user requests, model output, repository files, logs, issue text, downloaded artifacts and tool output.
- **Application domain:** existing Kira services and Python intelligence; no implicit privileged authority.
- **Policy/control domain:** deterministic authorization, approval records, capability grants and budgets.
- **Execution domain:** disposable worker, worktree and staging root with bounded resources.
- **Recovery domain:** independent supervisor, immutable policy and recovery assets.
- **Evidence domain:** append-only events, audit metadata, validation reports and repair records; sensitive payloads are minimized and redacted.

## 5. Mandatory contracts

| Contract | Minimum fields / semantics | Fail-closed condition |
|---|---|---|
| ACI Tool Descriptor | ID/version, input/output schema, capability, resource scope, side-effect class, timeout, output cap, idempotency, audit class. | Unknown tool/version, invalid schema or undeclared side effect. |
| ACI Invocation | Invocation ID, actor, arguments, canonical paths, capability grant, policy decision, deadline, idempotency key, correlation/causation IDs. | Expired/missing grant, invalid path, policy failure, exceeded budget. |
| Policy Decision | DENY / ALLOW / REQUIRE_APPROVAL, rule IDs, policy version, scope, limits, expiry, decision ID and rationale code. | Missing policy, unknown action, malformed request or engine failure means DENY. |
| Event Envelope | Event ID, aggregate ID/sequence, type/schema version, producer, timestamp, correlation/causation IDs, sensitivity label and payload reference. | Invalid schema or inability to durably record a required security/deployment event blocks the protected action. |
| Repair Record | Fault signature, component/version/platform, evidence, confidence, preconditions, action, patch hash, validation and rollback evidence, provenance, approval and expiry. | Unknown or out-of-scope fault is report-only. |
| Sandbox Execution | Profile, worker identity, staging root, allowed paths/capabilities, resource limits, network policy, timeout, result and audit IDs. | Required isolation profile unavailable or policy cannot be enforced. |
| Secret Lease | Secret reference (never value in event), audience/resource, permitted operation, expiry, owner approval and revocation ID. | No ambient credentials; absent/expired/revoked lease denies access. |
| Deployment Journal | Candidate/previous version, manifest hash/signature, phase, snapshot, activation pointer, health result, rollback target and supervisor reconciliation. | Unknown/interrupted state is reconciled to known-good; never assume success. |
| Evaluation Result | Scenario ID, environment/version, expected/observed result, replay mode, metrics, artifact references and approval tier. | Missing evidence cannot promote autonomy. |

All contracts are typed, versioned and JSON-compatible at process boundaries. Schema evolution must define compatibility, migration, unknown-field handling and downgrade behavior. Correlation IDs must survive every boundary.

## 6. Windows execution profile

Isolation is risk-tiered:
- **Tier A — Read-only inspection:** no write capability; bounded file allowlist and output limits.
- **Tier B — Low-risk bounded tools:** dedicated non-admin worker, restricted token, ACL-protected staging, Job Objects, strict handle inheritance, scrubbed environment and network disabled by default.
- **Tier C — Untrusted code/dependency execution:** AppContainer if workload-compatible and validated; otherwise disposable Windows Sandbox/Hyper-V or equivalent VM boundary.
- **Unavailable profile:** block the operation. Any weaker alternative requires an explicit owner decision and documented risk acceptance.

A restricted token, ACL or Job Object alone is not represented as a complete sandbox. Validate filesystem reparse points/symlinks after canonicalization, prevent path escape and TOCTOU races, constrain inherited handles, and fence stale workers. Windows behavior requires owner acceptance on the target Windows installation.

## 7. Event durability, replay and idempotency

Use an append-only journal with per-aggregate ordering, deduplication and explicit retention/redaction. State and event consistency requires a transactional outbox or a design with equivalent crash guarantees. Consumers must be idempotent and detect sequence gaps. Replay defaults to side-effect-free simulation; replay must not send messages, update packages, mutate the live repository or deploy. Persist authorization and action intent before protected side effects, then persist the outcome. If outcome persistence fails, mark the operation uncertain and require supervisor reconciliation before retry.

If telemetry is unavailable, the core conversation may continue with a degraded-health marker. Any write, repair, permission change or deployment that requires an audit record must stop when durable audit cannot be guaranteed. A bounded queue and backpressure policy prevent memory growth.

## 8. Network and secret broker

- Egress is disabled unless a capability explicitly allows a destination, port and protocol.
- Validate TLS and redirects; resolve and validate destination addresses at connection time to reduce DNS rebinding/SSRF risk.
- No arbitrary proxy, ambient credentials, credential-store enumeration or secrets in command-line arguments.
- Secret access uses short-lived, resource-scoped leases and a broker; the worker receives only the minimum value needed for one operation.
- Redaction happens before data enters model context and again before logs/events/export. Secret values are never used as correlation metadata.

## 9. Deployment and recovery invariants

1. Candidate code is prepared in a disposable staging area; the active version is immutable.
2. Verify signed release metadata, artifact hashes, compatibility and disk/rollback prerequisites.
3. Write a durable deployment journal before each irreversible phase.
4. Keep user data outside version directories; migrations are separately versioned and owner-approved where destructive.
5. Activate using a Windows-appropriate atomic pointer/switch and explicit flush ordering.
6. The independent supervisor reconciles interrupted states after process crash or reboot.
7. Commit only after bounded health checks; otherwise restore known-good.
8. Rollback never overwrites user data, secrets, character memory or audit evidence.
9. Repeated recovery failure enters safe mode and requests owner intervention.

Power-loss safety is a target property, not an assumption: validate with failure injection on the actual target filesystem.

## 10. Evaluation and autonomy policy

Maintain a versioned golden corpus of incidents, expected diagnoses/actions, adversarial repository/log instructions, malformed model/tool outputs, path attacks, dependency tampering and interrupted deployments. Replay deterministically with side effects disabled. Evaluate false repair rate, recurrence, rollback rate, diagnosis quality, time-to-detect/recover and regressions.

| Tier | Capability | Gate |
|---|---|---|
| 0 Observe | Read-only inventory, metrics, diagnostics | Safe read-only policy and redaction |
| 1 Recommend | Evidence-backed plan only | Evidence and uncertainty visible |
| 2 Owner-approved staging | Scoped edits/commands in isolation | Approval bound to plan/patch hash |
| 3 Approved low-risk repair | Individually allowlisted reversible repair | Repeated replay evidence, strict budgets, circuit breaker, post-check |
| 4 Deployment automation | Activation and rollback automation | Windows supervisor/sandbox/deployment acceptance; high-impact actions remain owner-gated |

Promotion is per capability and repair class, explicit, reversible and audited. Default posture is Tier 0/1.

## 11. Task ownership map

| Task | Architecture responsibility |
|---|---|
| KSE-00 | Verify repository facts, current storage/runtime, threat model and real integration points. |
| KSE-00.5 | Complete reference review, diagrams, decisions and architecture gaps; no production implementation. |
| KSE-01 | Freeze versioned contracts, event/policy semantics, capability model and schema evolution. |
| KSE-02 | Evidence-backed repository map and revision-pinned symbol/dependency index. |
| KSE-03 | Health probes, structured diagnostics, event producers and end-to-end correlation. |
| KSE-04 | Independent supervisor, policy enforcement boundary, ACI executor, Windows isolation and secret/network controls. |
| KSE-05 | Python coding agent, plan/patch workflow and ACI-only tool integration. |
| KSE-06 | Replay/validation pipeline, durable deployment journal, activation, rollback and power-loss tests. |
| KSE-07 | Repair Knowledge Base, evidence thresholds, allowlisted handlers and circuit breakers. |
| KSE-08 | Signed updates, dependency provenance, egress policy and secret-broker integration. |
| KSE-09 | Golden corpus, benchmark baselines, shadow evaluation and measured optimization. |
| KSE-10 | Durable event-driven orchestration, idempotency, single-writer fencing and resume. |
| KSE-11 | Windows acceptance, adversarial/fault-injection drills and per-capability autonomy sign-off. |

## 12. Open decisions that must be resolved from repository evidence

KSE-00/KSE-00.5/KSE-01 must record, not guess:
- Existing persistence technology and whether it can support event journaling/outbox safely.
- Existing PyO3 and local IPC facilities and whether they can serve the supervisor boundary.
- Windows packaging/installer/update entry points and whether immutable version directories are feasible.
- AppContainer compatibility for actual Kira tools; availability and operational cost of Windows Sandbox/Hyper-V.
- Required network destinations for model providers and update channels.
- Secret storage available on target systems and the safest broker integration.
- Retention, encryption and privacy constraints for diagnostics and repair evidence.

No new database, message broker, framework, sandbox package or IPC stack is approved by this document. Any such choice requires repository evidence, dependency/license review, threat analysis and owner approval.

## 13. Optimization decisions and complexity budget

The reference architecture is intentionally optimized for a single-user Windows desktop application, not a cloud fleet. The first implementation is a **modular monolith with isolated execution/recovery boundaries**.

| Area | Optimized decision | Reason / guardrail |
|---|---|---|
| Python runtime | Keep intelligence, planning, deterministic policy evaluation, ACI dispatch and orchestration in the existing Kira process as modules. | Avoid a second application, duplicated startup and cross-process overhead. Preserve module contracts and independent testability. |
| Rust runtime | One minimal independent Recovery Supervisor. | Security/recovery boundary must survive failure or compromise of editable Python runtime. Do not duplicate orchestration or LLM policy. |
| Worker lifecycle | On-demand isolated worker per approved job; batch related commands inside that job where safe. | Avoid one process per tool call while retaining disposable isolation and bounded resources. |
| ACI | Typed in-process Python facade; process crossing only for worker/supervisor. | Minimize IPC latency and schema duplication; keep authorization and audit on every action. |
| Persistence | Preserve existing stores. Add at most one isolated KSE operational store if repository audit proves current stores cannot meet isolation/transaction/backup needs. | Avoid both contaminating character memory and creating a database per subsystem. No assumption that SQLite is automatically correct. |
| Events | Durable KSE lifecycle/security journal only; bounded in-process transient dispatcher. | No full application event sourcing or mandatory message broker. Existing structured logs remain diagnostic logs. |
| Outbox | Use only for a proven atomic handoff between separately owned stores. | A single transaction is simpler when state and audit share one KSE store. |
| Repository intelligence | Revision-pinned, incremental, rebuildable symbol/dependency index; no vector database initially. | Deterministic symbol search first; add embeddings only if measured recall/latency needs justify it. |
| Concurrency | One active writer per repository; bounded parallel read-only analysis. | Avoid merge races, stale snapshots and duplicate external side effects. |
| Scheduling | Reuse existing Kira lifecycle/background facilities; no separate always-on scheduler in the initial desktop version. | Lower idle cost and fewer recovery states. |
| Observability | Correlation IDs in existing logs; bounded metrics in process. | Avoid a parallel logging/telemetry stack. |

### Explicit complexity ceilings

Initial topology is the existing Kira process + one independent Rust supervisor + zero or one on-demand worker per active execution job. No mandatory Kafka/RabbitMQ/Redis, Kubernetes, service mesh, vector database, cloud control plane, microservices, CQRS split or plugin marketplace.

Do not introduce an additional process, database, broker, dependency or daemon unless the design record states: (1) measured bottleneck or concrete security boundary, (2) expected benefit, (3) operational/upgrade owner, (4) Windows packaging and permission model, (5) failure and rollback behavior, and (6) owner approval.

Security boundaries are not optimization targets: the independent supervisor and isolated worker cannot be collapsed into the editable Python process merely to reduce complexity.

