"""HNS-118..123: one KSE maintenance Run, driven through the real SelfMaintenanceOrchestrator and its audit journal."""
import pytest

from kira.harness.kse_profile import KseRun
from kira.kse.maintenance_orchestrator import MaintenanceState as M, SelfMaintenanceOrchestrator
from kira.kse.workflow_lifecycle import AuditJournal

core = pytest.importorskip("kira_harness_core")
SHA = "a" * 64


class Store:
    def __init__(self):
        self.real, self.seen = core.RunStore(None), []

    def create(self, *a):
        self.real.create(*a)

    def __getattr__(self, name):                 # steps, leases, idempotency go to the real store
        return getattr(self.real, name)

    def apply(self, run_id, target, sequence, now):
        self.real.apply(run_id, target, sequence, now)
        self.seen.append(target)


class Verifier:
    def __init__(self, accept=True):
        self.accept, self.used = accept, 0

    def verify_and_consume(self, approval, *, task_id, source_revision, correlation_id):
        if not self.accept or self.used:
            return False
        self.used += 1
        return True


def build(tmp_path, verifier=None, **override):
    orch = SelfMaintenanceOrchestrator(task_id="t1", journal=AuditJournal(tmp_path / "j.jsonl", workflow_id="w1"),
                                       source_revision="abcdef1", correlation_id="c1",
                                       approval_verifier=verifier or Verifier())
    calls = []

    def step(name, value):
        def run():
            calls.append(name)
            return value
        return run

    steps = {"inspect": step("inspect", SHA), "diagnose": step("diagnose", SHA), "plan": step("plan", SHA),
             "review": step("review", True), "stage": step("stage", None), "validate": step("validate", (SHA, True)),
             "deliver": step("deliver", SHA), "verify": step("verify", (SHA, True)), "report": step("report", SHA)}
    steps.update(override)
    store = Store()
    return KseRun(store, orch, steps), orch, store, calls


def test_run_pauses_at_approval_and_nothing_is_staged(tmp_path):
    run, orch, store, calls = build(tmp_path)
    assert run.start() == "paused"
    assert calls == ["inspect", "diagnose", "plan", "review"]
    assert orch.snapshot.state == M.AWAITING_APPROVAL
    assert store.seen[-2:] == ["approval_required", "paused"]


def test_approval_completes_every_phase_in_one_run(tmp_path):
    run, orch, store, calls = build(tmp_path)
    run.start()
    assert run.approve({"approval_id": "x"}) == "completed"
    assert calls == ["inspect", "diagnose", "plan", "review", "stage", "validate", "deliver", "verify", "report"]
    assert orch.snapshot.state == M.COMPLETED and run.flow.finished
    assert store.seen.count("completed") == 1


def test_rejected_approval_keeps_waiting(tmp_path):
    run, orch, store, calls = build(tmp_path, Verifier(accept=False))
    run.start()
    assert run.approve({"approval_id": "x"}) == "paused" and "approval" in run.error
    assert "stage" not in calls and orch.snapshot.state == M.AWAITING_APPROVAL


def test_deny_cancels(tmp_path):
    run, orch, store, calls = build(tmp_path)
    run.start()
    assert run.deny() == "cancelled" and orch.snapshot.state == M.DENIED
    with pytest.raises(ValueError):
        run.approve({"approval_id": "x"})


def test_unclean_review_fails_before_approval(tmp_path):
    run, orch, store, calls = build(tmp_path, review=lambda: False)
    assert run.start() == "failed" and orch.snapshot.state == M.FAILED


def test_failed_validation_never_delivers(tmp_path):
    run, orch, store, calls = build(tmp_path, validate=lambda: (SHA, False))
    run.start()
    assert run.approve({"approval_id": "x"}) == "failed"
    assert "deliver" not in calls and orch.snapshot.state == M.FAILED


def test_crash_after_deploy_needs_reconciliation_not_retry(tmp_path):
    def boom():
        raise OSError("disk")
    run, orch, store, calls = build(tmp_path, deliver=boom)
    run.start()
    assert run.approve({"approval_id": "x"}) == "recovery_required"
    assert orch.snapshot.state == M.DEPLOYING and "verify" not in calls


def test_unhealthy_deploy_fails(tmp_path):
    run, orch, store, calls = build(tmp_path, verify=lambda: (SHA, False))
    run.start()
    assert run.approve({"approval_id": "x"}) == "failed" and "report" not in calls


def test_second_maintenance_run_cannot_take_the_writer_lease(tmp_path):      # HNS-099
    run, orch, store, calls = build(tmp_path)
    store.real.acquire_lease("kse:writer", "other-run", int(__import__("time").time()), 3600)
    run.start()
    assert "writer lease" in run.error and calls == []


def test_phases_are_recorded_as_steps(tmp_path):                             # HNS-097
    run, orch, store, calls = build(tmp_path)
    run.start()
    done = {name for name, state in store.real.steps(run.run_id) if state == "done"}
    assert {"inspect", "diagnose", "plan", "review"} <= done
