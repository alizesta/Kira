"""HNS-087/151: duplicate approval clicks, Stop while paused, and parallel runs stay isolated."""
import threading

import pytest

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput, RunStatus as S
from kira.harness.runtime import HarnessRuntime
from kira.tools.registry import SENSITIVE, ToolResult

pytest.importorskip("kira_harness_core")
CALL = '<kira_tool>{"tool": "x", "args": {"who": "%s"}}</kira_tool>'


class Registry:
    def __init__(self):
        self.ran, self.lock = [], threading.Lock()
        self.access = type("A", (), {"grant": lambda *a: None})()

    def execute(self, name, args, confirmed=False):
        if not confirmed:
            return ToolResult(name, "needs_confirmation", "", args, SENSITIVE, summary="s")
        with self.lock:
            self.ran.append(args["who"])
        return ToolResult(name, "ok", "", args, SENSITIVE)


def start(registry, who):
    model = lambda messages: "done" if len(messages) > 1 else CALL % who
    runtime = HarnessRuntime(model, registry)
    state = runtime.submit(RunInput(CharacterId(who), SessionId(who), ConversationId(who), ProfileId("chat"), "go"))
    return runtime, state


def parallel(*jobs):
    threads = [threading.Thread(target=job) for job in jobs]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(10)


def test_many_approval_clicks_run_the_action_once():
    registry, errors = Registry(), []
    runtime, state = start(registry, "kira")

    def click():
        try:
            runtime.resume(state, True)
        except ValueError:
            errors.append(1)

    parallel(*[click] * 8)
    assert registry.ran == ["kira"] and len(errors) == 7 and state.run.status == S.COMPLETED


def test_stop_while_paused_revokes_the_approval():
    registry = Registry()
    runtime, state = start(registry, "ren")
    runtime.cancel(state)
    with pytest.raises(ValueError):
        runtime.resume(state, True)
    assert state.run.status == S.CANCELLED and registry.ran == []


def test_parallel_character_runs_do_not_mix():
    registry = Registry()
    runs = [start(registry, who) for who in ("kira", "ren", "mika")]
    parallel(*[lambda r=r, s=s: r.resume(s, True) for r, s in runs])
    assert sorted(registry.ran) == ["kira", "mika", "ren"]
    assert len({s.run.run_id.value for _, s in runs}) == 3
