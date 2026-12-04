from __future__ import annotations

import hashlib
import json
from dataclasses import replace

import pytest

from kira.kse.maintenance_orchestrator import MaintenanceSnapshot, MaintenanceState
from kira.kse.maintenance_report import (
    BudgetRecord,
    ChangedFileRecord,
    CheckRecord,
    CheckpointRecord,
    CommitRecord,
    DeploymentRecord,
    FindingRecord,
    MaintenanceReportBuilder,
    MaintenanceReportError,
    RollbackRecord,
    store_report,
)
from kira.kse.workflow_lifecycle import AuditJournal

REVISION = "a" * 40
CORRELATION = "maintenance-correlation-1"
DIGEST = "b" * 64
EVIDENCE = ({"ref_id": "evidence:run-1", "kind": "validation", "sha256": DIGEST},)


def snapshot(state=MaintenanceState.CREATED):
    return MaintenanceSnapshot(
        task_id="maintenance-task-1",
        state=state,
        source_revision=REVISION,
        correlation_id=CORRELATION,
        approved=False,
        validation_sha256=None,
        validation_passed=False,
        resume_state=None,
        last_event_id=None,
    )


def full_report(*, current_snapshot=None, audit_events=()):
    return MaintenanceReportBuilder().build(
        current_snapshot or snapshot(),
        findings=(
            FindingRecord(
                "finding:1", "LOW", "LIKELY",
                "A bounded retry path requires a clearer cancellation check.",
                EVIDENCE,
            ),
        ),
        changed_files=(
            ChangedFileRecord("kira/service.py", "MODIFY", DIGEST, "c" * 64, "d" * 64),
        ),
        commits=(
            CommitRecord("e" * 40, "new-main", "fix: handle retry cancellation", True, "f" * 64),
        ),
        checks=(
            CheckRecord(
                "focused-tests", "Focused regression tests", "PASS",
                "python -m pytest tests/kse", "2026-12-04T10:00:00+00:00",
                "2026-12-04T10:00:02+00:00", 2000, 0, EVIDENCE,
            ),
            CheckRecord(
                "windows-smoke", "Owner Windows smoke test", "NOT_RUN",
                None,
            ),
        ),
        deployment=DeploymentRecord("NOT_STARTED"),
        rollback=RollbackRecord("UNKNOWN", reason="Deployment has not started."),
        budget=BudgetRecord(2.5, 10, 50, 1, 1024, 0, 1, False),
        checkpoints=(CheckpointRecord("inspect", "inspect-once", "COMMITTED", False, 1, DIGEST),),
        audit_events=audit_events,
    )


def test_report_contains_exact_check_outcomes_and_active_owner_controls():
    report = full_report()
    data = report.to_dict()
    assert data["report_status"] == "PARTIAL"
    assert "AUDIT_EVENTS" in data["missing_sections"]
    assert [item["status"] for item in data["checks"]] == ["PASS", "NOT_RUN"]
    assert data["checks"][1]["started_at"] is None
    assert data["checks"][1]["exit_code"] is None
    assert data["deployment"]["state"] == "NOT_STARTED"
    assert data["rollback"]["availability"] == "UNKNOWN"
    assert data["owner_controls"]["inspect"] is True
    assert data["owner_controls"]["pause"] is True
    assert data["owner_controls"]["cancel"] is True


def test_missing_report_sections_produce_partial_not_pass():
    report = MaintenanceReportBuilder().build(
        snapshot(),
        checks=None,
        deployment=None,
        rollback=None,
    )
    assert report.report_status == "PARTIAL"
    assert set(report.missing_sections) == {
        "CHECK_RESULTS", "DEPLOYMENT_STATE", "ROLLBACK_AVAILABILITY",
        "BUDGET_SNAPSHOT", "CHECKPOINTS", "AUDIT_EVENTS",
    }


def test_not_run_check_cannot_claim_execution_metadata():
    with pytest.raises(MaintenanceReportError, match="NOT_RUN"):
        full_report_with_checks((
            CheckRecord(
                "skipped", "Skipped check", "NOT_RUN",
                "python -m pytest", "2026-12-04T10:00:00+00:00",
            ),
        ))


def full_report_with_checks(checks):
    return MaintenanceReportBuilder().build(
        snapshot(),
        checks=checks,
        deployment=DeploymentRecord("NOT_STARTED"),
        rollback=RollbackRecord("UNKNOWN", reason="Not deployed."),
    )


def test_pass_or_fail_check_requires_evidence():
    with pytest.raises(MaintenanceReportError, match="require execution timestamps"):
        full_report_with_checks((CheckRecord("tests", "Tests", "PASS"),))


def test_unknown_evidence_kind_is_rejected():
    bad_refs = ({"ref_id": "evidence:1", "kind": "custom", "sha256": DIGEST},)
    with pytest.raises(MaintenanceReportError, match="outside the v1 contract"):
        MaintenanceReportBuilder().build(
            snapshot(),
            findings=(FindingRecord("finding:1", "LOW", "LIKELY", "Finding", bad_refs),),
            checks=(CheckRecord("not-run", "Not run", "NOT_RUN"),),
            deployment=DeploymentRecord("NOT_STARTED"),
            rollback=RollbackRecord("UNKNOWN", reason="Not deployed."),
        )


def test_changed_file_path_traversal_is_rejected():
    with pytest.raises(MaintenanceReportError, match="traversal"):
        MaintenanceReportBuilder().build(
            snapshot(),
            changed_files=(ChangedFileRecord("../outside.py", "MODIFY", DIGEST),),
            checks=(CheckRecord("not-run", "Not run", "NOT_RUN"),),
            deployment=DeploymentRecord("NOT_STARTED"),
            rollback=RollbackRecord("UNKNOWN", reason="Not deployed."),
        )


def test_verified_deployment_requires_activation_and_health_evidence():
    with pytest.raises(MaintenanceReportError, match="activation and health"):
        MaintenanceReportBuilder().build(
            snapshot(),
            checks=(CheckRecord("not-run", "Not run", "NOT_RUN"),),
            deployment=DeploymentRecord("VERIFIED"),
            rollback=RollbackRecord("AVAILABLE", "restore", DIGEST),
        )


def test_available_rollback_requires_evidence_and_unavailable_requires_reason():
    with pytest.raises(MaintenanceReportError, match="verifiable evidence"):
        MaintenanceReportBuilder().build(
            snapshot(),
            checks=(CheckRecord("not-run", "Not run", "NOT_RUN"),),
            deployment=DeploymentRecord("NOT_STARTED"),
            rollback=RollbackRecord("AVAILABLE", "restore"),
        )
    with pytest.raises(MaintenanceReportError, match="requires a reason"):
        MaintenanceReportBuilder().build(
            snapshot(),
            checks=(CheckRecord("not-run", "Not run", "NOT_RUN"),),
            deployment=DeploymentRecord("NOT_STARTED"),
            rollback=RollbackRecord("UNAVAILABLE"),
        )


def test_owner_approved_commit_requires_approval_evidence():
    with pytest.raises(MaintenanceReportError, match="approval hash"):
        MaintenanceReportBuilder().build(
            snapshot(),
            commits=(CommitRecord("e" * 40, "new-main", "commit", True),),
            checks=(CheckRecord("not-run", "Not run", "NOT_RUN"),),
            deployment=DeploymentRecord("NOT_STARTED"),
            rollback=RollbackRecord("UNKNOWN", reason="Not deployed."),
        )


def test_audit_events_are_filtered_to_task_and_bound_to_revision_and_correlation(tmp_path):
    journal = AuditJournal(tmp_path / "audit.jsonl", workflow_id="maintenance-workflow")
    event = journal.append(
        event_type="MAINTENANCE_CREATED",
        correlation_id=CORRELATION,
        source_revision=REVISION,
        details={"task_id": "maintenance-task-1"},
    )
    report = full_report(audit_events=journal.events())
    assert report.report_status == "COMPLETE"
    assert report.audit_events[0]["event_id"] == event.event_id
    assert report.audit_events[0]["event_hash"] == event.event_hash


def test_audit_event_from_another_revision_is_rejected(tmp_path):
    journal = AuditJournal(tmp_path / "other-audit.jsonl", workflow_id="maintenance-workflow")
    journal.append(
        event_type="MAINTENANCE_CREATED",
        correlation_id=CORRELATION,
        source_revision="f" * 40,
        details={"task_id": "maintenance-task-1"},
    )
    with pytest.raises(MaintenanceReportError, match="different revision"):
        full_report(audit_events=journal.events())


def test_unknown_checkpoint_requires_started_side_effect():
    with pytest.raises(MaintenanceReportError, match="started side effect"):
        MaintenanceReportBuilder().build(
            snapshot(),
            checks=(CheckRecord("not-run", "Not run", "NOT_RUN"),),
            deployment=DeploymentRecord("NOT_STARTED"),
            rollback=RollbackRecord("UNKNOWN", reason="Not deployed."),
            checkpoints=(CheckpointRecord("publish", "publish-once", "UNKNOWN", False, 1),),
        )


def test_agent_report_does_not_leak_secret_values():
    report = full_report_with_checks((
        CheckRecord(
            "manual", "Manual command", "NOT_RUN",
            "python tool.py token=supersecretvalue",
        ),
    ))
    assert "supersecretvalue" not in json.dumps(report.to_dict())
    assert "[REDACTED]" in report.checks[0]["command"]


def test_completed_task_exposes_no_active_stop_controls():
    report = full_report(current_snapshot=snapshot(MaintenanceState.COMPLETED))
    assert report.owner_controls["inspect"] is True
    assert report.owner_controls["pause"] is False
    assert report.owner_controls["cancel"] is False
    assert report.owner_controls["emergency_stop"] is False


def test_report_mutation_after_digest_is_rejected():
    report = full_report()
    tampered = replace(report, checks=())
    with pytest.raises(MaintenanceReportError, match="changed after its digest"):
        tampered.to_dict()


def test_report_digest_and_write_once_storage(tmp_path):
    report = full_report()
    payload = report._payload()
    expected = hashlib.sha256(
        json.dumps(payload, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()
    ).hexdigest()
    assert report.report_sha256 == expected
    first = store_report(report, tmp_path)
    second = store_report(report, tmp_path)
    assert first == second
    saved = json.loads(first.read_text(encoding="utf-8"))
    assert saved["report_sha256"] == expected


def test_report_does_not_advertise_pause_during_deployment_or_verification():
    for state in (MaintenanceState.DEPLOYING, MaintenanceState.VERIFYING):
        report = full_report(current_snapshot=replace(snapshot(), state=state))
        controls = report.to_dict()["owner_controls"]
        assert controls["pause"] is False
        assert controls["cancel"] is True
        assert controls["emergency_stop"] is True
