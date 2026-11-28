import tempfile
import unittest
from pathlib import Path

from kira.tools.access import PathPolicy
from kira.tools.registry import ToolError
from kira.tools.selffix import SelfFixTools, STAGE


class SelfFixStagingTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        base = Path(self.tmp.name)
        self.app, self.data = base / "app", base / "data"
        (self.app / "kira").mkdir(parents=True)
        self.data.mkdir()
        self.orig = self.app / "kira" / "a.py"
        self.orig.write_text("def f():\n    return 1\n", encoding="utf-8")
        (self.app / ".env").write_text("K=1", encoding="utf-8")
        (self.data / "settings.json").write_text("{}", encoding="utf-8")
        self.tool = SelfFixTools(PathPolicy({}, self.data, self.app))

    def tearDown(self):
        self.tmp.cleanup()

    def run_(self, **a):
        return self.tool.run(a)

    def snapshot(self):
        return {p: p.read_bytes() for p in Path(self.tmp.name).rglob("*") if p.is_file() and STAGE not in p.parts}

    def test_edit_changes_only_the_copy(self):
        before = self.snapshot()
        out = self.run_(action="edit", path="kira/a.py", old="return 1", new="return 2")
        self.assertIn("نحو پایتون سالم", out)
        staged = self.app / STAGE / "latest" / "kira" / "a.py"
        self.assertIn("return 2", staged.read_text(encoding="utf-8"))
        self.assertEqual(before, self.snapshot())                      # originals (and settings) untouched
        self.assertIn("تغییر کرده", (self.app / STAGE / "latest" / "CHANGES.txt").read_text(encoding="utf-8"))
        self.assertIn("+    return 2", self.run_(action="diff"))

    def test_syntax_error_is_reported(self):
        self.assertIn("خطای نحوی", self.run_(action="write", path="kira/a.py", content="def f(:\n"))

    def test_edit_needs_exactly_one_match(self):
        with self.assertRaises(ToolError):
            self.run_(action="edit", path="kira/a.py", old="nope", new="x")
        self.orig.write_text("a\na\n", encoding="utf-8")
        with self.assertRaises(ToolError):
            self.run_(action="edit", path="kira/a.py", old="a", new="b")

    def test_new_file_and_list(self):
        self.run_(action="write", path="kira/new_mod.py", content="x = 1\n")
        self.assertIn("فایل جدید", (self.app / STAGE / "latest" / "CHANGES.txt").read_text(encoding="utf-8"))
        self.assertIn("kira/new_mod.py", self.run_(action="list", name="latest"))
        self.assertIn("latest", self.run_(action="list"))

    def test_blocked_targets(self):
        for path in (".env", "../data/settings.json", "../../etc/passwd", f"{STAGE}/latest/kira/a.py", "logs/x.jsonl"):
            with self.assertRaises(ToolError):
                self.run_(action="write", path=path, content="x")
        for name in ("../..", "../../evil", "..\\..\\evil"):
            self.run_(action="write", path="kira/a.py", content="x = 1\n", name=name)
        self.assertFalse((Path(self.tmp.name) / "evil").exists())
        self.assertEqual({p for p in (self.app / STAGE).iterdir()}, {p for p in (self.app / STAGE).iterdir() if p.is_dir()})
        self.assertTrue(all(p.resolve().is_relative_to((self.app / STAGE).resolve()) for p in (self.app / STAGE).rglob("*")))

    def test_hidden_key_marker_is_never_written(self):
        with self.assertRaises(ToolError):
            self.run_(action="write", path="kira/a.py", content='k = "[پنهان‌شده]"\n')

    def test_registered_as_action_level(self):
        from kira.tools.builtin import build_registry
        from kira.tools.registry import ACTION
        reg = build_registry(PathPolicy({}, self.data, self.app))
        tool = reg.get("kira_fix") if hasattr(reg, "get") else reg.tools["kira_fix"]
        self.assertEqual(tool.level, ACTION)


if __name__ == "__main__":
    unittest.main()
