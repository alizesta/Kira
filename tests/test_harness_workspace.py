import tempfile
import unittest
from pathlib import Path

from kira.harness.workspace_binding import close_workspace, open_workspace


class WorkspaceTests(unittest.TestCase):
    def test_lifecycle(self):
        with tempfile.TemporaryDirectory() as d:
            src, par = Path(d, "src"), Path(d, "ws")
            src.mkdir(); par.mkdir()
            (src / "a.py").write_text("x=1")
            (src / ".env").write_text("KEY=1")
            b = open_workspace("r1", src, par)
            self.assertTrue((b.root / "a.py").exists())
            self.assertFalse((b.root / ".env").exists())
            self.assertFalse(b.changed())
            (b.root / "a.py").write_text("x=2")
            self.assertTrue(b.changed())
            self.assertEqual((src / "a.py").read_text(), "x=1")
            self.assertTrue(b.owns(b.root / "a.py"))
            self.assertFalse(b.owns(src / "a.py"))
            with self.assertRaises(ValueError):
                open_workspace("r1", src, par)
            self.assertTrue(close_workspace(b, par))
            self.assertTrue(src.exists())

    def test_cleanup_refuses_foreign(self):
        with tempfile.TemporaryDirectory() as d:
            src, par, other = Path(d, "src"), Path(d, "ws"), Path(d, "o")
            for p in (src, par, other):
                p.mkdir()
            b = open_workspace("r2", src, par)
            self.assertFalse(close_workspace(b, other))
            self.assertTrue(b.root.exists())


if __name__ == "__main__":
    unittest.main()
