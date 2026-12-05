import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from kira.tools.agent import ToolAgent, ToolPlan
from kira.tools.registry import NEEDS_CONFIRM, OK, ToolResult



class Router:
    def __init__(self, replies):
        self.replies = iter(replies)

    def chat_stream(self, messages, prompt, temperature, on_chunk=None, on_event=None, retry_index=0):
        on_chunk(next(self.replies))
        return {}


class BridgeTests(unittest.TestCase):
    def test_flagged_turn_uses_harness(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder, mock.patch.dict(os.environ, {"KIRA_HARNESS": "1"}):
            agent = ToolAgent({}, Path(folder), Path(folder))
            chunks = []
            plan = ToolPlan(set())
            result = agent._run_harness(Router(["سلام! چطور می‌تونم کمک کنم؟"]), [{"role": "user", "content": "سلام"}],
                                        "sys", 0.2, plan, chunks.append, None)
        self.assertEqual(result["text"], "سلام! چطور می‌تونم کمک کنم؟")
        self.assertEqual(chunks, [result["text"]])

    def test_confirmation_resumes_the_same_run(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            agent = ToolAgent({}, Path(folder), Path(folder))
            calls = []

            def execute(name, args, confirmed=False):
                calls.append(confirmed)
                return ToolResult(name, OK if confirmed else NEEDS_CONFIRM, "r", args, summary="demo")

            agent.registry.execute = execute
            agent._execute_guarded = execute
            router = Router(['<kira_tool>{"tool": "demo", "args": {}}</kira_tool>', "انجام شد"])
            alive = [True]

            def ui(chunk):                                          # like a Qt signal that dies with its turn
                if not alive[0]:
                    raise RuntimeError("Signal source has been deleted")

            agent._run_harness(router, [{"role": "user", "content": "x"}], "sys", 0.2, ToolPlan(set()), ui, ui)
            alive[0] = False
            run_id = agent._harness_paused[""][2].run.run_id
            state = agent._harness_paused[""][2]
            reply = agent.handle_confirmation_reply("تأیید")
        self.assertEqual((reply, calls, state.run.run_id), ("انجام شد", [False, True], run_id))


if __name__ == "__main__":
    unittest.main()


class StoreTests(unittest.TestCase):
    def test_pending_round_trip(self):
        from kira.harness.store import PendingStore
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            store = PendingStore(folder)
            store.save("s", {"tool": "t", "args": {}, "summary": "x", "created": 1})
            self.assertIn("s", PendingStore(folder).load())
            store.forget("s")
            self.assertEqual(store.load(), {})
