"""Model gateway contract (HNS-058/061) against a fake router; no external calls."""
import pytest

from kira.harness.gateway import ModelGateway


class Router:
    def __init__(self, chunks, response=None):
        self.chunks, self.response, self.seen = chunks, response or {}, None

    def chat_stream(self, messages, system_prompt, temperature, on_chunk=None, on_event=None):
        self.seen = messages
        for piece in self.chunks:
            on_chunk(piece)
        return self.response


def test_history_precedes_run_messages_and_text_streams_once():
    shown = []
    router = Router(["سلام ", "دنیا"])
    gateway = ModelGateway(router, "P", 0.5, history=[{"role": "user", "content": "q"}], on_chunk=shown.append)
    reply = gateway([{"role": "user", "content": "q"}, {"role": "assistant", "content": "a"}])
    assert reply == "".join(shown) == "سلام دنیا"
    assert [m["content"] for m in router.seen] == ["q", "a"]


def test_interrupted_stream_is_an_error_not_a_reply():
    with pytest.raises(RuntimeError):
        ModelGateway(Router(["نیمه"], {"interrupted": True}), "P", 0.5)([{"role": "user", "content": "q"}])


class _Router:
    def __init__(self, pieces):
        self.pieces = pieces

    def chat_stream(self, messages, prompt, temp, on_chunk=None, on_event=None):
        for p in self.pieces:
            on_chunk(p)
        return {}


def test_text_streams_once():
    seen = []
    g = ModelGateway(_Router(["سلام ", "دنیا"]), "", 0.2, on_chunk=seen.append)
    out = g([{}])
    assert "".join(seen) == out == g.streamed
