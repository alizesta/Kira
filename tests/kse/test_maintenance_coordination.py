from __future__ import annotations

from pathlib import Path

import pytest

from kira.kse.maintenance_coordination import (
    BudgetExceeded,
    BudgetLimits,
    CoordinationError,
    LeaseConflict,
    MaintenanceCoordinator,
    ReconciliationRequired,
    StaleWorker,
)
from kira.kse.workflow_lifecycle import AuditJournal


REVISION = "a" * 40
CORRELATION = "coordination-run-1"
DIGEST = "b" * 64


class Reconciler:
    def __init__(self, accepted=True):
        self.accepted = accepted
        self.calls = []

    def verify_and_consume(
        self, approval, *, task_id, step_id, idempotency_key, outcome, evidence_sha256,
    ):
        self.calls.append((approval, task_id, step_id, idempotency_key, outcome, evidence_sha256))
        return self.accepted


def make_coordinator(tmp_path, *, reconciler=None, limits=None):
    journal = AuditJournal(
        tmp_path / "coordination-audit.jsonl",
        workflow_id="coordination-workflow-1",
    )
    coordinator = MaintenanceCoordinator(
        tmp_path / "state" / "coordination.sqlite3",
        audit_journal=journal,
        source_revision=REVISION,
        correlation_id=CORRELATION,
        lease_ttl_seconds=60,
        reconciliation_verifier=reconciler,
    )
    coordinator.configure_task("task-1", limits or BudgetLimits())
    return coordinator, journal


def lease_for(coordinator, tmp_path, *, owner="worker-1"):
    return coordinator.acquire_lease(
        worktree=tmp_path,
        task_id="task-1",
        owner_id=owner,
    )


def test_budget_limits_are_enforced_and_persisted(tmp_path):
    limits = BudgetLimits(
        wall_time_seconds=60, model_tokens=10, model_cost_micros=50,
        process_count=2, disk_bytes=100, retries=1, concurrency=1,
    )
    coordinator, _ = make_coordinator(tmp_path, limits=limits)
    coordinator.consume("task-1", "tokens", 7)
    coordinator.consume("task-1", "cost_micros", 20)
    coordinator.consume("task-1", "disk_bytes", 80)
    coordinator.consume("task-1", "retries", 1)
    snapshot = coordinator.snapshot("task-1")
    assert snapshot.tokens_used == 7
    assert snapshot.cost_micros_used == 20
    assert snapshot.disk_bytes_used == 80
    assert snapshot.retries_used == 1
    with pytest.raises(BudgetExceeded):
        coordinator.consume("task-1", "tokens", 4)
    with pytest.raises(BudgetExceeded):
        coordinator.consume("task-1", "retries", 1)


def test_process_and_concurrency_slots_are_bounded_and_released_on_cancel(tmp_path):
    coordinator, _ = make_coordinator(
        tmp_path,
        limits=BudgetLimits(process_count=2, concurrency=1),
    )
    coordinator.reserve_process("task-1")
    with pytest.raises(BudgetExceeded):
        coordinator.reserve_process("task-1")
    coordinator.cancel_task("task-1", reason_code="OWNER_CANCEL")
    coordinator.release_process("task-1")
    assert coordinator.snapshot("task-1").processes_used == 0
    with pytest.raises(CoordinationError, match="cancelled"):
        coordinator.reserve_process("task-1")


def test_task_cancellation_blocks_new_budget_consumption(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    coordinator.cancel_task("task-1", reason_code="OWNER_CANCEL")
    with pytest.raises(CoordinationError, match="cancelled"):
        coordinator.consume("task-1", "tokens", 1)


def test_single_writer_lease_rejects_concurrent_owner(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    first = lease_for(coordinator, tmp_path, owner="worker-a")
    with pytest.raises(LeaseConflict):
        lease_for(coordinator, tmp_path, owner="worker-b")
    renewed = coordinator.renew_lease(first, ttl_seconds=90)
    assert renewed.fencing_token == first.fencing_token
    coordinator.release_lease(renewed)
    second = lease_for(coordinator, tmp_path, owner="worker-b")
    assert second.fencing_token > first.fencing_token


def test_expired_lease_is_reclaimed_with_new_fencing_token(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    old = lease_for(coordinator, tmp_path, owner="old-worker")
    with coordinator._db() as db:
        db.execute(
            "UPDATE worktree_leases SET expires_at=0 WHERE worktree_key=?",
            (old.worktree_key,),
        )
    new = lease_for(coordinator, tmp_path, owner="new-worker")
    assert new.fencing_token == old.fencing_token + 1
    with pytest.raises(StaleWorker):
        coordinator.prepare_step(
            lease=old, step_id="deploy", idempotency_key="deploy-once", side_effect=True,
        )


def test_fencing_token_blocks_stale_checkpoint_commit(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    old = lease_for(coordinator, tmp_path, owner="old")
    checkpoint = coordinator.prepare_step(
        lease=old, step_id="write", idempotency_key="write-once", side_effect=True,
    )
    assert checkpoint.status == "PREPARED"
    with coordinator._db() as db:
        db.execute(
            "UPDATE worktree_leases SET expires_at=0 WHERE worktree_key=?",
            (old.worktree_key,),
        )
    new = lease_for(coordinator, tmp_path, owner="new")
    with pytest.raises(StaleWorker):
        coordinator.mark_side_effect_started(lease=old, step_id="write")
    coordinator.prepare_step(
        lease=new, step_id="write", idempotency_key="write-once", side_effect=True,
    )
    coordinator.mark_side_effect_started(lease=new, step_id="write")
    committed = coordinator.commit_step(lease=new, step_id="write", result_sha256=DIGEST)
    assert committed.status == "COMMITTED"


def test_committed_idempotency_key_is_never_executed_twice(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    lease = lease_for(coordinator, tmp_path)
    coordinator.prepare_step(
        lease=lease, step_id="migration", idempotency_key="migration-42", side_effect=True,
    )
    coordinator.mark_side_effect_started(lease=lease, step_id="migration")
    first = coordinator.commit_step(lease=lease, step_id="migration", result_sha256=DIGEST)
    second = coordinator.prepare_step(
        lease=lease, step_id="migration", idempotency_key="migration-42", side_effect=True,
    )
    assert first.status == second.status == "COMMITTED"
    assert second.result_sha256 == DIGEST


def test_uncertain_interrupted_side_effect_requires_owner_reconciliation(tmp_path):
    reconciler = Reconciler()
    coordinator, _ = make_coordinator(tmp_path, reconciler=reconciler)
    lease = lease_for(coordinator, tmp_path)
    coordinator.prepare_step(
        lease=lease, step_id="publish", idempotency_key="publish-once", side_effect=True,
    )
    coordinator.mark_side_effect_started(lease=lease, step_id="publish")
    assert coordinator.recover_interrupted_steps(task_id="task-1") == ("publish",)
    with pytest.raises(ReconciliationRequired):
        coordinator.prepare_step(
            lease=lease, step_id="publish", idempotency_key="publish-once", side_effect=True,
        )
    reconciled = coordinator.reconcile_step(
        lease=lease, step_id="publish", outcome="APPLIED",
        evidence_sha256=DIGEST, approval={"approval_id": "owner-reconcile-1"},
    )
    assert reconciled.status == "COMMITTED"
    assert reconciler.calls


def test_uncertain_side_effect_cannot_be_reconciled_without_trusted_verifier(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    lease = lease_for(coordinator, tmp_path)
    coordinator.prepare_step(
        lease=lease, step_id="deploy", idempotency_key="deploy-once", side_effect=True,
    )
    coordinator.mark_side_effect_started(lease=lease, step_id="deploy")
    coordinator.recover_interrupted_steps(task_id="task-1")
    with pytest.raises(CoordinationError, match="verifier is unavailable"):
        coordinator.reconcile_step(
            lease=lease, step_id="deploy", outcome="NOT_APPLIED",
            evidence_sha256=DIGEST, approval={"approval_id": "fake"},
        )


def test_failed_before_side_effect_can_be_retried_with_same_idempotency_key(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    lease = lease_for(coordinator, tmp_path)
    coordinator.prepare_step(
        lease=lease, step_id="read", idempotency_key="read-once", side_effect=False,
    )
    failed = coordinator.fail_step(lease=lease, step_id="read", reason_code="TRANSIENT_READ")
    assert failed.status == "FAILED"
    retried = coordinator.prepare_step(
        lease=lease, step_id="read", idempotency_key="read-once", side_effect=False,
    )
    assert retried.status == "PREPARED"


def test_side_effect_checkpoint_must_be_marked_started_before_commit(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    lease = lease_for(coordinator, tmp_path)
    coordinator.prepare_step(
        lease=lease, step_id="external", idempotency_key="external-once", side_effect=True,
    )
    with pytest.raises(CoordinationError, match="marked started"):
        coordinator.commit_step(lease=lease, step_id="external", result_sha256=DIGEST)


def test_side_effect_classification_cannot_change_on_retry(tmp_path):
    coordinator, _ = make_coordinator(tmp_path)
    lease = lease_for(coordinator, tmp_path)
    coordinator.prepare_step(
        lease=lease, step_id="task", idempotency_key="task-once", side_effect=True,
    )
    with pytest.raises(CoordinationError, match="classification"):
        coordinator.prepare_step(
            lease=lease, step_id="task", idempotency_key="task-once", side_effect=False,
        )


def test_audit_failure_prevents_budget_or_lease_state_mutation(tmp_path, monkeypatch):
    coordinator, journal = make_coordinator(tmp_path)
    monkeypatch.setattr(
        journal, "append",
        lambda **kwargs: (_ for _ in ()).throw(OSError("audit unavailable")),
    )
    with pytest.raises(CoordinationError, match="audit append failed"):
        coordinator.consume("task-1", "tokens", 3)
    assert coordinator.snapshot("task-1").tokens_used == 0
