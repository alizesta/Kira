import unittest

from kira.harness.gateway import ModelGateway
from kira.harness.scope import Request, Scope, evaluate
from kira.harness.tool_calls import decode_calls


class _Router:
    def __init__(self, response, pieces=("hello",)):
        self.response, self.pieces = response, pieces

    def chat_stream(self, messages, prompt, temp, on_chunk=None, on_event=None, **kw):
        for piece in self.pieces:
            on_chunk(piece)
        return self.response


def gw(router):
    return ModelGateway(router, "sys", 0.2, [{"role": "user", "content": "x"}])


class GatewayContract(unittest.TestCase):
    def test_one_terminal_outcome_completed(self):
        g = gw(_Router({}))
        self.assertEqual(g([{"role": "user", "content": "x"}]), "hello")
        self.assertEqual(g.outcome, "completed")

    def test_interrupted_is_the_single_outcome(self):
        g = gw(_Router({"interrupted": True}))
        with self.assertRaises(RuntimeError):
            g([{"role": "user", "content": "x"}])
        self.assertEqual(g.outcome, "interrupted")

    def test_native_and_text_calls_decode_to_the_same_invocation(self):
        text, _ = decode_calls('<kira_tool>{"tool": "get_datetime", "args": {}}</kira_tool>')
        native, _ = decode_calls("", [{"tool": "get_datetime", "args": {}}])
        self.assertEqual([(i.tool, i.args) for i in text], [(i.tool, i.args) for i in native])


class ScopeTests(unittest.TestCase):
    S = Scope("kira", "s1", workspace_id="w", revision="r1", network_hosts=frozenset({"example.com"}), max_calls=2)

    def req(self, **kw):
        base = dict(character_id="kira", session_id="s1", workspace_id="w", revision="r1")
        return Request(**{**base, **kw})

    def test_inside_scope(self):
        self.assertIsNone(evaluate(self.S, self.req(url="https://example.com/x")))

    def test_every_mismatch_denies(self):
        for kw in ({"character_id": "ren"}, {"session_id": "s2"}, {"workspace_id": "x"}, {"revision": "r2"},
                   {"url": "https://evil.test"}, {"spawns_process": True}, {"calls_so_far": 2}):
            self.assertIsNotNone(evaluate(self.S, self.req(**kw)), kw)


if __name__ == "__main__":
    unittest.main()


class DispatcherScopeTests(unittest.TestCase):
    def test_scope_check_denies_before_execution(self):
        from types import SimpleNamespace
        from kira.harness.dispatcher import Dispatcher
        from kira.tools.registry import DENIED
        ran = []
        reg = SimpleNamespace(access=None, execute=lambda n, a, confirmed=False: ran.append(n))
        res = Dispatcher(reg, scope_check=lambda n, a: "out").execute("t", {})
        self.assertEqual((res.status, ran), (DENIED, []))
