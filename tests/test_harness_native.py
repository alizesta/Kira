import unittest

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput, RunStatus as S
from kira.harness.runtime import HarnessRuntime
from tests.test_harness_runtime import CALL, FakeRegistry


class NativeModel:
    def __init__(self, *turns):
        self.turns, self.native_calls, self.text_calls = list(turns), 0, 0

    def native_turn(self, messages):
        self.native_calls += 1
        return self.turns.pop(0)

    def __call__(self, messages):
        self.text_calls += 1
        return "text"


def go(model, registry=None, **kw):
    registry = registry or FakeRegistry()
    state = HarnessRuntime(model, registry, **kw).submit(
        RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "go"))
    return state, registry


class NativeTests(unittest.TestCase):
    def test_native_call_then_answer(self):
        model = NativeModel({"text": "", "tool_calls": [{"tool": "demo", "args": {}}]}, {"text": "ok", "tool_calls": []})
        state, registry = go(model)
        self.assertEqual((state.run.status, state.output, registry.executed, model.text_calls), (S.COMPLETED, "ok", 1, 0))

    def test_route_without_native_falls_back_to_text(self):
        model = NativeModel(None, None)
        state, _ = go(model)
        self.assertEqual((state.output, model.text_calls), ("text", 1))

    def test_empty_native_reply_fails_the_run(self):
        state, _ = go(NativeModel({"text": "", "tool_calls": []}))
        self.assertEqual(state.run.status, S.FAILED)

    def test_triage_escalates_without_executing(self):
        state, registry = go(lambda m: CALL, triage=True)
        self.assertEqual((state.run.status, state.escalate, state.output, registry.executed), (S.COMPLETED, True, "", 0))

    def test_triage_plain_answer_is_kept(self):
        state, _ = go(lambda m: "hi", triage=True)
        self.assertEqual((state.escalate, state.output), (False, "hi"))

    def test_use_tools_escalates_on_narrow_catalog(self):
        state, registry = go(lambda m: '<kira_tool>{"tool": "use_tools", "args": {}}</kira_tool>', escalate_on=("use_tools",))
        self.assertEqual((state.escalate, registry.executed), (True, 0))


if __name__ == "__main__":
    unittest.main()


class WiringTests(unittest.TestCase):
    def test_metrics_record_terminal_status(self):
        rt = HarnessRuntime(lambda m: "hi", FakeRegistry())
        rt.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "go"))
        self.assertEqual(rt.metrics.counts, {"COMPLETED": 1})

    def test_long_runs_are_compacted_for_the_model(self):
        seen = []
        replies = iter([CALL] * 8 + ["done"])
        rt = HarnessRuntime(lambda m: (seen.append(m), next(replies))[1], FakeRegistry(), max_turns=12)
        rt.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "x" * 13000))
        self.assertEqual(seen[-1][0]["content"], "x" * 13000)          # stable prefix
        self.assertLessEqual(len(seen[-1]), 8)

    def test_excluded_tool_is_denied(self):
        from types import SimpleNamespace
        from kira.harness.dispatcher import Dispatcher
        from kira.tools.registry import DENIED
        reg = FakeRegistry()
        reg.get = lambda n: SimpleNamespace(name=n, level=1, categories=(), external=False)
        res = Dispatcher(reg).execute("read_password", {})
        self.assertEqual((res.status, reg.executed), (DENIED, 0))


class AdmissionTests(unittest.TestCase):
    def _input(self, **kw):
        return RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "go", **kw)

    def test_other_policy_version_is_refused(self):
        with self.assertRaises(ValueError):
            HarnessRuntime(lambda m: "hi", FakeRegistry()).submit(self._input(policy_version="0"))

    def test_subscribers_see_ordered_transitions_and_cannot_break_a_run(self):
        seen = []
        rt = HarnessRuntime(lambda m: "hi", FakeRegistry())
        rt.subscribe(lambda *a: seen.append(a))
        rt.subscribe(lambda *a: 1 / 0)
        state = rt.submit(self._input())
        self.assertEqual(state.run.status, S.COMPLETED)
        self.assertEqual([x[1] for x in seen], sorted(x[1] for x in seen))
        self.assertEqual(seen[-1][2], "completed")

    def test_each_approval_has_its_own_nonce(self):
        reg = FakeRegistry(sensitive=True)
        a = HarnessRuntime(iter([CALL, "ok"]).__next__ and (lambda it=iter([CALL, "ok"]): lambda m: next(it))(), reg).submit(self._input())
        b = HarnessRuntime((lambda it=iter([CALL, "ok"]): lambda m: next(it))(), reg).submit(self._input())
        self.assertNotEqual(a.pending["nonce"], b.pending["nonce"])
    def test_missing_approval_ticket_is_rejected(self):
        reg = FakeRegistry(sensitive=True)
        replies = iter([CALL, "ok"])
        rt = HarnessRuntime(lambda _messages: next(replies), reg)
        state = rt.submit(self._input())
        self.assertEqual(state.run.status, S.PAUSED)
        state.pending.pop("ticket")
        rt.resume(state, True)
        self.assertEqual(reg.executed, 0)
        self.assertEqual(state.output, "ok")


class ArgSizeTests(unittest.TestCase):
    def test_oversized_arguments_are_rejected_before_policy(self):
        from kira.tools.registry import BAD_ARGS, MAX_ARGS_SIZE, Param, Tool, ToolError, ToolRegistry
        registry = ToolRegistry.__new__(ToolRegistry)
        tool = Tool.__new__(Tool)
        tool.name, tool.params, tool.precheck = "t", [Param("data", "string")], None
        with self.assertRaises(ToolError) as cm:
            registry.clean_args(tool, {"data": "x" * (MAX_ARGS_SIZE + 1)})
        self.assertEqual(cm.exception.status, BAD_ARGS) if hasattr(cm.exception, "status") else None


class DeadlineTests(unittest.TestCase):
    def test_slow_model_turn_ends_in_safe_stop_not_failure(self):
        import time
        def slow(messages):
            time.sleep(0.25)
            return CALL
        rt = HarnessRuntime(slow, FakeRegistry(), max_active_seconds=1)
        rt.deadline = 0.1                                   # shorter than one model turn
        state = rt.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "go"))
        self.assertEqual(state.run.status, S.SAFE_STOP)
        self.assertEqual(state.error, "time budget exhausted")

    def test_waiting_for_approval_does_not_spend_active_time(self):
        import time
        reg = FakeRegistry(sensitive=True)
        it = iter([CALL, "ok"])
        rt = HarnessRuntime(lambda m: next(it), reg, max_active_seconds=1)
        rt.deadline = 0.3
        state = rt.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "go"))
        self.assertEqual(state.run.status, S.PAUSED)
        time.sleep(0.5)
        rt.resume(state, True)
        self.assertEqual(state.run.status, S.COMPLETED)


class FastPathConvergenceTests(unittest.TestCase):
    def test_fast_path_calls_reach_the_registry_through_the_dispatcher(self):
        import tempfile
        from pathlib import Path
        from unittest import mock
        from kira.harness.dispatcher import Dispatcher
        from kira.tools.agent import ToolAgent
        with tempfile.TemporaryDirectory() as tmp:
            agent = ToolAgent({"tools_mode": "auto"}, data_dir=Path(tmp), program_root=Path("."))
            with mock.patch.object(Dispatcher, "execute", autospec=True, wraps=None,
                                   side_effect=lambda self, n, a, confirmed=False: __import__("kira.tools.registry", fromlist=["x"]).ToolResult(n, "ok", "via dispatcher", a)) as spy:
                results = agent._run_calls([{"tool": "get_datetime", "args": {}}], [], None)
            self.assertEqual(spy.call_count, 1)
            self.assertEqual(results[0].text, "via dispatcher")


class PolicyEngineTests(unittest.TestCase):
    def test_precedence_and_fail_closed(self):
        from kira.harness.contracts.policy import ALLOW, DENY, REQUIRE_APPROVAL
        from kira.harness.policy_engine import combine, first_denial
        self.assertEqual(combine(ALLOW, REQUIRE_APPROVAL, DENY), DENY)
        self.assertEqual(combine(ALLOW, REQUIRE_APPROVAL), REQUIRE_APPROVAL)
        self.assertEqual(combine(), DENY)
        self.assertEqual(first_denial([("a", lambda: None), ("b", lambda: "no")]), ("b", "no"))
        name, reason = first_denial([("fault", lambda: 1 / 0)])
        self.assertEqual(name, "fault")
        self.assertIn("denied", reason)


class SourceWiringTests(unittest.TestCase):
    def test_web_results_are_logged_as_sources_per_character(self):
        from types import SimpleNamespace
        from kira.harness import adapters_chat as ac
        from kira.tools.registry import ToolResult
        registry = SimpleNamespace(access=SimpleNamespace(tainted=False),
                                   execute=lambda *a, **k: ToolResult("web_search", "ok", "see https://example.com/a, and http://x.org/b)", {}),
                                   get=lambda n: SimpleNamespace(categories=("web",)))
        agent = SimpleNamespace(registry=registry, _turn_session_id="kira", settings={},
                                _execute_guarded=lambda n, a: registry.execute(n, a))
        cap = ac._Capabilities(agent)
        cap.execute("web_search", {})
        urls = [s.url for s in cap.sources.visible_to("kira")]
        self.assertEqual(urls, ["https://example.com/a", "http://x.org/b"])
        self.assertEqual(cap.sources.visible_to("ren"), [])


class RunStoreStepTests(unittest.TestCase):                       # HNS-092
    def test_store_has_steps_leases_idempotency(self):
        import kira_harness_core as k
        s = k.RunStore()
        s.create("r", "c", 1)
        s.set_step("r", "0001", "running", 2)
        self.assertEqual(s.steps("r"), [("0001", "running")])
        self.assertTrue(s.claim_idempotent("x", "r"))
        self.assertFalse(s.claim_idempotent("x", "r"))
        self.assertTrue(s.acquire_lease("f", "r", 1, 5))
        self.assertFalse(s.acquire_lease("f", "q", 2, 5))


class ScopedViewTests(unittest.TestCase):                          # HNS-073
    def test_runtime_passes_scope_to_dispatcher(self):
        from kira.harness.runtime import HarnessRuntime
        rt = HarnessRuntime(None, object(), allowed=["a"])
        self.assertEqual(rt.allowed, frozenset({"a"}))
        self.assertIsNone(HarnessRuntime(None, object()).allowed)


def test_remove_session_only_deletes_directory_containing_work(tmp_path):
    from kira.harness.workspace_binding import remove_session
    s = tmp_path / "a" / "sess"; (s / "proj").mkdir(parents=True)
    other = tmp_path / "elsewhere"; other.mkdir()
    assert remove_session(s, other) is False and s.exists()
    assert remove_session(s, s / "proj") is True and not s.exists()
    assert remove_session("/") is False


def test_cleanup_stale_sessions_removes_only_old_session_folders(tmp_path):
    import os
    import time
    from kira.harness.workspace_binding import cleanup_stale_sessions
    old, fresh, other = tmp_path / ("a" * 20), tmp_path / ("b" * 20), tmp_path / "keep-me"
    for d in (old, fresh, other):
        d.mkdir()
    long_ago = time.time() - 40 * 86400
    os.utime(old, (long_ago, long_ago))
    os.utime(other, (long_ago, long_ago))
    assert cleanup_stale_sessions(tmp_path) == ["a" * 20]
    assert fresh.exists() and other.exists() and not old.exists()
