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


def test_ui_receives_tool_and_run_status_events():
    import tempfile
    from pathlib import Path
    from kira.tools.agent import ToolAgent
    events = []

    class Router:
        def __init__(self):
            self.replies = iter(['<kira_tool>{"tool": "get_datetime", "args": {}}</kira_tool>', "ساعت را گفتم."])

        def chat_stream(self, messages, prompt, temp, on_chunk=None, on_event=None, **kw):
            text = next(self.replies)
            on_chunk(text)
            return {"text": text}

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        agent = ToolAgent({"tools_mode": "auto"}, data_dir=Path(tmp), program_root=Path("."))
        plan = agent.plan("ساعت چند است؟ لطفا بگو", session_id="kira")
        plan.index_only, plan.fast_call = False, None
        agent.run(Router(), [{"role": "user", "content": "ساعت چند است؟ لطفا بگو"}], "sys", 0.2, plan,
                  on_chunk=lambda s: None, on_tool=events.append)
    phases = [e["phase"] for e in events]
    assert "tool_start" in phases and "tool_done" in phases and "run_status" in phases


def test_tool_done_event_carries_standard_outcome():             # HNS-072
    from kira.harness.contracts.result import outcome_of
    from kira.tools.registry import DENIED, ToolResult
    assert outcome_of(ToolResult("t", DENIED, "x")).value == "denied"


def test_background_runtime_scope_contains_only_free_tier_tools():
    from types import SimpleNamespace
    from kira.harness import adapters_chat as ac
    from kira.harness.access_tiers import tier_of, FREE
    tools = [SimpleNamespace(name="read_file", categories=(), level=0, permission=0), SimpleNamespace(name="send_email", categories=(), level=0, permission=0),
             SimpleNamespace(name="delete_file", categories=(), level=0, permission=0)]
    from unittest import mock
    agent = mock.MagicMock()
    agent.registry.for_selected_categories.return_value = tools
    agent._turn_session_id = "kira"
    agent.tools_block.return_value = ""
    agent._harness_store = None
    rt = ac.background_runtime(agent, router=SimpleNamespace(), system_prompt="s")
    assert all(tier_of(t) == FREE for t in tools if t.name in rt.allowed)
    assert "send_email" not in rt.allowed


def test_kode_model_call_goes_through_the_bounded_gateway():
    import pytest
    from kira.harness.gateway import MAX_REPLY_CHARS, complete

    class Router:
        def chat_stream(self, messages, system, temperature=0.2, on_chunk=None, **kw):
            on_chunk("x" * 10)
            return {"text": "ok"}

    class Big(Router):
        def chat_stream(self, *a, on_chunk=None, **k):
            on_chunk("x" * (MAX_REPLY_CHARS + 1))
    assert complete(Router(), [], "s")["text"] == "ok"
    with pytest.raises(RuntimeError):
        complete(Big(), [], "s")
