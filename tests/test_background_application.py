import unittest
from types import SimpleNamespace

from kira.app.background_application import CONSENT_KEY, ENABLED_KEY, BackgroundApplicationService
from kira.harness.proactive import Signal
from kira.harness.runtime import HarnessRuntime
from kira.tools.registry import OK, ToolResult


class Reg:
    access = SimpleNamespace(grant=lambda *a: None)

    def execute(self, name, args, confirmed=False):
        return ToolResult(name, OK, "ok", args)


def make(settings, sources=(), replies=("done",), quiet=False):
    built, events, it = [], [], iter(replies)

    def factory():
        built.append(1)
        return HarnessRuntime(lambda m: next(it), Reg())

    svc = BackgroundApplicationService(lambda: settings, factory, lambda j, s, e: events.append((j.job_id, e)),
                                       signal_sources=sources, is_quiet=lambda now: quiet)
    return svc, built, events


class BackgroundApplicationTests(unittest.TestCase):
    def test_disabled_by_default_and_for_corrupt_values(self):
        for settings in ({}, {ENABLED_KEY: "true"}, {ENABLED_KEY: 1}):
            svc, built, _ = make(settings, sources=[lambda now: [Signal("memory", "k", "x")]])
            self.assertFalse(svc.schedule("job"))
            self.assertEqual(svc.pulse(now=1), [])
            self.assertFalse(svc.accept("s1"))
            self.assertEqual(built, [])

    def test_runtime_is_built_only_when_a_job_starts(self):
        svc, built, events = make({ENABLED_KEY: True})
        svc.pulse(now=1)
        self.assertEqual(built, [])
        self.assertTrue(svc.schedule("report", job_id="a"))
        svc.pulse(now=2)
        self.assertEqual((built, events), ([1], [("a", "completed")]))

    def test_signals_need_consent_and_accept_runs_the_action(self):
        src = lambda now: [Signal("schedule", "k", "summarise?", action="summarise inbox"), Signal("memory", "m", "hi")]
        svc, _, events = make({ENABLED_KEY: True, CONSENT_KEY: ["schedule", "bogus"]}, sources=[src])
        got = svc.pulse(now=1)
        self.assertEqual([s.kind for s in got], ["schedule"])
        self.assertTrue(svc.accept(got[0].sid))
        svc.pulse(now=2)
        self.assertEqual(events, [(f"proactive:{got[0].sid}", "completed")])

    def test_consent_must_be_a_list(self):
        svc, _, _ = make({ENABLED_KEY: True, CONSENT_KEY: "memory"}, sources=[lambda n: [Signal("memory", "k", "x")]])
        self.assertEqual(svc.pulse(now=1), [])

    def test_failing_source_does_not_break_the_beat(self):
        def boom(now): raise RuntimeError("x")
        svc, _, _ = make({ENABLED_KEY: True, CONSENT_KEY: ["memory"]},
                         sources=[boom, lambda n: [Signal("memory", "k", "x")]])
        self.assertEqual(len(svc.pulse(now=1)), 1)

    def test_quiet_hours_hold_everything(self):
        svc, built, _ = make({ENABLED_KEY: True, CONSENT_KEY: ["memory"]}, quiet=True,
                             sources=[lambda n: [Signal("memory", "k", "x")]])
        svc.schedule("job")
        self.assertEqual(svc.pulse(now=1), [])
        self.assertEqual((built, svc.queue.queued), ([], 1))

    def test_stop_all_clears_queue(self):
        svc, _, _ = make({ENABLED_KEY: True})
        svc.schedule("a")
        svc.schedule("b")
        svc.stop_all()
        self.assertEqual(svc.queue.queued, 0)

    def test_dismiss_silences_the_signal(self):
        src = lambda now: [Signal("memory", "k", "hi")]
        svc, _, _ = make({ENABLED_KEY: True, CONSENT_KEY: ["memory"]}, sources=[src])
        first = svc.pulse(now=0)
        svc.dismiss(first[0].sid)
        self.assertEqual(svc.pulse(now=7200), [])


if __name__ == "__main__":
    unittest.main()
