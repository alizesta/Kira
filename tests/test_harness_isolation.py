"""HNS-137 (approvals): one character's waiting approval is never visible to or removed by another."""
import pytest

from kira.harness.store import PendingStore, RunStorePending

pytest.importorskip("kira_harness_core")


@pytest.mark.parametrize("kind", [PendingStore, RunStorePending])
def test_pending_approvals_stay_with_their_owner(tmp_path, kind):
    store = kind(tmp_path)
    ids = {}
    for owner in ("kira", "ren"):
        if kind is RunStorePending:
            ids[owner] = f"run-{owner}"
            store.runs.create(ids[owner], owner, 1)
        store.save(owner, {"tool": owner, "args": {}}, ids.get(owner))
    store.forget("ren")
    left = store.load()
    assert list(left) == ["kira"] and left["kira"]["tool"] == "kira"
