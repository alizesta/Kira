"""Owner-run security tests for KSE-05.2 staged patch generation."""
from __future__ import annotations

import os
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path

from kira.kse.change_planner import (
    AuthorizedPath, ChangeIntent, EvidenceTarget, PlanStepInput, SelfChangePlanner,
)
from kira.kse.introspection import IndexSnapshot, IndexedFile, SymbolRef
from kira.kse.staged_patch import StagedPatchError, StagedPatchService


class StagedPatchServiceTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        base = Path(self.temp.name)
        self.repository = base / "live"
        self.staging = base / "staging"
        self.repository.mkdir()
        self.staging.mkdir()
        (self.staging / ".git").mkdir()
        (self.staging / ".git" / "HEAD").write_text("ref: refs/heads/staging\n", encoding="utf-8")
        self.source = self.repository / "kira" / "example.py"
        self.source.parent.mkdir()
        self.original = "class Example:\n    def value(self):\n        return 1\n"
        self.source.write_text(self.original, encoding="utf-8")
        import hashlib
        digest = hashlib.sha256(self.original.encode("utf-8")).hexdigest()
        self.revision = "a" * 40
        self.snapshot = IndexSnapshot(
            snapshot_id="b" * 64, source_revision=self.revision, index_version="1",
            scanned_at="2026-12-04T00:00:00+00:00",
            files=(IndexedFile(
                path="kira/example.py", sha256=digest, size_bytes=len(self.original),
                kind="python", symbols=(SymbolRef("Example", "classdef", 1),),
            ),),
            ownership=(), diagnostics=(), complete=True,
        )
        self.planner = SelfChangePlanner()
        intent = ChangeIntent(
            goal="Correct the example result.",
            expected_behavior="The method returns two.",
            non_goals=("No public API changes.",),
            compatibility_risks=("Callers may rely on the previous result.",),
            acceptance_checks=("Parse the changed Python source.",),
            rollback_impact="Restore the original file from the pinned revision.",
            authorized_paths=(AuthorizedPath("kira/example.py", "MODIFY"),),
            dependencies=("stdlib",),
            evidence=(EvidenceTarget("kira/example.py", ("Example",)),),
            steps=(PlanStepInput("Change the return value.", "LOW"),),
        )
        self.plan = self.planner.create_plan(intent, self.snapshot, current_revision=self.revision)
        self.service = StagedPatchService()

    def prepare(self, replacement: str):
        return self.service.prepare_patch(
            self.plan, self.snapshot, {"kira/example.py": replacement},
            repository_root=self.repository, staging_worktree=self.staging,
            current_revision=self.revision, staging_revision=self.revision,
        )

    def test_patch_is_created_in_staging_and_live_source_is_unchanged(self) -> None:
        artifact = self.prepare("class Example:\n    def value(self):\n        return 2\n")
        self.service.verify_artifact(artifact)
        self.assertIn("-        return 1", artifact.diff_preview)
        self.assertIn("+        return 2", artifact.diff_preview)
        self.assertEqual(self.source.read_text(encoding="utf-8"), self.original)
        self.assertTrue(Path(artifact.export_path).is_file())
        self.assertTrue(Path(artifact.manifest_path).is_file())
        self.assertTrue(Path(artifact.export_path).is_relative_to(self.staging))

    def test_out_of_plan_path_is_rejected(self) -> None:
        with self.assertRaisesRegex(StagedPatchError, "allowlist"):
            self.service.prepare_patch(
                self.plan, self.snapshot, {"kira/other.py": "print('x')\n"},
                repository_root=self.repository, staging_worktree=self.staging,
                current_revision=self.revision, staging_revision=self.revision,
            )

    def test_source_drift_blocks_staging(self) -> None:
        self.source.write_text("class Example:\n    pass\n", encoding="utf-8")
        with self.assertRaisesRegex(StagedPatchError, "changed since"):
            self.prepare("class Example:\n    def value(self):\n        return 2\n")

    def test_stale_staging_revision_is_rejected(self) -> None:
        with self.assertRaisesRegex(StagedPatchError, "does not match"):
            self.service.prepare_patch(
                self.plan, self.snapshot, {"kira/example.py": self.original},
                repository_root=self.repository, staging_worktree=self.staging,
                current_revision=self.revision, staging_revision="c" * 40,
            )

    def test_staging_inside_live_repository_is_rejected(self) -> None:
        nested = self.repository / "staging"
        nested.mkdir()
        (nested / ".git").mkdir()
        (nested / ".git" / "HEAD").write_text("ref: refs/heads/staging\n", encoding="utf-8")
        with self.assertRaisesRegex(StagedPatchError, "outside the live repository"):
            self.service.prepare_patch(
                self.plan, self.snapshot, {"kira/example.py": self.original + "\n"},
                repository_root=self.repository, staging_worktree=nested,
                current_revision=self.revision, staging_revision=self.revision,
            )

    def test_non_worktree_directory_is_rejected(self) -> None:
        empty = Path(self.temp.name) / "not-a-worktree"
        empty.mkdir()
        with self.assertRaisesRegex(StagedPatchError, "Git worktree"):
            self.service.prepare_patch(
                self.plan, self.snapshot, {"kira/example.py": self.original + "\n"},
                repository_root=self.repository, staging_worktree=empty,
                current_revision=self.revision, staging_revision=self.revision,
            )

    def test_invalid_python_syntax_is_rejected(self) -> None:
        with self.assertRaisesRegex(StagedPatchError, "Syntax-level"):
            self.prepare("class Example(\n")

    def test_trailing_whitespace_is_rejected(self) -> None:
        with self.assertRaisesRegex(StagedPatchError, "Trailing whitespace"):
            self.prepare("class Example:\n    def value(self):  \n        return 2\n")

    def test_tampered_patch_digest_is_rejected(self) -> None:
        artifact = self.prepare("class Example:\n    def value(self):\n        return 2\n")
        tampered = replace(artifact, unified_diff=artifact.unified_diff.replace("return 2", "return 3"))
        with self.assertRaisesRegex(StagedPatchError, "Diff preview differs"):
            self.service.verify_artifact(tampered)

    def test_delete_requires_none_replacement(self) -> None:
        delete_intent = ChangeIntent(
            goal="Remove the obsolete example.",
            expected_behavior="The obsolete file is absent from the staged candidate.",
            non_goals=("No unrelated file changes.",),
            compatibility_risks=("Imports of the removed module must be updated separately.",),
            acceptance_checks=("Review the deletion diff.",),
            rollback_impact="Restore the file from the pinned base revision.",
            authorized_paths=(AuthorizedPath("kira/example.py", "DELETE"),),
            dependencies=("stdlib",),
            evidence=(EvidenceTarget("kira/example.py"),),
            steps=(PlanStepInput("Delete the obsolete module.", "MEDIUM"),),
        )
        delete_plan = self.planner.create_plan(delete_intent, self.snapshot, current_revision=self.revision)
        with self.assertRaisesRegex(StagedPatchError, "DELETE must not include"):
            self.service.prepare_patch(
                delete_plan, self.snapshot, {"kira/example.py": "replacement"},
                repository_root=self.repository, staging_worktree=self.staging,
                current_revision=self.revision, staging_revision=self.revision,
            )

    def test_hostile_repository_paths_are_rejected_before_staging(self) -> None:
        hostile_paths = (
            "../outside.py",
            "kira/../../outside.py",
            "/etc/passwd",
            "C:/Windows/win.ini",
            "C:relative.py",
            r"\\server\share\secret.py",
            "kira/example.py:alternate-stream",
            "kira/CON.txt",
            "kira/trailing.py.",
            "kira/trailing.py ",
        )
        for path in hostile_paths:
            with self.subTest(path=path):
                with self.assertRaises(StagedPatchError):
                    self.service._safe_path(path)

    def test_malformed_persisted_manifest_is_rejected(self) -> None:
        artifact = self.prepare("class Example:\n    def value(self):\n        return 2\n")
        manifest_path = Path(artifact.manifest_path)
        manifest_path.write_bytes(b'{"schema_version":"1.0","files":[')
        with self.assertRaisesRegex(StagedPatchError, "Persisted patch artifact differs"):
            self.service.verify_artifact(artifact)
        self.assertEqual(self.source.read_text(encoding="utf-8"), self.original)

    def test_symlink_escape_inside_staged_worktree_is_rejected(self) -> None:
        artifact = self.prepare("class Example:\n    def value(self):\n        return 2\n")
        worktree = Path(artifact.export_path).parent / "worktree"
        outside = Path(self.temp.name) / "outside-secret.txt"
        outside.write_text("synthetic outside sentinel", encoding="utf-8")
        link = worktree / "kira" / "escape.py"
        try:
            link.symlink_to(outside)
        except (OSError, NotImplementedError) as exc:
            self.skipTest(f"symlink creation is unavailable in this test environment: {type(exc).__name__}")
        with self.assertRaisesRegex(StagedPatchError, "linked or non-regular file"):
            self.service.verify_artifact(artifact)
        self.assertEqual(outside.read_text(encoding="utf-8"), "synthetic outside sentinel")
        self.assertEqual(self.source.read_text(encoding="utf-8"), self.original)

    def test_symlinked_staged_directory_is_rejected_without_following_it(self) -> None:
        artifact = self.prepare("class Example:\n    def value(self):\n        return 2\n")
        worktree = Path(artifact.export_path).parent / "worktree"
        outside = Path(self.temp.name) / "outside-directory"
        outside.mkdir()
        (outside / "sentinel.txt").write_text("outside", encoding="utf-8")
        link = worktree / "escape-directory"
        try:
            link.symlink_to(outside, target_is_directory=True)
        except (OSError, NotImplementedError) as exc:
            self.skipTest(f"directory symlink creation is unavailable: {type(exc).__name__}")
        with self.assertRaisesRegex(StagedPatchError, "linked directory"):
            self.service.verify_artifact(artifact)
        self.assertEqual((outside / "sentinel.txt").read_text(encoding="utf-8"), "outside")

    def test_hard_link_escape_inside_staged_worktree_is_rejected(self) -> None:
        artifact = self.prepare("class Example:\n    def value(self):\n        return 2\n")
        worktree = Path(artifact.export_path).parent / "worktree"
        outside = Path(self.temp.name) / "outside-hardlink-sentinel.txt"
        outside.write_text("outside sentinel remains unchanged", encoding="utf-8")
        alias = worktree / "kira" / "hardlink.py"
        try:
            os.link(outside, alias)
        except (OSError, NotImplementedError) as exc:
            self.skipTest(f"hard-link creation is unavailable on this filesystem: {type(exc).__name__}")
        with self.assertRaisesRegex(StagedPatchError, "linked or non-regular file"):
            self.service.verify_artifact(artifact)
        self.assertEqual(outside.read_text(encoding="utf-8"), "outside sentinel remains unchanged")
        self.assertEqual(self.source.read_text(encoding="utf-8"), self.original)

    def test_persisted_patch_tampering_is_detected(self) -> None:
        artifact = self.prepare("class Example:\n    def value(self):\n        return 2\n")
        Path(artifact.export_path).write_text("tampered", encoding="utf-8")
        self.assertEqual(self.source.read_text(encoding="utf-8"), self.original)
        self.assertNotEqual(Path(artifact.export_path).read_text(encoding="utf-8"), artifact.unified_diff)
        with self.assertRaisesRegex(StagedPatchError, "Persisted patch artifact"):
            self.service.verify_artifact(artifact)


if __name__ == "__main__":
    unittest.main()
