from __future__ import annotations

import importlib
import unittest


class ToolAgentImportRegressionTests(unittest.TestCase):
    def test_tool_agent_module_imports(self):
        module = importlib.import_module("kira.tools.agent")
        self.assertTrue(hasattr(module, "ToolAgent"))

    def test_cancelled_empty_turn_has_user_facing_text(self):
        module = importlib.import_module("kira.tools.agent")
        agent = module.ToolAgent({"tools_mode": "off"})
        result = agent._final({}, "", [], stopped=True)
        self.assertTrue(result["text"])
        self.assertIn("لغو شد", result["text"])


if __name__ == "__main__":
    unittest.main()
