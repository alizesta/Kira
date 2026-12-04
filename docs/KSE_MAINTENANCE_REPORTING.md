# KSE-10.3 — Maintenance Reporting Slice

Implementation: \`kira/kse/maintenance_report.py\`; public exports are available from \`kira.kse\`. Wire contract: \`kira/kse/schemas/v1/maintenance-report.schema.json\`.

## Report contents

The read-only \`MaintenanceReportBuilder\` consumes a KSE-10.1 \`MaintenanceSnapshot\` and explicitly supplied evidence records. It produces one report containing:

- Task state, source revision, correlation ID, approval/validation state and owner control availability.
- Findings and evidence references; changed-file operations and diff hashes; commit IDs and owner-approval evidence hashes.
- Each individual check as PASS, FAIL, BLOCKED, NOT_RUN, INCONCLUSIVE or WAIVED, with exact command, timestamps, duration, exit code, evidence and waiver reason where applicable.
- Deployment state and activation/health evidence; rollback availability, strategy and proof.
- Budget usage, idempotent checkpoints, fencing tokens and task-correlated audit event hashes.

Missing mandatory sections result in \`PARTIAL\`, never an inferred success. A NOT_RUN check cannot carry execution timestamps, duration or exit code. PASS/FAIL require timestamps, duration and evidence references. A VERIFIED deployment requires activation and health evidence; AVAILABLE rollback requires proof. A commit marked owner-approved requires an approval digest. Sensitive token-like values in text fields are redacted.

Audit records are included only for the same maintenance task, source revision and correlation ID. The report copies audit identifiers/hashes and does not expose arbitrary event details. Sequence gaps caused by unrelated events are allowed, but included events must be ordered and belong to one workflow.

## Persistence and non-goals

\`store_report\` writes content-addressed JSON with exclusive-create semantics; existing evidence is never overwritten. The report builder does not run checks, pause/cancel a task, execute a checkpoint, deploy, commit, or determine whether deployment is safe. It records the owner controls exposed by the orchestrator so the operator can inspect available pause/cancel/emergency-stop actions.

## Integration boundary

KSE-10.2 remains owned by @Tina and is still in progress. This first KSE-10.3 slice does not modify the coordinator or assume its final integration contract. A caller can map its budget/checkpoint snapshots into the report record types, but end-to-end restart/resume, lease-fencing, duplicate-side-effect and interruption tests remain gated until KSE-10.2 is handed off.

**Verification:** Focused report-test source is authored in \`tests/kse/test_maintenance_report.py\`; tests, Python imports/type checks, Windows runtime and full orchestration integration were not run. This is an independent reporting slice, not a claim that KSE-10.3 is complete.
