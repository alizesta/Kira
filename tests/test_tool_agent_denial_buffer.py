"""Regression coverage for ToolAgent's streamed access-denial retry."""
import unittest
from unittest.mock import patch

from kira.tools.agent import ToolAgent, ToolPlan


class ToolAgentDenialBufferTests(unittest.TestCase):
    def _agent(self):
        agent = ToolAgent.__new__(ToolAgent)
        return agent

    def test_unsupported_denial_is_not_emitted_before_full_catalog_retry(self):
        agent = self._agent()
        plan = ToolPlan(categories={"apps"}, schema_categories={"apps"})
        visible = []

        def first_round(*args):
            args[6]("من به کامپیوتر دسترسی ندارم.")
            return {"text": "من به کامپیوتر دسترسی ندارم.", "tools": []}

        def retry_round(*args):
            args[6]("برنامه پیدا شد.")
            return {"text": "برنامه پیدا شد.", "tools": [{"tool": "find_app", "status": "ok"}]}

        calls = 0

        def run_once_side_effect(*args):
            nonlocal calls
            calls += 1
            handler = first_round if calls == 1 else retry_round
            return handler(*args)

        with patch.object(agent, "_direct_bridge", return_value=False), \
             patch.object(agent, "_run_once", side_effect=run_once_side_effect) as run_once, \
             patch.object(agent, "planning_enabled", return_value=False), \
             patch.object(agent, "_schema_categories", return_value={"apps"}):
            result = agent.run(None, [], "", 0.2, plan, on_chunk=visible.append)

        self.assertEqual(result["text"], "برنامه پیدا شد.")
        self.assertEqual(visible, ["برنامه پیدا شد."])
        self.assertEqual(run_once.call_count, 2)

    def test_successful_inventory_tool_is_not_replayed_for_catalog_retry(self):
        agent = self._agent()
        plan = ToolPlan(categories={"apps"}, schema_categories={"apps"})
        visible = []
        calls = []

        def run_once(*args):
            calls.append(1)
            args[6]("Inventory ready.")
            return {
                "text": "Inventory ready.",
                "tools": [{"tool": "windows_control_info", "status": "ok"}],
            }

        with patch.object(agent, "_direct_bridge", return_value=False), \
             patch.object(agent, "_run_once", side_effect=run_once) as run_once_mock, \
             patch.object(agent, "planning_enabled", return_value=False), \
             patch.object(agent, "_schema_categories", return_value={"apps"}):
            result = agent.run(None, [], "", 0.2, plan, on_chunk=visible.append)

        self.assertEqual(result["text"], "Inventory ready.")
        self.assertEqual(visible, ["Inventory ready."])
        self.assertEqual(len(calls), 1)
        run_once_mock.assert_called_once()

    def test_non_denial_first_answer_is_emitted_after_validation(self):
        agent = self._agent()
        plan = ToolPlan(categories={"apps"}, schema_categories={"apps"})
        visible = []

        def first_round(*args):
            args[6]("سلام، چطور کمک کنم؟")
            return {"text": "سلام، چطور کمک کنم؟", "tools": []}

        with patch.object(agent, "_direct_bridge", return_value=False), \
             patch.object(agent, "_run_once", side_effect=first_round) as run_once, \
             patch.object(agent, "_schema_categories", return_value={"apps"}):
            result = agent.run(None, [], "", 0.2, plan, on_chunk=visible.append)

        self.assertEqual(result["text"], "سلام، چطور کمک کنم؟")
        self.assertEqual(visible, ["سلام، چطور کمک کنم؟"])
        run_once.assert_called_once()


if __name__ == "__main__":
    unittest.main()
