"""What WorkflowLifecycle used to own, now beside the Harness KSE Run (HNS-168): staged-artifact cleanup, owner diff
handoff, orphan sweep and hashed tool-call audit. The tamper-evident AuditJournal stays in kira.kse.workflow_lifecycle."""
from __future__ import annotations

import re
import shutil
import time
from pathlib import Path


def cleanup_staged(patch_service, holder: dict, staging_worktree) -> bool:
    """Remove the Run's staged patch unless the owner already received it. Safe to call twice."""
    artifact = holder.get("artifact")
    if artifact is None or holder.get("handoff"):
        return False
    done = patch_service.cleanup_patch(artifact.manifest.patch_id, staging_worktree=staging_worktree,
                                       expected_patch_sha256=artifact.patch_sha256)
    holder["artifact"] = holder["binding"] = None
    return bool(done)


def owner_handoff(patch_service, holder: dict) -> dict:
    """Verify the staged patch and hand its diff and manifest paths to the owner; the patch is then never auto-cleaned."""
    artifact = holder.get("artifact")
    if artifact is None:
        raise RuntimeError("no staged patch to hand off")
    patch_service.verify_artifact(artifact)
    holder["handoff"] = True
    return {"patch_id": artifact.manifest.patch_id, "patch_sha256": artifact.patch_sha256,
            "diff_path": artifact.export_path, "manifest_path": artifact.manifest_path}


def sweep_orphans(staging_worktree, max_age_days: int = 1, now=None) -> list:
    """After a crash no Run remembers its staged patch; remove patch folders older than the limit (never links)."""
    root = Path(staging_worktree) / ".kse" / "staged-patches"
    removed = []
    if not root.is_dir() or root.is_symlink():
        return removed
    limit = (time.time() if now is None else now) - max_age_days * 86400
    for child in root.iterdir():
        try:
            if re.fullmatch(r"patch-[0-9a-f]{32}", child.name) and child.is_dir() and not child.is_symlink() \
                    and child.stat().st_mtime < limit:
                shutil.rmtree(child, ignore_errors=True)
                removed.append(child.name)
        except OSError:
            continue
    return removed


def audit_tool_call(journal, *, tool_id, status, arguments, result=None, correlation_id, source_revision, **extra):
    """Record a tool call by hashes only: neither arguments nor results are ever written."""
    from ..kse.workflow_lifecycle import ToolCallAudit, _digest_value
    call = ToolCallAudit(tool_id=tool_id, status=status, arguments_sha256=_digest_value(arguments),
                         result_sha256=_digest_value(result) if result is not None else None,
                         started_at=extra.get("started_at"), completed_at=extra.get("completed_at"))
    return journal.append(event_type="TOOL_CALL_RECORDED", correlation_id=correlation_id,
                          source_revision=source_revision, tool_calls=(call,))
