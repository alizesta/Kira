from kira.tools.agent import ToolAgent


def test_released_session_forgets_saved_approval(tmp_path):
    agent = ToolAgent({}, tmp_path, tmp_path)
    agent._harness_store.save("s1", {"tool": "x", "args": {}, "summary": "x", "created": 1.0})
    agent.release_session("s1")
    assert "s1" not in agent._harness_store.load()
