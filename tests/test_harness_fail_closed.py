"""HNS-032/078: nothing runs on an unknown tool, bad arguments, a broken policy or an expired deadline."""
import time

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput, RunStatus
from kira.harness.runtime import HarnessRuntime
from kira.tools.agent import ToolAgent
from kira.tools.registry import OK, Param, Tool


def _agent(tmp_path, ran):
    agent = ToolAgent({}, tmp_path, tmp_path)
    agent.registry.register(Tool("probe", "x", lambda a: ran.append(a) or "done", (Param("n", "integer"),)))
    return agent


def test_unknown_bad_and_policy_fault_never_run(tmp_path, monkeypatch):
    ran = []
    registry = _agent(tmp_path, ran).registry
    assert registry.execute("nope", {}).status != OK
    assert registry.execute("probe", {"n": "abc"}).status != OK
    assert registry.execute("probe", {"zzz": 1}).status != OK

    def broken(*a):
        raise RuntimeError("policy down")

    monkeypatch.setattr(registry.access, "confirmation_reason", broken)
    assert registry.execute("probe", {"n": 1}).status != OK
    assert ran == []


def test_no_action_after_deadline(tmp_path):
    ran = []
    agent = _agent(tmp_path, ran)

    def slow(messages):
        time.sleep(1.1)
        return '<kira_tool>{"tool": "probe", "args": {"n": 1}}</kira_tool>'

    state = HarnessRuntime(slow, agent.registry, max_active_seconds=1).submit(
        RunInput(CharacterId("a"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "hi"))
    assert state.run.status == RunStatus.SAFE_STOP and ran == []
