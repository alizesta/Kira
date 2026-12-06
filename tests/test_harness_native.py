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
