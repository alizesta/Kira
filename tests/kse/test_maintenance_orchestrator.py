from __future__ import annotations

from pathlib import Path

import pytest

from kira.kse.maintenance_orchestrator import (
    MaintenanceError,
    MaintenanceState,
    SelfMaintenanceOrchestrator,
)
from kira.kse.workflow_lifecycle import AuditJournal


REVISION = "a" * 40
CORRELATION = "maintenance-correlation-1"
DIGEST = "b" * 64


class Approval:
    def __init__(self, accepted=True):
        self.accepted = accepted
        self.calls = []

    def verify_and_consume(self, approval, *, task_id, source_revision, correlation_id):
        self.calls.append((approval, task_id, source_revision, correlation_id))
        return self.accepted


def make_orchestrator(tmp_path, *, approval=None, task_id="maintenance-1"):
    journal = AuditJournal(
        tmp_path / "maintenance.jsonl",
        workflow_id="maintenance-workflow-1",
    )
    return SelfMaintenanceOrchestrator(
        task_id=task_id,
        journal=journal,
        source_revision=REVISION,
        correlation_id=CORRELATION,
        approval_verifier=approval,
    ), journal


def reach_approval(orchestrator):
    orchestrator.start_inspection()
    orchestrator.finish_inspection(DIGEST)
    orchestrator.finish_diagnosis(DIGEST)
    orchestrator.submit_proposal(DIGEST)


def approve(orchestrator):
    return orchestrator.approve({"approval_id": "owner-approval-1", "token": "opaque"})


def test_complete_owner_gated_lifecycle(tmp_path):
    verifier = Approval()
    orchestrator, journal = make_orchestrator(tmp_path, approval=verifier)
    reach_approval(orchestrator)
    approve(orchestrator)
    assert orchestrator.begin_staging() is MaintenanceState.STAGING
    assert orchestrator.begin_validation() is MaintenanceState.VALIDATING
    assert orchestrator.record_validation(report_sha256=DIGEST, passed=True) is MaintenanceState.READY
    assert orchestrator.begin_deployment() is MaintenanceState.DEPLOYING
    assert orchestrator.deployment_activated(DIGEST) is MaintenanceState.VERIFYING
    assert orchestrator.verification_completed(DIGEST, healthy=True) is MaintenanceState.REPORTING
    assert orchestrator.complete(DIGEST) is MaintenanceState.COMPLETED
    assert verifier.calls
    assert len(journal.events()) >= 10


def test_staging_and_deployment_require_approval_and_validation(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path, approval=Approval())
    reach_approval(orchestrator)
    with pytest.raises(MaintenanceError, match="owner approval"):
        orchestrator.begin_staging()

    approve(orchestrator)
    orchestrator.begin_staging()
    orchestrator.begin_validation()
    with pytest.raises(MaintenanceError, match="state"):
        orchestrator.begin_deployment()


def test_missing_or_rejected_owner_verifier_fails_closed(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path)
    reach_approval(orchestrator)
    with pytest.raises(MaintenanceError, match="unavailable"):
        approve(orchestrator)

    rejected, _ = make_orchestrator(tmp_path / "rejected", approval=Approval(False))
    reach_approval(rejected)
    with pytest.raises(MaintenanceError, match="rejected"):
        approve(rejected)
    assert rejected.snapshot.approved is False
    assert rejected.snapshot.state is MaintenanceState.AWAITING_APPROVAL


def test_owner_can_deny_and_denied_workflow_is_terminal(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path)
    reach_approval(orchestrator)
    assert orchestrator.deny("OWNER_DECLINED") is MaintenanceState.DENIED
    with pytest.raises(MaintenanceError, match="state"):
        orchestrator.begin_staging()


def test_failed_validation_blocks_deployment(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path, approval=Approval())
    reach_approval(orchestrator)
    approve(orchestrator)
    orchestrator.begin_staging()
    orchestrator.begin_validation()
    assert orchestrator.record_validation(report_sha256=DIGEST, passed=False) is MaintenanceState.FAILED
    with pytest.raises(MaintenanceError, match="state"):
        orchestrator.begin_deployment()


def test_pause_resume_preserves_exact_checkpoint_and_replays(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path, approval=Approval())
    orchestrator.start_inspection()
    assert orchestrator.pause() is MaintenanceState.PAUSED
    recovered, _ = make_orchestrator(tmp_path, approval=Approval())
    assert recovered.snapshot.state is MaintenanceState.PAUSED
    assert recovered.resume() is MaintenanceState.INSPECTING


def test_cancel_is_terminal_before_external_deployment(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path)
    orchestrator.start_inspection()
    assert orchestrator.cancel() is MaintenanceState.CANCELLED
    with pytest.raises(MaintenanceError, match="state"):
        orchestrator.resume()


def test_cancel_during_deployment_requires_safe_stop_acknowledgement(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path, approval=Approval())
    reach_approval(orchestrator)
    approve(orchestrator)
    orchestrator.begin_staging()
    orchestrator.begin_validation()
    orchestrator.record_validation(report_sha256=DIGEST, passed=True)
    orchestrator.begin_deployment()
    assert orchestrator.cancel() is MaintenanceState.CANCEL_REQUESTED
    with pytest.raises(MaintenanceError, match="state"):
        orchestrator.begin_staging()
    assert orchestrator.acknowledge_safe_stop(DIGEST) is MaintenanceState.CANCELLED


def test_emergency_stop_requires_explicit_external_acknowledgement(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path)
    orchestrator.start_inspection()
    assert orchestrator.emergency_stop() is MaintenanceState.EMERGENCY_STOP_REQUESTED
    with pytest.raises(MaintenanceError, match="state"):
        orchestrator.resume()
    assert orchestrator.acknowledge_safe_stop(DIGEST) is MaintenanceState.EMERGENCY_STOPPED


def test_interrupted_staging_recovers_paused_not_running(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path, approval=Approval())
    orchestrator.start_inspection()
    orchestrator.finish_inspection(DIGEST)
    orchestrator.finish_diagnosis(DIGEST)
    orchestrator.submit_proposal(DIGEST)
    approve(orchestrator)
    orchestrator.begin_staging()
    orchestrator = None

    recovered, _ = make_orchestrator(tmp_path, approval=Approval())
    assert recovered.snapshot.state is MaintenanceState.PAUSED
    assert recovered.snapshot.resume_state is MaintenanceState.STAGING
    assert recovered.resume() is MaintenanceState.STAGING


def test_interrupted_deployment_requires_owner_reconciliation(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path, approval=Approval())
    reach_approval(orchestrator)
    approve(orchestrator)
    orchestrator.begin_staging()
    orchestrator.begin_validation()
    orchestrator.record_validation(report_sha256=DIGEST, passed=True)
    orchestrator.begin_deployment()
    orchestrator = None

    recovered, _ = make_orchestrator(tmp_path, approval=Approval())
    assert recovered.snapshot.state is MaintenanceState.EMERGENCY_STOP_REQUESTED
    with pytest.raises(MaintenanceError, match="state"):
        recovered.begin_deployment()


def test_audit_failure_does_not_commit_state_transition(tmp_path, monkeypatch):
    orchestrator, journal = make_orchestrator(tmp_path)
    monkeypatch.setattr(journal, "append", lambda **kwargs: (_ for _ in ()).throw(OSError("disk full")))
    with pytest.raises(MaintenanceError, match="audit append failed"):
        orchestrator.start_inspection()
    assert orchestrator.snapshot.state is MaintenanceState.CREATED


def test_invalid_evidence_and_reason_codes_are_rejected(tmp_path):
    orchestrator, _ = make_orchestrator(tmp_path)
    with pytest.raises(MaintenanceError, match="SHA-256"):
        orchestrator.finish_inspection("not-a-digest")
    with pytest.raises(MaintenanceError, match="reason code"):
        orchestrator.cancel("../delete")
