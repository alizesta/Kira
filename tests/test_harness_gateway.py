from kira.harness.gateway import ModelGateway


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
