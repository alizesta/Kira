import unittest
from types import SimpleNamespace

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput, RunStatus as S
from kira.harness.runtime import HarnessRuntime
from kira.tools.registry import NEEDS_CONFIRM, OK, ToolResult

CALL = '<kira_tool>{"tool": "demo", "args": {}}</kira_tool>'


class FakeRegistry:
    def __init__(self, sensitive=False):
        self.sensitive, self.executed = sensitive, 0
        self.access = SimpleNamespace(grant=lambda *a: None)

    def execute(self, name, args, confirmed=False):
        if self.sensitive and not confirmed:
            return ToolResult(name, NEEDS_CONFIRM, "wait", args, summary="demo")
        self.executed += 1
        return ToolResult(name, OK, "done", args)


def run(replies, registry, **kw):
    it = iter(replies)
    runtime = HarnessRuntime(lambda messages: next(it), registry, **kw)
    state = runtime.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "go"))
    return runtime, state


class RuntimeTests(unittest.TestCase):
    def test_tool_then_answer(self):
        registry = FakeRegistry()
        _, state = run([CALL, "ok"], registry)
        self.assertEqual((state.run.status, state.output, registry.executed), (S.COMPLETED, "ok", 1))

    def test_approval_resumes_same_run_once(self):
        registry = FakeRegistry(sensitive=True)
        runtime, state = run([CALL, "ok"], registry)
        run_id = state.run.run_id
        self.assertEqual((state.run.status, registry.executed), (S.PAUSED, 0))
        runtime.resume(state, True)
        self.assertEqual((state.run.run_id, state.run.status, registry.executed), (run_id, S.COMPLETED, 1))
        with self.assertRaises(ValueError):
            runtime.resume(state, True)

    def test_reject_and_cancel(self):
        registry = FakeRegistry(sensitive=True)
        runtime, state = run([CALL, "no"], registry)
        runtime.resume(state, False)
        self.assertEqual((state.run.status, registry.executed), (S.COMPLETED, 0))
        runtime, state = run([CALL], registry)
        runtime.cancel(state)
        self.assertEqual(state.run.status, S.CANCELLED)

    def test_budget_and_model_failure(self):
        _, state = run([CALL, CALL], FakeRegistry(), max_turns=2)
        self.assertEqual(state.run.status, S.SAFE_STOP)
        _, state = run([], FakeRegistry())
        self.assertEqual(state.run.status, S.FAILED)


if __name__ == "__main__":
    unittest.main()


def test_raising_action_requires_recovery_and_empty_input_is_rejected():
    from kira.harness.contracts import identity as i
    from kira.harness.contracts.run import RunInput, RunStatus
    from kira.harness.runtime import HarnessRuntime

    class Registry:
        access = None

        def execute(self, name, args, confirmed=False):
            raise OSError("boom")

    ids = (i.CharacterId("c"), i.SessionId("s"), i.ConversationId("v"), i.ProfileId("p"))
    runtime = HarnessRuntime(lambda m: CALL, Registry())
    state = runtime.submit(RunInput(*ids, "go"))
    assert state.run.status == RunStatus.RECOVERY_REQUIRED, (state.run.status, state.error)
    try:
        runtime.submit(RunInput(*ids, "  "))
    except ValueError:
        return
    raise AssertionError("empty input admitted")


def test_stop_during_action_that_needs_approval_cancels_run():
    import threading
    from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
    from kira.harness.contracts.run import RunInput, RunStatus
    from kira.harness.runtime import HarnessRuntime
    from kira.tools.registry import NEEDS_CONFIRM, ToolResult

    stop = threading.Event()

    class Registry:
        access = None

        def execute(self, name, args, confirmed=False):
            stop.set()
            return ToolResult(name, NEEDS_CONFIRM, "", args=args, summary="x")

    runtime = HarnessRuntime(lambda m: '<kira_tool>{"tool": "x", "args": {}}</kira_tool>', Registry())
    state = runtime.submit(RunInput(CharacterId("a"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "hi"), cancel=stop)
    assert state.run.status == RunStatus.CANCELLED and state.pending is None


def test_events_are_ordered_with_one_terminal_and_budgets_validated():
    import pytest
    from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
    from kira.harness.contracts.run import RunInput
    from kira.harness.runtime import HarnessRuntime

    class Registry:
        access = None

    state = HarnessRuntime(lambda m: "ok", Registry()).submit(
        RunInput(CharacterId("a"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "hi"))
    assert [n for n, _ in state.events] == list(range(1, len(state.events) + 1))
    assert [s for _, s in state.events].count("completed") == 1 and state.events[-1][1] == "completed"
    with pytest.raises(ValueError):
        HarnessRuntime(lambda m: "", Registry(), max_turns=0)


def test_run_traces_share_one_id():
    from kira.request_trace import current_request_id
    from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
    from kira.harness.contracts.run import RunInput
    from kira.harness.runtime import HarnessRuntime

    class Registry:
        access = None

    seen = []
    state = HarnessRuntime(lambda m: seen.append(current_request_id()) or "ok", Registry()).submit(
        RunInput(CharacterId("a"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "hi"))
    assert seen == [state.run.run_id.value] and current_request_id() == ""


def test_provider_abort_after_stop_ends_cancelled():
    import threading

    from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
    from kira.harness.contracts.run import RunInput, RunStatus
    from kira.harness.runtime import HarnessRuntime

    stop = threading.Event()

    def model(_messages):
        stop.set()
        raise RuntimeError("aborted")

    class Registry:
        access = None

    run_input = RunInput(CharacterId("kira"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "x")
    state = HarnessRuntime(model, Registry()).submit(run_input, cancel=stop)
    assert state.run.status == RunStatus.CANCELLED and not state.error
