from kira.tools.plugin_loader import register_plugins
from kira.tools.registry import ToolRegistry


def test_broken_plugin_is_skipped(tmp_path, monkeypatch):
    package = tmp_path / "demo_plugins"
    package.mkdir()
    (package / "__init__.py").write_text("")
    (package / "bad.py").write_text("raise RuntimeError('x')")
    (package / "good.py").write_text(
        "PLUGIN = {'name': 'plugin_good', 'description': 'd', 'run': lambda a: 'ok'}")
    monkeypatch.syspath_prepend(str(tmp_path))
    assert register_plugins(ToolRegistry(), "demo_plugins") == ["plugin_good"]
