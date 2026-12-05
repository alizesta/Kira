import unittest
from types import SimpleNamespace

from kira.harness.background import NEEDS_APPROVAL, BackgroundQueue, Job
from kira.harness.runtime import HarnessRuntime
from kira.tools.registry import NEEDS_CONFIRM, OK, ToolResult

CALL = '<kira_tool>{"tool": "demo", "args": {}}</kira_tool>'


class FakeRegistry:
    def __init__(self, sensitive=False):
        self.sensitive, self.executed = sensitive, 0
        self.access = SimpleNamespace(grant=lambda *a: None)

    def execute(self, name, args, confirmed=False):
        if self.sensitive and not confirmed:
            return ToolResult(name, NEEDS_CONFIRM, "wait", args, summary="demo")
        self.executed += 1
        return ToolResult(name, OK, "done", args)


def make(replies, *, sensitive=False, quiet=False, **kw):
    it = iter(replies)
    runtime = HarnessRuntime(lambda messages: next(it), FakeRegistry(sensitive))
    events = []
    q = BackgroundQueue(runtime, lambda job, state, ev: events.append((job.job_id, ev)),
                        is_quiet=lambda now: quiet, **kw)
    return runtime, q, events


class BackgroundTests(unittest.TestCase):
    def test_add_validation(self):
        _, q, _ = make([], max_queued=1)
        self.assertFalse(q.add(Job("", "kira", "x")))
        self.assertFalse(q.add(Job("a", "kira", "  ")))
        self.assertTrue(q.add(Job("a", "kira", "x")))
        self.assertFalse(q.add(Job("a", "kira", "y")))      # duplicate id
        self.assertFalse(q.add(Job("b", "kira", "y")))      # full

    def test_waits_until_due_then_completes_and_notifies_once(self):
        _, q, events = make(["done"])
        q.add(Job("a", "kira", "report", not_before=100))
        self.assertEqual(q.tick(now=50), [])
        self.assertEqual(q.tick(now=100), ["a"])
        self.assertEqual(events, [("a", "completed")])
        self.assertIsNone(q.active_state)
        q.tick(now=101)
        self.assertEqual(events, [("a", "completed")])
        self.assertTrue(q.add(Job("a", "kira", "again")))   # id is free after completion

    def test_one_run_at_a_time_and_approval_waits_for_owner(self):
        runtime, q, events = make([CALL, "first ok", "second ok"], sensitive=True)
        q.add(Job("a", "kira", "one"))
        q.add(Job("b", "kira", "two"))
        self.assertEqual(q.tick(now=1), ["a"])
        self.assertEqual(events, [("a", NEEDS_APPROVAL)])
        self.assertEqual(q.tick(now=2), [])                 # paused run still owns the single slot
        self.assertEqual(events, [("a", NEEDS_APPROVAL)])   # told once
        runtime.resume(q.active_state, True)                # normal owner approval path
        self.assertEqual(q.tick(now=3), ["b"])
        self.assertEqual([e for e in events if e[0] == "a"], [("a", NEEDS_APPROVAL), ("a", "completed")])
        self.assertEqual(events[-1], ("b", "completed"))

    def test_quiet_hours_defer_start_and_notifications(self):
        _, q, events = make(["ok"], quiet=True)
        q.add(Job("a", "kira", "x"))
        self.assertEqual(q.tick(now=1), [])
        self.assertEqual((q.queued, events), (1, []))
        q._is_quiet = lambda now: False
        self.assertEqual(q.tick(now=2), ["a"])

    def test_cancel_all_stops_active_and_clears_queue(self):
        runtime, q, events = make([CALL], sensitive=True)
        q.add(Job("a", "kira", "one"))
        q.add(Job("b", "kira", "two"))
        q.tick(now=1)
        q.cancel_all()
        self.assertEqual((q.queued, q.active_state), (0, None))
        self.assertIn(("a", "cancelled"), events)

    def test_rejected_admission_is_dropped_and_reported(self):
        runtime, q, events = make([])
        runtime.submit = lambda *a, **k: (_ for _ in ()).throw(ValueError("bad"))
        q.add(Job("a", "kira", "x"))
        q.tick(now=1)
        self.assertEqual(events[0][0], "a")
        self.assertTrue(events[0][1].startswith("rejected"))
        self.assertEqual(q.queued, 0)

    def test_broken_notifier_does_not_stall(self):
        it = iter(["ok"])
        runtime = HarnessRuntime(lambda m: next(it), FakeRegistry())
        q = BackgroundQueue(runtime, lambda *a: 1 / 0, is_quiet=lambda n: False)
        q.add(Job("a", "kira", "x"))
        q.tick(now=1)
        self.assertIsNone(q.active_state)
        self.assertIn("ZeroDivisionError", q.last_notify_error)


if __name__ == "__main__":
    unittest.main()
