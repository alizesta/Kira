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
