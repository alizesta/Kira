import unittest
from types import SimpleNamespace

from kira.harness.background_profile import BackgroundCapabilities
from kira.tools import registry as r


class FakeRegistry:
    def __init__(self, tools):
        self.tools, self.calls = tools, []
        self.access = SimpleNamespace()

    def get(self, name):
        return self.tools.get(name)

    def execute(self, name, args, confirmed=False):
        self.calls.append((name, confirmed))
        return r.ToolResult(name, r.OK, "ran", args)


def tool(level, external=False):
    return SimpleNamespace(name="t", level=level, external=external, categories=(), permission=0)


class BackgroundCapabilitiesTests(unittest.TestCase):
    def setUp(self):
        self.reg = FakeRegistry({"read": tool(r.READ), "write": tool(r.ACTION)})
        self.caps = BackgroundCapabilities(self.reg)

    def test_read_only_tool_runs_unattended(self):
        self.assertEqual(self.caps.execute("read", {}).status, r.OK)
        self.assertEqual(self.reg.calls, [("read", False)])

    def test_non_read_tool_waits_for_owner(self):
        res = self.caps.execute("write", {"a": 1})
        self.assertEqual(res.status, r.NEEDS_CONFIRM)
        self.assertEqual(self.reg.calls, [])                 # nothing executed

    def test_approved_call_executes_normally(self):
        self.assertEqual(self.caps.execute("write", {}, confirmed=True).status, r.OK)
        self.assertEqual(self.reg.calls, [("write", True)])

    def test_unknown_tool_goes_to_registry(self):
        self.caps.execute("nope", {})
        self.assertEqual(self.reg.calls, [("nope", False)])

    def test_registry_attributes_stay_reachable(self):
        self.assertIs(self.caps.get("read"), self.reg.tools["read"])


if __name__ == "__main__":
    unittest.main()
