"""Static guards: Harness owns orchestration, adds no second shell runner and no nested loops."""
import ast
import pathlib
import unittest

H = pathlib.Path(__file__).resolve().parent.parent / "kira" / "harness"
SRC = {p.name: p.read_text(encoding="utf-8") for p in H.glob("*.py")}


class ArchitectureGuards(unittest.TestCase):
    def test_no_second_shell_runner(self):                      # HNS-106
        for name, text in SRC.items():
            self.assertNotIn("subprocess", text, name)
            self.assertNotIn("os.system", text, name)

    def test_only_runtime_loops_over_model(self):               # HNS-124
        for name, text in SRC.items():
            if name in ("runtime.py", "gateway.py", "plan_profile.py"):
                continue
            for node in ast.walk(ast.parse(text)):
                if isinstance(node, (ast.While, ast.For)):
                    body = ast.dump(node)
                    self.assertNotIn("chat_stream", body, name)
                    self.assertNotIn("chat_with_tools", body, name)

    def test_legacy_tool_api_still_importable(self):            # HNS-074
        from kira.tools.registry import Param, Tool, ToolResult
        self.assertTrue(all((Param, Tool, ToolResult)))

    def test_access_manager_is_policy_authority(self):          # HNS-080
        self.assertNotIn("import AccessManager", SRC["dispatcher.py"])
        self.assertNotIn("access.allow", SRC["dispatcher.py"])

    def test_ui_tool_runs_through_dispatcher(self):             # HNS-069
        import inspect
        from kira.tools.agent import ToolAgent
        src = inspect.getsource(ToolAgent.run_ui_tool)
        self.assertIn("run_ui_command", src)
        self.assertIn("Dispatcher", src)
        self.assertNotIn("registry.execute", src)


if __name__ == "__main__":
    unittest.main()


def test_registry_execute_has_only_the_known_call_sites():
    """HNS-070: every capability call (native, MCP, plugin, UI) ends in ToolRegistry.execute from one of these places."""
    import re
    from pathlib import Path
    allowed = {"kira/harness/dispatcher.py", "kira/harness/background_profile.py", "kira/harness/adapters_chat.py",
               "kira/harness/plan_loop.py", "kira/tools/agent.py"}
    found = set()
    for p in Path("kira").rglob("*.py"):
        if re.search(r"\bregistry\.execute\(", p.read_text(encoding="utf-8")):
            found.add(p.as_posix())
    extra = {f for f in found if f not in allowed and not f.startswith("kira/tools/")}
    assert not extra, extra


def test_planner_module_makes_no_execution_decisions():
    import pathlib
    src = pathlib.Path("kira/tools/planner.py").read_text(encoding="utf-8")
    for banned in ("registry.execute(", "subprocess", "os.system", ".run_tool("):
        assert banned not in src


def test_kode_model_calls_never_bypass_the_gateway():
    import pathlib
    src = pathlib.Path("kira/auto_agent.py").read_text(encoding="utf-8")
    assert "chat_stream(" not in src and "chat_with_tools(" not in src      # every Kode call is harness.gateway.complete
    assert "complete(" in src


def test_scope_failure_fails_closed():
    from types import SimpleNamespace
    from kira.harness.adapters_chat import _scope_names
    agent = SimpleNamespace(registry=SimpleNamespace(for_selected_categories=lambda c: 1 / 0))
    assert _scope_names(agent, SimpleNamespace(categories=("files",))) == []


def test_missing_native_core_is_one_clear_error(monkeypatch):
    import sys
    import pytest
    from kira.harness import native
    monkeypatch.setitem(sys.modules, "kira_harness_core", None)
    with pytest.raises(native.HarnessUnavailable):
        native.core()
