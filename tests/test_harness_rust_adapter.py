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


if __name__ == "__main__":
    unittest.main()
