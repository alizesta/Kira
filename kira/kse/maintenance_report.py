"""Evidence-complete reporting for KSE-10.3.

The builder is read-only: it serializes supplied orchestrator/coordinator
evidence and never executes work, resumes a task, deploys, or changes state.
"""
from __future__ import annotations

import hashlib
import json
import math
import re
from dataclasses import asdict, dataclass
from datetime import datetime
from pathlib import Path
from typing import Any, Literal, Mapping, Sequence

from .maintenance_orchestrator import MaintenanceSnapshot, MaintenanceState
from .workflow_lifecycle import AuditEvent

_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA_RE = re.compile(r"^[a-fA-F0-9]{64}$")
_COMMIT_RE = re.compile(r"^[a-fA-F0-9]{7,64}$")
_PATH_PARTS = re.compile(r"[\x00-\x1f]")
_SECRET_PATTERNS = (
    (re.compile(r"(?i)\bBearer\s+[A-Za-z0-9._~+/-]+=*"), "Bearer [REDACTED]"),
    (re.compile(r"(?i)\b(?:ghp|gho|github_pat|sk)-[A-Za-z0-9_-]{12,}"), "[REDACTED]"),
    (re.compile(r"(?i)\b(api[_-]?key|access[_-]?token|token|password|secret)\s*[:=]\s*[^\s,;]+"), r"\1=[REDACTED]"),
)
_CHECK_STATES = {"PASS", "FAIL", "BLOCKED", "NOT_RUN", "INCONCLUSIVE", "WAIVED"}
_FINDING_STATES = {"CONFIRMED", "LIKELY", "HYPOTHESIS", "REFUTED"}
_SEVERITIES = {"CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"}
_DEPLOYMENT_STATES = {"NOT_STARTED", "PREPARED", "ACTIVATED", "VERIFIED", "ROLLED_BACK", "FAILED", "UNKNOWN"}
_ROLLBACK_STATES = {"AVAILABLE", "UNAVAILABLE", "UNKNOWN", "NOT_REQUIRED"}
_TERMINAL_STATES = {
    MaintenanceState.CANCELLED, MaintenanceState.DENIED,
    MaintenanceState.EMERGENCY_STOPPED, MaintenanceState.COMPLETED,
    MaintenanceState.FAILED,
}


class MaintenanceReportError(ValueError):
    """Malformed or cross-workflow maintenance report evidence."""


def _text(value: str, label: str, limit: int = 2048) -> str:
    if not isinstance(value, str):
        raise MaintenanceReportError(f"{label} must be text.")
    result = value.strip()
    for pattern, replacement in _SECRET_PATTERNS:
        result = pattern.sub(replacement, result)
    if not result or len(result) > limit or _PATH_PARTS.search(result):
        raise MaintenanceReportError(f"{label} is empty or outside its safe text bounds.")
    return result


def _identifier(value: str, label: str) -> str:
    if not isinstance(value, str) or not _ID_RE.fullmatch(value):
        raise MaintenanceReportError(f"{label} is not a valid KSE identifier.")
    return value


def _digest(value: str | None, label: str, *, required: bool = True) -> str | None:
    if value is None and not required:
        return None
    if not isinstance(value, str) or not _SHA_RE.fullmatch(value):
        raise MaintenanceReportError(f"{label} must be a SHA-256 digest.")
    return value.lower()


def _timestamp(value: str | None, label: str, *, required: bool = False) -> str | None:
    if value is None and not required:
        return None
    if not isinstance(value, str) or len(value) > 64:
        raise MaintenanceReportError(f"{label} must be an ISO-8601 timestamp.")
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise MaintenanceReportError(f"{label} must be an ISO-8601 timestamp.") from exc
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        raise MaintenanceReportError(f"{label} must include a timezone.")
    return parsed.isoformat()


def _safe_path(value: str) -> str:
    if not isinstance(value, str) or not value or len(value) > 1024:
        raise MaintenanceReportError("Changed-file path is invalid.")
    if value.startswith(("/", "\\")) or "\\" in value or ":" in value or _PATH_PARTS.search(value):
        raise MaintenanceReportError("Changed-file path must be a safe repository-relative path.")
    parts = value.split("/")
    if any(part in {"", ".", ".."} for part in parts):
        raise MaintenanceReportError("Changed-file path contains traversal or empty segments.")
    return value


def _evidence_refs(values: Sequence[Mapping[str, Any]], label: str) -> list[dict[str, str]]:
    if isinstance(values, (str, bytes)) or len(values) > 64:
        raise MaintenanceReportError(f"{label} evidence references exceed their bound.")
    result = []
    seen = set()
    for item in values:
        if not isinstance(item, Mapping):
            raise MaintenanceReportError(f"{label} evidence reference must be an object.")
        ref_id = _identifier(item.get("ref_id"), f"{label} evidence ref_id")
        kind = _identifier(item.get("kind"), f"{label} evidence kind")
        if kind not in {"log", "file", "commit", "tool_result", "validation", "event", "metric"}:
            raise MaintenanceReportError(f"{label} evidence kind is outside the v1 contract.")
        digest = _digest(item.get("sha256"), f"{label} evidence hash")
        key = (ref_id, kind, digest)
        if key in seen:
            raise MaintenanceReportError(f"{label} contains duplicate evidence references.")
        seen.add(key)
        ref = {"ref_id": ref_id, "kind": kind, "sha256": digest}
        revision = item.get("revision")
        if revision is not None:
            ref["revision"] = _text(revision, f"{label} evidence revision", 128)
        uri = item.get("uri")
        if uri is not None:
            ref["uri"] = _text(uri, f"{label} evidence URI", 2048)
        result.append(ref)
    return result


@dataclass(frozen=True)
class FindingRecord:
    finding_id: str
    severity: str
    status: str
    summary: str
    evidence_refs: tuple[Mapping[str, Any], ...] = ()


@dataclass(frozen=True)
class ChangedFileRecord:
    path: str
    operation: str
    diff_sha256: str
    base_blob_sha: str | None = None
    new_blob_sha: str | None = None


@dataclass(frozen=True)
class CommitRecord:
    commit_sha: str
    branch: str
    subject: str
    owner_approved: bool
    approval_sha256: str | None = None


@dataclass(frozen=True)
class CheckRecord:
    check_id: str
    title: str
    status: str
    command: str | None = None
    started_at: str | None = None
    completed_at: str | None = None
    duration_ms: int | None = None
    exit_code: int | None = None
    evidence_refs: tuple[Mapping[str, Any], ...] = ()
    waiver_reason: str | None = None


@dataclass(frozen=True)
class DeploymentRecord:
    state: str
    release_id: str | None = None
    activation_sha256: str | None = None
    health_sha256: str | None = None
    reason_code: str | None = None


@dataclass(frozen=True)
class RollbackRecord:
    availability: str
    strategy: str | None = None
    evidence_sha256: str | None = None
    target_revision: str | None = None
    reason: str | None = None


@dataclass(frozen=True)
class BudgetRecord:
    elapsed_seconds: float
    tokens_used: int
    cost_micros_used: int
    processes_used: int
    disk_bytes_used: int
    retries_used: int
    concurrency_used: int
    cancelled: bool


@dataclass(frozen=True)
class CheckpointRecord:
    step_id: str
    idempotency_key: str
    status: str
    side_effect_started: bool
    fencing_token: int
    result_sha256: str | None = None


@dataclass(frozen=True)
class MaintenanceRunReport:
    report_id: str
    report_status: Literal["COMPLETE", "PARTIAL"]
    task_id: str
    state: str
    source_revision: str
    correlation_id: str
    approved: bool
    validation_sha256: str | None
    validation_passed: bool
    owner_controls: Mapping[str, bool]
    findings: tuple[dict[str, Any], ...]
    changed_files: tuple[dict[str, Any], ...]
    commits: tuple[dict[str, Any], ...]
    checks: tuple[dict[str, Any], ...]
    deployment: Mapping[str, Any]
    rollback: Mapping[str, Any]
    budget: Mapping[str, Any] | None
    checkpoints: tuple[dict[str, Any], ...]
    audit_events: tuple[dict[str, Any], ...]
    missing_sections: tuple[str, ...]
    report_sha256: str

    def _payload(self) -> dict[str, Any]:
        return {
            "schema_version": "1.0",
            "report_id": self.report_id,
            "report_status": self.report_status,
            "task_id": self.task_id,
            "state": self.state,
            "source_revision": self.source_revision,
            "correlation_id": self.correlation_id,
            "approved": self.approved,
            "validation_sha256": self.validation_sha256,
            "validation_passed": self.validation_passed,
            "owner_controls": dict(self.owner_controls),
            "findings": [dict(item) for item in self.findings],
            "changed_files": [dict(item) for item in self.changed_files],
            "commits": [dict(item) for item in self.commits],
            "checks": [dict(item) for item in self.checks],
            "deployment": dict(self.deployment),
            "rollback": dict(self.rollback),
            "budget": dict(self.budget) if self.budget is not None else None,
            "checkpoints": [dict(item) for item in self.checkpoints],
            "audit_events": [dict(item) for item in self.audit_events],
            "missing_sections": list(self.missing_sections),
        }

    def to_dict(self) -> dict[str, Any]:
        result = self._payload()
        expected = hashlib.sha256(
            json.dumps(result, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
        ).hexdigest()
        if expected != self.report_sha256:
            raise MaintenanceReportError("Maintenance report changed after its digest was calculated.")
        result["report_sha256"] = self.report_sha256
        return result


class MaintenanceReportBuilder:
    """Create a truthful report without triggering or mutating maintenance work."""

    def build(
        self,
        snapshot: MaintenanceSnapshot,
        *,
        findings: Sequence[FindingRecord] = (),
        changed_files: Sequence[ChangedFileRecord] = (),
        commits: Sequence[CommitRecord] = (),
        checks: Sequence[CheckRecord] | None,
        deployment: DeploymentRecord | None,
        rollback: RollbackRecord | None,
        budget: BudgetRecord | None = None,
        checkpoints: Sequence[CheckpointRecord] = (),
        audit_events: Sequence[AuditEvent] = (),
    ) -> MaintenanceRunReport:
        if not isinstance(snapshot, MaintenanceSnapshot):
            raise TypeError("snapshot must be a KSE-10.1 MaintenanceSnapshot.")
        if not isinstance(snapshot.approved, bool) or not isinstance(snapshot.validation_passed, bool):
            raise MaintenanceReportError("Orchestrator approval/validation state must be boolean.")
        if len(findings) > 128 or len(changed_files) > 256 or len(commits) > 64:
            raise MaintenanceReportError("Report section exceeds its configured bound.")
        if checks is not None and (len(checks) > 512 or not checks):
            raise MaintenanceReportError("At least one bounded check record is required when checks are supplied.")
        if len(checkpoints) > 512 or len(audit_events) > 100_000:
            raise MaintenanceReportError("Checkpoint or audit section exceeds its configured bound.")

        active = snapshot.state not in _TERMINAL_STATES
        owner_controls = {
            "inspect": True,
            "pause": active and snapshot.state not in {
                MaintenanceState.PAUSED, MaintenanceState.CANCEL_REQUESTED,
                MaintenanceState.DEPLOYING, MaintenanceState.VERIFYING,
            },
            "resume": snapshot.state is MaintenanceState.PAUSED,
            "cancel": active and snapshot.state is not MaintenanceState.CANCEL_REQUESTED,
            "emergency_stop": active and snapshot.state is not MaintenanceState.EMERGENCY_STOP_REQUESTED,
        }

        finding_rows = []
        seen = set()
        for item in findings:
            if not isinstance(item, FindingRecord):
                raise TypeError("findings must contain FindingRecord values.")
            finding_id = _identifier(item.finding_id, "finding ID")
            if finding_id in seen:
                raise MaintenanceReportError("Duplicate finding ID.")
            seen.add(finding_id)
            if item.severity not in _SEVERITIES or item.status not in _FINDING_STATES:
                raise MaintenanceReportError("Finding severity or status is invalid.")
            finding_rows.append({
                "finding_id": finding_id,
                "severity": item.severity,
                "status": item.status,
                "summary": _text(item.summary, "finding summary"),
                "evidence_refs": _evidence_refs(item.evidence_refs, "finding"),
            })

        file_rows = []
        seen_paths = set()
        for item in changed_files:
            if not isinstance(item, ChangedFileRecord):
                raise TypeError("changed_files must contain ChangedFileRecord values.")
            path = _safe_path(item.path)
            if path.casefold() in seen_paths:
                raise MaintenanceReportError("Changed-file list contains duplicate/case-colliding paths.")
            seen_paths.add(path.casefold())
            if item.operation not in {"ADD", "MODIFY", "DELETE", "RENAME"}:
                raise MaintenanceReportError("Changed-file operation is invalid.")
            file_rows.append({
                "path": path,
                "operation": item.operation,
                "diff_sha256": _digest(item.diff_sha256, "file diff hash"),
                "base_blob_sha": _digest(item.base_blob_sha, "base blob hash", required=False),
                "new_blob_sha": _digest(item.new_blob_sha, "new blob hash", required=False),
            })

        commit_rows = []
        seen_commits = set()
        for item in commits:
            if not isinstance(item, CommitRecord):
                raise TypeError("commits must contain CommitRecord values.")
            if not isinstance(item.commit_sha, str) or not _COMMIT_RE.fullmatch(item.commit_sha):
                raise MaintenanceReportError("Commit SHA is invalid.")
            if item.commit_sha in seen_commits:
                raise MaintenanceReportError("Duplicate commit SHA.")
            seen_commits.add(item.commit_sha)
            if not isinstance(item.owner_approved, bool):
                raise MaintenanceReportError("Commit owner_approved must be boolean.")
            approval_sha = _digest(item.approval_sha256, "commit approval hash", required=item.owner_approved)
            commit_rows.append({
                "commit_sha": item.commit_sha.lower(),
                "branch": _text(item.branch, "commit branch", 128),
                "subject": _text(item.subject, "commit subject"),
                "owner_approved": item.owner_approved,
                "approval_sha256": approval_sha,
            })

        check_rows = []
        seen_checks = set()
        for item in checks or ():
            if not isinstance(item, CheckRecord):
                raise TypeError("checks must contain CheckRecord values.")
            check_id = _identifier(item.check_id, "check ID")
            if check_id in seen_checks:
                raise MaintenanceReportError("Duplicate check ID.")
            seen_checks.add(check_id)
            if item.status not in _CHECK_STATES:
                raise MaintenanceReportError("Check status is invalid.")
            if item.duration_ms is not None and (
                isinstance(item.duration_ms, bool) or not isinstance(item.duration_ms, int) or item.duration_ms < 0
            ):
                raise MaintenanceReportError("Check duration must be a non-negative integer.")
            if item.exit_code is not None and (isinstance(item.exit_code, bool) or not isinstance(item.exit_code, int)):
                raise MaintenanceReportError("Check exit code must be an integer.")
            started = _timestamp(item.started_at, "check started_at")
            completed = _timestamp(item.completed_at, "check completed_at")
            refs = _evidence_refs(item.evidence_refs, "check")
            if started and completed:
                start_dt = datetime.fromisoformat(started)
                end_dt = datetime.fromisoformat(completed)
                if end_dt < start_dt:
                    raise MaintenanceReportError("Check completion cannot precede its start.")
            if item.status != "WAIVED" and item.waiver_reason is not None:
                raise MaintenanceReportError("Only WAIVED checks may carry a waiver reason.")
            if item.status in {"PASS", "FAIL"} and (
                not refs or not started or not completed or item.duration_ms is None
            ):
                raise MaintenanceReportError("PASS/FAIL checks require execution timestamps, duration and evidence.")
            if item.status == "PASS" and item.exit_code not in {None, 0}:
                raise MaintenanceReportError("PASS checks cannot carry a non-zero exit code.")
            if item.status == "FAIL" and item.exit_code == 0:
                raise MaintenanceReportError("FAIL checks cannot carry a zero exit code.")
            if item.status == "NOT_RUN" and (started or completed or item.duration_ms is not None or item.exit_code is not None):
                raise MaintenanceReportError("NOT_RUN checks cannot claim execution timestamps, duration or exit code.")
            if item.status == "WAIVED" and not item.waiver_reason:
                raise MaintenanceReportError("WAIVED checks require a waiver reason.")
            check_rows.append({
                "check_id": check_id,
                "title": _text(item.title, "check title", 160),
                "status": item.status,
                "command": _text(item.command, "check command") if item.command else None,
                "started_at": started,
                "completed_at": completed,
                "duration_ms": item.duration_ms,
                "exit_code": item.exit_code,
                "evidence_refs": refs,
                "waiver_reason": _text(item.waiver_reason, "check waiver reason") if item.waiver_reason else None,
            })

        deployment_row: dict[str, Any] = {"state": "UNKNOWN"}
        if deployment is not None:
            if not isinstance(deployment, DeploymentRecord) or deployment.state not in _DEPLOYMENT_STATES:
                raise MaintenanceReportError("Deployment evidence is invalid.")
            deployment_row = {
                "state": deployment.state,
                "release_id": _identifier(deployment.release_id, "release ID") if deployment.release_id else None,
                "activation_sha256": _digest(deployment.activation_sha256, "activation hash", required=False),
                "health_sha256": _digest(deployment.health_sha256, "deployment health hash", required=False),
                "reason_code": _identifier(deployment.reason_code, "deployment reason") if deployment.reason_code else None,
            }
            if deployment.state == "VERIFIED" and (not deployment.activation_sha256 or not deployment.health_sha256):
                raise MaintenanceReportError("VERIFIED deployment requires activation and health evidence.")

        rollback_row: dict[str, Any] = {"availability": "UNKNOWN", "strategy": None, "evidence_sha256": None, "target_revision": None, "reason": None}
        if rollback is not None:
            if not isinstance(rollback, RollbackRecord) or rollback.availability not in _ROLLBACK_STATES:
                raise MaintenanceReportError("Rollback evidence is invalid.")
            rollback_row = {
                "availability": rollback.availability,
                "strategy": _text(rollback.strategy, "rollback strategy", 128) if rollback.strategy else None,
                "evidence_sha256": _digest(rollback.evidence_sha256, "rollback evidence hash", required=False),
                "target_revision": _text(rollback.target_revision, "rollback target revision", 128) if rollback.target_revision else None,
                "reason": _text(rollback.reason, "rollback reason") if rollback.reason else None,
            }
            if rollback.availability == "AVAILABLE" and not rollback.evidence_sha256:
                raise MaintenanceReportError("Available rollback requires verifiable evidence.")
            if rollback.availability == "UNAVAILABLE" and not rollback.reason:
                raise MaintenanceReportError("Unavailable rollback requires a reason.")

        budget_row = None
        if budget is not None:
            if not isinstance(budget, BudgetRecord):
                raise TypeError("budget must be a BudgetRecord.")
            if isinstance(budget.elapsed_seconds, bool) or not isinstance(budget.elapsed_seconds, (int, float)):
                raise MaintenanceReportError("Budget elapsed time must be numeric.")
            elapsed = float(budget.elapsed_seconds)
            if not math.isfinite(elapsed) or elapsed < 0:
                raise MaintenanceReportError("Budget elapsed time is invalid.")
            for name in ("tokens_used", "cost_micros_used", "processes_used", "disk_bytes_used", "retries_used", "concurrency_used"):
                value = getattr(budget, name)
                if isinstance(value, bool) or not isinstance(value, int) or value < 0:
                    raise MaintenanceReportError(f"Budget {name} must be a non-negative integer.")
            if not isinstance(budget.cancelled, bool):
                raise MaintenanceReportError("Budget cancelled flag must be boolean.")
            budget_row = asdict(budget)

        checkpoint_rows = []
        seen_steps = set()
        for item in checkpoints:
            if not isinstance(item, CheckpointRecord):
                raise TypeError("checkpoints must contain CheckpointRecord values.")
            step_id = _identifier(item.step_id, "checkpoint step ID")
            if step_id in seen_steps:
                raise MaintenanceReportError("Duplicate checkpoint step ID.")
            seen_steps.add(step_id)
            if item.status not in {"PREPARED", "FAILED", "UNKNOWN", "COMMITTED"}:
                raise MaintenanceReportError("Checkpoint status is invalid.")
            if not isinstance(item.side_effect_started, bool):
                raise MaintenanceReportError("Checkpoint side_effect_started must be boolean.")
            if item.status == "UNKNOWN" and not item.side_effect_started:
                raise MaintenanceReportError("UNKNOWN checkpoint must record a started side effect.")
            if isinstance(item.fencing_token, bool) or not isinstance(item.fencing_token, int) or item.fencing_token < 0:
                raise MaintenanceReportError("Checkpoint fencing token is invalid.")
            if item.status == "COMMITTED" and not item.result_sha256:
                raise MaintenanceReportError("COMMITTED checkpoint requires a result digest.")
            checkpoint_rows.append({
                "step_id": step_id,
                "idempotency_key": _identifier(item.idempotency_key, "checkpoint idempotency key"),
                "status": _identifier(item.status, "checkpoint status"),
                "side_effect_started": item.side_effect_started,
                "fencing_token": item.fencing_token,
                "result_sha256": _digest(item.result_sha256, "checkpoint result hash", required=False),
            })

        audit_rows = []
        seen_events = set()
        audit_workflow_id = None
        last_sequence = 0
        for event in audit_events:
            if not isinstance(event, AuditEvent):
                raise TypeError("audit_events must contain KSE-05.3 AuditEvent values.")
            if event.details.get("task_id") != snapshot.task_id:
                continue
            if event.source_revision != snapshot.source_revision or event.correlation_id != snapshot.correlation_id:
                raise MaintenanceReportError("Maintenance audit event belongs to a different revision or correlation.")
            if event.event_id in seen_events:
                raise MaintenanceReportError("Duplicate maintenance audit event.")
            if isinstance(event.sequence, bool) or not isinstance(event.sequence, int) or event.sequence <= last_sequence:
                raise MaintenanceReportError("Maintenance audit sequence must be strictly increasing.")
            if audit_workflow_id is not None and event.workflow_id != audit_workflow_id:
                raise MaintenanceReportError("Maintenance audit events span multiple workflows.")
            audit_workflow_id = event.workflow_id
            last_sequence = event.sequence
            seen_events.add(event.event_id)
            audit_rows.append({
                "workflow_id": _identifier(event.workflow_id, "audit workflow ID"),
                "event_id": _identifier(event.event_id, "audit event ID"),
                "sequence": event.sequence,
                "event_type": _identifier(event.event_type, "audit event type"),
                "occurred_at": _timestamp(event.occurred_at, "audit event timestamp", required=True),
                "event_hash": _digest(event.event_hash, "audit event hash"),
                "previous_hash": _digest(event.previous_hash, "audit previous hash"),
            })

        missing = []
        if checks is None or not check_rows:
            missing.append("CHECK_RESULTS")
        if deployment is None:
            missing.append("DEPLOYMENT_STATE")
        if rollback is None:
            missing.append("ROLLBACK_AVAILABILITY")
        if budget is None:
            missing.append("BUDGET_SNAPSHOT")
        if not checkpoints:
            missing.append("CHECKPOINTS")
        if not audit_rows:
            missing.append("AUDIT_EVENTS")
        report_status: Literal["COMPLETE", "PARTIAL"] = "PARTIAL" if missing else "COMPLETE"
        payload: dict[str, Any] = {
            "schema_version": "1.0",
            "report_id": "maintenance-report-" + hashlib.sha256(
                (snapshot.task_id + snapshot.source_revision + snapshot.correlation_id).encode()
            ).hexdigest()[:24],
            "report_status": report_status,
            "task_id": _identifier(snapshot.task_id, "maintenance task ID"),
            "state": snapshot.state.value,
            "source_revision": snapshot.source_revision,
            "correlation_id": snapshot.correlation_id,
            "approved": snapshot.approved,
            "validation_sha256": _digest(snapshot.validation_sha256, "maintenance validation hash", required=False),
            "validation_passed": snapshot.validation_passed,
            "owner_controls": owner_controls,
            "findings": finding_rows,
            "changed_files": file_rows,
            "commits": commit_rows,
            "checks": check_rows,
            "deployment": deployment_row,
            "rollback": rollback_row,
            "budget": budget_row,
            "checkpoints": checkpoint_rows,
            "audit_events": audit_rows,
            "missing_sections": missing,
        }
        digest = hashlib.sha256(
            json.dumps(payload, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
        ).hexdigest()
        return MaintenanceRunReport(
            report_id=payload["report_id"],
            report_status=report_status,
            task_id=payload["task_id"],
            state=payload["state"],
            source_revision=payload["source_revision"],
            correlation_id=payload["correlation_id"],
            approved=snapshot.approved,
            validation_sha256=payload["validation_sha256"],
            validation_passed=snapshot.validation_passed,
            owner_controls=owner_controls,
            findings=tuple(finding_rows),
            changed_files=tuple(file_rows),
            commits=tuple(commit_rows),
            checks=tuple(check_rows),
            deployment=deployment_row,
            rollback=rollback_row,
            budget=budget_row,
            checkpoints=tuple(checkpoint_rows),
            audit_events=tuple(audit_rows),
            missing_sections=tuple(missing),
            report_sha256=digest,
        )


def store_report(report: MaintenanceRunReport, directory: Path) -> Path:
    """Persist a content-addressed report without overwriting existing evidence."""
    if not isinstance(report, MaintenanceRunReport):
        raise TypeError("report must be a MaintenanceRunReport.")
    data = json.dumps(report.to_dict(), sort_keys=True, indent=2, allow_nan=False).encode("utf-8")
    directory.mkdir(parents=True, exist_ok=True)
    target = directory / f"maintenance-{report.report_sha256}.json"
    try:
        with target.open("xb") as handle:
            handle.write(data)
    except FileExistsError:
        if target.read_bytes() != data:
            raise MaintenanceReportError("Existing report does not match its content digest.") from None
    return target


__all__ = [
    "BudgetRecord",
    "ChangedFileRecord",
    "CheckRecord",
    "CheckpointRecord",
    "CommitRecord",
    "DeploymentRecord",
    "FindingRecord",
    "MaintenanceReportBuilder",
    "MaintenanceReportError",
    "MaintenanceRunReport",
    "RollbackRecord",
    "store_report",
]
