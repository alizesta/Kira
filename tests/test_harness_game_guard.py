"""HNS-081: the app-level execution guard holds on the Harness dispatcher path."""
import tempfile
from pathlib import Path

from kira.harness.adapters_chat import _Capabilities
from kira.harness.dispatcher import Dispatcher
from kira.tools.agent import ToolAgent


def test_tools_off_denies_through_dispatcher():
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        agent = ToolAgent({"tools_mode": "off"}, Path(folder), Path(folder))
        name = agent.registry.names()[0]
        result = Dispatcher(_Capabilities(agent)).execute(name, {})
        assert result.status != "ok"
        assert "خاموش" in result.text or result.status in ("denied", "bad_args")
