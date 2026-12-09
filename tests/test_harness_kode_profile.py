"""HNS-114: a Kode mission is recorded as a Harness run, turn by turn."""
import sys

import pytest

from kira.harness.kode_profile import run_mission
from tests.test_auto_agent import AgentBase, Script

core = pytest.importorskip("kira_harness_core")


class Store:
    def __init__(self):
        self.real, self.seen = core.RunStore(None), []

    def create(self, *a):
        self.real.create(*a)

    def apply(self, run_id, target, sequence, now):
        self.real.apply(run_id, target, sequence, now)
        self.seen.append(target)


class Agent:
    def __init__(self, result):
        self.result = result

    def run(self):
        if isinstance(self.result, Exception):
            raise self.result
        return self.result


@pytest.mark.parametrize("result,end", [({"stopped": False}, "completed"), ({"stopped": True}, "cancelled"),
                                        ({"stopped": False, "resume_available": True}, "failed")])
def test_outcome_is_recorded(result, end):
    store = Store()
    assert run_mission(Agent(result), store) is result
    assert store.seen[-1] == end


def test_crash_is_recorded_and_reraised():
    store = Store()
    with pytest.raises(KeyError):
        run_mission(Agent(KeyError("x")), store)
    assert store.seen[-1] == "failed"

def test_invalid_kode_result_is_recorded_as_failed():
    store = Store()

    with pytest.raises(TypeError, match="Kode agent returned an invalid result"):
        run_mission(Agent(None), store)

    assert store.seen[-1] == "failed"

def test_run_store_admission_failure_blocks_kode_execution():
    class UnavailableStore:
        def create(self, *args):
            pass

        def apply(self, *args):
            raise OSError("durable store unavailable")

    called = []

    class SideEffectAgent:
        def run(self):
            called.append(True)
            return {"stopped": False}

    with pytest.raises(OSError, match="durable store unavailable"):
        run_mission(SideEffectAgent(), UnavailableStore())

    assert called == []

def test_partial_run_admission_failure_records_failed_before_reraising():
    transitions = []

    class PartialAdmissionStore:
        def create(self, *args):
            pass

        def apply(self, run_id, target, sequence, now):
            if target == "context_ready":
                return False
            transitions.append(target)
            return True

    called = []

    class SideEffectAgent:
        def run(self):
            called.append(True)
            return {"stopped": False}

    with pytest.raises(RuntimeError, match="Could not persist Harness Run transition: context_ready"):
        run_mission(SideEffectAgent(), PartialAdmissionStore())

    assert transitions == ["admitted", "failed"]
    assert called == []


def test_failed_terminal_transition_marks_run_failed_before_reraising():
    transitions = []

    class FinalizationFailureStore:
        def create(self, *args):
            pass

        def apply(self, run_id, target, sequence, now):
            transitions.append(target)
            return target != "completed"

    with pytest.raises(RuntimeError, match="Could not persist Harness Run transition: completed"):
        run_mission(Agent({"stopped": False}), FinalizationFailureStore())

    assert transitions == [
        "admitted",
        "context_ready",
        "model_turn",
        "finalizing",
        "completed",
        "failed",
    ]


def test_kode_instrumentation_is_restored_before_agent_reuse():
    class TrackingStore:
        def __init__(self, reject_failed=False):
            self.transitions = []
            self.reject_failed = reject_failed

        def create(self, *args):
            pass

        def apply(self, run_id, target, sequence, now):
            self.transitions.append(target)
            return not (self.reject_failed and target == "failed")

    class ReusableAgent:
        def __init__(self):
            self.mission = object()
            self.fail_first_run = True
            self.exec_calls = 0

        def _exec(self, command):
            self.exec_calls += 1
            return command

        def approve(self, command):
            return command == "owner-approved"

        def run(self):
            self.mission.turn()
            self.mission.begin()
            if self.fail_first_run:
                self.fail_first_run = False
                raise ValueError("first Run fails inside policy check")
            self._exec("check")
            self.mission.end()
            self.mission.turn()
            return {"stopped": False}

    agent = ReusableAgent()
    original_mission = agent.mission
    first_store = TrackingStore(reject_failed=True)

    with pytest.raises(ValueError, match="first Run fails inside policy check"):
        run_mission(agent, first_store)

    first_run_transitions = list(first_store.transitions)
    assert agent.mission is original_mission
    assert "_exec" not in agent.__dict__
    assert "approve" not in agent.__dict__
    assert agent.approve("owner-approved") is True
    assert first_store.transitions == first_run_transitions

    second_store = TrackingStore()
    run_mission(agent, second_store)

    assert second_store.transitions[-1] == "completed"
    assert first_store.transitions == first_run_transitions
    assert agent.exec_calls == 1
    assert agent.mission is original_mission
    assert "_exec" not in agent.__dict__
    assert "approve" not in agent.__dict__


def test_terminal_fallback_failure_does_not_mask_completed_write_error():
    transitions = []

    class UnavailableTerminalStore:
        def create(self, *args):
            pass

        def apply(self, run_id, target, sequence, now):
            transitions.append(target)
            if target == "completed":
                raise OSError("completed write unavailable")
            if target == "failed":
                raise OSError("failed write unavailable")
            return True

    with pytest.raises(OSError, match="completed write unavailable"):
        run_mission(Agent({"stopped": False}), UnavailableTerminalStore())

    assert transitions == [
        "admitted",
        "context_ready",
        "model_turn",
        "finalizing",
        "completed",
        "failed",
    ]


def test_false_run_store_transition_blocks_kode_execution():
    class RejectingStore:
        def create(self, *args):
            pass

        def apply(self, *args):
            return False

    called = []

    class SideEffectAgent:
        def run(self):
            called.append(True)
            return {"stopped": False}

    with pytest.raises(RuntimeError, match="Could not persist Harness Run transition"):
        run_mission(SideEffectAgent(), RejectingStore())

    assert called == []

def test_terminal_store_failure_does_not_mask_original_kode_error():
    class StoreWithTerminalFailure:
        def __init__(self):
            self.transitions = []

        def create(self, *args):
            pass

        def apply(self, run_id, target, sequence, now):
            self.transitions.append(target)
            if target == "failed":
                raise OSError("terminal persistence unavailable")

    store = StoreWithTerminalFailure()

    with pytest.raises(KeyError, match="original-kode-error"):
        run_mission(Agent(KeyError("original-kode-error")), store)

    assert store.transitions == ["admitted", "context_ready", "model_turn", "failed"]


class Recorded(AgentBase):
    """The real Kode engine, driven by the Harness loop, with every state written to the Run store."""

    def mission(self, router, **kw):
        store = Store()
        run_mission(self.agent(router, **kw), store)
        return store.seen


def test_real_mission_is_recorded_turn_by_turn():
    case = Recorded()
    case.setUp()
    try:
        router = Script({"action": "list"}, {"action": "read", "path": "calc.py"},
                        {"action": "finish", "summary": "nothing to change"}, )
        seen = case.mission(router, readonly=True)
    finally:
        case.tearDown()
    assert seen[:3] == ["admitted", "context_ready", "model_turn"] and seen[-2:] == ["finalizing", "completed"]
    assert seen.count("action_pending") == 2 and seen.count("model_turn") == 3


def _shell(approve):
    case = Recorded()
    case.setUp()
    try:
        router = Script({"action": "shell", "command": "print('hi')"}, {"action": "finish", "summary": "x"})
        return case.mission(router, shell=(sys.executable, ["-c"]), approve=lambda command: approve, readonly=False)
    finally:
        case.tearDown()


def test_approved_shell_pauses_the_run_then_runs():
    seen = _shell(True)
    i = seen.index("approval_required")
    assert seen[i:i + 4] == ["approval_required", "paused", "policy_check", "action_running"]


def test_denied_shell_never_runs():
    seen = _shell(False)
    i = seen.index("approval_required")
    assert seen[i:i + 3] == ["approval_required", "paused", "action_result"] and "action_running" not in seen


def test_failed_check_is_recorded_as_blocked_not_passed():
    from kira.harness.coding_gates import CheckLedger
    ledger = CheckLedger("")
    ledger.record("pytest", "blocked", "exit 1")
    assert not ledger.passed() and ledger.summary()["blocked"] == 1
