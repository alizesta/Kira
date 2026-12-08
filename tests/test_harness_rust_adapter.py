import unittest
from types import SimpleNamespace

from kira.harness.adapters_chat import _Capabilities, _RustActionPort, _RustModelPort
from kira.tools.registry import OK, ToolResult


class _Gateway:
    def __init__(self, *, text="", native=None):
        self.text = text
        self.native = native
        self.native_calls = 0
        self.text_calls = 0

    def native_turn(self, messages):
        self.native_calls += 1
        return self.native

    def __call__(self, messages):
        self.text_calls += 1
        return self.text


class _Agent:
    def __init__(self):
        self._turn_session_id = "kira"
        self.result = ToolResult("get_datetime", OK, "الان ساعت ۱۰ است", {})
        self.registry = SimpleNamespace(
            access=SimpleNamespace(tainted=False, mark_tainted=lambda: None),
            get=lambda name: SimpleNamespace(
                categories=("time",), description="Read the current local date and time",
                level=1, params=(),
            ),
            execute=lambda name, args, confirmed=False: self.result,
        )
        self._execute_guarded = lambda name, args: self.result


class RustPortAdapterTests(unittest.TestCase):
    def test_text_gateway_is_decoded_to_the_rust_model_port_shape(self):
        gateway = _Gateway(
            text='<kira_tool>{"tool":"read_file","args":{"path":"notes.txt"}}</kira_tool>'
        )
        payload = _RustModelPort(gateway).turn([{"role": "user", "content": "read"}])

        self.assertFalse(payload["native"])
        self.assertEqual(payload["errors"], [])
        self.assertEqual(payload["text"], gateway.text)
        self.assertEqual(payload["calls"], [{
            "tool": "read_file",
            "args_json": '{"path":"notes.txt"}',
        }])
        self.assertEqual((gateway.native_calls, gateway.text_calls), (1, 1))

    def test_native_gateway_uses_native_calls_without_text_reparsing(self):
        gateway = _Gateway(native={
            "text": "",
            "tool_calls": [{"tool": "get_datetime", "args": {}}],
        })
        payload = _RustModelPort(gateway).turn([{"role": "user", "content": "time"}])

        self.assertTrue(payload["native"])
        self.assertEqual(payload["calls"], [{"tool": "get_datetime", "args_json": "{}"}])
        self.assertEqual(payload["errors"], [])
        self.assertEqual((gateway.native_calls, gateway.text_calls), (1, 0))

    def test_triage_never_attempts_native_function_calling(self):
        gateway = _Gateway(
            text='<kira_tool>{"tool":"use_tools","args":{}}</kira_tool>',
            native={"text": "", "tool_calls": [{"tool": "danger", "args": {}}]},
        )
        payload = _RustModelPort(gateway, triage=True).turn([{"role": "user", "content": "inspect"}])

        self.assertFalse(payload["native"])
        self.assertEqual(payload["calls"][0]["tool"], "use_tools")
        self.assertEqual(gateway.native_calls, 0)
        self.assertEqual(gateway.text_calls, 1)

    def test_action_port_parses_json_and_returns_a_plain_mapping(self):
        agent = _Agent()
        adapter = _RustActionPort(_Capabilities(agent))
        result = adapter.execute("get_datetime", '{"zone":"Europe/Berlin"}')

        self.assertEqual(result, {
            "status": "ok",
            "text": "الان ساعت ۱۰ است",
            "summary": "",
            "ok": True,
        })

    def test_action_port_rejects_non_object_arguments(self):
        agent = _Agent()
        adapter = _RustActionPort(_Capabilities(agent))
        with self.assertRaises(ValueError):
            adapter.execute("get_datetime", "[]")

    def test_direct_result_shortcut_is_limited_to_successful_allowlisted_tools(self):
        agent = _Agent()
        adapter = _RustActionPort(_Capabilities(agent))
        adapter.execute("get_datetime", "{}")
        self.assertEqual(
            adapter.direct_result_output("get_datetime", "{}", "ok", "ignored"),
            "✅ الان ساعت ۱۰ است",
        )
        self.assertIsNone(adapter.direct_result_output("delete_file", "{}", "ok", "ignored"))
        self.assertIsNone(adapter.direct_result_output("get_datetime", "{}", "error", "ignored"))

    def test_capability_digest_and_redaction_delegate_to_existing_contracts(self):
        agent = _Agent()
        adapter = _RustActionPort(_Capabilities(agent))
        self.assertEqual(len(adapter.capability("get_datetime")), 16)
        self.assertNotIn("sk-abcdefghijklmnopqrstuvwxyz123456", adapter.redact(
            "api_key=sk-abcdefghijklmnopqrstuvwxyz123456"
        ))

    def test_empty_native_reply_fails_instead_of_completing_with_empty_text(self):
        gateway = _Gateway(native={"text": "  ", "tool_calls": []})
        with self.assertRaises(RuntimeError):
            _RustModelPort(gateway).turn([{"role": "user", "content": "run"}])

    def test_independent_action_verifier_is_forwarded_to_rust(self):
        agent = _Agent()
        agent.result = ToolResult("get_datetime", OK, "result", {"zone": "Europe/Berlin"})
        adapter = _RustActionPort(_Capabilities(agent), verifiers={
            "get_datetime": lambda args, result: args.get("zone") == "Europe/Berlin" and result.ok,
        })
        adapter.execute("get_datetime", '{"zone":"Europe/Berlin"}')
        self.assertIs(adapter.verify("get_datetime", '{"zone":"Europe/Berlin"}', "result"), True)
        adapter.verifiers["get_datetime"] = lambda args, result: False
        self.assertIs(adapter.verify("get_datetime", '{"zone":"Europe/Berlin"}', "result"), False)

    def test_sensitive_action_is_not_executed_twice_inside_one_adapter(self):
        agent = _Agent()
        calls = []
        agent.registry.get = lambda name: SimpleNamespace(
            categories=("files",), description="Delete a file", level=3, params=(),
        )
        agent._execute_guarded = lambda name, args: (calls.append((name, args)) or ToolResult(
            name, OK, "deleted", args, level=3,
        ))
        adapter = _RustActionPort(_Capabilities(agent))
        first = adapter.execute("delete_file", '{"path":"x"}')
        second = adapter.execute("delete_file", '{"path":"x"}')
        self.assertTrue(first["ok"])
        self.assertEqual(second["status"], "denied")
        self.assertEqual(len(calls), 1)


if __name__ == "__main__":
    unittest.main()


class RustRuntimeFacadeTests(unittest.TestCase):
    def _fake_core(self):
        class FakeEngine:
            instances = []

            def __init__(self, store, policy):
                self.store, self.policy = store, policy
                self.cancelled = False
                self.subscribers = []
                self.snapshot = None
                self.last_request = None
                self.last_resume = None
                type(self).instances.append(self)

            def subscribe(self, callback):
                self.subscribers.append(callback)

            def submit(self, model, actions, run_id, character, text, session, conversation, profile, **kwargs):
                self.last_request = (run_id, character, text, session, conversation, profile, kwargs)
                self.snapshot = {
                    "run_id": run_id, "status": "paused", "sequence": 3,
                    "output": "", "error": "", "escalate": False, "restored": False,
                    "messages": [], "events": [(1, "created"), (3, "paused")],
                    "metrics": {"completed": 0, "failed": 0, "failure_rate": 0.0},
                    "pending": {
                        "tool": "delete_file", "args_json": '{"path":"x"}',
                        "summary": "Delete x", "expires": 500, "nonce": "nonce", "ticket": "ticket",
                    },
                }
                return self.snapshot

            def restore(self, run_id, **kwargs):
                self.last_request = (run_id, kwargs)
                self.snapshot = {
                    "run_id": run_id, "status": "paused", "sequence": 3,
                    "output": "", "error": "", "escalate": False, "restored": True,
                    "messages": [], "events": [(1, "created"), (3, "paused")],
                    "metrics": {"completed": 0, "failed": 0, "failure_rate": 0.0},
                    "pending": {
                        "tool": "delete_file", "args_json": '{"path":"x"}',
                        "summary": "Delete x", "expires": 500, "nonce": "nonce", "ticket": "ticket",
                    },
                }
                return self.snapshot

            def resume(self, model, actions, approved, finish):
                self.last_resume = (approved, finish)
                self.snapshot = {
                    **self.snapshot, "status": "completed", "sequence": 5,
                    "output": "done", "pending": None,
                }
                return self.snapshot

            def cancel(self):
                self.cancelled = True

        return SimpleNamespace(HarnessEngine=FakeEngine), FakeEngine

    def _runtime(self, model=None):
        from unittest.mock import patch
        from kira.harness.adapters_chat import RustHarnessRuntimeAdapter
        agent = _Agent()
        core, engine_type = self._fake_core()
        patcher = patch("kira.harness.native.core", return_value=core)
        patcher.start()
        self.addCleanup(patcher.stop)
        runtime = RustHarnessRuntimeAdapter(
            model, _Capabilities(agent), store=object(), max_turns=5, max_active_seconds=45,
            allowed=["get_datetime"],
        )
        return runtime, engine_type

    def test_submit_builds_scoped_rust_request_and_python_state_view(self):
        from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
        from kira.harness.contracts.run import RunInput, RunStatus

        runtime, engine_type = self._runtime(_Gateway(text="ok"))
        request = RunInput(CharacterId("kira"), SessionId("session-1"), ConversationId("conversation-1"),
                           ProfileId("chat"), "hello")
        state = runtime.submit(request)

        engine = engine_type.instances[-1]
        run_id, character, text, session, conversation, profile, options = engine.last_request
        self.assertEqual((character, text, session, conversation, profile),
                         ("kira", "hello", "session-1", "conversation-1", "chat"))
        self.assertEqual(options["allowed"], ["get_datetime"])
        self.assertEqual(options["max_turns"], 5)
        self.assertEqual(options["max_active_seconds"], 45)
        self.assertEqual(state.run.run_id.value, run_id)
        self.assertEqual(state.run.status, RunStatus.PAUSED)
        self.assertEqual(state.pending["args"], {"path": "x"})

    def test_restore_and_resume_keep_finish_semantics(self):
        from kira.harness.adapters_chat import RustHarnessRuntimeAdapter
        runtime, engine_type = self._runtime(None)
        state = runtime.restore("run-restore")
        self.assertTrue(state.restored)
        self.assertEqual(state.pending["args"], {"path": "x"})
        runtime.resume(state, True, finish=True)
        self.assertEqual(state.output, "done")
        self.assertEqual(state.run.status.value, "completed")
        self.assertEqual(engine_type.instances[-1].last_resume, (True, True))

    def test_cancel_sets_python_event_and_rust_atomic_flag(self):
        from kira.harness.adapters_chat import RustHarnessRuntimeAdapter
        runtime, engine_type = self._runtime(_Gateway(text="ok"))
        event = __import__("threading").Event()
        request = SimpleNamespace(
            character_id=SimpleNamespace(value="kira"), text="hello",
            session_id=SimpleNamespace(value="s"), conversation_id=SimpleNamespace(value="c"),
            profile_id=SimpleNamespace(value="chat"), policy_version="",
        )
        state = runtime.submit(request, cancel=event)
        runtime.cancel(state)
        self.assertTrue(event.is_set())
        self.assertTrue(engine_type.instances[-1].cancelled)
