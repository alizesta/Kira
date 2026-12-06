"""HNS-075: every tool runs through ToolRegistry.execute; a new entry path must be reviewed here."""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "kira"


def _files(pattern):
    return sorted(p.relative_to(ROOT).as_posix() for p in ROOT.rglob("*.py") if re.search(pattern, p.read_text(encoding="utf-8")))


def test_only_the_registry_invokes_a_tool_handler():
    assert _files(r"\btool\.handler\(") == ["tools/registry.py"]


def test_registry_entry_paths_are_the_reviewed_ones():
    # plan_loop.py (planned turns) and agent.py (approved-action resume) still call the registry directly until the plan loop dispatches through Dispatcher
    # background_profile.py is a wrapper that delegates to registry.execute
    assert _files(r"registry\.execute\(") == [
        "harness/adapters_chat.py",
        "harness/background_profile.py",
        "harness/dispatcher.py",
        "harness/plan_loop.py",
        "tools/agent.py",
    ]
