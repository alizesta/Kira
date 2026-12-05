"""HNS-059: an interrupted provider reply never executes its tool call."""
import pytest

from kira.harness.gateway import ModelGateway


class Router:
    def chat_stream(self, messages, system, temperature, on_chunk=None, on_event=None):
        on_chunk('<kira_tool>{"tool": "demo", "args": {}}</kira_tool>')
        return {"interrupted": True}


def test_interrupted_tool_call_is_not_returned_for_execution():
    gateway = ModelGateway(Router(), "s", 0)
    with pytest.raises(RuntimeError):
        gateway([{"role": "user", "content": "x"}])
    assert gateway.streamed == ""
