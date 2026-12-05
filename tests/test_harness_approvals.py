"""HNS-067/086/087: approvals are one-shot, bound to args and owner, and revoked by Stop."""
import re
from pathlib import Path

from kira.tools.agent import ToolAgent
from kira.tools.registry import NEEDS_CONFIRM, OK, SENSITIVE, Param, Tool


def _setup(tmp_path):
    ran = []
    agent = ToolAgent({}, tmp_path, tmp_path)
    agent.registry.register(Tool("danger", "x", lambda a: ran.append(a) or "done", (Param("n", "integer"),), level=SENSITIVE))
    agent.registry.access.require_grants = True
    return agent.registry, ran


def test_replay_and_substitution_are_rejected(tmp_path):
    registry, ran = _setup(tmp_path)
    assert registry.execute("danger", {"n": 1}, confirmed=True).status == NEEDS_CONFIRM   # confirmed flag alone is nothing
    registry.access.grant("danger", {"n": 1})
    assert registry.execute("danger", {"n": 2}, confirmed=True).status == NEEDS_CONFIRM   # other arguments
    assert registry.execute("danger", {"n": 1}, confirmed=True).status == OK
    assert registry.execute("danger", {"n": 1}, confirmed=True).status == NEEDS_CONFIRM   # replay
    assert ran == [{"n": 1}]


def test_stop_revokes_grants(tmp_path):
    ran = []
    agent = ToolAgent({}, tmp_path, tmp_path)
    agent.registry.register(Tool("danger", "x", lambda a: ran.append(a) or "done", (), level=SENSITIVE))
    agent.registry.access.require_grants = True
    agent.registry.access.grant("danger", {})
    agent.request_cancel()
    assert agent.registry.execute("danger", {}, confirmed=True).status == NEEDS_CONFIRM and ran == []


def test_mcp_calls_only_go_through_registered_tools():
    root = Path(__file__).resolve().parents[1] / "kira"
    callers = [p.relative_to(root).as_posix() for p in root.rglob("*.py")
               if re.search(r"\.call_tool\(", p.read_text(encoding="utf-8"))]
    assert callers == ["mcp/hub.py"]


def test_ticket_changes_with_run_or_arguments():
    from kira.harness.runtime import _ticket

    base = _ticket("run-1", "write", {"path": "a"})
    assert base == _ticket("run-1", "write", {"path": "a"})
    assert base != _ticket("run-2", "write", {"path": "a"})
    assert base != _ticket("run-1", "write", {"path": "b"})
