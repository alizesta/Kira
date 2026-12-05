"""HNS-081: the app-level guard (Game Mode / Competitive Safe) also binds Harness actions, confirmed ones included."""
import pytest

from kira.tools.registry import DENIED, SENSITIVE, Tool, ToolRegistry

pytest.importorskip("kira_harness_core")


@pytest.mark.parametrize("confirmed", [False, True])
def test_guard_wins_over_confirmation(confirmed):
    from kira.harness.dispatcher import Dispatcher

    ran = []
    registry = ToolRegistry()
    registry.register(Tool("wipe", "x", lambda a: ran.append(a), level=SENSITIVE))
    registry.execution_guard = lambda tool: "blocked in game mode"
    result = Dispatcher(registry).execute("wipe", {}, confirmed=confirmed)
    assert result.status == DENIED and not ran
