"""HNS-090/091: a planned turn is recorded as a Harness run bound to its TaskPlan."""
import pytest

from kira.harness.plan_profile import run_planned_turn, step_executor
from kira.tools.tasks import P_DONE, P_PAUSED, TaskStore, harness_run_scope

core = pytest.importorskip("kira_harness_core")


class Store:
    def __init__(self):
        self.real, self.seen, self.characters = core.RunStore(None), [], []

    def create(self, run_id, character_id, created_at):
        self.characters.append(character_id)
        self.real.create(run_id, character_id, created_at)

    def apply(self, run_id, target, sequence, now):
        self.real.apply(run_id, target, sequence, now)
        self.seen.append(target)


class Agent:
    _turn_session_id = "kira"

    registry = type("R", (), {"access": None})()

    def __init__(self, tmp_path):
        self.tasks, self._turn_plan_ids = TaskStore(tmp_path), {}

    def turn(self, status=None, **result):
        def go():
            if status:
                plan = self.tasks.new("goal", session_id="kira")
                plan.status, plan.updated = status, plan.updated + 1
                self._turn_plan_ids["kira"] = plan.id
            return result
        return go


@pytest.mark.parametrize("status,result,end", [(P_DONE, {}, "completed"), (P_PAUSED, {}, "safe_stop"),
                                               (P_PAUSED, {"stopped": True}, "cancelled"), (None, {}, "completed")])
def test_outcome_and_binding(tmp_path, status, result, end):
    agent, store = Agent(tmp_path), Store()
    run_planned_turn(agent, agent.turn(status, **result), store)
    assert store.seen[-1] == end
    if status:
        reloaded = TaskStore(tmp_path)
        reloaded.load()
        assert reloaded.latest("kira").run_id


def test_crash_is_recorded(tmp_path):
    store = Store()
    with pytest.raises(KeyError):
        run_planned_turn(Agent(tmp_path), lambda: {}["x"], store)
    assert store.seen[-1] == "failed"


def test_new_task_plan_run_id_is_saved_during_the_turn(tmp_path):
    agent, store = Agent(tmp_path), Store()
    observed = {}

    def turn():
        plan = agent.tasks.new("new goal", session_id="kira")
        plan.status = P_PAUSED
        plan.updated += 1
        agent._turn_plan_ids["kira"] = plan.id
        assert agent.tasks.save()

        reloaded = TaskStore(tmp_path)
        reloaded.load()
        saved = reloaded.latest("kira")
        assert saved is not None
        observed["plan_id"] = saved.id
        observed["run_id"] = saved.run_id
        assert saved.run_id
        return {}

    run_planned_turn(agent, turn, store)

    assert observed["plan_id"]
    assert observed["run_id"]
    assert store.seen[-1] == "safe_stop"


def test_latest_plan_fallback_binds_without_mapping_after_clock_change(tmp_path):
    agent, store = Agent(tmp_path), Store()
    observed = {}

    def turn():
        plan = agent.tasks.new("unmapped goal", session_id="kira")
        plan.status = P_PAUSED
        plan.updated = -1e20
        agent._turn_plan_ids.pop("kira", None)
        assert agent.tasks.save()
        observed["run_id"] = plan.run_id
        assert plan.run_id
        return {}

    run_planned_turn(agent, turn, store)

    reloaded = TaskStore(tmp_path)
    reloaded.load()
    saved = reloaded.latest("kira")
    assert saved is not None
    assert saved.run_id == observed["run_id"]
    assert saved.run_id
    assert store.seen[-1] == "safe_stop"


def test_fresh_turn_does_not_rebind_an_existing_paused_plan(tmp_path):
    agent, store = Agent(tmp_path), Store()
    old_plan = agent.tasks.new("older paused goal", session_id="kira")
    old_plan.status = P_PAUSED
    old_plan.run_id = "previous-run"
    old_plan.updated = -1e20
    assert agent.tasks.save()
    agent._turn_plan_ids.pop("kira", None)

    def turn():
        reloaded = TaskStore(tmp_path)
        reloaded.load()
        saved = reloaded.latest("kira")
        assert saved is not None
        assert saved.run_id == "previous-run"
        return {}

    run_planned_turn(agent, turn, store, resume_plan=False)

    reloaded = TaskStore(tmp_path)
    reloaded.load()
    saved = reloaded.latest("kira")
    assert saved is not None
    assert saved.run_id == "previous-run"
    assert store.seen[-1] == "completed"


def test_task_plan_is_bound_before_a_resumed_turn_starts(tmp_path):
    agent, store = Agent(tmp_path), Store()
    plan = agent.tasks.new("resume goal", session_id="kira")
    plan.status = P_PAUSED
    plan.updated += 1
    assert agent.tasks.save()
    observed = {}

    def turn():
        reloaded = TaskStore(tmp_path)
        reloaded.load()
        saved = reloaded.latest("kira")
        assert saved is not None
        observed["run_id_before_turn"] = saved.run_id
        assert saved.run_id
        return {}

    run_planned_turn(agent, turn, store, resume_plan=True)

    assert observed["run_id_before_turn"] == plan.run_id
    assert store.seen[-1] == "safe_stop"


def test_task_plan_run_binding_survives_a_mid_turn_failure(tmp_path):
    agent, store = Agent(tmp_path), Store()
    observed = {}

    def turn():
        plan = agent.tasks.new("crash-safe goal", session_id="kira")
        plan.status = P_PAUSED
        plan.updated += 1
        agent._turn_plan_ids["kira"] = plan.id
        assert agent.tasks.save()
        observed["run_id"] = plan.run_id
        raise RuntimeError("failure after durable plan save")

    with pytest.raises(RuntimeError, match="failure after durable plan save"):
        run_planned_turn(agent, turn, store)

    reloaded = TaskStore(tmp_path)
    reloaded.load()
    saved = reloaded.latest("kira")
    assert saved is not None
    assert saved.run_id == observed["run_id"]
    assert saved.run_id
    assert store.seen[-1] == "failed"

def test_task_run_scope_only_binds_the_matching_character(tmp_path):
    tasks = TaskStore(tmp_path)

    with harness_run_scope("run-kira", "kira"):
        kira = tasks.new("Kira plan", session_id="kira")
        ren = tasks.new("Ren plan", session_id="ren")

    assert kira.run_id == "run-kira"
    assert ren.run_id == ""


def test_task_run_scope_is_restored_after_an_exception(tmp_path):
    tasks = TaskStore(tmp_path)

    with pytest.raises(RuntimeError, match="interrupt scoped turn"):
        with harness_run_scope("run-mika", "mika"):
            scoped = tasks.new("Mika plan", session_id="mika")
            assert scoped.run_id == "run-mika"
            raise RuntimeError("interrupt scoped turn")

    outside = tasks.new("outside plan", session_id="mika")
    assert outside.run_id == ""


def test_invalid_turn_result_is_recorded_as_failed(tmp_path):
    store = Store()

    with pytest.raises(TypeError, match="planned turn returned an invalid result"):
        run_planned_turn(Agent(tmp_path), lambda: None, store)

    assert store.seen[-1] == "failed"

def test_task_plan_binding_save_failure_marks_run_failed(tmp_path):
    agent, store = Agent(tmp_path), Store()
    plan = agent.tasks.new("goal", session_id="kira")
    plan.status = P_DONE
    plan.updated = float("inf")
    agent._turn_plan_ids["kira"] = plan.id
    agent.tasks.save = lambda: False

    previous_run_id = plan.run_id
    with pytest.raises(RuntimeError, match="Could not persist planned TaskPlan binding"):
        run_planned_turn(agent, lambda: {}, store)

    assert plan.run_id == previous_run_id
    assert store.seen[-1] == "failed"

def test_failed_terminal_transition_marks_plan_run_failed_before_reraising(tmp_path):
    transitions = []

    class FinalizationFailureStore:
        def create(self, *args):
            pass

        def apply(self, run_id, target, sequence, now):
            transitions.append(target)
            if target == "completed":
                raise OSError("completed write unavailable")
            return True

    with pytest.raises(RuntimeError, match="Could not persist planned Run transition: completed"):
        run_planned_turn(Agent(tmp_path), lambda: {}, FinalizationFailureStore())

    assert transitions == [
        "admitted",
        "context_ready",
        "model_turn",
        "finalizing",
        "completed",
        "failed",
    ]


def test_terminal_fallback_failure_does_not_mask_completed_plan_write_error(tmp_path):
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

    with pytest.raises(RuntimeError, match="Could not persist planned Run transition: completed"):
        run_planned_turn(Agent(tmp_path), lambda: {}, UnavailableTerminalStore())

    assert transitions == [
        "admitted",
        "context_ready",
        "model_turn",
        "finalizing",
        "completed",
        "failed",
    ]


def test_terminal_store_failure_does_not_mask_original_plan_error(tmp_path):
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

    with pytest.raises(KeyError):
        run_planned_turn(Agent(tmp_path), lambda: {}["original-failure"], store)

    assert store.transitions == ["admitted", "context_ready", "model_turn", "failed"]


def test_run_store_failure_blocks_the_planned_turn(tmp_path):
    class UnavailableStore:
        def create(self, *args):
            self.created = True

        def apply(self, *args):
            raise OSError("durable store unavailable")

    called = []
    with pytest.raises(RuntimeError, match="Could not persist planned Run transition"):
        run_planned_turn(Agent(tmp_path), lambda: called.append(True) or {}, UnavailableStore())

    assert called == []

def test_false_run_store_transition_blocks_the_planned_turn(tmp_path):
    class RejectingStore:
        def create(self, *args):
            pass

        def apply(self, *args):
            return False

    called = []
    with pytest.raises(RuntimeError, match="Could not persist planned Run transition"):
        run_planned_turn(Agent(tmp_path), lambda: called.append(True) or {}, RejectingStore())

    assert called == []

@pytest.mark.parametrize("character_id", ["ren", "mika"])
def test_planned_run_inherits_the_active_character_scope(tmp_path, character_id):
    agent, store = Agent(tmp_path), Store()
    agent._turn_session_id = character_id

    run_planned_turn(agent, lambda: {}, store)

    assert store.characters == [character_id]


def test_explicit_planned_run_character_override_is_preserved(tmp_path):
    agent, store = Agent(tmp_path), Store()
    agent._turn_session_id = "mika"

    run_planned_turn(agent, lambda: {}, store, character_id="kira")

    assert store.characters == ["kira"]


def test_steps_go_through_the_run_dispatcher_only_inside_a_run(tmp_path):
    agent, seen = Agent(tmp_path), []
    run_planned_turn(agent, lambda: seen.append(step_executor(agent.registry)) or {}, Store())
    assert type(seen[0]).__name__ == "Dispatcher"
    assert step_executor(agent.registry) is agent.registry


def test_an_approved_action_is_not_reported_done_when_the_disk_disagrees(tmp_path):
    from kira.harness.plan_profile import verified_executor
    from kira.tools.registry import OK, ToolResult

    class Registry:
        access = None

        def execute(self, name, args, confirmed=False):
            return ToolResult(name, OK, "done", args)

    class Policy:
        def check(self, value, must_exist=False):
            return value

    still_there = tmp_path / "a.txt"
    still_there.write_text("x")
    result = verified_executor(Registry(), Policy()).execute("delete_file", {"path": str(still_there)}, confirmed=True)
    assert not result.ok
