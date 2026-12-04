from pathlib import Path

from kira.tools.agent import ToolAgent


def test_self_description_lists_real_tools(tmp_path):
    agent = ToolAgent({}, tmp_path, Path(__file__).resolve().parents[1])
    result = agent.registry.execute("kira_self", {"query": "kira_"})
    assert result.ok and "kira_files" in result.text and "version" in result.text
