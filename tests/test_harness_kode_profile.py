"""HNS-114: a Kode mission is recorded as a Harness run, turn by turn."""
import pytest

from kira.harness.kode_profile import run_mission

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


class Engine:
    """Mimics the Kode loop: ask the model, run the action it names, repeat; "finish" ends the mission."""

    def __init__(self, script, approve=True):
        self.script, self.approve = script, (lambda command: approve)

    def _ask_model(self, messages, role="surface"):
        return "{}"

    def _exec(self, cmd):
        return 0, ""

    def tool_read(self, a):
        return "ok"

    def tool_write(self, a):
        raise ValueError("boom")

    def tool_shell(self, a):
        if not self.approve("dir"):
            raise ValueError("denied")
        self._exec(["dir"])
        return "done"

    def tool_git(self, a):
        return self.tool_diff(a)

    def tool_diff(self, a):
        return "diff"

    def run(self):
        for name in self.script:
            self._ask_model([])
            if name == "finish":
                return {"stopped": False}
            if name == "bad":                                   # a reply that is not an action
                continue
            try:
                getattr(self, f"tool_{name}")({})
            except ValueError:
                pass                                            # the engine feeds the error back to the model
        return {"stopped": False, "resume_available": True}


def seen(engine):
    store = Store()
    run_mission(engine, store)
    return store.seen


ACTION = ["action_pending", "policy_check", "action_running", "action_result"]


def test_turns_and_actions_move_the_run():
    assert seen(Engine(["read", "finish"])) == [
        "admitted", "context_ready", "model_turn", *ACTION, "model_turn", "finalizing", "completed"]


def test_approval_pauses_the_run_until_answered():
    assert seen(Engine(["shell", "finish"], approve=True)) == [
        "admitted", "context_ready", "model_turn", "action_pending", "policy_check", "approval_required", "paused",
        "policy_check", "action_running", "action_result", "model_turn", "finalizing", "completed"]


def test_denied_approval_ends_the_action_without_running():
    states = seen(Engine(["shell", "finish"], approve=False))
    assert states[3:9] == ["action_pending", "policy_check", "approval_required", "paused", "action_result", "model_turn"]
    assert "action_running" not in states


def test_failed_action_still_completes_its_cycle():
    assert seen(Engine(["write", "finish"]))[3:7] == ACTION


def test_nested_tool_is_one_action():
    assert seen(Engine(["git", "finish"])).count("action_pending") == 1


def test_bad_reply_stays_in_the_same_model_turn():
    assert seen(Engine(["bad", "bad", "finish"])).count("model_turn") == 1


def test_unfinished_mission_fails():
    assert seen(Engine(["read"]))[-1] == "failed"
