"""HNS-114: a Kode mission is recorded as a Harness run."""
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
