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

    def test_keyword_phrases_do_not_select_tool_schemas(self):
        module = importlib.import_module("kira.tools.agent")
        agent = module.ToolAgent({"tools_mode": "auto"})
        for message in ("سلام چه خبر", "یکم درستت کنم، بهت eye vision میدم"):
            with self.subTest(message=message):
                plan = agent._plan_simple(message)
                self.assertTrue(plan.index_only)
                self.assertEqual(plan.schema_categories, set())
                self.assertIsNone(plan.fast_call)


if __name__ == "__main__":
    unittest.main()
