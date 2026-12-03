import base64
import io
import json
import os
import urllib.error
import urllib.parse
import unittest
from unittest import mock

from kira.tools.registry import ToolError, SENSITIVE, ToolRegistry, Tool, NEEDS_CONFIRM, OK
from kira.tools.selfgithub import SelfGitHubTools, TOKEN_ENV


class FakeGitHub:
    def __init__(self):
        self.head = "a" * 40
        self.files = {"kira/a.py": "x = 1\n"}
        self.blobs = {"kira/a.py": "b" * 40}
        self.requests = []
        self.blob_calls = 0
        self.tree_calls = 0
        self.commit_calls = 0
        self.ref_updates = 0
        self.next_commit = "d" * 40
        self.target_sha = "f" * 40
        self.parent_sha = "0" * 40
        self.target_message = "kira: test change"
        self.content_refs = {
            ("kira/a.py", self.target_sha): ("x = 1\n", "b" * 40),
            ("kira/a.py", self.parent_sha): ("x = 0\n", "c" * 40),
        }

    def opener(self, req, timeout):
        method = req.method
        url = urllib.parse.urlsplit(req.full_url)
        body = json.loads(req.data.decode("utf-8")) if req.data else None
        self.requests.append((method, url.path + ("?" + url.query if url.query else ""), body))
        path = url.path

        if path.endswith("/git/ref/heads/new-main") and method == "GET":
            data = {"object": {"sha": self.head}}
        elif path.endswith("/git/refs/heads/new-main") and method == "PATCH":
            self.head = body["sha"]
            self.ref_updates += 1
            data = {"object": {"sha": self.head}}
        elif "/contents/" in path and method == "GET":
            rel = urllib.parse.unquote(path.split("/contents/", 1)[1])
            ref = urllib.parse.parse_qs(url.query).get("ref", ["new-main"])[0]
            if (rel, ref) in self.content_refs:
                content, blob_sha = self.content_refs[(rel, ref)]
            elif rel in self.files:
                content, blob_sha = self.files[rel], self.blobs[rel]
            else:
                raise urllib.error.HTTPError(req.full_url, 404, "Not Found", None, io.BytesIO())
            raw = content.encode("utf-8")
            data = {
                "encoding": "base64",
                "size": len(raw),
                "sha": blob_sha,
                "content": base64.b64encode(raw).decode("ascii"),
            }
        elif path.endswith("/git/commits/" + self.head) and method == "GET":
            data = {"tree": {"sha": "c" * 40}}
        elif path.endswith("/git/blobs") and method == "POST":
            self.blob_calls += 1
            data = {"sha": f"{self.blob_calls:040x}"}
        elif path.endswith("/git/trees") and method == "POST":
            self.tree_calls += 1
            data = {"sha": "e" * 40}
        elif path.endswith("/git/commits") and method == "POST":
            self.commit_calls += 1
            data = {"sha": self.next_commit, "html_url": "https://github.com/alizesta/Kira/commit/" + self.next_commit}
        elif path.endswith("/search/code") and method == "GET":
            data = {
                "items": [{
                    "path": "kira/a.py",
                    "html_url": "https://github.com/alizesta/Kira/blob/new-main/kira/a.py",
                    "text_matches": [{"fragment": "class Example: pass"}],
                }]
            }
        elif path.endswith("/commits") and method == "GET":
            data = [{
                "sha": "d" * 40,
                "commit": {"message": "kira: test change", "author": {"date": "2026-12-04T00:00:00Z"}},
                "html_url": "https://github.com/alizesta/Kira/commit/" + "d" * 40,
            }]
        elif "/commits/" in path and method == "GET":
            data = {
                "sha": self.target_sha,
                "commit": {"message": self.target_message},
                "parents": [{"sha": self.parent_sha}],
                "files": [{"filename": "kira/a.py", "status": "modified", "sha": "b" * 40}],
            }
        elif "/compare/" in path and method == "GET":
            data = {"status": "ahead"}
        else:
            raise AssertionError(f"Unexpected GitHub API request: {method} {req.full_url}")

        return io.BytesIO(json.dumps(data).encode("utf-8"))


class SelfGitHubTests(unittest.TestCase):
    def setUp(self):
        patcher = mock.patch.dict(os.environ, {TOKEN_ENV: "test-token"})
        patcher.start()
        self.addCleanup(patcher.stop)
        self.api = FakeGitHub()
        self.tools = SelfGitHubTools(self.api.opener)

    def test_single_file_commit_uses_atomic_git_data_and_approval_binding(self):
        args = {"path": "kira/a.py", "old": "1", "new": "2", "message": "m"}
        prepared = self.tools.precheck(args)
        self.assertEqual(prepared["_kse_head"], "a" * 40)
        preview = self.tools.summary(prepared)
        self.assertIn("-x = 1", preview)
        self.assertIn("+x = 2", preview)

        result = self.tools.commit(prepared)
        self.assertIn("https://github.com/alizesta/Kira/commit/", result)
        methods = [(method, path) for method, path, _ in self.api.requests]
        self.assertIn(("POST", "/repos/alizesta/Kira/git/blobs"), methods)
        self.assertIn(("POST", "/repos/alizesta/Kira/git/trees"), methods)
        self.assertIn(("POST", "/repos/alizesta/Kira/git/commits"), methods)
        self.assertIn(("PATCH", "/repos/alizesta/Kira/git/refs/heads/new-main"), methods)
        commit_body = next(body for method, path, body in self.api.requests if method == "POST" and path.endswith("/git/commits"))
        self.assertIn("[skip ci]", commit_body["message"])
        self.assertEqual(self.api.ref_updates, 1)

    def test_approval_is_rejected_if_branch_moves_after_preview(self):
        prepared = self.tools.precheck({"path": "kira/a.py", "old": "1", "new": "2", "message": "m"})
        self.api.head = "9" * 40
        with self.assertRaises(ToolError):
            self.tools.commit(prepared)
        self.assertEqual(self.api.ref_updates, 0)
        self.assertEqual(self.api.commit_calls, 0)

    def test_commit_without_prepared_owner_approval_is_rejected(self):
        with self.assertRaises(ToolError):
            self.tools.commit({"path": "kira/a.py", "old": "1", "new": "2", "message": "m"})
        self.assertEqual(self.api.ref_updates, 0)

    def test_multi_file_change_is_one_atomic_commit(self):
        args = {
            "files": [
                {"path": "kira/a.py", "old": "1", "new": "2"},
                {"path": "kira/b.py", "content": "y = 3\n"},
            ],
            "message": "two file update",
        }
        prepared = self.tools.precheck_batch(args)
        preview = self.tools.summary_batch(prepared)
        self.assertIn("kira/a.py", preview)
        self.assertIn("kira/b.py", preview)
        result = self.tools.commit_batch(prepared)
        self.assertIn("ثبت اتمیک 2 فایل", result)
        self.assertEqual(self.api.blob_calls, 2)
        self.assertEqual(self.api.tree_calls, 1)
        self.assertEqual(self.api.commit_calls, 1)
        self.assertEqual(self.api.ref_updates, 1)

    def test_rejects_protected_traversal_and_syntax_errors(self):
        for args in (
            {"path": ".github/workflows/a.yml"},
            {"path": "../a.py"},
            {"path": "kira/a.py", "old": "1", "new": "("},
        ):
            with self.assertRaises(ToolError):
                self.tools.prepare(args)
        self.assertEqual(self.api.ref_updates, 0)

    def test_search_and_history_use_fixed_repository(self):
        search = self.tools.search({"query": "BehaviorEngine"})
        history = self.tools.history()
        self.assertIn("kira/a.py", search)
        self.assertIn("دادهٔ غیرقابل‌اعتماد", search)
        self.assertIn("d" * 12, history)
        search_request = next(item for item in self.api.requests if "/search/code" in item[1])
        self.assertIn("repo:alizesta/Kira", urllib.parse.parse_qs(urllib.parse.urlsplit(
            "https://api.github.com" + search_request[1]
        ).query).get("q", [""])[0])

    def test_revert_rejects_non_kira_commit(self):
        self.api.target_message = "manual change"
        with self.assertRaises(ToolError):
            self.tools.prepare_revert({"commit": self.api.target_sha})
        self.assertEqual(self.api.ref_updates, 0)

    def test_revert_previews_and_publishes_a_new_commit(self):
        args = {"commit": self.api.target_sha}
        prepared = self.tools.prepare_revert(args)
        preview = self.tools.summary_revert(prepared)
        self.assertIn("-x = 1", preview)
        self.assertIn("+x = 0", preview)
        result = self.tools.revert(prepared)
        self.assertIn("Revert در یک Commit جدید", result)
        self.assertEqual(self.api.ref_updates, 1)
        commit_body = next(body for method, path, body in self.api.requests if method == "POST" and path.endswith("/git/commits"))
        self.assertIn("kira: revert", commit_body["message"])
        self.assertIn("[skip ci]", commit_body["message"])

    def test_registry_preserves_private_approval_binding_until_confirmation(self):
        registry = ToolRegistry()

        def precheck(args):
            if args.get("_kse_head"):
                self.assertEqual(args["_kse_head"], "a" * 40)
                self.assertEqual(args["_kse_digest"], "b" * 64)
                return args
            return {**args, "_kse_head": "a" * 40, "_kse_digest": "b" * 64}

        registry.register(Tool(
            "kira_github_fake", "test approval binding", lambda args: "committed",
            (), SENSITIVE, confirm_summary=lambda args: "full diff",
            precheck=precheck,
        ))
        pending = registry.execute("kira_github_fake", {})
        self.assertEqual(pending.status, NEEDS_CONFIRM)
        self.assertEqual(pending.args["_kse_digest"], "b" * 64)
        registry.access.grant("kira_github_fake", pending.args)
        result = registry.execute("kira_github_fake", pending.args, confirmed=True)
        self.assertEqual(result.status, OK)
        self.assertEqual(result.text, "committed")

    def test_commit_tools_require_sensitive_confirmation(self):
        from kira.tools.access import PathPolicy
        from kira.tools.builtin import build_registry
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            reg = build_registry(PathPolicy({}, Path(d), Path(d)))
            for name in ("kira_github_commit", "kira_github_batch_commit", "kira_github_revert"):
                self.assertEqual(reg.get(name).level, SENSITIVE)
            for name in ("kira_github_search", "kira_github_history"):
                self.assertLess(reg.get(name).level, SENSITIVE)


if __name__ == "__main__":
    unittest.main()
