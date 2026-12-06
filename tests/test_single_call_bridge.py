"""Single-call bridge: native tools from the first call, no triage / planner round trips for ordinary requests."""
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from kira.tools import fast_commands
from kira.tools.agent import ToolAgent


class _NativeRouter:
    """Scripted native-function-calling route; records every model call."""

    def __init__(self, *replies):
        self.replies = list(replies)
        self.native_prompts = []
        self.stream_calls = 0

    def chat_with_tools(self, messages, prompt, temperature, tools, on_event=None):
        self.native_prompts.append(prompt)
        return self.replies.pop(0)

    def chat_stream(self, *args, **kwargs):
        self.stream_calls += 1
        raise AssertionError("native route must not fall back to the text protocol")


class _TextOnlyRouter:
    def chat_stream(self, *args, **kwargs):
        raise AssertionError("not called in this test")


def _call(tool, args=None):
    return {"text": "", "tool_calls": [{"id": "c1", "tool": tool, "args": args or {}}]}


class SingleCallBridgeTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.agent = ToolAgent({"tools_mode": "auto"}, data_dir=Path(self.tmp.name), program_root=Path("."))

    def _run(self, text, router, agent=None):
        agent = agent or self.agent
        plan = agent.plan(text, session_id="kira")
        self.assertIsNotNone(plan)
        chunks = []
        result = agent.run(router, [{"role": "user", "content": text}], "system", 0.2, plan, on_chunk=chunks.append)
        return plan, result, chunks


    def test_bridge_is_not_used_without_native_function_calling(self):
        plan = self.agent.plan("یه چیزی بگو ببینم ساعت رو بیار", session_id="kira")
        self.assertFalse(self.agent._direct_bridge(_TextOnlyRouter(), plan))

    def test_setting_can_restore_the_old_path(self):
        agent = ToolAgent({"tools_mode": "auto", "agent_single_call": "off"},
                          data_dir=Path(self.tmp.name), program_root=Path("."))
        plan = agent.plan("یه چیزی بگو ببینم ساعت رو بیار", session_id="kira")
        self.assertFalse(agent._direct_bridge(_NativeRouter(), plan))

    def test_resumed_task_keeps_the_planner(self):
        plan = self.agent.plan("یه چیزی بگو ببینم ساعت رو بیار", session_id="kira")
        plan.resume = True
        self.assertFalse(self.agent._direct_bridge(_NativeRouter(), plan))


    def test_direct_turn_does_not_take_the_web_lock_for_non_web_tools(self):
        class Probe:
            acquires = 0

            def acquire(self, timeout=None):
                Probe.acquires += 1
                return True

            def release(self):
                pass

        self.agent._web_research_lock = Probe()
        router = _NativeRouter(_call("get_datetime"))
        self._run("یه چیزی بگو ببینم ساعت رو بیار", router)
        self.assertEqual(Probe.acquires, 0)
