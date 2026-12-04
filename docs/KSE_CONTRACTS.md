# KSE-01 — Architecture Contracts & Capability Model

**Status:** Contract v1 draft complete — static review only; owner verification pending  
**Branch:** `new-main`  
**Depends on:** KSE-00, KSE-00.5  
**Architecture source:** [KSE Reference Architecture](KSE_REFERENCE_ARCHITECTURE.md)  
**Schema bundle:** [`kira/kse/schemas/v1/`](../kira/kse/schemas/v1/)

## 1. Scope and implementation boundary

This task formalizes the contracts required by the next KSE implementation tasks. It does not wire them into the live tool registry, start a supervisor, add a database, or change runtime permissions. JSON Schema Draft 2020-12 is the initial language-neutral wire/data contract. Schemas use only repository files and do not add runtime dependencies.

The existing tool registry remains the legacy execution surface until a later task implements an explicit adapter. Do not silently reinterpret existing `READ/ACTION/SENSITIVE` levels as KSE capabilities.

## 2. Schema package

| File | Contract definitions |
|---|---|
| `common.schema.json` | Identifiers, timestamps, evidence references, resource scopes and resource limits |
| `security.schema.json` | CapabilityGrant, PolicyDecision, ApprovalRecord, ToolRequest, ToolResult, SecretLease and SandboxExecution |
| `workflow.schema.json` | LifecycleState, HealthSnapshot, DiagnosticFinding, ChangePlan, PatchManifest, ValidationReport, DeploymentRecord and RollbackRecord |
| `evidence.schema.json` | EventEnvelope, RepairRecord and EvaluationResult |

All documents declare JSON Schema Draft 2020-12 and a stable v1 identifier. Breaking changes require a new schema major version and explicit migration. Additive optional fields may be introduced in a compatible v1 minor release; do not change the meaning or type of an existing field.

### Serialization rules

- UTF-8 JSON; no NaN or Infinity; timestamps are RFC 3339 date-time strings with an explicit timezone.
- Identifiers are opaque, non-secret, bounded strings. Do not encode tokens or user data in identifiers.
- Hashes use lowercase/uppercase hexadecimal SHA-256 strings; canonicalization algorithm must be fixed by the producer before hashing.
- Paths and destinations are canonicalized by the owning adapter; a schema-valid path is not an authorization decision.
- Unknown fields are rejected at security-sensitive boundaries (`additionalProperties: false`); a reader must never interpret an unknown capability as permission.
- Secret values are never schema fields. `SecretLease` contains a reference and scope only.
- Large or sensitive payloads are stored out-of-line and referenced through `EvidenceRef`; ordinary events carry metadata, not raw logs or secrets.

## 3. Lifecycle state machine

The common task lifecycle is:

`OBSERVED → DIAGNOSED → PLANNED → STAGED → AWAITING_APPROVAL → VALIDATING → READY → ACTIVATING → HEALTHY`

Terminal/exception transitions:
- Any state before activation may become `FAILED` or `CANCELLED` in the workflow record.
- `ACTIVATING` may transition to `ROLLED_BACK` after a failed health gate.
- `HEALTHY` is only reached from an independently observed health result, not from a successful write or process spawn.
- A transition must record actor, previous state, next state, timestamp, source revision, correlation ID and evidence reference.
- Illegal transitions are rejected. State changes use compare-and-swap/revision checks so stale workers cannot advance a newer task.

Deployment has its own monotonic journal phases in `DeploymentRecord`: `PREPARED → VERIFIED → SNAPSHOTTED → ACTIVATION_PENDING → ACTIVE_CANDIDATE → HEALTHY`; failure uses `ROLLBACK_PENDING → KNOWN_GOOD_ACTIVE → REPORTED`. A crash leaves a recoverable pending phase, never an implicit success.

## 4. Capability model

Capabilities are explicit enum values:
- `repository.read`
- `repository.stage_write`
- `process.execute_bounded`
- `tests.invoke` (owner-gated under current execution rules)
- `package.metadata.read`
- `update.download_approved`
- `deployment.activate`
- `recovery.execute`
- `network.egress`
- `secret.lease`

Each grant binds subject, capability, action, resource scope, limits, purpose, issue/expiry time, policy version, correlation ID and (when applicable) approval and exact plan hash.

No `allow_all`, wildcard capability, implicit admin mode or ambient credential is defined. A missing limit is not infinite permission; the policy must apply a safe configured ceiling. A grant is non-transferable and expires. The Rust Supervisor later validates grant integrity/signature, issuer, subject, operation, resource, expiry and bounds before process/deployment effects.

### Deterministic policy outcomes

Exactly one outcome:
- `DENY`
- `ALLOW`
- `REQUIRE_APPROVAL`

Deny precedence is absolute. Unknown actions, invalid schemas, expired grants, stale revisions, policy exceptions, missing audit persistence and unavailable enforcement all resolve to deny for protected operations. Policy decisions are immutable records, including policy version, matched rules, resource scope, reason code, expiry and correlation ID.

### Approval binding

An approval binds to:
- one actor;
- one decision and one canonical plan/patch SHA-256;
- explicit resource scope and approved action set;
- issue and expiry times;
- one-time consumption by default.

Changing the base revision, patch bytes, file list, arguments, destination, permissions, dependency set or requested capability invalidates approval. The model is never an approver and cannot mint or broaden a grant.

## 5. ACI request/result contract

`ToolRequest` is the normalized invocation envelope. The tool registry descriptor (documented in the reference architecture) additionally defines schema refs, side-effect class, deadline ceiling, output ceiling, resource budget, idempotency and audit class.

Execution sequence:

```mermaid
sequenceDiagram
  participant M as Model planner
  participant P as Deterministic policy
  participant O as Owner
  participant A as ACI adapter
  participant S as Supervisor / worker
  participant J as Durable audit
  M->>A: ToolRequest (untrusted intent)
  A->>P: Canonical request + current revision
  P-->>A: DENY / ALLOW / REQUIRE_APPROVAL
  alt Approval required
    A->>O: Exact scope + plan hash
    O-->>A: Approval or denial
    A->>P: Re-evaluate approved request
  end
  P-->>A: Decision + bounded grant
  A->>J: Persist authorization and intent
  J-->>A: Durable receipt
  A->>S: Execute bounded operation
  S-->>A: Typed result
  A->>J: Persist outcome / unknown outcome
  A-->>M: ToolResult (redacted, bounded)
```

Rules:
- Schema validation and path/argument canonicalization precede policy evaluation.
- Authorization and action intent are durably recorded before privileged side effects.
- Tool results are bounded, redacted and carry stable error codes and evidence references.
- Retries are permitted only for declared idempotent operations or with a durable idempotency key.
- If the outcome cannot be recorded, report `UNKNOWN_OUTCOME`; do not blindly retry.

## 6. Stable error taxonomy

| Error code | Meaning | Retry policy |
|---|---|---|
| `INVALID_SCHEMA` | Request or result violates its declared schema | Never retry unchanged |
| `UNKNOWN_TOOL` | Tool ID/version is not registered | Never retry |
| `POLICY_DENIED` | Policy denied the action | No retry without changed authorization context |
| `APPROVAL_REQUIRED` | Owner decision is required | Wait for owner; no side effect |
| `APPROVAL_STALE` | Plan/patch hash or base revision changed | Re-plan and re-approve |
| `GRANT_EXPIRED` | Grant is absent, expired or revoked | Re-evaluate; no automatic refresh |
| `RESOURCE_OUT_OF_SCOPE` | Path/destination/process exceeds scope | Never broaden scope automatically |
| `DEADLINE_EXCEEDED` | Operation exceeded deadline | Reconcile before retry if side effects may have started |
| `CANCELLED` | Cancellation accepted | Confirm process termination before resubmission |
| `REVISION_CONFLICT` | Repository head or file blob changed | Re-read, re-plan and re-approve |
| `AUDIT_UNAVAILABLE` | Required pre-action audit could not persist | Protected operation denied |
| `UNKNOWN_OUTCOME` | Side effect may have occurred but result is not durable | Supervisor reconciliation required |
| `SANDBOX_UNAVAILABLE` | Required isolation profile unavailable | Block; no silent downgrade |
| `SECRET_LEASE_INVALID` | Lease missing, expired, revoked or wrong audience | Deny; request owner authorization |
| `INTERNAL_FAILURE` | Unexpected adapter/runtime failure | Fail closed; preserve diagnostic evidence |

User-facing messages may be localized; error codes remain stable and language-neutral.

## 7. Event journal and transaction semantics

`EventEnvelope` has a unique event ID, aggregate ID and sequence, event/schema version, producer, timestamp, correlation/causation IDs, sensitivity and optional payload reference.

Durability classes:
- **Must persist:** approval, policy decision, privileged action intent/outcome, KSE task checkpoint needed for safe resume, deployment transition and recovery outcome.
- **Transient:** progress ticks, debug traces, high-frequency metrics and UI/voice events. These remain in bounded in-process telemetry or existing logs.

Consistency:
1. If KSE state and its required event share one transactional store, write both in the same transaction.
2. Use a transactional outbox only when an atomic state/event handoff crosses independently owned stores.
3. Consumers deduplicate by event ID and enforce per-aggregate sequence.
4. Replay is side-effect-free by default; command execution requires a new policy decision and approval.
5. If the journal is unavailable before a privileged action, deny it. If it fails after an action, record uncertainty and reconcile before retry.

No persistence technology is selected in this task. KSE-00 did not establish the current stores' full transaction, backup, migration or ACL guarantees.

## 8. Repair, sandbox, secret and evaluation records

- `RepairRecord` lifecycle: `CANDIDATE → EVIDENCE_BACKED → OWNER_APPROVED/ALLOWLISTED → DEPRECATED/REVOKED`. Evidence includes source revision, platform, fault signature, reproduction, preconditions, patch hash, validation, regression and rollback result. One successful repair is insufficient for promotion.
- `SandboxExecution` is an execution request, not proof of isolation. The supervisor must resolve profile to verified Windows controls; a missing profile blocks execution. Restricted token/Job Object alone is not labeled a complete sandbox.
- `SecretLease` carries secret reference, audience, scope, permitted operation and expiry only. Secret values never enter schema payloads, prompts, command lines or ordinary logs.
- `EvaluationResult` ties a scenario to corpus version, source revision, expected/observed outcome, evidence, metrics and a conservative autonomy gate. No evidence means no promotion.

## 9. Python/Rust ownership

| Contract family | Authoritative owner | Cross-boundary rule |
|---|---|---|
| Health, diagnostic, plan, patch, validation | Python KSE workflow | In-process typed data; no IPC |
| ACI descriptor/request/result | Python ACI registry/dispatcher | In-process except explicit worker call |
| Policy decision, approval, capability grant | Python deterministic policy; owner approves | Supervisor verifies grant integrity and scope, not LLM intent |
| Event envelope and repair knowledge | Python KSE persistence adapter | Supervisor emits bounded outcome metadata |
| Sandbox execution | Rust Supervisor | Authenticated local IPC; strict schema and limits |
| Secret lease | Existing DPAPI-backed store + narrow broker | Secret reference crosses; secret value only at authorized sink |
| Deployment/rollback | Rust Supervisor | Durable journal phases and idempotent reconciliation |
| Evaluation result | Python evaluation workflow | Evidence references, no privileged action |

No new process, framework, dependency or database is introduced by the contract definitions.

## 10. Compatibility and migration plan

- Existing `kira/tools/registry.py` levels (`READ/ACTION/SENSITIVE`) and `ToolResult` are not silently redefined. A future adapter maps legacy tools to explicit ACI descriptors one at a time.
- Existing `sysaccess` confirmation and audit behavior remains active until the new policy adapter has equivalent or stronger owner acceptance. No parallel permission engine is activated in this task.
- Existing structured logging remains the diagnostic log. KSE adds correlation IDs at integration points; it does not duplicate logs.
- Existing settings and DPAPI secret store remain authoritative. Contract v1 stores secret references only.
- Existing Python/Rust workspace and PyO3 crates remain unchanged. Rust Supervisor IPC contract is specified but not implemented here.
- Unknown schema major versions are rejected. A reader may accept compatible minor additions only where the schema explicitly permits them.
- Migrations must be forward-only or provide an explicit rollback plan; never mutate user/character data as part of a KSE contract migration.

## 11. Implementation handoff and verification

Next implementation work should:
1. Add schema-loading/validation adapter using existing dependencies or a standard-library implementation only if appropriate; any validator dependency requires separate review.
2. Implement immutable Python contract types/adapters without changing the legacy tool registry behavior.
3. Add schema conformance, malformed input, unknown field, expired grant, stale approval, duplicate event, sequence gap and idempotency fixtures.
4. Keep supervisor IPC and enforcement in the later supervisor task; do not simulate it in Python.
5. Add contract version and migration compatibility checks to the owner-run validation set.

Static review only. No tests, builds, CI, Windows execution, IPC, sandbox, database transaction or deployment checks were run.


## 10. Repair and update sequences

Repair remains approval-gated until the later repair/autonomy tasks. A repair record is evidence, not executable authority.

```mermaid
sequenceDiagram
  participant D as Diagnostics
  participant P as Repair planner
  participant G as Policy engine
  participant O as Owner
  participant A as ACI
  participant W as Isolated worker
  participant J as KSE journal
  D->>P: Finding + revision-bound evidence
  P->>P: Match candidate repair; check preconditions
  P->>G: Proposed action + exact patch plan hash
  G-->>P: DENY / REQUIRE_APPROVAL
  P->>O: Full diff, scope, evidence and rollback impact
  O-->>G: Approval bound to plan hash
  G->>G: Re-evaluate grant, expiry and resource limits
  G-->>A: Bounded capability grant
  A->>J: Persist decision and action intent
  J-->>A: Durable receipt
  A->>W: Execute staged repair under selected profile
  W-->>A: Patch/evidence result
  A->>J: Persist outcome and repair record
  A-->>D: Validation evidence; no implicit promotion
```

```mermaid
sequenceDiagram
  participant U as Update planner
  participant R as Repository source
  participant G as Policy engine
  participant O as Owner
  participant A as ACI
  participant S as Rust Supervisor
  participant J as Deployment journal
  U->>R: Read current revision and signed/hashed manifest
  R-->>U: Candidate metadata + immutable revision
  U->>G: Update plan, destination and requested capabilities
  G-->>U: DENY / REQUIRE_APPROVAL
  U->>O: Exact revision, diff, dependencies and impact
  O-->>G: Approval bound to manifest hash
  G->>G: Re-evaluate current head, scope, expiry and policy
  G-->>A: Bounded deployment grant
  A->>J: Persist intent and previous known-good revision
  J-->>A: Durable receipt
  A->>S: Stage, verify, snapshot and request activation
  S->>J: Record monotonic deployment phases
  S->>S: Health gate and recovery reconciliation
  S-->>A: HEALTHY or ROLLED_BACK with evidence
  A->>J: Persist final outcome
```

## 11. Module ownership and compatibility

| Contract / responsibility | Current or planned owner | Compatibility boundary |
|---|---|---|
| Legacy tool descriptors and invocation | `kira/tools/registry.py` | Keep existing `READ/ACTION/SENSITIVE` behavior unchanged; a future ACI adapter maps only explicitly reviewed tools |
| GitHub self-edit delivery | `kira/tools/selfgithub.py` | Existing fixed repository/branch and exact-file SHA preconditions remain; KSE policy must not bypass owner confirmation |
| KSE planning and diagnostics | `kira/kse/` (new, Python) | Typed in-process objects; no new process or IPC |
| KSE policy and approval records | KSE Python policy layer (future implementation) | Must not infer KSE grants from legacy tool access levels |
| Existing application settings | Existing settings service and current persisted format | No migration or rewrite in KSE-01; KSE configuration is additive and separately versioned when introduced |
| Structured diagnostics | Existing structured logging/diagnostic services | Reuse current logs as evidence references; do not duplicate log storage or copy secret-bearing message bodies |
| Worker isolation and deployment | Rust Recovery Supervisor (future task) | Only versioned, bounded IPC contracts cross the process boundary |
| Secret access | Existing DPAPI-backed secret store plus a narrow broker (future task) | Only opaque references and lease metadata cross contract boundaries; secret values remain at authorized sinks |

### Compatibility and migration rules

- KSE-01 introduces definitions only. It does not rewrite current settings, logs, tool descriptors, GitHub integration, user data or Rust IPC.
- Existing tool levels are not aliases for capabilities. A later adapter must use an explicit reviewed mapping and preserve confirmation behavior.
- Existing settings remain readable and writable by their current owners. KSE-specific settings, if later needed, use a separate versioned namespace and an additive migration with backup/rollback; no migration is performed here.
- Existing logs remain the diagnostic source. KSE stores only lifecycle checkpoints, approvals, privileged-action audit, deployment and recovery transitions; evidence references point back to logs.
- Python TypedDict declarations in `kira/kse/models.py` are static typing aids only. The JSON Schemas remain canonical. Neither typed annotations nor successful schema loading authorize an operation or replace instance validation.
- The schema loader uses only the Python standard library. A Draft 2020-12 validator may be integrated later only after dependency/license/version review and an explicit task decision.
- v1 readers reject unknown security-sensitive fields. Additive optional fields require an explicit v1 compatibility review; breaking semantic or type changes require a new major schema directory and migration path.


## Change planning (KSE-05.1)

The Python planner consumes a complete, revision-bound KSE-02 `IndexSnapshot`. A `SelfChangePlan` contains the base revision, snapshot ID, expected behavior, non-goals, compatibility risks, acceptance checks, rollback impact, dependencies, exact path operations, implementation steps, evidence references and mandatory owner approvals. Evidence references bind a tracked file SHA-256 to the exact source revision and optionally to an indexed symbol and line.

The plan's SHA-256 is calculated over canonical JSON. Revalidation checks the current revision, snapshot identity, file hashes, symbol references, path operations, capability list and approval gates. Missing or incomplete evidence blocks plan creation. Plans never authorize writes or execution; staging, patch generation and GitHub delivery are later tasks.
