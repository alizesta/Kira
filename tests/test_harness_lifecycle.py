import unittest

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, RunId, SessionId
from kira.harness.contracts.run import Run, RunInput, RunStatus as S
from kira.harness.lifecycle.state_machine import IllegalTransition, transition


def new_run():
    return Run(RunId.new(), RunInput(CharacterId("kira"), SessionId("s"), ConversationId("c"), ProfileId("chat"), "hi"))


class LifecycleTests(unittest.TestCase):
    def test_happy_path_and_single_terminal(self):
        run = new_run()
        for target in (S.ADMITTED, S.CONTEXT_READY, S.MODEL_TURN, S.FINALIZING, S.COMPLETED):
            run = transition(run, target, run.sequence)
        with self.assertRaises(IllegalTransition):
            transition(run, S.FAILED, run.sequence)

    def test_illegal_and_stale(self):
        run = new_run()
        with self.assertRaises(IllegalTransition):
            transition(run, S.ACTION_RUNNING, 0)
        with self.assertRaises(IllegalTransition):
            transition(run, S.ADMITTED, 5)
        self.assertEqual(transition(run, S.CANCELLED, 0).status, S.CANCELLED)

    def test_invalid_identity(self):
        with self.assertRaises(ValueError):
            CharacterId("a b")


if __name__ == "__main__":
    unittest.main()
