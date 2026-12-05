"""HNS-064/066 regression: one capability catalogue; the text protocol only parses."""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "kira"
SOURCES = {p.relative_to(ROOT).as_posix(): p.read_text(encoding="utf-8") for p in ROOT.rglob("*.py")}


def test_only_one_tool_registry():
    owners = [n for n, t in SOURCES.items() if re.search(r"^class \w*(Tool|Capability)Registry\b", t, re.M)]
    assert owners == ["tools/registry.py"]


def test_only_the_registry_runs_tool_handlers():
    assert [n for n, t in SOURCES.items() if re.search(r"\btool\.handler\(", t)] == ["tools/registry.py"]


def test_text_protocol_cannot_execute():
    text = SOURCES["tools/protocol.py"]
    assert "registry" not in re.findall(r"^from .*|^import .*", text, re.M).__str__() and ".execute(" not in text
