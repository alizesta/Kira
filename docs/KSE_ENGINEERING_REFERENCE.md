# Kira Self-Evolving Engine (KSE) — Engineering Reference

**Scope:** KSE is a controlled self-maintenance capability within Kira's unified runtime. It is not a second application, an unrestricted agent loop or a claim that a language model can rewrite its own weights.

**Current task status:** [root PROJECT_TRACKER.md](../PROJECT_TRACKER.md).  
**System boundaries:** [Architecture Reference](ARCHITECTURE_REFERENCE.md).  
**Operational procedures:** [KSE Operations Reference](KSE_OPERATIONS_REFERENCE.md).

## 1. Responsibilities

KSE provides a governed workflow for:

- Repository and runtime introspection: modules, entry points, dependencies, configuration, service ownership and supported tools.
- Health and fault diagnosis from structured logs, metrics, crash records and reproducible evidence.
- Change planning, diff generation, validation and regression evaluation.
- Approval-gated repair and controlled update delivery.
- Auditable maintenance history, rollback and capability-gap analysis.

KSE must reuse Kira's existing Runtime, provider/model gateway, settings, logging, repository access and authorization services. It must not create duplicate schedulers, stores, registries, event buses or model gateways.

## 2. Logical boundaries

| Area | Responsibility | Must not own |
|---|---|---|
| Intelligence | Interpret evidence, build context, propose diagnosis and plan changes | Privileged OS access or policy grants |
| Control | Versioned tool registry, capability checks, budgets, approval state and audit decisions | LLM-defined authorization |
| Execution | Run only validated, bounded operations through approved adapters | Arbitrary shell or inherited credentials |
| Recovery | Verify candidate state, activation, health and rollback through a narrow trusted boundary | Model reasoning or unrestricted feature logic |

The model proposes. Deterministic policy and the authorization layer decide. The owner remains the final authority for destructive actions, new permissions, credential access, data deletion, system-wide installation and security-policy changes.

The historic design describes an independent Rust Recovery Supervisor as the preferred trust boundary. The existence of a supervisor prototype is not proof that it is integrated into the production launcher. Check the active tracker and current startup code before treating recovery automation as available.

## 3. Agent-Computer Interface (ACI)

Every executable capability has a versioned contract containing:

- Stable tool ID and version; input/output schema.
- Required capability and resource scope.
- Side-effect class, timeout, output bound and cancellation behavior.
- Idempotency/retry rules and audit classification.

All inputs are schema-validated and canonicalized before execution. Compound tools declare their complete side-effect envelope. Retries are allowed only for explicitly idempotent operations or when a durable idempotency key exists.

No model-facing raw shell, arbitrary filesystem access, implicit credential inheritance or unrestricted process execution is permitted. Filesystem, network, process and device operations go through Host-owned adapters and the shared authorization boundary.

## 4. Policy, approvals and audit

Policy evaluation is deterministic and independent of model output. A decision is one of DENY, ALLOW or REQUIRE_APPROVAL and records policy version, matched rules, resource scope, limits, expiry and decision ID. Unknown actions, missing policy and malformed requests fail closed; DENY takes precedence.

Approvals bind to the exact action, canonical arguments, resource scope and diff hash. A changed repository HEAD or changed diff invalidates the approval and requires a fresh read, plan and approval. Audit records cover approvals, policy decisions, privileged invocations, deployment phases and recovery outcomes; ordinary UI/voice events do not need to be event-sourced.

## 5. Safe change and deployment lifecycle

The governed lifecycle is:

OBSERVE → DIAGNOSE → PLAN → REVIEW FULL DIFF → VALIDATE → APPROVE → STAGE/COMMIT → UPDATE → HEALTH CHECK → KEEP OR ROLLBACK.

- Keep the previous known-good version until post-activation health checks pass.
- Validate source, tests, package integrity, compatibility, available disk space and recovery prerequisites before activation.
- Use immutable or otherwise recoverable release artifacts and a durable deployment journal.
- A failed gate leads to rollback and a report; writing files or starting a process is not acceptance.
- Never force-push, silently switch branches or overwrite concurrent work.
- Do not delete user data, credentials, backups or audit records as an automatic repair action.

## 6. Autonomy and complexity limits

Default to observation and recommendations. Code changes, external permissions, credentials, data deletion and release activation require explicit approval. Any future unapproved repair must be individually allowlisted, low-risk, reversible, bounded and backed by measured regression evidence.

Keep KSE a modular capability, not a distributed platform. Do not add a mandatory external database, message broker, vector database, container runtime or cloud control plane without a measured requirement. Introduce a process boundary only for a concrete trust or fault-isolation need.

## 7. Completion and evidence

A KSE capability is not complete because a design or test file exists. Acceptance requires:

1. Implemented interface and explicit ownership.
2. Schema, authorization, scope and resource limits.
3. Deterministic tests for normal, failure, cancellation and recovery paths.
4. Executed tests with environment, command and result recorded.
5. Windows-specific evidence where the behavior depends on Windows.
6. Audit trail, rollback path and owner sign-off for privileged changes.

The detailed procedures and acceptance matrix are in [KSE Operations Reference](KSE_OPERATIONS_REFERENCE.md).

## 8. خلاصهٔ فارسی

KSE قابلیت نگه‌داری و بهبود کنترل‌شده درون Runtime واحد کیراست، نه یک برنامه یا حلقهٔ مستقل و بدون محدودیت. مدل فقط پیشنهاد می‌دهد؛ Policy قطعی و لایهٔ مجوزدهی تصمیم می‌گیرند. هر ابزار باید قرارداد نسخه‌دار، محدودهٔ دسترسی، سقف منابع، Timeout، Cancellation و ثبت ممیزی داشته باشد. تغییر کد باید با Diff دقیق، اعتبارسنجی، تأیید لازم و مسیر Rollback انجام شود. نمونهٔ Recovery Supervisor در اسناد قدیمی به معنی اتصال آن به Launcher فعلی نیست. وضعیت پیاده‌سازی فقط از ترکر ریشه و کد فعلی تعیین می‌شود.