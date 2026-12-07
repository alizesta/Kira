"""HNS-108: every writer shares PathPolicy, which resolves links; a link or junction out of the root is refused."""

import os
import tempfile
import unittest
from pathlib import Path

from kira.tools.access import PathPolicy
from kira.tools.registry import ToolError


class PathEscapeTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        base = Path(self.tmp.name)
        self.root, self.outside, data = base / "root", base / "outside", base / "data"
        for d in (self.root, self.outside, data):
            d.mkdir()
        (self.outside / "x.txt").write_text("x")
        self.policy = PathPolicy({"tools_allowed_paths": [str(self.root)]}, data)

    def tearDown(self):
        self.tmp.cleanup()

    def test_directory_link_out_of_root_is_refused(self):
        link = self.root / "jump"
        try:
            os.symlink(self.outside, link, target_is_directory=True)
        except (OSError, NotImplementedError):
            self.skipTest("links unavailable")
        with self.assertRaises(ToolError):
            self.policy.check(str(link / "x.txt"))

    def test_traversal_out_of_root_is_refused(self):
        with self.assertRaises(ToolError):
            self.policy.check(str(self.root / ".." / "outside" / "x.txt"))

    def test_inside_path_is_allowed(self):
        (self.root / "ok.txt").write_text("ok")
        self.assertTrue(self.policy.check(str(self.root / "ok.txt")))


if __name__ == "__main__":
    unittest.main()
