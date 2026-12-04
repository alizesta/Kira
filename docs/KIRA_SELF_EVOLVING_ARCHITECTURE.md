# Kira Self-Evolving Engine (KSE)

**Status:** KSE is a capability profile inside the unified Kira Harness; this document specifies its domain responsibilities, not a separate agent loop or orchestration platform.  
**Canonical architecture:** [Kira Harness Architecture](KIRA_HARNESS_ARCHITECTURE.md) · [Persian](KIRA_HARNESS_ARCHITECTURE_FA.md)  
**Active task tracker:** [`../rust/PROJECT_TRACKER.md`](../rust/PROJECT_TRACKER.md) — one ordered Harness plan.  
**Historical workstreams:** [Voice Runtime tracker archive](VOICE_RUNTIME_TRACKER_ARCHIVE_2026-12-03.md) · [UI tracker archive](UI_TRACKER_ARCHIVE_2026-12-03.md)

**Integration rule:** the Harness exclusively owns Run lifecycle, model/tool loop, context, authorization, approvals, task/checkpoint state and orchestration. KSE reuses those owners for self-introspection, health, diagnosis, coding, repair, update, evaluation and recovery. The independent Rust Recovery Supervisor remains the only separate trusted recovery process. Any older wording below that suggests a KSE-owned run loop, scheduler, task store or approval workflow is subordinate to the Harness architecture.

## 1. Objective

KSE is the controlled self-maintenance and self-evolution subsystem for Kira. It will let Kira inspect its own installation, diagnose faults, prepare code changes, repair supported defects, update approved components, optimize measurable behavior, and recover from failed deployments.

KSE is an engineering capability, not a claim that a language model can autonomously improve its own underlying intelligence or rewrite model weights. Model quality remains bounded by the selected model, available compute, data, and evaluation quality.

## 2. Required capabilities

- **Self-introspection:** inventory source modules, entry points, runtime services, dependencies, configuration schemas and ownership boundaries.
- **Self-monitoring:** collect structured health signals, logs, resource metrics, component readiness and crash/restart history.
- **Self-diagnosis:** connect symptoms to evidence and produce reproducible fault reports with confidence and uncertainty.
- **Self-editing:** read her own code and deliver every change as an owner-approved commit to `alizesta/Kira` `new-main`; never edit local source or the live installation.
- **Self-repair:** apply allowlisted repairs, validate them, deploy transactionally and roll back on failure.
- **Self-update:** verify signed release metadata, pinned dependencies and compatibility before updating; retain a known-good version.
- **Self-reconstruction:** restore missing or corrupted managed files from a verified release or backup; never reconstruct secrets or user data from guesses.
- **Self-improvement:** optimize only measured bottlenecks and retain before/after benchmarks and regression evidence.
- **Autonomous orchestration:** schedule bounded maintenance cycles, persist progress and resume interrupted work without duplicating side effects.

## 3. Safety and ownership model

KSE must not have unrestricted authority over the host. Its permissions are capability-based, least-privilege and auditable.

1. The owner remains the final authority for destructive actions, new external permissions, credential access, network exposure, data deletion, system-wide installation, and changes to safety policy.
2. A small Recovery Supervisor must run independently of the editable Kira application process. It owns health checks, deployment activation, rollback and recovery; the self-editing agent cannot replace or disable it.
3. All source changes are delivered through GitHub commits. A disposable worktree may prepare or validate them. The installation changes only by updating from GitHub.
4. Every change has a plan, file allowlist, patch, provenance, validation report and rollback point.
5. No secrets, tokens, private conversation data or personal files are sent to a model unless the owner explicitly authorizes that data flow.
6. Shell access is an allowlisted tool with timeouts, working-directory restrictions, environment filtering and command audit logs. No arbitrary elevated shell.
7. Network updates use trusted origins, signature/hash verification, pinned versions and explicit compatibility checks.
8. The agent cannot modify owner authorization, audit retention, recovery assets or the immutable supervisor policy.
9. On uncertainty, repeated failure, data migration, or a low-confidence diagnosis, stop and request owner approval rather than guessing.
10. No self-replication, persistence outside the installation, privilege escalation, disabling security controls, or concealment of activity.

## 4. Deployment lifecycle

`OBSERVE → DIAGNOSE → PLAN → REVIEW (full diff) → VALIDATE → COMMIT TO GITHUB → UPDATE → HEALTH-CHECK → KEEP | REVERT`

Validation before commit is static until isolated execution (KSE-04) exists.

Any failed gate leads to `ROLLBACK → REPORT`. A deployment is not successful merely because files were written or a process started. The previous known-good version remains available until post-activation health checks pass.

## 4A. GitHub self-connection and self-knowledge

- **Single delivery path:** Python ACI tools → policy → owner approval bound to the exact diff → atomic commit (no force push, no new branches, `[skip ci]`).
- **Credential:** fine-grained token for this repository only; never visible to the model, logs or child processes.
- **Concurrency:** every commit is based on a known head; a moved head means re-read, re-plan, re-approve.
- **Protected set:** CI, authorization, secrets, self-edit guard and startup guard cannot be changed by Kira.
- **Self-knowledge:** a module/symbol index tied to a revision (KSE-02); Kira states whether the installed revision matches `new-main`.
- **Recovery:** a minimal startup guard (KSE-04A) restores the last known-good revision; git revert fixes the repository. The full supervisor (KSE-04) extends the same contract.
- **Phases and exit gates:** defined in the tracker.

## 4B. Self-review and self-extension

- **Proactive review (KSE-13):** budgeted idle-time review with evidence-backed findings; fixes start approval-gated and only allowlisted low-risk classes can earn unapproved commits.
- **Capability acquisition (KSE-14):** missing ability → honest statement → owner request → plan → approved commit → update → verification. New dependencies, credentials and paid services stay owner-gated.

## 5. Agent ownership

The tracker assigns a single primary agent role to each task: Architecture, Runtime/Observability, Security/Sandbox, Coding Agent, Validation, Recovery/Deployment, Repair, Update/Dependencies, Optimization, and Orchestration. Agents must claim tasks, avoid overlapping file ownership, record dependencies, and hand off concrete artifacts rather than status-only notes.


## 6A. Reference architecture and cross-cutting control plane

KSE adopts patterns, not whole products. OpenHands informs separation of agent runtime from scheduling/workspace lifecycle; SWE-agent/SWE-ReX informs separation of reasoning from isolated execution and a constrained ACI; Aider informs evidence-backed repository maps and Git-aware changes; AutoMaxFix/RepairAgent inform reproducible fault-to-patch-to-validation workflows. These projects are references, not proof their security controls are suitable for Kira or Windows. Detailed adopt/adapt/reject decisions belong in docs/KSE_REFERENCE_ARCHITECTURE.md.

### Logical architecture and ownership

- **Application integration (existing Kira/Python):** user requests, existing settings/storage/logging, model/provider adapters and character-aware services.
- **Intelligence plane (Python):** repository intelligence, agent loop, context assembly, change planning, diagnostic interpretation, repair planning, evaluation and maintenance orchestration. It has no direct privileged host authority.
- **Control plane (Python contracts + deterministic policy):** ACI registry, approval workflow, capability grants, budgets, task state and policy decisions. Model reasoning cannot modify policy or mint grants.
- **Execution/recovery plane (Rust trusted core where justified):** independent Recovery Supervisor, authenticated local IPC, capability enforcement, sandbox process lifecycle, deployment activation and rollback primitives. Supervisor is outside the editable application trust domain.
- **Isolated execution environments:** per-task disposable worktrees/staging roots and threat-tiered Windows worker/VM profiles. Tools are reachable only through ACI and policy-approved capabilities.
- **Durable evidence plane:** event journal, audit trail, repository index metadata, repair knowledge, validation/replay artifacts and deployment journal. Reuse existing persistence where suitable; isolate KSE operational metadata from character memory and user content.

The model is an untrusted planner, not an authority. The policy evaluator is a small deterministic Python module; the Rust supervisor independently verifies the integrity, audience, expiry, scope and limits of the bounded capability grant at the OS/process boundary. ACI is the only route to tools; the supervisor is the final process/deployment enforcement and recovery boundary. This avoids duplicating two full policy engines.

### Agent-Computer Interface (ACI)

Every tool has a versioned schema: tool ID/version, input/output schema, required capability, resource scope, side-effect class, timeout, output limit, idempotency behavior and audit classification. Each invocation validates schema and canonicalized paths/arguments, obtains a current policy decision and unexpired grant, enforces working-directory/file/process/network/resource budgets, supports cancellation and bounded output, returns typed success/failure/partial/timeout/denied results with correlation IDs, and emits a redacted audit event.

No raw shell, arbitrary filesystem access or implicit credential inheritance is exposed to the model. Compound tools declare their complete side-effect envelope. Retries are allowed only for explicitly idempotent operations or with a durable idempotency key.

### Event journal and consistency

A versioned envelope is used only for durable KSE workflow/audit events (approvals, policy decisions, privileged tool invocations, deployment phases and recovery outcomes), not every UI, voice or application event. It contains event ID, aggregate ID, per-aggregate sequence where ordering matters, event/schema version, producer, timestamp, correlation/causation IDs, sensitivity label and payload reference. Existing structured logs remain the diagnostic log; transient metrics use a bounded in-process dispatcher. Events are append-only and redacted; define retention, access and export rules.

Keep authoritative state in its owning service. Use one transaction when state and audit record share the KSE store; use a transactional outbox only when an atomic cross-store handoff is genuinely required. Consumers are idempotent and detect duplicates/gaps. Replay is deterministic and side-effect-free by default. Persist the authorization/approval and action intent before a protected side effect; persist its outcome or recovery state immediately afterward. If outcome persistence fails after execution, mark the operation as uncertain and require supervisor reconciliation before retry. Telemetry loss may degrade observability but must not block normal conversation; a privileged action fails closed if its pre-action authorization/audit evidence cannot be committed.

### Deterministic Policy Engine and approvals

Policy evaluation is separate from LLM output and returns exactly one of DENY, ALLOW or REQUIRE_APPROVAL, with policy version, matched rule IDs, scope, limits, expiry and decision ID. Deny takes precedence. Missing policy, unknown action, malformed arguments, expired grant or policy-engine failure means deny. Grants bind actor/agent, action, resource, path/destination, limits, purpose and expiry. Approvals are one-time or explicitly bounded, tied to a plan/patch hash and invalidated when the plan changes. The model cannot approve its own action or expand a grant.

### Repair Knowledge Base

Store repair knowledge as versioned records, not free-form model memory. Each record contains fault signature, affected component/version/platform, diagnostic evidence, confidence/calibration, preconditions, permitted action, patch hash, validation/replay evidence, rollback outcome, provenance, approval state and expiry. Lifecycle: CANDIDATE → EVIDENCE_BACKED → OWNER_APPROVED/ALLOWLISTED → DEPRECATED/REVOKED. One successful repair is insufficient for promotion. Repeated failures, regressions, changed environment or revoked provenance disable the rule. Unknown faults remain report-only.

### Windows sandbox and network/secret boundary

Select isolation by risk, not convenience:
- For low-risk bounded tools, use a dedicated non-admin worker, restricted token, ACL-protected staging root, Job Objects for CPU/memory/process/time limits, strict handle inheritance, environment scrubbing and network denied by default.
- Prefer AppContainer for untrusted processes when the workload is compatible and the capability profile is verified.
- High-risk code/dependency execution requires disposable Windows Sandbox/Hyper-V or equivalent stronger boundary. A restricted token or Job Object alone is not a complete security sandbox.
- Never fall back silently to weaker isolation. If the required profile is unavailable, block the operation or request owner approval for a documented lower-risk alternative.

Network egress is deny-by-default. A broker enforces destination, port and protocol allowlists, TLS validation, redirect policy and DNS/IP resolution checks; no arbitrary proxy or ambient system credentials. A separate secret broker may issue short-lived, audience/resource-scoped leases after owner authorization. Secret values never enter model prompts, command lines, event payloads, patch context or ordinary logs; redact at source and sink.

### Transactional deployment, crash recovery and evaluation

Keep immutable versioned application directories and user data on separate managed paths. Before activation, verify candidate hash/signature, free space, compatibility, backup and rollback target; persist a deployment journal with monotonic phases. Use a Windows-appropriate atomic activation pointer/switch and explicit durable flush ordering. On boot/restart, the independent supervisor reconciles incomplete journal states and either completes a provably safe transition or restores the known-good version. Commit only after bounded post-activation health checks; rollback never rewrites user data. Power-loss behavior must be failure-injection tested on the target filesystem.

Before autonomy increases, maintain a golden incident corpus with expected diagnosis/action, deterministic replay adapters, adversarial prompt-injection samples, malformed tool outputs, fault-injection scenarios and regression metrics. Run new diagnosis/repair policies in shadow/report-only mode first. Track precision, recall where labels exist, false repair rate, rollback rate, recurrence and time-to-detect/recover. Autonomy is granted per capability and repair class only after owner review of evidence.

### Autonomy levels and safe degradation

Default to Tier 0/1 (observe/recommend). Tier 2 allows owner-approved staging in isolation. Tier 3 permits only individually allowlisted reversible low-risk repairs. Tier 4 permits deployment automation only after Windows acceptance of supervisor, sandbox, transactional activation and rollback. Promotion is explicit and reversible per capability; no global switch bypasses policy. If the event store, policy engine, supervisor or required sandbox is unavailable, fail closed for writes/deployment and preserve safe read-only diagnostics.

## 5A. Optimized deployment shape — modular monolith with isolated trust boundaries

**Decision:** Keep KSE operationally small. Do not turn every logical component into a service or process. Separate components by code ownership and trust boundary; introduce a process boundary only where it provides real isolation or independent recovery.

### Runtime topology
- **Existing Kira Python application:** host the intelligence plane, repository indexer, planner, repair workflow, orchestrator, deterministic policy evaluator and ACI dispatcher as modular packages in the existing application process. Keep these modules independently testable and typed; do not create a second Kira application or duplicate provider/settings/logging stacks.
- **One independent Rust Recovery Supervisor:** a small separately launched process with a deliberately narrow API. It owns worker creation/termination, final capability enforcement, deployment activation and rollback. It does not host LLM logic, scheduling, repository analysis or application policy.
- **On-demand isolated worker:** start a bounded worker only for an approved execution job; reuse it for a small batch of commands within the same job when isolation semantics permit, then terminate it. Never keep a general-purpose privileged worker alive.
- **No mandatory distributed control plane:** no Kubernetes, message broker, service mesh, Redis, Kafka or always-on scheduler is required for the initial Windows desktop deployment.

### Persistence and event strategy
- Preserve existing Kira stores and their ownership boundaries. Do not put KSE operational state into character memory, chat history or evidence/fact stores.
- KSE-00 must inspect actual transaction, backup, concurrency and migration behavior before selecting storage. Prefer one isolated KSE operational SQLite database if the current storage layer cannot safely host KSE tables; do not create one database per subsystem.
- Do **not** event-source the whole application. Keep normal application state in its owning services. Persist only durable KSE workflow checkpoints, approvals, policy decisions, security-relevant tool invocations, deployment phases and recovery outcomes.
- Use an in-process bounded event dispatcher for transient telemetry. Send only events requiring durability/audit to the KSE journal. Existing structured logs remain the diagnostic log; correlate them with trace/run IDs instead of creating a parallel log platform.
- A transactional outbox is required only when a state mutation and durable event must be atomic. Otherwise use a single transaction in the KSE store. Do not add an outbox abstraction to unrelated Kira subsystems.

### Boundary and performance rules
- ACI is a typed in-process facade for Python tools, not an RPC server. Only calls crossing into the isolated worker or Rust supervisor cross a process boundary.
- Batch related filesystem/process operations into a job to reduce IPC overhead while preserving per-action authorization, limits and audit records.
- Keep supervisor IPC narrow, local and authenticated. Prefer an OS-protected Windows named pipe after KSE-00 confirms packaging and ACL feasibility; do not introduce multiple IPC mechanisms for the same boundary.
- Start with one active write/repair/deployment task per repository. Permit bounded parallel read-only analysis only when it cannot observe inconsistent staged state.
- Indexes, embeddings and derived repository maps are rebuildable caches, not authoritative state. Store source revision/hash and invalidate on mismatch; avoid a separate vector database unless measured retrieval quality/scale proves it necessary.
- Use one shared correlation/trace context across Python, worker and Rust. Keep metrics in memory or existing telemetry unless retention is explicitly required.

### Complexity budgets and non-goals
- Initial topology target: existing Kira process + one independent Rust supervisor + zero or one on-demand worker per active execution job.
- No mandatory external database, broker, vector database, container runtime or cloud control plane.
- No duplicate scheduler, settings system, logging system, model gateway, permission engine or repository index.
- No full event sourcing, CQRS split, microservices, plugin marketplace or multi-agent concurrency in the first implementation.
- Add a new process, store, dependency or service only with a recorded bottleneck/security requirement, measured benefit, operational owner, Windows packaging plan and rollback path.

This topology is the default optimization target, not a reason to weaken isolation. The supervisor and worker boundaries remain mandatory even when the rest of KSE is in-process.

## 6. Language and runtime allocation

The approved baseline is **hybrid Python + Rust**, not a wholesale rewrite.

- **Python** owns application intelligence and orchestration: model/provider integration, reasoning and planning, coding-agent workflows, repository intelligence, diagnostics interpretation, repair planning, scheduling, checkpoints and approval workflows. It integrates with existing Kira application services.
- **Rust** owns narrowly scoped, security-sensitive runtime primitives: the independent Recovery Supervisor, sandboxed process execution, capability enforcement, bounded OS/process controls, and integrity-sensitive activation/rollback primitives where isolation or memory safety provides a concrete benefit.
- **Existing UI and Voice stacks** retain their current languages, frameworks and contracts. They are not migration targets for KSE.
- **Shared services** such as indexing, repair, updates and optimization default to Python orchestration. Rust is used only when measured performance, process isolation or OS-control requirements justify it.
- **Persistence** reuses the current storage layer where suitable. SQLite is a candidate for KSE operational metadata only (task state, checkpoints, index metadata and audit references); it must not replace character memory, conversation history or user data. KSE-00/KSE-01 must inspect existing storage before adding it.
- **Cross-language contracts** are typed, explicit, versioned and JSON-compatible. Prefer existing PyO3 integration for justified in-process calls; use authenticated local IPC for the independent supervisor. Avoid duplicate bridges.
- **Windows** is the primary owner-acceptance platform. Platform-specific code stays behind narrow adapters; Linux/container checks do not prove Windows behavior.
- **Model providers** remain replaceable and provider-agnostic.

KSE-00 must verify this allocation against the actual repository, dependencies, PyO3/IPC facilities and storage layer. KSE-01 formalizes the contracts. Any exception requires concrete evidence and an explicit owner decision. Agents must not initiate a broad language migration or add a new database/framework/IPC stack based only on preference.

## 6. Definition of done

KSE is complete only when:
- each capability has an implemented, documented interface and explicit permission boundary;
- changes are staged, reproducible, auditable and reversible;
- failure injection proves recovery and rollback paths;
- tests cover positive, negative, timeout, interruption and corrupted-state cases;
- owner-run Windows acceptance confirms real process, filesystem, update and recovery behavior;
- no unverified performance or reliability claims are made.

## 7. Explicit non-goals

- Unsupervised modification of model weights or claims of recursive intelligence improvement.
- Unrestricted control of Windows, administrator privileges or external accounts.
- Automatic deletion of user data, credentials, backups or audit records.
- Replacing the existing Python/Rust/UI/Voice architecture with a parallel application.
- Treating authored tests, static inspection or a successful patch write as proof of runtime success.
