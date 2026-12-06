"""Restored Harness approvals must never execute without their original in-memory Run."""
from contextlib import nullcontext

from kira.tools.agent import Pending, ToolAgent


class _Store:
    def __init__(self):
        self.forgotten = []

    def forget(self, owner):
        self.forgotten.append(owner)


def test_restored_confirmation_is_rejected_without_executing_tool():
    agent = ToolAgent.__new__(ToolAgent)
    store = _Store()
    pending = Pending(
        "delete_file",
        {"path": "C:/important.txt"},
        "Delete important file?",
        session_id="character-session",
        restored=True,
    )
    agent._pending_by_session = {"character-session": pending}
    agent._pending_new_sessions = {"character-session"}
    agent._harness_paused = {}
    agent._harness_store = store
    agent._use_session = lambda _owner: nullcontext()

    result = agent._resolve_confirmation_reply("بله", "character-session")

    assert "submit the request again" in result
    assert "nothing was executed" in result
    assert store.forgotten == ["character-session"]
    assert "character-session" not in agent._pending_by_session
    assert "character-session" not in agent._pending_new_sessions
