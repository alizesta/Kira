"""HNS-026B: HarnessRuntime persists Run state and approvals through the Rust RunStore."""
import pytest
from types import SimpleNamespace

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput, RunStatus as S
from kira.harness.runtime import HarnessRuntime
from kira.tools.registry import NEEDS_CONFIRM, OK, ToolResult

core = pytest.importorskip("kira_harness_core")
if not hasattr(core, "RunStore"):
    pytest.skip("native core built without RunStore", allow_module_level=True)

CALL = '<kira_tool>{"tool": "demo", "args": {}}</kira_tool>'


class Registry:
    def __init__(self):
        self.executed = 0
        self.access = SimpleNamespace(grant=lambda *a: None)

    def execute(self, name, args, confirmed=False):
        if not confirmed:
            return ToolResult(name, NEEDS_CONFIRM, "wait", args, summary="demo")
        self.executed += 1
        return ToolResult(name, OK, "done", args)


def _run(replies, store):
    it = iter(replies)
    runtime = HarnessRuntime(lambda m: next(it), Registry(), store=store)
    state = runtime.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "go"))
    return runtime, state


def test_store_mirrors_run_and_consumes_approval_once():
    store = core.RunStore()
    runtime, state = _run([CALL, "ok"], store)
    rid = state.run.run_id.value
    assert store.get(rid) == ("paused", state.run.sequence)
    runtime.resume(state, True)
    assert state.run.status == S.COMPLETED
    assert store.get(rid) == ("completed", state.run.sequence)
    assert store.take_pending(rid) is None


def test_cancel_is_persisted_and_pending_dropped():
    store = core.RunStore()
    runtime, state = _run([CALL], store)
    runtime.cancel(state)
    rid = state.run.run_id.value
    assert store.get(rid)[0] == "cancelled" and store.take_pending(rid) is None


def test_secret_bearing_approval_is_not_stored():
    store = core.RunStore()

    class Leaky(Registry):
        def execute(self, name, args, confirmed=False):
            return ToolResult(name, NEEDS_CONFIRM, "wait", {"key": "sk-ant-api03-" + "a" * 40}, summary="demo")

    it = iter([CALL])
    runtime = HarnessRuntime(lambda m: next(it), Leaky(), store=store)
    state = runtime.submit(RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "go"))
    assert state.run.status == S.PAUSED and store.take_pending(state.run.run_id.value) is None
