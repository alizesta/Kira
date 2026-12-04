from __future__ import annotations

import pytest

from kira.kse.maintenance_orchestrator import (
    MaintenanceError,
    MaintenanceState,
    SelfMaintenanceOrchestrator,
)
from kira.kse.workflow_lifecycle import AuditJournal, WorkflowLifecycleError


REVISION = "a" * 40
CORRELATION = "recovery-contract-1"
DIGEST = "b" * 64


class Approval:
    def __init__(self):
        self.calls = []

    def verify_and_consume(self, approval, *, task_id, source_revision, correlation_id):
        self.calls.append((approval, task_id, source_revision, correlation_id))
        return approval.get("approval_id") == "owner-approval"


def make(tmp_path, *, verifier=None, task_id="recovery-task"):
    journal = AuditJournal(tmp_path / "recovery.jsonl", workflow_id="recovery-workflow")
    orchestrator = SelfMaintenanceOrchestrator(
        task_id=task_id,
        journal=journal,
        source_revision=REVISION,
        correlation_id=CORRELATION,
        approval_verifier=verifier,
    )
    return orchestrator, journal


def approve_to_staging(orchestrator):
    orchestrator.start_inspection()
    orchestrator.finish_inspection(DIGEST)
    orchestrator.finish_diagnosis(DIGEST)
    orchestrator.submit_proposal(DIGEST)
    orchestrator.approve({"approval_id": "owner-approval"})
    orchestrator.begin_staging()


@pytest.mark.parametrize(
    ("prepare", "expected_resume"),
    [
        ("inspection", MaintenanceState.INSPECTING),
        ("diagnosis", MaintenanceState.DIAGNOSING),
        ("proposal", MaintenanceState.PROPOSING),
        ("staging", MaintenanceState.STAGING),
        ("validation", MaintenanceState.VALIDATING),
        ("ready", MaintenanceState.READY),
    ],
)
def test_each_safe_interruption_recovers_paused_at_exact_checkpoint(
    tmp_path, prepare, expected_resume
):
    verifier = Approval()
    orchestrator, journal = make(tmp_path, verifier=verifier)
    if prepare == "inspection":
        orchestrator.start_inspection()
    elif prepare == "diagnosis":
        orchestrator.start_inspection()
        orchestrator.finish_inspection(DIGEST)
    elif prepare == "proposal":
        orchestrator.start_inspection()
        orchestrator.finish_inspection(DIGEST)
        orchestrator.finish_diagnosis(DIGEST)
    else:
        approve_to_staging(orchestrator)
        if prepare in {"validation", "ready"}:
            orchestrator.begin_validation()
        if prepare == "ready":
            orchestrator.record_validation(report_sha256=DIGEST, passed=True)

    before = len(journal.events())
    recovered, _ = make(tmp_path, verifier=verifier)
    assert recovered.snapshot.state is MaintenanceState.PAUSED
    assert recovered.snapshot.resume_state is expected_resume
    assert len(journal.events()) == before + 1
    assert recovered.resume() is expected_resume
    with pytest.raises(MaintenanceError, match="state"):
        recovered.resume()


def test_restart_replays_consumed_approval_without_consuming_it_again(tmp_path):
    verifier = Approval()
    orchestrator, journal = make(tmp_path, verifier=verifier)
    approve_to_staging(orchestrator)
    assert len(verifier.calls) == 1

    recovered, _ = make(tmp_path, verifier=verifier)
    assert recovered.snapshot.approved is True
    assert recovered.snapshot.state is MaintenanceState.PAUSED
    assert len(verifier.calls) == 1
    assert recovered.resume() is MaintenanceState.STAGING
    assert len(verifier.calls) == 1


@pytest.mark.parametrize(
    "interrupted_state",
    [MaintenanceState.DEPLOYING, MaintenanceState.VERIFYING],
)
def test_restart_in_external_side_effect_window_requires_reconciliation(
    tmp_path, interrupted_state
):
    verifier = Approval()
    orchestrator, journal = make(tmp_path, verifier=verifier)
    approve_to_staging(orchestrator)
    orchestrator.begin_validation()
    orchestrator.record_validation(report_sha256=DIGEST, passed=True)
    orchestrator.begin_deployment()
    if interrupted_state is MaintenanceState.VERIFYING:
        orchestrator.deployment_activated(DIGEST)

    recovered, _ = make(tmp_path, verifier=verifier)
    assert recovered.snapshot.state is MaintenanceState.EMERGENCY_STOP_REQUESTED
    with pytest.raises(MaintenanceError, match="state"):
        recovered.begin_deployment()
    with pytest.raises(MaintenanceError, match="state"):
        recovered.resume()


@pytest.mark.parametrize(
    ("terminal_action", "expected"),
    [
        ("cancel", MaintenanceState.CANCELLED),
        ("deny", MaintenanceState.DENIED),
        ("fail", MaintenanceState.FAILED),
    ],
)
def test_terminal_states_survive_restart_without_reactivation(
    tmp_path, terminal_action, expected
):
    orchestrator, journal = make(tmp_path)
    if terminal_action == "cancel":
        orchestrator.start_inspection()
        orchestrator.cancel()
    elif terminal_action == "deny":
        orchestrator.start_inspection()
        orchestrator.finish_inspection(DIGEST)
        orchestrator.finish_diagnosis(DIGEST)
        orchestrator.submit_proposal(DIGEST)
        orchestrator.deny("OWNER_DECLINED")
    else:
        orchestrator.start_inspection()
        orchestrator.fail("INSPECTION_FAILED")

    before = len(journal.events())
    recovered, _ = make(tmp_path)
    assert recovered.snapshot.state is expected
    assert len(journal.events()) == before
    with pytest.raises(MaintenanceError, match="state"):
        recovered.start_inspection()


def test_emergency_stop_request_survives_restart_until_acknowledged(tmp_path):
    orchestrator, journal = make(tmp_path)
    orchestrator.start_inspection()
    orchestrator.emergency_stop()
    recovered, _ = make(tmp_path)
    assert recovered.snapshot.state is MaintenanceState.EMERGENCY_STOP_REQUESTED
    assert recovered.acknowledge_safe_stop(DIGEST) is MaintenanceState.EMERGENCY_STOPPED
    final, _ = make(tmp_path)
    assert final.snapshot.state is MaintenanceState.EMERGENCY_STOPPED


def test_restart_refuses_corrupted_or_wrong_task_audit_history(tmp_path):
    orchestrator, journal = make(tmp_path)
    orchestrator.start_inspection()
    journal.path.write_text("{invalid}\n", encoding="utf-8")
    with pytest.raises(WorkflowLifecycleError):
        make(tmp_path)

    other_journal = AuditJournal(tmp_path / "other.jsonl", workflow_id="other-workflow")
    other = SelfMaintenanceOrchestrator(
        task_id="different-task", journal=other_journal,
        source_revision=REVISION, correlation_id=CORRELATION,
    )
    other.start_inspection()
    with pytest.raises(MaintenanceError, match="different revision/correlation"):
        SelfMaintenanceOrchestrator(
            task_id="different-task", journal=other_journal,
            source_revision="c" * 40, correlation_id=CORRELATION,
        )
