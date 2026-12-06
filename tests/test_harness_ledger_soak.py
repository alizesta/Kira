import threading
import time

import pytest

from kira.harness.ledger import IdempotencyLedger, RunMetrics, WriterLease, artifact_ref


def test_once_lease_ref_metrics():
    l, calls = IdempotencyLedger(), []
    k = l.key("r", "a", {"x": 1})
    assert l.run_once(k, lambda: calls.append(1) or "v") == ("v", False)
    assert l.run_once(k, lambda: calls.append(1) or "w") == ("v", True) and len(calls) == 1
    now = [0]
    w = WriterLease(10, lambda: now[0])
    assert w.acquire("a") and not w.acquire("b")
    now[0] = 11
    assert w.acquire("b")
    assert artifact_ref(b"x").startswith("sha256:")
    m = RunMetrics(); m.record("COMPLETED"); m.record("FAILED")
    assert m.failure_rate() == 0.5


def test_soak_many_runs_stay_bounded():
    core = pytest.importorskip("kira_harness_core")
    store = core.RunStore(":memory:") if False else None
    done, errs = [], []

    def work():
        try:
            g = core.RepeatGuard()
            for i in range(2000):
                k = f"k{i % 7}"
                g.allows(k)
                g.record_failure(k, False)
            done.append(1)
        except Exception as e:                       # noqa: BLE001
            errs.append(e)

    t0 = time.time()
    ts = [threading.Thread(target=work) for _ in range(8)]
    [t.start() for t in ts]; [t.join() for t in ts]
    assert not errs and len(done) == 8 and time.time() - t0 < 20
