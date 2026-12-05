"""HNS-054/057/082: bounded single-terminal stream, local text-tool models, taint sources."""
from types import SimpleNamespace

import pytest

from kira.harness import gateway as g
from kira.tools.registry import ACTION, ToolResult
from kira.tools.sysaccess import AccessManager


class Router:
    def __init__(self, *chunks):
        self.chunks = chunks

    def chat_stream(self, messages, system, temperature, on_chunk=None, on_event=None):
        self.late = on_chunk
        for chunk in self.chunks:
            on_chunk(chunk)
        return {}


def test_a_runaway_stream_fails_and_late_chunks_are_dropped(monkeypatch):
    seen, router = [], Router("سلام")
    g.ModelGateway(router, "", 0, on_chunk=seen.append)([{}])
    router.late("بعد از پایان")
    assert "".join(seen) == "سلام"
    monkeypatch.setattr(g, "MAX_REPLY_CHARS", 3)
    with pytest.raises(RuntimeError):
        g.ModelGateway(Router("ab", "cd"), "", 0)([{}])


def test_a_local_text_model_tool_block_survives_split_chunks():
    reply = g.ModelGateway(Router("<kira_", 'tool>{"tool": "x", "args": {}}</kira_tool>'), "", 0)([{}])
    assert g.protocol.parse_calls(reply)[0][0]["tool"] == "x"


def test_taint_sources_are_named_and_reset_with_the_turn():
    access = AccessManager(None)
    web = SimpleNamespace(name="web_search", level=ACTION, categories=("web",))
    access.record(web, access.policy_for(web), ToolResult("web_search", "ok", ""))
    assert access.taint_sources == ("web_search",)
    access.begin_turn("next")
    assert access.taint_sources == ()
