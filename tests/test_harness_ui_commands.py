import pytest
from kira.harness.ui_commands import legacy_execute, run_ui_command
from kira.tools.registry import ToolRegistry

pytest.importorskip("kira_harness_core")


def test_unknown_command_is_refused_by_the_registry_gate():
    reg = ToolRegistry()
    for fn in (run_ui_command, legacy_execute):
        r = fn(reg, "nope", {})
        assert r.status != "ok"
