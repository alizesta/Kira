from __future__ import annotations

import unittest

try:
    import kira_harness_core
except ImportError:
    kira_harness_core = None


@unittest.skipIf(kira_harness_core is None, "build kira-harness-core with --features python-extension")
class HarnessEnginePyO3IntegrationTests(unittest.TestCase):
    class PlainModel:
        def turn(self, _messages):
            return {"text": "hello from Rust Run", "calls": [], "errors": [], "native": False}

    class ConfirmationModel:
        def turn(self, _messages):
            return {
                "text": "",
                "calls": [{"tool": "delete_file", "args_json": '{"path":"x.txt"}'}],
                "errors": [],
                "native": False,
            }

    class Actions:
        def __init__(self):
            self.executed = []

        def execute(self, tool, args_json, confirmed=False):
            self.executed.append((tool, args_json, confirmed))
            if not confirmed:
                return {
                    "status": "needs_confirmation",
                    "ok": False,
                    "text": "Delete x.txt?",
                    "summary": "Delete x.txt?",
                }
            return {"status": "ok", "ok": True, "text": "deleted", "summary": ""}

        def capability(self, tool):
            return "contract:" + tool

        def redact(self, text):
            return text

        def direct_result_output(self, _tool, _args_json, _status, _text):
            return None

        def final_result_output(self, _tool, _args_json, _status, _text):
            return "✅ deleted"

    def _engine(self, policy="policy-v1"):
        store = kira_harness_core.RunStore(None)
        return kira_harness_core.HarnessEngine(store, policy)

    def test_pre_cancelled_engine_does_not_invoke_the_model(self):
        engine = self._engine()

        class MustNotRunModel:
            def turn(self, _messages):
                raise AssertionError("a pre-cancelled Run must not invoke the provider")

        engine.cancel()
        state = engine.submit(
            MustNotRunModel(),
            self.Actions(),
            "run-pyo3-pre-cancelled",
            "kira",
            "cancelled before submit",
            "session-pre-cancel",
            "conversation-pre-cancel",
            "chat",
            max_turns=3,
            max_active_seconds=30,
        )

        self.assertEqual(state["status"], "cancelled")
        self.assertEqual(state["output"], "")

    def test_submit_runs_the_single_rust_loop_and_exposes_a_snapshot(self):
        engine = self._engine()
        state = engine.submit(
            self.PlainModel(),
            self.Actions(),
            "run-pyo3-plain",
            "kira",
            "hello",
            "session-1",
            "conversation-1",
            "chat",
            max_turns=3,
            max_active_seconds=30,
        )

        self.assertEqual(state["status"], "completed")
        self.assertEqual(state["output"], "hello from Rust Run")
        self.assertEqual(state["sequence"], 5)
        self.assertEqual([status for _, status in state["events"]], [
            "admitted", "context_ready", "model_turn", "finalizing", "completed"
        ])

    def test_verifier_exception_fails_closed_instead_of_being_treated_as_absent(self):
        engine = self._engine()

        class ToolThenAnswer:
            def __init__(self):
                self.turns = 0
                self.seen = []

            def turn(self, messages):
                self.turns += 1
                if self.turns == 1:
                    return {
                        "text": "",
                        "calls": [{"tool": "write_file", "args_json": '{"path":"x.txt"}'}],
                        "errors": [],
                        "native": False,
                    }
                self.seen = list(messages)
                return {"text": "The check failed; I will not claim success.", "calls": [], "errors": [], "native": False}

        class BrokenVerifierActions(self.Actions):
            def execute(self, tool, args_json, confirmed=False):
                self.executed.append((tool, args_json, confirmed))
                return {"status": "ok", "ok": True, "text": "written", "summary": ""}

            def verify(self, _tool, _args_json, _text):
                raise RuntimeError("verification service failed")

        model = ToolThenAnswer()
        actions = BrokenVerifierActions()
        state = engine.submit(
            model, actions, "run-pyo3-verifier-error", "kira", "write x.txt",
            "session-verifier-error", "conversation-verifier-error", "chat",
            max_turns=3, max_active_seconds=30,
        )
        self.assertEqual(state["status"], "completed")
        self.assertTrue(any("[result write_file error]" in item["content"] for item in model.seen))
        self.assertTrue(any("could not be verified" in item["content"] for item in model.seen))

    def test_failed_capability_verifier_is_fed_back_as_an_error(self):
        engine = self._engine()

        class ToolThenAnswer:
            def __init__(self):
                self.turns = 0
                self.seen = []

            def turn(self, messages):
                self.turns += 1
                if self.turns == 1:
                    return {
                        "text": "",
                        "calls": [{"tool": "write_file", "args_json": '{"path":"x.txt"}'}],
                        "errors": [],
                        "native": False,
                    }
                self.seen = list(messages)
                return {"text": "The verification failed; I will not claim success.", "calls": [], "errors": [], "native": False}

        class VerifyingActions(self.Actions):
            def execute(self, tool, args_json, confirmed=False):
                self.executed.append((tool, args_json, confirmed))
                return {"status": "ok", "ok": True, "text": "written", "summary": ""}

            def verify(self, tool, args_json, text):
                self.assertion = (tool, args_json, text)
                return False

        model = ToolThenAnswer()
        actions = VerifyingActions()
        state = engine.submit(
            model,
            actions,
            "run-pyo3-verifier",
            "kira",
            "write x.txt",
            "session-verifier",
            "conversation-verifier",
            "chat",
            max_turns=3,
            max_active_seconds=30,
        )

        self.assertEqual(state["status"], "completed")
        self.assertEqual(actions.executed, [("write_file", '{"path":"x.txt"}', False)])
        self.assertEqual(actions.assertion, ("write_file", '{"path":"x.txt"}', "written"))
        self.assertTrue(any("[result write_file error]" in item["content"] for item in model.seen))
        self.assertTrue(any("could not be verified" in item["content"] for item in model.seen))

    def test_approval_resume_executes_once_and_completes(self):
        engine = self._engine()
        model = self.ConfirmationModel()
        actions = self.Actions()
        paused = engine.submit(
            model,
            actions,
            "run-pyo3-approval",
            "kira",
            "delete x.txt",
            "session-2",
            "conversation-2",
            "chat",
            max_turns=3,
            max_active_seconds=30,
        )
        self.assertEqual(paused["status"], "paused")
        self.assertIsNotNone(paused["pending"])
        self.assertEqual(actions.executed, [("delete_file", '{"path":"x.txt"}', False)])
        with self.assertRaisesRegex(RuntimeError, "already owns a Run"):
            engine.restore("run-pyo3-approval", 3, 30)

        completed = engine.resume(model, actions, True, True)

        self.assertEqual(completed["status"], "completed")
        self.assertEqual(completed["output"], "✅ deleted")
        self.assertEqual(actions.executed, [
            ("delete_file", '{"path":"x.txt"}', False),
            ("delete_file", '{"path":"x.txt"}', True),
        ])
        self.assertIsNone(completed["pending"])

    def test_cancel_from_an_active_model_callback_is_nonblocking(self):
        engine = self._engine()

        class SelfCancellingModel:
            def turn(self, _messages):
                # Called while the Rust Engine owns its internal Run mutex.
                engine.cancel()
                return {"text": "must not complete", "calls": [], "errors": [], "native": False}

        state = engine.submit(
            SelfCancellingModel(),
            self.Actions(),
            "run-pyo3-callback-cancel",
            "kira",
            "cancel this run",
            "session-4",
            "conversation-4",
            "chat",
            max_turns=3,
            max_active_seconds=30,
        )

        self.assertEqual(state["status"], "cancelled")
        self.assertEqual(state["output"], "")

    def test_cancel_clears_a_paused_approval_without_resume(self):
        engine = self._engine()
        model = self.ConfirmationModel()
        actions = self.Actions()
        paused = engine.submit(
            model,
            actions,
            "run-pyo3-cancel",
            "kira",
            "delete x.txt",
            "session-3",
            "conversation-3",
            "chat",
            max_turns=3,
            max_active_seconds=30,
        )
        self.assertEqual(paused["status"], "paused")

        engine.cancel()
        cancelled = engine.snapshot_current()

        self.assertEqual(cancelled["status"], "cancelled")
        self.assertIsNone(cancelled["pending"])
        self.assertEqual(len(actions.executed), 1)


if __name__ == "__main__":
    unittest.main()
