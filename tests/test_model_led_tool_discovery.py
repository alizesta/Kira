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
    def test_index_escalates_to_real_weather_and_web_schemas(self):
        with tempfile.TemporaryDirectory() as temp:
            agent = ToolAgent(
                {"tools_mode": "auto", "agent_planning": "off"},
                data_dir=Path(temp),
                program_root=Path("."),
            )
            router = _ModelLedRouter()
            text = "هوای تهران چطوره؟"
            plan = agent.plan(text, session_id="mika")

            self.assertTrue(plan.index_only)
            self.assertEqual(plan.schema_categories, set())
            result = agent.run(
                router,
                [{"role": "user", "content": text}],
                "system",
                0.2,
                plan,
            )

        self.assertEqual(len(router.stream_prompts), 1)
        index_prompt = router.stream_prompts[0]
        self.assertIn("get_weather", index_prompt)
        self.assertIn("web_search", index_prompt)
        self.assertNotIn("get_weather(location", index_prompt)

        self.assertEqual(len(router.native_prompts), 1)
        schema_names = {item["name"] for item in router.native_tools[0]}
        self.assertIn("get_weather", schema_names)
        self.assertIn("web_search", schema_names)
        self.assertEqual(result["text"], "ابزارهای لازم در دسترس‌اند.")


if __name__ == "__main__":
    unittest.main()
