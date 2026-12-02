"""The compact index reaches the model first; native schemas follow only after model escalation."""
import tempfile
import unittest
from pathlib import Path

from kira.tools import protocol
from kira.tools.agent import ToolAgent


class _ModelLedRouter:
    def __init__(self):
        self.stream_prompts = []
        self.native_prompts = []
        self.native_tools = []

    def chat_stream(self, messages, system_prompt, temperature, on_chunk=None, on_event=None, retry_index=0):
        self.stream_prompts.append(system_prompt)
        if callable(on_chunk):
            on_chunk(protocol.canonical_call({"tool": protocol.USE_TOOLS, "args": {}}))
        return {"text": "", "stopped": False, "interrupted": None}

    def chat_with_tools(self, messages, system_prompt, temperature, tools, on_event=None):
        self.native_prompts.append(system_prompt)
        self.native_tools.append(list(tools))
        return {"text": "ابزارهای لازم در دسترس‌اند.", "tool_calls": []}


class ModelLedToolDiscoveryTests(unittest.TestCase):
    def test_all_characters_and_colloquial_queries_receive_index_then_native_schemas(self):
        characters = ("kira", "ren", "mika")
        prompts = (
            "هوای تهران چطوره؟",
            "امروز بارون میاد؟",
            "یه چیزی برام سرچ کن",
        )
        with tempfile.TemporaryDirectory() as temp:
            agent = ToolAgent(
                {"tools_mode": "auto"},
                data_dir=Path(temp),
                program_root=Path("."),
            )
            router = _ModelLedRouter()

            for character_id in characters:
                for text in prompts:
                    with self.subTest(character_id=character_id, text=text):
                        plan = agent.plan(text, session_id=character_id)
                        self.assertTrue(plan.index_only)
                        self.assertEqual(plan.schema_categories, set())
                        result = agent.run(
                            router,
                            [{"role": "user", "content": text}],
                            "system",
                            0.2,
                            plan,
                        )
                        self.assertEqual(result["text"], "ابزارهای لازم در دسترس‌اند.")

        self.assertEqual(len(router.stream_prompts), 9)
        self.assertEqual(len(router.native_prompts), 9)
        for index_prompt in router.stream_prompts:
            self.assertIn("get_weather", index_prompt)
            self.assertIn("web_search", index_prompt)
            self.assertNotIn("get_weather(location", index_prompt)
            self.assertNotIn("web_search(query", index_prompt)

        for schemas in router.native_tools:
            schema_names = {item["name"] for item in schemas}
            self.assertIn("get_weather", schema_names)
            self.assertIn("web_search", schema_names)


if __name__ == "__main__":
    unittest.main()
