"""HNS-123: app entry point drives the real inspect/diagnose/plan/review phases and pauses for the owner."""
import subprocess

import kira_harness_core as core

from kira.harness.kse_service import MaintenanceService
from kira.kse.change_planner import (AuthorizedPath, ChangeIntent, EvidenceTarget, PlanStepInput, SelfChangePlanner)
from kira.kse.health import ProbeResult, SelfHealthService
from kira.kse.introspection import SelfIntrospectionService


def repo(tmp_path):
    def git(*a):
        subprocess.run(["git", *a], cwd=tmp_path, check=True, capture_output=True)
    git("init", "-q"); git("config", "user.email", "t@t"); git("config", "user.name", "t")
    (tmp_path / "a.py").write_text("def f():\n    return 1\n", encoding="utf-8")
    git("add", "a.py"); git("commit", "-q", "-m", "init")
    return SelfIntrospectionService(tmp_path, SelfIntrospectionService.read_head(tmp_path))


def intent():
    return ChangeIntent(goal="make f return 2", expected_behavior="f returns 2", non_goals=("no refactor",),
                        compatibility_risks=("none",), acceptance_checks=("f() == 2",), rollback_impact="revert one file",
                        authorized_paths=(AuthorizedPath("a.py", "MODIFY"),), dependencies=(),
                        evidence=(EvidenceTarget("a.py", ("f",)),), steps=(PlanStepInput("edit f", "LOW"),))


def service(tmp_path):
    health = SelfHealthService(source_revision="abcdef1")
    health.register_probe("core", lambda: ProbeResult("HEALTHY"))
    return MaintenanceService(core.RunStore(), repo(tmp_path / "r") if (tmp_path / "r").mkdir() is None else None,
                              health, SelfChangePlanner(), tmp_path / "audit"), health


def test_pauses_for_owner_then_unconnected_phase_fails_safely(tmp_path):
    svc, health = service(tmp_path)
    try:
        assert svc.start(intent()) == "paused"
        assert svc.run.error == ""
        assert svc.approve("wrong-token") == "paused"                   # bad evidence: still waiting
        assert svc.approve(svc.approval_token()) in ("failed", "recovery_required")
        assert "not connected" in svc.run.error
    finally:
        health.close()


def test_deny_cancels(tmp_path):
    svc, health = service(tmp_path)
    try:
        svc.start(intent())
        assert svc.deny() == "cancelled"
    finally:
        health.close()


def test_validate_step_runs_checks_through_the_broker(tmp_path):
    import sys
    from kira.harness.kse_steps import validate_step
    from kira.kse.validation import ValidationCheckDefinition, ValidationRegistry, ValidationTier
    reg = ValidationRegistry([ValidationCheckDefinition("py.ok", ValidationTier.STATIC, "ok", f'"{sys.executable}" -c "print(1)"'),
                              ValidationCheckDefinition("py.bad", ValidationTier.STATIC, "bad", f'"{sys.executable}" -c "raise SystemExit(3)"')])
    sha, ok = validate_step(reg, tmp_path, lambda: "a" * 64)()
    assert len(sha) == 64 and ok is False
    reg = ValidationRegistry([ValidationCheckDefinition("py.ok", ValidationTier.STATIC, "ok", f'"{sys.executable}" -c "print(1)"')])
    assert validate_step(reg, tmp_path, lambda: "a" * 64)()[1] is True


def test_approved_run_stages_and_validates_then_stops_at_unconnected_delivery(tmp_path):
    import sys
    from kira.kse.staged_patch import StagedPatchService
    from kira.kse.validation import ValidationCheckDefinition, ValidationRegistry, ValidationTier
    health = SelfHealthService(source_revision="abcdef1")
    health.register_probe("core", lambda: ProbeResult("HEALTHY"))
    root = tmp_path / "r"; root.mkdir()
    intro = repo(root)
    rev = SelfIntrospectionService.read_head(root)
    stage = tmp_path / "stage"
    subprocess.run(["git", "worktree", "add", "-q", "--detach", str(stage), rev], cwd=root, check=True, capture_output=True)
    reg = ValidationRegistry([ValidationCheckDefinition("py.ok", ValidationTier.STATIC, "ok", f'"{sys.executable}" -c "print(1)"')])
    svc = MaintenanceService(core.RunStore(), intro, health, SelfChangePlanner(), tmp_path / "audit",
                             patch_service=StagedPatchService(), changes={"a.py": "def f():\n    return 2\n"},
                             staging_worktree=stage, validation_registry=reg)
    try:
        assert svc.start(intent()) == "paused"
        assert svc.approve(svc.approval_token()) in ("failed", "recovery_required")
        assert "deliver" in svc.run.error and "not connected" in svc.run.error
        done = {n for n, st in svc.store.steps(svc.run.run_id) if st == "done"}
        assert {"stage", "validate"} <= done
        assert (root / "a.py").read_text(encoding="utf-8").endswith("return 1\n")      # the live repository is untouched
    finally:
        health.close()


def test_report_step_builds_stored_report_from_orchestrator(tmp_path):
    from kira.harness.kse_steps import report_step
    from kira.kse.maintenance_orchestrator import SelfMaintenanceOrchestrator
    from kira.kse.workflow_lifecycle import AuditJournal
    orch = SelfMaintenanceOrchestrator(task_id="t1", journal=AuditJournal(tmp_path / "j.jsonl", workflow_id="t1"),
                                       source_revision="a" * 40, correlation_id="c1")
    sha = report_step(orch, tmp_path / "r")()
    assert len(sha) == 64 and list((tmp_path / "r").glob(f"maintenance-{sha}.json"))


def test_patch_binding_refuses_path_outside_plan():
    from kira.harness.coding_gates import PatchBinding
    b = PatchBinding("p1", "h", "rev", ("kira/a.py",), approved=True)
    assert b.check("p1", "h", "rev", ["kira/a.py"]) is None
    assert b.check("p1", "h", "rev", ["kira/b.py"])


def test_deliver_and_verify_steps_use_the_supervisor_and_roll_back_when_unhealthy():
    import pytest
    from types import SimpleNamespace
    from kira.harness.kse_steps import deliver_step, verify_step

    class Dep:
        rolled = False

        def activate_staged_candidate(self, bundle_id):
            return SimpleNamespace(bundle_id=bundle_id, source_commit="c", active_path="p")

        def rollback(self):
            self.rolled = True
    dep, holder = Dep(), {}
    with pytest.raises(RuntimeError):
        deliver_step(dep, holder, lambda: "b1")()                    # no binding from stage: refused
    holder.update(binding=object(), artifact=object())
    assert deliver_step(dep, holder, lambda: "b1")()
    sha, healthy = verify_step(dep, holder, lambda active: False)()
    assert healthy is False and dep.rolled
    with pytest.raises(RuntimeError):
        verify_step(dep, {}, lambda a: True)()


def test_default_service_builds_the_real_pieces_and_requires_health(tmp_path):
    import pytest
    from kira.harness.kse_service import default_service
    with pytest.raises(RuntimeError):
        default_service(tmp_path, tmp_path, object(), health=None)
