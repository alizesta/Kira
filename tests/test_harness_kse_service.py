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
