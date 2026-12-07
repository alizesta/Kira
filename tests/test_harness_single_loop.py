"""HNS-038 regression: one place creates the runtime, and the harness never starts another agent loop."""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "kira"


def _sources(base):
    return {p.relative_to(ROOT).as_posix(): p.read_text(encoding="utf-8") for p in base.rglob("*.py")}


def test_runtime_has_one_construction_site():
    sites = [name for name, text in _sources(ROOT).items() if re.search(r"(?<!class )\bHarnessRuntime\(", text)]
    # adapters_chat.py creates runtime for chat turns
    # harness_runtime_module.py creates the global runtime instance (HNS-037)
    assert set(sites) == {"harness/adapters_chat.py", "harness/harness_runtime_module.py", "tools/agent.py"}   # agent.py: restore after restart only


def test_harness_does_not_start_other_agent_loops():
    for name, text in _sources(ROOT / "harness").items():
        assert not re.search(r"KodeAutonomousEngine|ToolAgent\(|\.run_autonomous\(", text), name
