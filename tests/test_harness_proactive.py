import unittest

from kira.harness.proactive import COOLDOWN, DISMISS_COOLDOWN, ProactiveAdvisor, Signal


def advisor(kinds=("memory", "schedule", "perception"), quiet=False, **kw):
    return ProactiveAdvisor(lambda: kinds, is_quiet=lambda now: quiet, **kw)


class ProactiveTests(unittest.TestCase):
    def test_no_consent_means_no_suggestions(self):
        a = advisor(kinds=())
        self.assertEqual(a.propose([Signal("memory", "k", "hi")], now=1), [])

    def test_only_consented_kinds(self):
        a = advisor(kinds=("memory",))
        got = a.propose([Signal("memory", "m", "a"), Signal("perception", "p", "b"), Signal("bogus", "x", "c")], now=1)
        self.assertEqual([s.kind for s in got], ["memory"])

    def test_quiet_hours_suppress(self):
        self.assertEqual(advisor(quiet=True).propose([Signal("memory", "k", "hi")], now=1), [])

    def test_schedule_waits_until_due(self):
        a = advisor()
        sig = Signal("schedule", "meet", "meeting soon", due=100)
        self.assertEqual(a.propose([sig], now=50), [])
        self.assertEqual(len(a.propose([sig], now=100)), 1)

    def test_cooldown_and_dismiss(self):
        a = advisor()
        sig = Signal("memory", "k", "hi")
        first = a.propose([sig], now=0)
        self.assertEqual(a.propose([sig], now=COOLDOWN - 1), [])
        self.assertEqual(len(a.propose([sig], now=COOLDOWN)), 1)
        a.dismiss(first[0].sid, now=COOLDOWN)
        a.dismiss("nope")
        self.assertEqual(a.propose([sig], now=COOLDOWN + DISMISS_COOLDOWN - 1), [])
        self.assertEqual(len(a.propose([sig], now=COOLDOWN + DISMISS_COOLDOWN + 1)), 1)

    def test_daily_cap(self):
        a = advisor(max_per_day=2)
        got = a.propose([Signal("memory", f"k{i}", "x") for i in range(4)], now=0)
        self.assertEqual(len(got), 2)
        self.assertEqual(len(a.propose([Signal("memory", "z", "x")], now=86401)), 1)

    def test_text_is_trimmed_and_empty_dropped(self):
        a = advisor()
        got = a.propose([Signal("memory", "a", "  " + "x" * 500), Signal("memory", "b", "   "), Signal("memory", " ", "t")], now=1)
        self.assertEqual(len(got), 1)
        self.assertEqual(len(got[0].text), 200)

    def test_accept_queues_background_job_once(self):
        class Q:
            def __init__(self): self.jobs = []
            def add(self, job): self.jobs.append(job); return True
        a, q = advisor(), Q()
        s = a.propose([Signal("schedule", "k", "report?", action="summarize inbox")], now=1)[0]
        job = a.accept(s.sid, q)
        self.assertEqual((job.text, q.jobs), ("summarize inbox", [job]))
        self.assertIsNone(a.accept(s.sid, q))                # already answered
        self.assertEqual(len(q.jobs), 1)

    def test_accept_without_action_or_unknown_does_nothing(self):
        a = advisor()
        s = a.propose([Signal("memory", "k", "just a thought")], now=1)[0]
        self.assertIsNone(a.accept(s.sid))
        self.assertIsNone(a.accept("missing"))


if __name__ == "__main__":
    unittest.main()
