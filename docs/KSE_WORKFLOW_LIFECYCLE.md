> 2026-12-08: the `WorkflowLifecycle` state machine below was retired (HNS-168). Pause/cancel/recovery are the orchestrator's; staged-patch cleanup, owner diff handoff and the orphan sweep are in `kira/harness/kse_cleanup.py`. `AuditJournal` is unchanged.

# KSE-05.3 — Audit, Lifecycle & Safe Cancellation

## Scope and trust boundary

\`AuditJournal\` and \`WorkflowLifecycle\` provide an append-only, per-workflow JSONL journal and a resumable state machine. They are metadata/audit services only. They do not execute tools, apply patches, activate a local installation, or create a GitHub commit. Final delivery remains the responsibility of KSE-12.

Each event records the provider/model labels, prompt and template versions, pinned source revision, correlation/workflow IDs, patch SHA-256 values, and tool-call identifiers/statuses. Tool arguments and results are never stored: the journal records canonical SHA-256 digests only. Details are bounded and secret-redacted. Each record contains a sequence number, previous-record hash, and its own SHA-256 hash; verification fails closed on truncation, reordering, tampering, or a broken chain.

The journal is created with restrictive file permissions where supported and refuses symbolic-link paths. A single lifecycle writer per workflow is required; the in-process lock does not claim cross-process serialization. The hash chain detects accidental or unauthorized edits but is not a hardware-backed signature or a defense against an attacker who can rewrite the entire journal and recompute every hash.

## Lifecycle

Allowed states are \`CREATED\`, \`RUNNING\`, \`PAUSED\`, \`CANCEL_REQUESTED\`, \`CANCELLED\`, \`COMPLETED\`, and \`FAILED\`. Invalid transitions are rejected without appending an event. Tool-call recording and new patch attachment are permitted only while running. Pause stops further recorded work; resume returns a paused workflow to running.

Cancellation first records \`CANCEL_REQUESTED\`, then removes only the identified staged-patch artifact under the caller-provisioned Git worktree. Cleanup verifies the worktree marker, patch ID/manifest identity, path components, absence of links/junctions, expected artifact layout, and resource bounds. Audit history is retained. If cleanup is blocked, the workflow remains \`CANCEL_REQUESTED\` so an owner or supervisor can retry; it is never reported as cancelled prematurely.

On restart, an interrupted \`RUNNING\` workflow is recovered as \`PAUSED\`. An unhanded-off staged patch is cleaned before recovery completes; if cleanup is blocked, the pause is recorded with an explicit cleanup-blocked event. An interrupted cancellation retries cleanup and reaches \`CANCELLED\` only after successful cleanup. An owner-handoff patch is retained for review rather than silently deleted.

## Owner diff handoff and delivery

\`attach_patch()\` verifies the KSE-05.2 artifact and records its digest. \`owner_diff_handoff()\` returns the complete unified-diff export path and manifest path, and records that owner approval is required. Handoff does not approve or activate anything. The full diff remains available for inspection/export before any activation decision.

KSE-05.3 intentionally does not implement a local install or activation operation. KSE-12 must perform final delivery as a GitHub commit after the owner-controlled review and required validation gates.

## Example

\`\`\`python
journal = AuditJournal(audit_path, workflow_id=workflow_id)
workflow = WorkflowLifecycle(
    journal=journal,
    source_revision=base_revision,
    correlation_id=correlation_id,
    staging_worktree=supervisor_worktree,
    provider=provider_name,
    model=model_name,
    prompt_version=prompt_version,
    template_version=template_version,
)
workflow.start()
workflow.record_tool_call(
    tool_id="repository.read",
    status="SUCCEEDED",
    arguments={"path": "kira/module.py"},
    result={"content": source_text},
)
workflow.attach_patch(staged_artifact)
handoff = workflow.owner_diff_handoff(staged_artifact)
# Present handoff["diff_path"] and handoff["manifest_path"] for owner review.
# Only KSE-12 handles GitHub delivery; this lifecycle does not activate the patch.
\`\`\`

Tests are authored in \`tests/kse/test_workflow_lifecycle.py\` and are not run by this task unless the owner explicitly authorizes execution.
