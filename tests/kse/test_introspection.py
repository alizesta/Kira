"""Focused security and determinism tests for KSE repository introspection.

These tests are authored for owner execution; the KSE task workflow does not
run local tests or CI on the owner's behalf.
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from kira.kse.introspection import IntrospectionError, SelfIntrospectionService
from kira.kse.tools import SelfIntrospectionTools

FIXTURE_ROOT = Path(__file__).parents[1] / "fixtures" / "kse_introspection"


@unittest.skipUnless(shutil.which("git"), "Git is required for repository snapshot tests")
class SelfIntrospectionTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="kse-introspection-")
        self.root = Path(self.temp.name) / "repo"
        shutil.copytree(FIXTURE_ROOT, self.root)
        (self.root / "malformed.py").unlink()
        shutil.rmtree(self.root / "bad-package")
        self.git("init", "-q")
        self.git("config", "user.email", "kse-tests@example.invalid")
        self.git("config", "user.name", "KSE tests")
        self.git("add", "-A")
        self.git("commit", "-qm", "fixture baseline")
        self.revision = self.git("rev-parse", "HEAD").strip()
        self.assertEqual(SelfIntrospectionService.read_head(self.root), self.revision)
        self.service = SelfIntrospectionService(self.root, self.revision)

    def tearDown(self) -> None:
        self.temp.cleanup()

    def git(self, *args: str) -> str:
        result = subprocess.run(
            ["git", *args],
            cwd=getattr(self, "root", None),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=True,
            shell=False,
            text=True,
        )
        return result.stdout

    def test_index_is_deterministic_and_revision_bound(self) -> None:
        first = self.service.build_index()
        second = self.service.build_index()
        self.assertTrue(first.complete)
        self.assertEqual(first.snapshot_id, second.snapshot_id)
        self.assertEqual(first.source_revision, self.revision)
        self.assertEqual(first.index_version, "1")

    def test_symbol_dependency_owner_and_runtime_queries_have_evidence(self) -> None:
        self.service.build_index()
        symbol = self.service.query("BehaviorEngine", current_revision=self.revision)
        dependency = self.service.query("src.behavior", mode="dependency", current_revision=self.revision)
        owner = self.service.query("SelfIntrospectionService", mode="owner", current_revision=self.revision)
        runtime = self.service.query("python", mode="runtime", current_revision=self.revision)
        rust_runtime = self.service.query("rust", mode="runtime", current_revision=self.revision)
        node_runtime = self.service.query("node", mode="runtime", current_revision=self.revision)
        cargo_member = self.service.query("workspace-member:rust-core", mode="dependency", current_revision=self.revision)
        entry = self.service.query("install.bat", mode="entry_point", current_revision=self.revision)

        self.assertTrue(any(hit.path.endswith("src/behavior.py") and ":3" in hit.evidence for hit in symbol.hits))
        self.assertTrue(any(hit.path.endswith("src/consumer.py") and "src.behavior:1" in hit.evidence for hit in dependency.hits))
        self.assertTrue(any(hit.path.endswith("docs/MODULE_OWNERSHIP.md") for hit in owner.hits))
        self.assertTrue(any(hit.path.endswith("install.bat") for hit in runtime.hits))
        self.assertTrue(any(hit.path.endswith("Cargo.toml") for hit in rust_runtime.hits))
        self.assertTrue(any(hit.path.endswith("package.json") for hit in node_runtime.hits))
        self.assertTrue(any(hit.path.endswith("Cargo.toml") for hit in cargo_member.hits))
        self.assertTrue(any(hit.path.endswith("install.bat") for hit in entry.hits))
        self.assertEqual(symbol.freshness, "CURRENT")
        self.assertEqual(symbol.evidence_status, "FOUND")

    def test_read_only_facade_returns_revision_bound_evidence_without_source_text(self) -> None:
        class GitHubStub:
            def head(self):
                return self_revision

        self_revision = self.revision
        facade = SelfIntrospectionTools(self.root, GitHubStub())
        output = facade.run({"query": "BehaviorEngine", "mode": "symbol", "limit": 5})
        payload = json.loads(output.split("\\n", 1)[1])
        self.assertEqual(payload["freshness"], "CURRENT")
        self.assertEqual(payload["evidence_status"], "FOUND")
        self.assertTrue(payload["hits"])
        self.assertNotIn("class BehaviorEngine", output)

    def test_private_generated_and_secret_files_are_not_indexed(self) -> None:
        snapshot = self.service.build_index()
        paths = {item.path.replace("\\", "/") for item in snapshot.files}
        self.assertFalse(any(path.endswith(".env") for path in paths))
        self.assertFalse(any("/storage/" in path for path in paths))
        self.assertFalse(any("/logs/" in path for path in paths))
        self.assertFalse(any("/dist/" in path for path in paths))
        self.assertNotIn("fixture-secret-that-must-not-be-indexed", repr(snapshot))

    def test_malformed_source_and_manifest_mark_snapshot_incomplete(self) -> None:
        (self.root / "malformed.py").write_text("def broken(:\n    pass\n", encoding="utf-8")
        bad_package = self.root / "bad-package"
        bad_package.mkdir()
        (bad_package / "package.json").write_text('{"name": "broken", "dependencies": ', encoding="utf-8")
        self.git("add", "malformed.py", "bad-package/package.json")
        self.git("commit", "-qm", "add malformed source fixtures")
        revision = self.git("rev-parse", "HEAD").strip()
        service = SelfIntrospectionService(self.root, revision)
        snapshot = service.build_index()
        self.assertFalse(snapshot.complete)
        self.assertTrue(any(item.startswith("PYTHON_PARSE_FAILED:malformed.py:") for item in snapshot.diagnostics))
        self.assertIn("MANIFEST_PARSE_FAILED:bad-package/package.json", snapshot.diagnostics)
        repeated = service.build_index()
        self.assertFalse(repeated.complete)
        unavailable = service.query("MissingSymbol", current_revision=revision)
        self.assertEqual(unavailable.evidence_status, "UNAVAILABLE_INCOMPLETE")

    def test_stale_revision_and_dirty_tree_fail_closed(self) -> None:
        (self.root / "src" / "behavior.py").write_text("class Changed: pass\n", encoding="utf-8")
        with self.assertRaises(IntrospectionError):
            self.service.build_index()

    def test_query_reports_stale_when_caller_revision_moves(self) -> None:
        self.service.build_index()
        result = self.service.query("BehaviorEngine", current_revision="f" * 40)
        self.assertEqual(result.freshness, "STALE")

    def test_path_traversal_is_rejected(self) -> None:
        with self.assertRaises(IntrospectionError):
            self.service._safe_file("../outside.py")

    def test_symlink_is_rejected_when_platform_supports_symlinks(self) -> None:
        if os.name == "nt":
            self.skipTest("Windows symlink creation requires environment-specific privileges")
        outside = Path(self.temp.name) / "outside.py"
        outside.write_text("class Outside: pass\n", encoding="utf-8")
        link = self.root / "linked.py"
        link.symlink_to(outside)
        self.git("add", "linked.py")
        self.git("commit", "-qm", "add symlink fixture")
        service = SelfIntrospectionService(self.root, self.git("rev-parse", "HEAD").strip())
        snapshot = service.build_index()
        self.assertTrue(any(item.startswith("UNREADABLE_OR_UNSAFE:linked.py") for item in snapshot.diagnostics))
        self.assertNotIn("linked.py", {item.path for item in snapshot.files})

    def test_windows_junction_is_rejected_when_available(self) -> None:
        if os.name != "nt":
            self.skipTest("Windows junction test")
        outside = Path(self.temp.name) / "outside"
        outside.mkdir()
        (outside / "escape.py").write_text("class Outside: pass\n", encoding="utf-8")
        junction = self.root / "junction"
        command = 'mklink /J "{}" "{}"'.format(junction, outside)
        result = subprocess.run(["cmd.exe", "/c", command], stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
        if result.returncode != 0:
            self.skipTest("Junction creation is unavailable in this environment")
        try:
            with self.assertRaises(IntrospectionError):
                self.service._safe_file("junction/escape.py")
        finally:
            junction.rmdir()

    def test_file_budget_marks_snapshot_incomplete(self) -> None:
        limited = SelfIntrospectionService(self.root, self.revision, max_files=1)
        snapshot = limited.build_index()
        self.assertFalse(snapshot.complete)
        self.assertIn("MAX_FILES_REACHED", snapshot.diagnostics)

    def test_stale_index_is_not_silently_rebuilt_against_new_head(self) -> None:
        self.service.build_index()
        (self.root / "src" / "new_file.py").write_text("VALUE = 1\n", encoding="utf-8")
        self.git("add", "src/new_file.py")
        self.git("commit", "-qm", "move head")
        with self.assertRaises(IntrospectionError):
            self.service.build_index()


if __name__ == "__main__":
    unittest.main()
