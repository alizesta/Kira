"""HNS-059/083/084/087: expiring approvals, no replay of sensitive actions, side-effect classes."""
import time

import pytest

from kira.harness.contracts.risk import SideEffect, classify
from kira.tools.registry import ACTION, READ, SENSITIVE, Tool, ToolResult

pytest.importorskip("kira_harness_core")


class Registry:
    def __init__(self):
        self.ran, self.access = 0, type("A", (), {"grant": lambda *a: None})()

    def execute(self, name, args, confirmed=False):
        if not confirmed:
            return ToolResult(name, "needs_confirmation", "", args, SENSITIVE, summary="s")
        self.ran += 1
        return ToolResult(name, "ok", "", args, SENSITIVE)


def test_an_expired_approval_does_not_run(monkeypatch):
    from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
    from kira.harness.contracts.run import RunInput
    from kira.harness.runtime import HarnessRuntime

    registry = Registry()
    replies = iter(['<kira_tool>{"tool": "x", "args": {}}</kira_tool>', "done"])
    runtime = HarnessRuntime(lambda m: next(replies), registry)
    state = runtime.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "go"))
    later = time.time() + 7200
    monkeypatch.setattr(time, "time", lambda: later)
    runtime.resume(state, True)
    assert registry.ran == 0


def test_a_succeeded_sensitive_action_is_not_replayed():
    from kira.harness.dispatcher import Dispatcher

    registry = Registry()
    dispatcher = Dispatcher(registry)
    assert dispatcher.execute("x", {}, confirmed=True).ok
    assert dispatcher.execute("x", {}, confirmed=True).status == "denied"
    assert registry.ran == 1


@pytest.mark.parametrize("kw,expected", [({"level": READ}, SideEffect.READ_ONLY), ({"level": ACTION}, SideEffect.REVERSIBLE),
                                         ({"level": ACTION, "external": True}, SideEffect.EXTERNAL),
                                         ({"level": SENSITIVE}, SideEffect.DESTRUCTIVE)])
def test_classification(kw, expected):
    assert classify(Tool("t", "d", lambda a: "", categories=("files",), **kw)) == expected


def test_the_approval_prompt_names_the_risk():
    from kira.harness.contracts.risk import risk_label

    tool = Tool("t", "d", lambda a: "", level=SENSITIVE, categories=("files",))
    assert risk_label({"t": tool}, "t") == "مخرب یا سیستمی"
    assert risk_label({}, "missing") == ""
