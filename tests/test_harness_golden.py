"""HNS-145/149: recorded scenarios replayed with a fake model and fake tools; no network, no side effects."""
import json
from pathlib import Path

import pytest

from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
from kira.harness.contracts.run import RunInput
from kira.harness.runtime import HarnessRuntime
from kira.tools.registry import ACTION, READ, SENSITIVE, ToolResult

pytest.importorskip("kira_harness_core")
CASES = json.loads((Path(__file__).parent / "golden" / "harness_runs.json").read_text(encoding="utf-8"))
LEVELS = {"read": READ, "write": ACTION, "erase": SENSITIVE}


@pytest.mark.parametrize("case", CASES, ids=[c["name"] for c in CASES])
def test_golden_run(case):
    replies, statuses, ran = iter(case["replies"]), iter(case["tools"]), []

    class Registry:
        access = None

        def execute(self, name, args, confirmed=False):
            ran.append(name)
            return ToolResult(name, next(statuses), "r", args, LEVELS[name], summary="s")

    def model(messages):
        reply = next(replies)
        return f'<kira_tool>{{"tool": "{reply[1:]}", "args": {{}}}}</kira_tool>' if reply.startswith("@") else reply

    state = HarnessRuntime(model, Registry(), max_turns=case.get("max_turns", 6)).submit(
        RunInput(CharacterId("kira"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "go"))
    assert (state.run.status.value, ran) == (case["end"], case["ran"]), state.error
