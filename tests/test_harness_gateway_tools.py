import unittest
from kira.harness.gateway import ModelGateway


class _Router:
    def __init__(self, result): self.result = result
    def chat_with_tools(self, *a, **kw): return self.result


def _gw(result):
    g = ModelGateway.__new__(ModelGateway)
    g.router = _Router(result); g.system_prompt = ""; g.temperature = 0.4
    g.on_event = None; g.character_id = "kira"; g.profile = "chat"; g.history = []; g.schemas = lambda: [1]; g.native_prompt = None; g.response = {}; g.on_chunk = None; g._closed = False; g.streamed = ""
    return g


class GatewayToolsTest(unittest.TestCase):
    def test_returns_result(self):
        self.assertEqual(_gw({"text": "ok"}).native_turn(["s", "m"])["text"], "ok")

    def test_interrupted_raises(self):
        with self.assertRaises(RuntimeError):
            _gw({"interrupted": True}).native_turn(["s", "m"])


if __name__ == "__main__":
    unittest.main()
