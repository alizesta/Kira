"""HNS-179: kira_self reports the running revision, docs and the live catalogue — read-only."""
from types import SimpleNamespace

from kira.tools import selfinfo


def test_kira_self_lists_live_capabilities_and_docs(tmp_path):
    (tmp_path / "docs").mkdir()
    (tmp_path / "docs" / "BRAIN.md").write_text("x")
    tools = {n: SimpleNamespace(name=n, description=d) for n, d in (("get_disks", "disk space"), ("web", "search the web"))}
    reg = SimpleNamespace(_tools=tools)
    out = selfinfo.describe(reg, tmp_path, {})
    assert "revision" in out and "docs/BRAIN.md" in out and "get_disks" in out and "capabilities (2)" in out
    assert "web" not in selfinfo.describe(reg, tmp_path, {"query": "disk"})
    assert not any(p.is_file() and p.name != "BRAIN.md" for p in tmp_path.rglob("*"))   # nothing written
