"""HNS-118/122: kira_maintenance_check runs real inspection and health as a capability of the calling Run."""
import json
import subprocess

import pytest

from kira.harness import kse_check
from kira.kse.health import ProbeResult, SelfHealthService
from kira.tools.registry import ToolError


def repo(tmp_path):
    def git(*args):
        subprocess.run(["git", *args], cwd=tmp_path, check=True, capture_output=True)
    git("init", "-q")
    git("config", "user.email", "t@t")
    git("config", "user.name", "t")
    (tmp_path / "a.py").write_text("def f():\n    return 1\n", encoding="utf-8")
    git("add", "a.py")
    git("commit", "-q", "-m", "init")
    return tmp_path


@pytest.fixture()
def health():
    service = SelfHealthService(source_revision="abcdef1")
    service.register_probe("core", lambda: ProbeResult("HEALTHY"))
    kse_check.attach_health(service)
    yield service
    service.close()
    kse_check._services.clear()


def test_reports_both_phases_with_evidence(tmp_path, health):
    out = kse_check.MaintenanceCheck(repo(tmp_path)).run({})
    data = json.loads(out.split("\n", 1)[1])
    assert data["phases"] == ["inspect", "diagnose"]
    assert len(data["inspect"]["evidence_sha256"]) == 64 and len(data["diagnose"]["evidence_sha256"]) == 64
    assert data["diagnose"]["components"][0]["id"] == "core"


def test_without_health_service_it_refuses(tmp_path):
    kse_check._services.clear()
    with pytest.raises(ToolError):
        kse_check.MaintenanceCheck(repo(tmp_path)).run({})


def test_without_install_root_it_refuses(health):
    with pytest.raises(ToolError):
        kse_check.MaintenanceCheck(None).run({})


def test_tool_is_registered_read_only():
    from kira.tools.builtin import build_registry
    from kira.tools.access import PathPolicy
    tool = build_registry(PathPolicy({}, None, None)).get("kira_maintenance_check")
    assert tool is not None and tool.level == 1
