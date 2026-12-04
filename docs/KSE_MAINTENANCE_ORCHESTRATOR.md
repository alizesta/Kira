# KSE-10.1 — Maintenance State Machine

## Scope

SelfMaintenanceOrchestrator is a persisted lifecycle controller. It does not run a scheduler, invoke tools, mutate the repository, grant permissions, change security policy or deploy an update. Existing KSE services remain responsible for inspection, diagnosis, proposals, staged artifacts, validation and KSE-06 deployment.

## State flow

CREATED → INSPECTING → DIAGNOSING → PROPOSING → AWAITING_APPROVAL → STAGING → VALIDATING → READY → DEPLOYING → VERIFYING → REPORTING → COMPLETED.

Validation failure moves to FAILED. Owner denial moves to DENIED. Pause stores the exact safe checkpoint and resume returns only to that checkpoint. Cancellation before deployment is terminal. During deployment/verification, cancellation becomes CANCEL_REQUESTED and cannot be reported as complete until an external safe-stop acknowledgement is recorded. Emergency stop follows the same request/acknowledgement pattern.

## Authorization gates

- Approval is available only in AWAITING_APPROVAL and requires an injected trusted one-time owner verifier.
- Staging cannot begin until approval has been consumed.
- Deployment cannot begin until approval is consumed and a content-addressed validation report has passed.
- The orchestrator does not infer approval from a user-facing boolean or a model-generated decision.
- Every transition is appended to the KSE-04 AuditJournal. If durable audit append fails, the in-memory state does not advance.

## Restart behavior

The controller replays its task-specific audit events. Interrupted inspection/diagnosis/proposal/staging/validation/ready phases recover into PAUSED with the last safe checkpoint. An interrupted DEPLOYING or VERIFYING phase becomes EMERGENCY_STOP_REQUESTED because the external outcome may be uncertain; it is never automatically resumed or retried. The owner must reconcile the state with KSE-06 and acknowledge a safe stop before the workflow can be treated as stopped.

## Boundaries and verification

The approval verifier is an injected production dependency and missing verification blocks staging. Scheduler integration and budget/checkpoint/repository-lease behavior belong to KSE-10.2. Recovery/reporting end-to-end integration belongs to KSE-10.3. Focused regression tests are authored in tests/kse/test_maintenance_orchestrator.py and remain owner-run.
