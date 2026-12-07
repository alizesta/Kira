"""HNS-036: a Run paused for approval is rebuilt from its checkpoint after a restart, and fails closed otherwise."""
import json
import time

import pytest

from kira.harness import runtime as rt
from kira.harness.contracts.run import RunStatus as S


class _Store:
    """Just enough of kira_harness_core.RunStore: one run, one pending payload."""

    def __init__(self, status="paused", sequence=7, payload=None):
        self.status, self.sequence, self.payload, self.applied = status, sequence, payload, []

    def pending_all(self):
        return [("r1", self.payload)] if self.payload else []

    def get(self, run_id):
        return (self.status, self.sequence)

    def take_pending(self, run_id):
        payload, self.payload = self.payload, None
        return payload

    def apply(self, run_id, to, expected, now):
        self.applied.append(to)
        self.sequence = expected + 1
        return self.sequence

    def save_pending(self, run_id, text):
        self.payload = text


def _payload(**override):
    args, expires, nonce = {"path": "C:/x.txt"}, int(time.time()) + 600, "n1"
    record = {"tool": "delete_file", "args": args, "summary": "delete", "expires": expires, "nonce": nonce,
              "ticket": rt._ticket("r1", "delete_file", args, expires, nonce),
              "checkpoint": {"v": 1, "character": "kira", "session": "s1", "conversation": "c1", "profile": "chat",
                             "text": "delete it", "active_used": 12.5,
                             "messages": [{"role": "user", "content": "delete it"},
                                          {"role": "assistant", "content": "ok"}]}}
    record.update(override)
    return json.dumps(record)


def _runtime(store):
    return rt.HarnessRuntime(lambda messages: "done", registry=object(), store=store)


def test_restore_rebuilds_paused_run_without_executing():
    store = _Store(payload=_payload())
    state = _runtime(store).restore("r1")
    assert state is not None and state.restored
    assert state.run.status == S.PAUSED and state.run.sequence == 7
    assert state.run.input.character_id.value == "kira"
    assert state.pending["tool"] == "delete_file" and state.active_used == 12.5
    assert len(state.messages) == 2 and store.applied == []


def test_restored_run_resumes_the_same_run_once():
    store = _Store(payload=_payload())
    runtime = _runtime(store)
    state, twin = runtime.restore("r1"), runtime.restore("r1")
    runtime.resume(state, approved=False)                # denied: nothing executes, the model then finishes the Run
    assert state.run.status == S.COMPLETED and store.applied[0] == "action_result"
    with pytest.raises(ValueError):                      # a second copy cannot answer the same approval again
        runtime.resume(twin, approved=False)


@pytest.mark.parametrize("store", [
    _Store(payload=None),                                                     # no ticket
    _Store(status="recovery_required", payload=_payload()),                   # run is not paused
    _Store(payload=_payload(ticket="0" * 64)),                                # ticket does not match (tampered or other policy)
    _Store(payload=_payload(args={"path": "C:/other.txt"})),                  # arguments changed after approval was requested
    _Store(payload=json.dumps({k: v for k, v in json.loads(_payload()).items() if k != "checkpoint"})),   # ticket without checkpoint
    _Store(payload="not json"),
])
def test_restore_fails_closed(store):
    assert _runtime(store).restore("r1") is None


def test_checkpoint_is_saved_with_the_pending_approval():
    store = _Store()
    runtime = _runtime(store)
    state = rt.RunState(rt.Run(rt.RunId("r1"), _runtime(store).restore.__self__ and __import__(
        "kira.harness.contracts.run", fromlist=["RunInput"]).RunInput(
        rt.CharacterId("kira"), rt.SessionId("s1"), rt.ConversationId("c1"), rt.ProfileId("chat"), "hi")),
        [{"role": "user", "content": "hi"}])
    state.pending = {"tool": "t", "args": {}, "summary": "s", "expires": 1, "nonce": "n", "ticket": "x"}
    state.active_start = time.monotonic()
    runtime._save_pending(state)
    saved = json.loads(store.payload)
    assert saved["checkpoint"]["messages"] == [{"role": "user", "content": "hi"}]
    assert saved["checkpoint"]["character"] == "kira"


def test_secret_in_checkpoint_is_never_written():
    store = _Store()
    runtime = _runtime(store)
    from kira.harness.contracts.run import RunInput
    run_input = RunInput(rt.CharacterId("kira"), rt.SessionId("s1"), rt.ConversationId("c1"), rt.ProfileId("chat"), "hi")
    state = rt.RunState(rt.Run(rt.RunId("r1"), run_input), [{"role": "user", "content": "api_key=sk-abcdefghijklmnopqrstuvwxyz123456"}])
    state.pending = {"tool": "t", "args": {}, "summary": "s", "expires": 1, "nonce": "n", "ticket": "x"}
    state.active_start = time.monotonic()
    runtime._save_pending(state)
    assert store.payload is None or "checkpoint" not in json.loads(store.payload)
