from __future__ import annotations

import json
import threading
import unittest
from types import SimpleNamespace

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput, RunStatus
from kira.harness.native_runtime import NativeRunState, RustHarnessRuntime, _ActionPort, _ModelPort


class _FakeEngine:
    def __init__(self):
        self.cancel_calls = 0

    def cancel(self):
        self.cancel_calls += 1


class _TextModel:
    def __init__(self, response):
        self.response = response

    def native_turn(self, _messages):
        return None

    def __call__(self, _messages):
        return self.response


class _NativeModel:
    def native_turn(self, _messages):
        return {
            "text": "reading",
            "tool_calls": [
                {"function": {"name": "read_file", "arguments": "{\"path\":\"a.txt\"}"}}
            ],
        }

    def __call__(self, _messages):
        raise AssertionError("text route must not be used after a native response")


class _ToolResult:
    def __init__(self, tool, status, text, args=None, level=1, summary=""):
        self.tool = tool
        self.status = status
        self.text = text
        self.args = args or {}
        self.level = level
        self.summary = summary
        self.ok = status == "ok"


class _Registry:
    def get(self, name):
        return SimpleNamespace(
            description=f"Read capability {name}",
            level=1,
            params=(),
        )


class _Dispatcher:
    def __init__(self, result):
        self.registry = _Registry()
        self.result = result
        self.calls = []

    def execute(self, name, args, confirmed=False):
        self.calls.append((name, args, confirmed))
        return self.result


class NativeRuntimePortTests(unittest.TestCase):
    def test_text_protocol_is_decoded_into_json_arguments(self):
        engine = _FakeEngine()
        model = _TextModel('<kira_tool>{"tool":"read_file","args":{"path":"a.txt"}}</kira_tool>')
        port = _ModelPort(model, engine, threading.Event())

        reply = port.turn([{"role": "user", "content": "read"}])

        self.assertFalse(reply["native"])
        self.assertEqual(reply["calls"], [{
            "tool": "read_file",
            "args_json": '{"path":"a.txt"}',
        }])
        self.assertEqual(reply["errors"], [])

    def test_native_function_call_is_normalized_without_text_fallback(self):
        engine = _FakeEngine()
        port = _ModelPort(_NativeModel(), engine, threading.Event())

        reply = port.turn([{"role": "user", "content": "read"}])

        self.assertTrue(reply["native"])
        self.assertEqual(reply["calls"], [{
            "tool": "read_file",
            "args_json": '{"path":"a.txt"}',
        }])

    def test_preexisting_cancellation_prevents_model_invocation(self):
        engine = _FakeEngine()
        event = threading.Event()
        event.set()
        port = _ModelPort(_NativeModel(), engine, event)

        reply = port.turn([])

        self.assertEqual(engine.cancel_calls, 1)
        self.assertEqual(reply["calls"], [])
        self.assertEqual(reply["text"], "")

    def test_cancellation_during_failed_model_call_reaches_rust_engine(self):
        engine = _FakeEngine()
        event = threading.Event()

        class CancelledModel:
            def native_turn(self, _messages):
                event.set()
                raise RuntimeError("provider interrupted")

        port = _ModelPort(CancelledModel(), engine, event)
        with self.assertRaisesRegex(RuntimeError, "provider interrupted"):
            port.turn([])

        self.assertEqual(engine.cancel_calls, 1)

    def test_resume_uses_the_same_cancel_aware_action_adapter_contract(self):
        # Both initial and resumed actions use a three-argument ActionPort adapter.
        engine = _FakeEngine()
        dispatcher = _Dispatcher(_ToolResult("delete_file", "ok", "done", {}, level=3))
        port = _ActionPort(dispatcher, threading.Event(), engine)
        self.assertEqual(port.execute("delete_file", "{}", True)["status"], "ok")
        self.assertEqual(dispatcher.calls, [("delete_file", {}, True)])

    def test_chat_action_result_hooks_require_exact_argument_correlation(self):
        from kira.harness.adapters_chat import _RustActionPort

        result = _ToolResult("get_datetime", "ok", "12:00", {"zone": "UTC"}, level=1)
        capabilities = SimpleNamespace(results=[result])
        adapter = _RustActionPort(capabilities)
        self.assertIsNone(adapter.direct_result_output("get_datetime", '{"zone":"local"}', "ok", "12:00"))
        self.assertIsNone(adapter.final_result_output("get_datetime", '{"zone":"local"}', "ok", "12:00"))
        self.assertIsNone(adapter.verify("get_datetime", '{"zone":"local"}', "12:00"))

    def test_chat_direct_result_hook_formats_only_verified_success(self):
        from kira.harness.adapters_chat import _RustActionPort

        result = _ToolResult("get_datetime", "ok", "12:00", {}, level=1)
        capabilities = SimpleNamespace(results=[result])
        adapter = _RustActionPort(capabilities)

        output = adapter.direct_result_output("get_datetime", "{}", "ok", "12:00")

        self.assertEqual(output, "✅ 12:00")

    def test_chat_action_adapter_formats_restored_approval_result(self):
        from kira.harness.adapters_chat import _RustActionPort

        result = _ToolResult("delete_file", "ok", "deleted", {"path": "x.txt"}, level=3)
        capabilities = SimpleNamespace(results=[result])
        adapter = _RustActionPort(capabilities)

        output = adapter.final_result_output(
            "delete_file", '{"path":"x.txt"}', "ok", "deleted"
        )

        self.assertEqual(output, "✅ deleted")

    def test_rust_run_operation_sets_request_trace_id_only_when_missing(self):
        from kira.harness.adapters_chat import RustHarnessRuntimeAdapter
        from kira.request_trace import current_request_id, set_request_id, reset_request_id

        runtime = RustHarnessRuntimeAdapter.__new__(RustHarnessRuntimeAdapter)
        runtime.engine = SimpleNamespace(cancel=lambda: None)
        event = threading.Event()

        observed = runtime._watch_cancel(event, current_request_id, run_id="run-trace-1")
        self.assertEqual(observed, "run-trace-1")
        self.assertEqual(current_request_id(), "")

        token = set_request_id("outer-request")
        try:
            observed = runtime._watch_cancel(event, current_request_id, run_id="run-trace-2")
            self.assertEqual(observed, "outer-request")
            self.assertEqual(current_request_id(), "outer-request")
        finally:
            reset_request_id(token)

    def test_rust_model_port_exposes_active_cancel_scope_to_gateway(self):
        from kira.harness.adapters_chat import _RustModelPort
        from kira.tools.cancellation import current_cancel_event

        event = threading.Event()

        class Gateway:
            history = []
            def native_turn(self, _messages):
                self.seen_native_cancel = current_cancel_event()
                return None
            def __call__(self, _messages):
                self.seen_text_cancel = current_cancel_event()
                return "ok"

        gateway = Gateway()
        port = _RustModelPort(gateway)
        port.cancel_event = event
        port.turn([{"role": "user", "content": "hello"}])

        self.assertIs(gateway.seen_native_cancel, event)
        self.assertIs(gateway.seen_text_cancel, event)
        self.assertIsNone(current_cancel_event())

    def test_rust_action_port_exposes_active_cancel_scope_to_tool_handlers(self):
        from kira.harness.adapters_chat import _RustActionPort
        from kira.tools.cancellation import current_cancel_event

        event = threading.Event()

        class ScopedCapabilities(_Dispatcher):
            def execute(self, name, args, confirmed=False):
                self.seen_cancel = current_cancel_event()
                return super().execute(name, args, confirmed)

        result = _ToolResult("get_datetime", "ok", "12:00", {}, level=1)
        capabilities = ScopedCapabilities(result)
        port = _RustActionPort(capabilities)
        port.cancel_event = event

        port.execute("get_datetime", "{}", False)

        self.assertIs(capabilities.seen_cancel, event)
        self.assertIsNone(current_cancel_event())

    def test_background_model_port_does_not_drop_the_initial_run_message(self):
        from kira.harness.adapters_chat import _RustModelPort

        class Gateway:
            def __init__(self):
                self.history = []
                self.seen_native = None
                self.seen_text = None

            def native_turn(self, messages):
                self.seen_native = list(messages)
                return None

            def __call__(self, messages):
                self.seen_text = list(messages)
                return "background response"

        gateway = Gateway()
        port = _RustModelPort(gateway)
        initial = [{"role": "user", "content": "summarize the queued task"}]

        reply = port.turn(initial)

        expected = [{"role": "system", "content": ""}, *initial]
        self.assertEqual(gateway.seen_native, expected)
        self.assertEqual(gateway.seen_text, expected)
        self.assertEqual(reply["text"], "background response")

    def test_scoped_stop_keeps_paused_ticket_when_runtime_cancel_fails(self):
        from kira.tools.agent import ToolAgent
        from types import SimpleNamespace
        import time

        pending = SimpleNamespace(restored=False, created=time.time(), tool="delete_file", args={"path": "x.txt"})
        state = SimpleNamespace(cancel=threading.Event())
        class BrokenRuntime:
            def cancel(self, _state):
                raise RuntimeError("store is unavailable")
        turn = SimpleNamespace(runtime=BrokenRuntime())
        events = []
        store = SimpleNamespace(forget=lambda owner: events.append(owner))
        fake = SimpleNamespace(
            _harness_paused={"session-1": (pending, turn, state)},
            _pending_by_session={"session-1": pending},
            _pending_new_sessions={"session-1"},
            _harness_store=store,
        )

        ToolAgent._cancel_paused_runs(fake, "session-1")

        self.assertIn("session-1", fake._harness_paused)
        self.assertIs(fake._pending_by_session["session-1"], pending)
        self.assertEqual(fake._pending_new_sessions, {"session-1"})
        self.assertEqual(events, [])

    def test_session_stop_declines_restored_approval_without_execution(self):
        from kira.tools.agent import ToolAgent
        from types import SimpleNamespace

        events = []
        pending = SimpleNamespace(restored=True)
        store = SimpleNamespace(forget=lambda owner: events.append(("forget", owner)))
        fake = SimpleNamespace(
            _harness_paused={},
            _pending_by_session={"session-restored": pending},
            _pending_new_sessions={"session-restored"},
            _harness_store=store,
            _answer_restored=lambda value, approved: (
                events.append(("resume", value, approved)),
                events.append(("forget", "session-restored")),
            ),
        )

        ToolAgent._cancel_paused_runs(fake, "session-restored")

        self.assertEqual(events, [
            ("resume", pending, False),
            ("forget", "session-restored"),
        ])
        self.assertEqual(fake._pending_by_session, {})
        self.assertEqual(fake._pending_new_sessions, set())

    def test_expired_in_memory_approval_cancels_the_paused_runtime(self):
        from kira.tools.agent import ToolAgent
        from types import SimpleNamespace
        from contextlib import nullcontext
        import time

        events = []
        pending = SimpleNamespace(restored=False, created=time.time() - 10_000, tool="delete_file", args={"path": "x.txt"})
        state = SimpleNamespace(cancel=threading.Event())
        turn = SimpleNamespace(runtime=SimpleNamespace(cancel=lambda run_state: events.append(("cancel", run_state))))
        store = SimpleNamespace(forget=lambda owner: events.append(("forget", owner)))
        fake = SimpleNamespace(
            _pending_by_session={"session-1": pending},
            _pending_new_sessions={"session-1"},
            _harness_paused={"session-1": (pending, turn, state)},
            _harness_store=store,
            _use_session=lambda _owner: nullcontext(),
        )

        result = ToolAgent._resolve_confirmation_reply(fake, "yes", "session-1")

        self.assertIsNone(result)
        self.assertEqual(events, [("cancel", state), ("forget", "session-1")])
        self.assertEqual(fake._pending_by_session, {})
        self.assertEqual(fake._harness_paused, {})

    def test_new_request_cancels_old_paused_approval_before_replacement(self):
        from kira.tools.agent import ToolAgent
        from types import SimpleNamespace
        from contextlib import nullcontext
        import time

        events = []
        pending = SimpleNamespace(restored=False, created=time.time(), tool="delete_file", args={"path": "x.txt"})
        state = SimpleNamespace(cancel=threading.Event())
        turn = SimpleNamespace(runtime=SimpleNamespace(cancel=lambda run_state: events.append(("cancel", run_state))))
        store = SimpleNamespace(forget=lambda owner: events.append(("forget", owner)))
        fake = SimpleNamespace(
            _pending_by_session={"session-1": pending},
            _pending_new_sessions={"session-1"},
            _harness_paused={"session-1": (pending, turn, state)},
            _harness_store=store,
            _use_session=lambda _owner: nullcontext(),
        )

        result = ToolAgent._resolve_confirmation_reply(fake, "start a new task", "session-1")

        self.assertIsNone(result)
        self.assertEqual(events, [("cancel", state), ("forget", "session-1")])
        self.assertEqual(fake._pending_by_session, {})
        self.assertEqual(fake._harness_paused, {})

    def test_failed_resume_restores_mapping_when_run_remains_paused(self):
        from kira.tools.agent import ToolAgent
        from types import SimpleNamespace
        import time

        events = []
        pending = SimpleNamespace(restored=False, created=time.time(), tool="delete_file", args={"path": "x.txt"})
        state = SimpleNamespace(
            cancel=threading.Event(),
            pending={"tool": "delete_file", "args": {"path": "x.txt"}},
            run=SimpleNamespace(status=__import__("kira.harness.contracts.run", fromlist=["RunStatus"]).RunStatus.PAUSED),
        )
        class Turn:
            def resume(self, _state):
                raise RuntimeError("temporary bridge failure")
        store = SimpleNamespace(forget=lambda owner: events.append(("forget", owner)))
        fake = SimpleNamespace(
            _pending_by_session={"session-1": pending},
            _pending_new_sessions={"session-1"},
            _harness_paused={"session-1": (pending, Turn(), state)},
            _harness_store=store,
        )

        with self.assertRaisesRegex(RuntimeError, "temporary bridge failure"):
            ToolAgent._resolve_confirmation_reply(fake, "yes", "session-1")

        self.assertIs(fake._pending_by_session["session-1"], pending)
        self.assertIs(fake._harness_paused["session-1"][0], pending)
        self.assertIs(fake._harness_paused["session-1"][2], state)
        self.assertEqual(fake._pending_new_sessions, {"session-1"})
        self.assertEqual(events, [])

    def test_in_memory_approval_does_not_forget_ticket_before_rust_resume(self):
        from kira.tools.agent import ToolAgent
        from types import SimpleNamespace
        from contextlib import nullcontext
        import time

        events = []
        pending = SimpleNamespace(restored=False, created=time.time(), tool="delete_file", args={"path": "x.txt"})
        state = SimpleNamespace(
            cancel=threading.Event(),
            pending=None,
            run=SimpleNamespace(status=__import__("kira.harness.contracts.run", fromlist=["RunStatus"]).RunStatus.COMPLETED),
        )

        class Runtime:
            def cancel(self, _state):
                events.append("cancel")

        class Turn:
            runtime = Runtime()
            def resume(self, _state):
                events.append("resume")

        class Store:
            def forget(self, _owner):
                events.append("forget")

        fake = SimpleNamespace(
            _pending_by_session={"session-1": pending},
            _pending_new_sessions={"session-1"},
            _harness_paused={"session-1": (pending, Turn(), state)},
            _harness_store=Store(),
            _use_session=lambda _owner: nullcontext(),
            _harness_outcome=lambda _turn, _state, _result: {"text": "✅ deleted"},
        )

        answer = ToolAgent._resolve_confirmation_reply(fake, "yes", "session-1")

        self.assertEqual(answer, "✅ deleted")
        self.assertLess(events.index("resume"), events.index("forget"))
        self.assertEqual(events, ["resume", "forget"])

    def test_agent_stop_cancels_and_forgets_the_paused_runtime(self):
        from kira.tools.agent import ToolAgent

        cancelled = []
        forgotten = []
        pending = object()
        run_state = object()
        runtime = SimpleNamespace(cancel=lambda state: cancelled.append(state))
        fake = SimpleNamespace(
            _harness_paused={"session-1": (pending, SimpleNamespace(runtime=runtime), run_state)},
            _pending_by_session={"session-1": pending},
            _pending_new_sessions={"session-1"},
            _harness_store=SimpleNamespace(forget=lambda owner: forgotten.append(owner)),
        )

        ToolAgent._cancel_paused_runs(fake, "session-1")

        self.assertEqual(cancelled, [run_state])
        self.assertEqual(forgotten, ["session-1"])
        self.assertEqual(fake._harness_paused, {})
        self.assertEqual(fake._pending_by_session, {})
        self.assertEqual(fake._pending_new_sessions, set())

    def test_chat_adapter_cancel_syncs_a_paused_state_snapshot(self):
        from kira.harness.adapters_chat import RustHarnessRuntimeAdapter

        class State:
            def __init__(self):
                self.cancel = threading.Event()
                self.updated = None

            def update(self, snapshot):
                self.updated = snapshot

        class Engine:
            def __init__(self):
                self.cancelled = False

            def cancel(self):
                self.cancelled = True

            def snapshot_current(self):
                return {"status": "cancelled", "pending": None}

        runtime = RustHarnessRuntimeAdapter.__new__(RustHarnessRuntimeAdapter)
        runtime.engine = Engine()
        state = State()

        runtime.cancel(state)

        self.assertTrue(state.cancel.is_set())
        self.assertTrue(runtime.engine.cancelled)
        self.assertEqual(state.updated, {"status": "cancelled", "pending": None})

    def test_chat_adapter_cancel_does_not_wait_for_busy_engine_snapshot(self):
        from kira.harness.adapters_chat import RustHarnessRuntimeAdapter

        class State:
            def __init__(self):
                self.cancel = threading.Event()
                self.updated = None

            def update(self, snapshot):
                self.updated = snapshot

        class Engine:
            def cancel(self):
                self.cancelled = True

            def snapshot_current(self):
                raise RuntimeError("Harness Engine is busy; retry after the active operation")

        runtime = RustHarnessRuntimeAdapter.__new__(RustHarnessRuntimeAdapter)
        runtime.engine = Engine()
        state = State()

        runtime.cancel(state)

        self.assertTrue(state.cancel.is_set())
        self.assertIsNone(state.updated)

    def test_chat_runtime_factory_uses_legacy_loop_only_when_extension_is_unavailable(self):
        from unittest.mock import patch
        from kira.harness import adapters_chat

        legacy = object()
        with patch("kira.harness.native.core", return_value=SimpleNamespace()), patch(
            "kira.harness.runtime.HarnessRuntime", return_value=legacy
        ):
            selected = adapters_chat.create_runtime(object(), object(), max_turns=1)
        self.assertIs(selected, legacy)

    def test_legacy_and_native_adapters_share_the_same_capability_digest(self):
        from kira.harness.capability_digest import capability_digest
        from kira.harness.runtime import _capability

        registry = _Registry()
        self.assertEqual(capability_digest(registry, "read_file"), _capability(registry, "read_file"))
        self.assertEqual(capability_digest(registry, "missing"), "")

    def test_action_port_preserves_dispatcher_execution_and_contract_digest(self):
        result = _ToolResult("get_datetime", "ok", "12:00", {}, level=1)
        dispatcher = _Dispatcher(result)
        port = _ActionPort(dispatcher, threading.Event(), _FakeEngine())

        returned = port.execute("get_datetime", "{}", False)

        self.assertEqual(dispatcher.calls, [("get_datetime", {}, False)])
        self.assertTrue(returned["ok"])
        self.assertEqual(port.capability("get_datetime"), port.capability("get_datetime"))
        self.assertEqual(port.direct_result_output("get_datetime", "{}", "ok", "12:00"), "✅ 12:00")
        self.assertEqual(port.final_result_output("read_file", "{}", "ok", "12:00"), "✅ 12:00")
        self.assertIsNone(port.direct_result_output("read_file", "{}", "ok", "12:00"))

    def test_ambiguous_mutating_result_is_marked_uncertain_for_rust_recovery(self):
        result = _ToolResult("delete_file", "error", "process exited before result", {}, level=3)
        port = _ActionPort(_Dispatcher(result), threading.Event(), _FakeEngine())

        returned = port.execute("delete_file", "{}", False)

        self.assertEqual(returned["status"], "uncertain")
        self.assertFalse(returned["ok"])

    def test_known_read_failure_remains_a_normal_action_result(self):
        result = _ToolResult("read_file", "error", "file not found", {}, level=1)
        port = _ActionPort(_Dispatcher(result), threading.Event(), _FakeEngine())

        returned = port.execute("read_file", "{}", False)

        self.assertEqual(returned["status"], "error")
        self.assertFalse(returned["ok"])

    def test_cancellation_before_action_does_not_dispatch(self):
        engine = _FakeEngine()
        event = threading.Event()
        event.set()
        dispatcher = _Dispatcher(_ToolResult("delete_file", "ok", "done", {}, level=3))
        port = _ActionPort(dispatcher, event, engine)

        returned = port.execute("delete_file", "{}", False)

        self.assertEqual(engine.cancel_calls, 1)
        self.assertEqual(dispatcher.calls, [])
        self.assertEqual(returned["status"], "cancelled")

    def test_runtime_cancel_synchronizes_a_paused_python_view(self):
        cancel_event = threading.Event()
        run_input = RunInput(
            CharacterId("kira"), SessionId("s1"), ConversationId("c1"), ProfileId("chat"), "hello"
        )
        paused = {
            "run_id": "run-2",
            "status": "paused",
            "sequence": 4,
            "output": "",
            "error": "",
            "character": "kira",
            "text": "hello",
            "session": "s1",
            "conversation": "c1",
            "profile": "chat",
            "messages": [{"role": "user", "content": "hello"}],
            "events": [(4, "paused")],
            "metrics": {"cancelled": 0, "failure_rate": 0.0},
            "pending": {
                "tool": "delete_file",
                "args_json": '{"path":"x.txt"}',
                "summary": "Delete x.txt",
                "expires": 100,
                "nonce": "nonce",
                "ticket": "ticket",
            },
        }
        cancelled = {
            **paused,
            "status": "cancelled",
            "sequence": 5,
            "events": [(4, "paused"), (5, "cancelled")],
            "metrics": {"cancelled": 1, "failure_rate": 0.0},
            "pending": None,
        }

        class SnapshotEngine:
            def cancel(self):
                self.cancelled = True

            def snapshot_current(self):
                return cancelled

        runtime = RustHarnessRuntime.__new__(RustHarnessRuntime)
        runtime.engine = SnapshotEngine()
        runtime._state = NativeRunState(runtime.engine, run_input, paused, cancel_event, object())
        from kira.harness.ledger import RunMetrics
        runtime.metrics = RunMetrics()

        runtime.cancel(runtime._state)

        self.assertTrue(cancel_event.is_set())
        self.assertTrue(runtime.engine.cancelled)
        self.assertEqual(runtime._state.run.status, RunStatus.CANCELLED)
        self.assertIsNone(runtime._state.pending)
        self.assertEqual(runtime.metrics.counts["CANCELLED"], 1)

    def test_chat_rust_run_state_exposes_durable_sequence_and_pending_args(self):
        from kira.harness.adapters_chat import _RustRunState
        from kira.harness.contracts.run import RunStatus

        payload = {
            "run_id": "run-chat-1",
            "status": "paused",
            "sequence": 12,
            "output": "",
            "error": "",
            "messages": [{"role": "user", "content": "hello"}],
            "events": [(11, "approval_required"), (12, "paused")],
            "metrics": {"completed": 0, "failed": 0, "failure_rate": 0.0},
            "pending": {
                "tool": "delete_file",
                "args_json": '{"path":"x.txt"}',
                "summary": "Delete x.txt",
                "expires": 500,
                "nonce": "nonce",
                "ticket": "ticket",
            },
        }

        state = _RustRunState(payload, threading.Event())

        self.assertEqual(state.run.status, RunStatus.PAUSED)
        self.assertEqual(state.run.run_id.value, "run-chat-1")
        self.assertEqual(state.run.sequence, 12)
        self.assertEqual(state.pending["args"], {"path": "x.txt"})
        self.assertEqual(state.events[-1], (12, "paused"))

    def test_native_state_snapshot_preserves_status_scope_and_pending_args(self):
        run_input = RunInput(
            CharacterId("kira"), SessionId("s1"), ConversationId("c1"), ProfileId("chat"), "hello"
        )
        payload = {
            "run_id": "run-1",
            "status": "paused",
            "sequence": 7,
            "output": "",
            "error": "",
            "character": "kira",
            "text": "hello",
            "session": "s1",
            "conversation": "c1",
            "profile": "chat",
            "messages": [{"role": "user", "content": "hello"}],
            "events": [(6, "approval_required"), (7, "paused")],
            "metrics": {"completed": 0, "failed": 0, "failure_rate": 0.0},
            "pending": {
                "tool": "delete_file",
                "args_json": '{"path":"a.txt"}',
                "summary": "Delete a.txt",
                "expires": 100,
                "nonce": "nonce",
                "ticket": "ticket",
            },
        }

        state = NativeRunState(_FakeEngine(), run_input, payload, threading.Event(), object())

        self.assertEqual(state.run.status, RunStatus.PAUSED)
        self.assertEqual(state.run.run_id.value, "run-1")
        self.assertEqual(state.run.sequence, 7)
        self.assertEqual(state.pending["args"], {"path": "a.txt"})
        self.assertEqual(list(state.events), [(6, "approval_required"), (7, "paused")])


if __name__ == "__main__":
    unittest.main()
