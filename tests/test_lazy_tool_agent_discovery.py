"""Regression tests for model-led tool discovery across all character chats."""
import tempfile
import unittest
from pathlib import Path

from kira.lazy_tool_agent import LazyToolAgent
from kira.tools.agent import ToolAgent
from kira.tools import protocol


class LazyToolAgentDiscoveryTests(unittest.TestCase):
    def test_every_character_gets_the_same_compact_index_for_ordinary_chat(self):
        with tempfile.TemporaryDirectory() as temp:
            agent = LazyToolAgent(
                lambda: ToolAgent(
                    {"tools_mode": "auto"},
                    data_dir=Path(temp),
                    program_root=Path.cwd(),
                ),
                data_dir=Path(temp),
            )
            agent.set_settings({"tools_mode": "auto"})

            messages = (
                "هوای تهران چطوره؟",
                "امروز بارون میاد؟",
                "یه چیزی برام سرچ کن",
            )
            plans = [
                agent.plan(message, session_id=character_id)
                for character_id in ("kira", "ren", "mika")
                for message in messages
            ]

        self.assertTrue(all("web" not in protocol.detect_categories(message) for message in messages))
        self.assertTrue(all(plan is not None for plan in plans))
        self.assertTrue(all(plan.index_only for plan in plans))
        self.assertTrue(all(plan.schema_categories == set() for plan in plans))
        self.assertEqual(plans[0].categories, plans[1].categories)
        self.assertTrue(all(plan.categories == plans[0].categories for plan in plans))
        self.assertLess(len(protocol.build_index(agent._instance.registry.for_categories(plans[0].categories))), 2000)
        self.assertTrue(agent.realized)

    def test_game_mode_still_uses_model_discovery_without_restricting_tool_catalog(self):
        with tempfile.TemporaryDirectory() as temp:
            agent = LazyToolAgent(
                lambda: ToolAgent(
                    {"tools_mode": "auto"},
                    data_dir=Path(temp),
                    program_root=Path.cwd(),
                ),
                data_dir=Path(temp),
            )
            agent.set_settings({"tools_mode": "auto"})
            agent.set_competitive_safe_mode(True)

            plan = agent.plan("هوای تهران چطوره؟", session_id="kira")

            self.assertIsNotNone(plan)
            self.assertTrue(plan.index_only)
            self.assertEqual(
                plan.categories,
                set(protocol.ALL_CATEGORIES) - {"mcp", "agents"},
            )
            registry = agent._instance.registry
            index = protocol.build_index(registry.for_categories(plan.categories))
            self.assertIn("get_weather", index)
            self.assertIn("window_close", index)
            self.assertIsNone(
                agent._instance._game_mode_execution_guard(registry.get("window_close"))
            )

    def test_tools_off_still_skips_the_agent(self):
        created = []
        agent = LazyToolAgent(lambda: created.append(True), data_dir=None)
        agent.set_settings({"tools_mode": "off"})

        self.assertIsNone(agent.plan("هوای تهران چطوره؟", session_id="mika"))
        self.assertEqual(created, [])
        self.assertFalse(agent.realized)


if __name__ == "__main__":
    unittest.main()
