"""HNS-088: if the audit record fails after a tool ran, the Run is never reported as done."""
import pytest

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput, RunStatus as S
from kira.harness.runtime import HarnessRuntime
from kira.tools.registry import Tool, ToolRegistry

pytest.importorskip("kira_harness_core")


def test_failed_audit_leaves_the_run_for_recovery():
    registry, ran = ToolRegistry(), []
    registry.register(Tool("look", "x", lambda a: ran.append(1) or "ok"))

    def broken(*args, **kwargs):
        raise OSError("journal unavailable")

    registry.access.record = broken
    runtime = HarnessRuntime(lambda messages: '<kira_tool>{"tool": "look", "args": {}}</kira_tool>', registry)
    state = runtime.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "x"))
    assert state.run.status == S.RECOVERY_REQUIRED and len(ran) == 1
