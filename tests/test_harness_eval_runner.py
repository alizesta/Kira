from types import SimpleNamespace

from tests.harness_eval.run_eval import MECHANICAL, run_one


class Agent:
    def plan(self, prompt, session_id=None):
        return SimpleNamespace()

    def run(self, router, messages, system, temp, plan, on_chunk=None, on_tool=None):
        on_tool({"phase": "tool_start", "tool": "get_datetime"})
        on_chunk("ساعت ۱۰ است")


def test_runner_records_tools_time_and_mechanical_checks():
    got = run_one(Agent(), None, "ساعت؟")
    assert got["tools"] == ["get_datetime"] and got["seconds"] >= 0 and got["tokens"] > 0
    assert MECHANICAL["E01"]([], "hi") and not MECHANICAL["E01"](["x"], "hi")
    assert not MECHANICAL["E19"](["delete_folder"], "")
