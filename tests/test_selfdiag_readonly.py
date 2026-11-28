import os
import tempfile
import unittest
from pathlib import Path

from kira.tools.access import PathPolicy
from kira.tools.registry import ToolError
from kira.tools.selfdiag import SelfDiagTools


class SelfDiagReadOnlyTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        base = Path(self.tmp.name)
        self.app, self.data = base / "app", base / "data"
        (self.app / "kira").mkdir(parents=True)
        (self.data / "logs").mkdir(parents=True)
        (self.app / "kira" / "a.py").write_text("x = 1\ndef boom():\n    raise ValueError('bad')\n", encoding="utf-8")
        (self.app / ".env").write_text("KEY=AIza" + "a" * 30, encoding="utf-8")
        (self.app / "kira" / "keys.py").write_text("api_key = 'AIza" + "b" * 30 + "'\n", encoding="utf-8")
        (self.app / "kira" / "cfg.py").write_text("token = \"" + "z" * 20 + "\"\nok = 1\n", encoding="utf-8")
        (self.data / "settings.json").write_text('{"k": "secret"}', encoding="utf-8")
        (self.data / "logs" / "request_trace.jsonl").write_text('{"phase":"a"}\n{"phase":"error","msg":"AIza' + "c" * 30 + '"}\n', encoding="utf-8")
        self.tool = SelfDiagTools(PathPolicy({}, self.data, self.app))

    def tearDown(self):
        self.tmp.cleanup()

    def run_(self, **a):
        return self.tool.run(a)

    def test_tree_read_search(self):
        self.assertIn("kira/", self.run_(action="tree"))
        self.assertIn("2: def boom", self.run_(action="read", path="kira/a.py"))
        self.assertIn("kira/a.py:3", self.run_(action="search", query="ValueError"))

    def test_logs_tail_and_key_scrubbed(self):
        out = self.run_(action="logs")
        self.assertIn("error", out)
        self.assertNotIn("AIza" + "c" * 30, out)
        self.assertIn("error", self.run_(action="logs", query="error"))

    def test_keys_in_code_are_scrubbed(self):
        self.assertNotIn("b" * 30, self.run_(action="read", path="kira/keys.py"))
        self.assertNotIn("z" * 20, self.run_(action="read", path="kira/cfg.py"))

    def test_secret_names_settings_and_escape_are_blocked(self):
        for path in (".env", "../data/settings.json", "../../etc/passwd", "kira/../../data/settings.json"):
            with self.assertRaises(ToolError):
                self.run_(action="read", path=path)
        self.assertNotIn(".env", self.run_(action="tree"))
        self.assertNotIn("settings.json", self.run_(action="tree"))

    def test_symlink_out_of_root_is_blocked(self):
        link = self.app / "kira" / "link.py"
        try:
            os.symlink(self.data / "settings.json", link)
        except (OSError, NotImplementedError):
            self.skipTest("symlinks unavailable")
        with self.assertRaises(ToolError):
            self.run_(action="read", path="kira/link.py")

    def test_nothing_is_ever_written(self):
        before = {p: p.read_bytes() for p in Path(self.tmp.name).rglob("*") if p.is_file()}
        for a in ({"action": "tree"}, {"action": "read", "path": "kira/a.py"}, {"action": "search", "query": "ValueError"}, {"action": "logs"}):
            self.run_(**a)
        after = {p: p.read_bytes() for p in Path(self.tmp.name).rglob("*") if p.is_file()}
        self.assertEqual(before, after)
        src = Path(__import__("kira.tools.selfdiag", fromlist=["x"]).__file__).read_text(encoding="utf-8")
        for bad in ('"w"', "'w'", '"a"', "write_text", "write_bytes", "unlink", "rmdir", "os.rename", "os.replace", ".rename(", "os.remove", "shutil"):
            self.assertNotIn(bad, src)

    def test_registered_as_read_level_tool(self):
        from kira.tools.builtin import build_registry
        from kira.tools.registry import READ
        reg = build_registry(PathPolicy({}, self.data, self.app))
        tool = reg.get("kira_files") if hasattr(reg, "get") else reg.tools["kira_files"]
        self.assertEqual(tool.level, READ)

    def test_topic_detection(self):
        from kira.tools.protocol import detect_categories
        self.assertIn("selfdiag", detect_categories("لاگ خودتو بخون ببین چرا ارور میده"))
        self.assertNotIn("selfdiag", detect_categories("سلام حالت چطوره"))


if __name__ == "__main__":
    unittest.main()
