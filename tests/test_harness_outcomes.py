"""HNS-072/073: bounded capability outcomes and run scope enforced at execution."""
import pytest

from kira.harness.contracts.result import Outcome, outcome_of
from kira.tools.registry import ACTION, READ, ToolResult


@pytest.mark.parametrize("status,level,expected", [
    ("ok", ACTION, Outcome.SUCCESS), ("error", READ, Outcome.FAILED), ("error", ACTION, Outcome.UNCERTAIN),
    ("timeout", ACTION, Outcome.UNCERTAIN), ("timeout", READ, Outcome.TIMEOUT), ("bad_args", ACTION, Outcome.FAILED),
    ("unknown_tool", READ, Outcome.UNAVAILABLE), ("weird", READ, Outcome.FAILED)])
def test_outcomes(status, level, expected):
    assert outcome_of(ToolResult("t", status, "", {}, level)) == expected


def test_a_tool_outside_the_run_scope_never_reaches_the_registry():
    pytest.importorskip("kira_harness_core")
    from kira.harness.dispatcher import Dispatcher

    class Registry:
        access = None

        def execute(self, name, args, confirmed=False):
            assert name == "inside"
            return ToolResult(name, "ok", "")

    scoped = Dispatcher(Registry(), allowed={"inside"})
    assert scoped.execute("outside", {}, confirmed=True).status == "denied"
    assert scoped.execute("inside", {}).ok
