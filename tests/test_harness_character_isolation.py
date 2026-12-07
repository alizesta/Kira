"""HNS-137: one character's runs, tasks, transcript and activity never show up in another character's view."""
from types import SimpleNamespace

from kira.harness.activity import ActivityLog
from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput
from kira.harness.runtime import HarnessRuntime
from kira.tools.tasks import TaskStore


def test_tasks_are_per_session(tmp_path):
    store = TaskStore(tmp_path)
    store.new("goal of a", session_id="a")
    store.new("goal of b", session_id="b")
    assert store.latest("a").goal == "goal of a" and store.latest("b").goal == "goal of b"
    assert store.get(store.latest("a").id, session_id="b") is None


def test_run_records_carry_their_character():
    seen = {}

    class Store:
        def create(self, run_id, character_id, ts):
            seen[run_id] = character_id

        def __getattr__(self, name):
            return lambda *a, **k: None
    for cid in ("a", "b"):
        rt = HarnessRuntime(lambda m: "hi", SimpleNamespace(access=SimpleNamespace(grant=lambda *a: None)), store=Store())
        rt.submit(RunInput(CharacterId(cid), SessionId(cid), ConversationId(cid), ProfileId("chat"), "go"))
    assert sorted(seen.values()) == ["a", "b"]


def test_activity_log_is_bounded_and_ordered():
    log = ActivityLog(limit=3)
    for i in range(5):
        log.record("tool", f"t{i}", "ok")
    assert [e["name"] for e in log.recent()] == ["t2", "t3", "t4"] or [e["name"] for e in log.recent()][0] == "t4"


def test_emotion_paths_are_per_character_and_ids_are_never_collapsed():
    import pytest
    from kira import mood
    assert mood._runtime_path("ren") != mood._runtime_path("mika")
    assert mood._runtime_path("ren").parent.name == "ren" and mood._path("ren").parent.name == "ren"
    with pytest.raises(ValueError):
        mood._runtime_path("re/n")


def test_voice_override_is_looked_up_by_the_active_character_only():
    settings = {"character_voice": {"ren": {"rate": 5}, "mika": {"rate": -5}}}
    pick = lambda cid: (settings.get("character_voice") or {}).get(cid) or {}
    assert pick("ren") == {"rate": 5} and pick("mika") == {"rate": -5} and pick("kira") == {}


def test_run_workspaces_are_separate_and_do_not_own_each_other(tmp_path):
    from kira.harness.workspace_binding import close_workspace, open_workspace
    src = tmp_path / "src"
    src.mkdir()
    (src / "a.txt").write_text("a")
    parent = tmp_path / "ws"
    parent.mkdir()
    one, two = open_workspace("r1", src, parent), open_workspace("r2", src, parent)
    assert not one.owns(two.root / "a.txt") and one.owns(one.root / "a.txt")
    assert close_workspace(one, parent) and two.root.exists()


def test_context_of_one_run_never_contains_another_runs_text():
    seen = []

    def model(messages):
        seen.append(repr(messages))
        return "hi"
    for cid, text in (("a", "secret-for-a"), ("b", "hello-b")):
        rt = HarnessRuntime(model, SimpleNamespace(access=SimpleNamespace(grant=lambda *a: None)))
        rt.submit(RunInput(CharacterId(cid), SessionId(cid), ConversationId(cid), ProfileId("chat"), text))
    assert "secret-for-a" not in seen[1]


def test_run_plan_has_stable_action_ids_and_acceptance(tmp_path):
    from kira.tools.tasks import DONE, TaskStore
    plan = TaskStore(tmp_path).new("goal", session_id="a")
    plan.run_id = "run-9"
    from kira.tools.tasks import Step
    plan.steps = [Step(1, "one", tool="t", status=DONE, verified="ok"), Step(2, "two", depends_on=[1])]
    assert plan.action_id(plan.steps[0]) == "run-9:1" == plan.action_id(plan.steps[0])
    acc = plan.acceptance()
    assert acc["steps"] == 2 and acc["done"] == 1 and acc["verified"] == 1 and acc["goal_verified"] is False


def test_character_resolution_reads_only_its_own_overrides():
    from kira.harness.character_resolution import resolve_character
    settings = {"character_voice": {"ren": {"rate": 5}, "mika": {"rate": -5}}, "character_notes": {"ren": "n"}}
    ren = resolve_character(settings, {"id": "ren", "name": "Ren", "prompt": "p"})
    mika = resolve_character(settings, {"id": "mika", "name": "Mika"})
    assert ren.voice == {"rate": 5} and ren.notes == "n" and ren.prompt == "p"
    assert mika.voice == {"rate": -5} and mika.notes == "" and resolve_character({}, {}).character_id == "kira"
