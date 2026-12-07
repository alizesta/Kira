"""HNS-036: the owner-keyed approval record must not erase the Run's ticket and checkpoint."""
import json

from kira.harness.store import RunStorePending

PAUSED_PATH = ["admitted", "context_ready", "model_turn", "action_pending", "policy_check", "approval_required", "paused"]


def _paused_store():
    store = RunStorePending(None)                          # in-memory Rust RunStore
    store.runs.create("r1", "kira", 1)
    sequence = 0
    for status in PAUSED_PATH:
        sequence = store.runs.apply("r1", status, sequence, 2)
    return store


def test_owner_record_keeps_the_runtime_ticket_and_checkpoint():
    store = _paused_store()
    store.runs.save_pending("r1", json.dumps({"tool": "t", "args": {}, "ticket": "x", "checkpoint": {"v": 1}}))
    store.save("kira", {"tool": "t", "args": {}, "summary": "s", "created": 1.0}, "r1")
    loaded = store.load()["kira"]
    assert loaded["ticket"] == "x" and loaded["checkpoint"] == {"v": 1}
    assert loaded["owner"] == "kira" and loaded["summary"] == "s"
    assert store.run_id_of("kira") == "r1"


def test_forget_consumes_the_approval_once():
    store = _paused_store()
    store.save("kira", {"tool": "t", "args": {}, "summary": "s", "created": 1.0}, "r1")
    store.forget("kira")
    assert store.runs.pending_all() == [] and store.run_id_of("kira") is None
