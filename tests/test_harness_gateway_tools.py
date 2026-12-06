import unittest
from kira.harness.gateway import ModelGateway


class _Router:
    def __init__(self, result): self.result = result
    def chat_with_tools(self, **kw): return self.result


def _gw(result):
    g = ModelGateway.__new__(ModelGateway)
    g.router = _Router(result); g.system_prompt = ""; g.temperature = 0.4
    g.on_event = None; g._closed = False; g.streamed = ""
    return g


class GatewayToolsTest(unittest.TestCase):
    def test_returns_result(self):
        self.assertEqual(_gw({"text": "ok"}).chat_with_tools(["s", "m"], [])["text"], "ok")

    def test_interrupted_raises(self):
        with self.assertRaises(RuntimeError):
            _gw({"interrupted": True}).chat_with_tools(["s", "m"], [])


if __name__ == "__main__":
    unittest.main()
