"""HNS-177: bounded activity view of what Kira did."""
from kira.harness.activity import ActivityLog


def test_bounded_and_ordered():
    log = ActivityLog(limit=3)
    for i in range(5):
        log.record("tool", f"t{i}", "success")
    assert [x["name"] for x in log.recent()] == ["t2", "t3", "t4"]
    assert [x["name"] for x in log.recent(1)] == ["t4"]
