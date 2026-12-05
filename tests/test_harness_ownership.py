"""HNS-088/127/135/136/143: the Harness owns no transcript, voice or domain engine; one trace id; no action without a durable record."""
import ast
from pathlib import Path

import pytest

from kira.request_trace import current_request_id
from kira.tools.registry import ACTION, ToolResult

FORBIDDEN = ("chat_persistence", "chat_history", "chat_sessions", "voice", "memory_engine", "kira_emotional_engine", "emotion", "memory")


def test_the_harness_imports_no_transcript_voice_or_domain_owner():
    root = Path(__file__).resolve().parents[1] / "kira" / "harness"
    bad = []
    for path in root.rglob("*.py"):
        for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
            if isinstance(node, ast.ImportFrom):
                names = [node.module or ""] + [a.name for a in node.names]
            elif isinstance(node, ast.Import):
                names = [a.name for a in node.names]
            else:
                continue
            bad += [(path.name, n) for n in names for part in n.split(".") if part in FORBIDDEN]
    assert bad == []


def _run(store=None):
    pytest.importorskip("kira_harness_core")
    from kira.harness.contracts.identity import CharacterId, ConversationId, ProfileId, SessionId
    from kira.harness.contracts.run import RunInput
    from kira.harness.runtime import HarnessRuntime

    seen = []

    class Registry:
        access = None

        def execute(self, name, args, confirmed=False):
            seen.append(("tool", current_request_id()))
            return ToolResult(name, "ok", "", args, ACTION)

    replies = iter(['<kira_tool>{"tool": "x", "args": {}}</kira_tool>', "done"])

    def model(messages):
        seen.append(("model", current_request_id()))
        return next(replies)

    state = HarnessRuntime(model, Registry(), store=store).submit(
        RunInput(CharacterId("kira"), SessionId("s"), ConversationId("s"), ProfileId("chat"), "go"))
    return state, seen


def test_model_and_tool_share_one_trace_id():
    state, seen = _run()
    assert {trace_id for _, trace_id in seen} == {state.run.run_id.value}


def test_no_action_runs_when_the_run_record_cannot_be_written():
    class Store:
        def create(self, *a):
            pass

        def apply(self, run_id, target, sequence, now):
            if target == "policy_check":
                raise OSError("disk full")

    state, seen = _run(Store())
    assert state.error and not [kind for kind, _ in seen if kind == "tool"]
