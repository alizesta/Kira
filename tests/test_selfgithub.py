import base64
import io
import json
import os
import unittest
from unittest import mock

from kira.tools.registry import ToolError, SENSITIVE
from kira.tools.selfgithub import SelfGitHubTools, TOKEN_ENV


class SelfGitHubTests(unittest.TestCase):
    def setUp(self):
        self.sent = []
        patcher = mock.patch.dict(os.environ, {TOKEN_ENV: "t"})
        patcher.start()
        self.addCleanup(patcher.stop)
        self.tools = SelfGitHubTools(self.opener)

    def opener(self, req, timeout):
        if req.data:
            self.sent.append(json.loads(req.data))
            data = {"commit": {"html_url": "u"}}
        else:
            data = {"encoding": "base64", "size": 6, "sha": "s", "content": base64.b64encode(b"x = 1\n").decode()}
        return io.BytesIO(json.dumps(data).encode())

    def test_edit_commits_to_new_main_without_ci(self):
        args = {"path": "kira/a.py", "old": "1", "new": "2", "message": "m"}
        self.assertEqual(self.tools.precheck(args), args)
        self.tools.commit(args)
        body = self.sent[0]
        self.assertEqual((body["branch"], body["sha"]), ("new-main", "s"))
        self.assertIn("[skip ci]", body["message"])
        self.assertEqual(base64.b64decode(body["content"]), b"x = 2\n")

    def test_rejects_protected_traversal_and_syntax_errors(self):
        for args in ({"path": ".github/workflows/a.yml"}, {"path": "../a.py"},
                     {"path": "kira/a.py", "old": "1", "new": "("}):
            with self.assertRaises(ToolError):
                self.tools.commit(args)
        self.assertEqual(self.sent, [])

    def test_commit_needs_confirmation(self):
        from kira.tools.access import PathPolicy
        from kira.tools.builtin import build_registry
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            reg = build_registry(PathPolicy({}, Path(d), Path(d)))
            self.assertEqual(reg.get("kira_github_commit").level, SENSITIVE)


if __name__ == "__main__":
    unittest.main()
