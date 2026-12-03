# Kira Self-Evolving Engine (KSE)

**Status:** Planned — no KSE production implementation is claimed by this document.  
**Active task tracker:** [`../rust/PROJECT_TRACKER.md`](../rust/PROJECT_TRACKER.md)  
**Historical workstreams:** [Voice Runtime tracker archive](VOICE_RUNTIME_TRACKER_ARCHIVE_2026-12-03.md) · [UI tracker archive](UI_TRACKER_ARCHIVE_2026-12-03.md)

## 1. Objective

KSE is the controlled self-maintenance and self-evolution subsystem for Kira. It will let Kira inspect its own installation, diagnose faults, prepare code changes, repair supported defects, update approved components, optimize measurable behavior, and recover from failed deployments.

KSE is an engineering capability, not a claim that a language model can autonomously improve its own underlying intelligence or rewrite model weights. Model quality remains bounded by the selected model, available compute, data, and evaluation quality.

## 2. Required capabilities

- **Self-introspection:** inventory source modules, entry points, runtime services, dependencies, configuration schemas and ownership boundaries.
- **Self-monitoring:** collect structured health signals, logs, resource metrics, component readiness and crash/restart history.
- **Self-diagnosis:** connect symptoms to evidence and produce reproducible fault reports with confidence and uncertainty.
- **Self-editing:** prepare scoped patches in an isolated worktree or staging copy; never edit the live installation in place.
- **Self-repair:** apply allowlisted repairs, validate them, deploy transactionally and roll back on failure.
- **Self-update:** verify signed release metadata, pinned dependencies and compatibility before updating; retain a known-good version.
- **Self-reconstruction:** restore missing or corrupted managed files from a verified release or backup; never reconstruct secrets or user data from guesses.
- **Self-improvement:** optimize only measured bottlenecks and retain before/after benchmarks and regression evidence.
- **Autonomous orchestration:** schedule bounded maintenance cycles, persist progress and resume interrupted work without duplicating side effects.

## 3. Safety and ownership model

KSE must not have unrestricted authority over the host. Its permissions are capability-based, least-privilege and auditable.

1. The owner remains the final authority for destructive actions, new external permissions, credential access, network exposure, data deletion, system-wide installation, and changes to safety policy.
2. A small Recovery Supervisor must run independently of the editable Kira application process. It owns health checks, deployment activation, rollback and recovery; the self-editing agent cannot replace or disable it.
3. All source edits occur in a disposable worktree/staging directory. The running installation is immutable until a validated deployment is activated.
4. Every change has a plan, file allowlist, patch, provenance, validation report and rollback point.
5. No secrets, tokens, private conversation data or personal files are sent to a model unless the owner explicitly authorizes that data flow.
6. Shell access is an allowlisted tool with timeouts, working-directory restrictions, environment filtering and command audit logs. No arbitrary elevated shell.
7. Network updates use trusted origins, signature/hash verification, pinned versions and explicit compatibility checks.
8. The agent cannot modify owner authorization, audit retention, recovery assets or the immutable supervisor policy.
9. On uncertainty, repeated failure, data migration, or a low-confidence diagnosis, stop and request owner approval rather than guessing.
10. No self-replication, persistence outside the installation, privilege escalation, disabling security controls, or concealment of activity.

## 4. Deployment lifecycle

`OBSERVE → DIAGNOSE → PLAN → STAGE → REVIEW → VALIDATE → ACTIVATE → HEALTH-CHECK → COMMIT`

Any failed gate leads to `ROLLBACK → REPORT`. A deployment is not successful merely because files were written or a process started. The previous known-good version remains available until post-activation health checks pass.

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

The model is an untrusted planner, not an authority. The policy engine makes deterministic decisions; ACI is the only route to tools; the supervisor is the final enforcement/recovery boundary.

### Agent-Computer Interface (ACI)

Every tool has a versioned schema: tool ID/version, input/output schema, required capability, resource scope, side-effect class, timeout, output limit, idempotency behavior and audit classification. Each invocation validates schema and canonicalized paths/arguments, obtains a current policy decision and unexpired grant, enforces working-directory/file/process/network/resource budgets, supports cancellation and bounded output, returns typed success/failure/partial/timeout/denied results with correlation IDs, and emits a redacted audit event.

No raw shell, arbitrary filesystem access or implicit credential inheritance is exposed to the model. Compound tools declare their complete side-effect envelope. Retries are allowed only for explicitly idempotent operations or with a durable idempotency key.

### Event journal and consistency

A versioned event envelope contains event ID, aggregate ID, per-aggregate sequence, event type/schema version, producer, timestamp, correlation ID, causation ID, sensitivity label and payload reference. Events are append-only; corrections are compensating events, not silent mutation. Define retention, encryption-at-rest where supported, redaction, access control, export and deletion/legal-retention behavior.

State changes and corresponding events commit consistently through a transactional outbox or equivalent design proven against crash injection. Consumers are idempotent, tolerate duplicates and detect sequence gaps. Replay is deterministic and side-effect-free by default; external effects require replay-disabled mode or simulated adapters. Event-store outage/backpressure must not block the core conversation loop; writes, repairs and deployments fail closed if required audit durability is unavailable.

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
