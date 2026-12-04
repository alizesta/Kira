"""Security and evidence tests for KSE-05.1 repository change planning.

These tests are authored for owner execution; this task does not run local tests.
"""
from __future__ import annotations

import unittest

from kira.kse.change_planner import (
    AuthorizedPath, ChangeIntent, EvidenceTarget, PlanStepInput, SelfChangePlanner,
)
from kira.kse.introspection import IndexSnapshot, IndexedFile, SymbolRef


class SelfChangePlannerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.revision = "a" * 40
        self.file = IndexedFile(
            path="kira/services/example.py", sha256="b" * 64, size_bytes=128, kind="python",
            symbols=(SymbolRef(name="BehaviorService", kind="class", line=10),),
        )
        self.docs_file = IndexedFile(
            path="docs/ARCHITECTURE.md", sha256="c" * 64, size_bytes=64, kind="markdown",
        )
        self.snapshot = IndexSnapshot(
            snapshot_id="d" * 64, source_revision=self.revision, index_version="1",
            scanned_at="2026-12-04T00:00:00+00:00", files=(self.file, self.docs_file),
            ownership=(), diagnostics=(), complete=True,
        )
        self.planner = SelfChangePlanner()

    def intent(self, **overrides) -> ChangeIntent:
        values = {
            "goal": "Correct the bounded service behavior.",
            "expected_behavior": "The service returns a deterministic result for valid input.",
            "non_goals": ("No UI changes.",),
            "compatibility_risks": ("Existing callers may depend on the previous edge-case result.",),
            "acceptance_checks": ("Add a focused regression case.", "Preserve the public method signature."),
            "rollback_impact": "Revert the single service-file commit; no persisted data migration.",
            "authorized_paths": (AuthorizedPath("kira/services/example.py", "MODIFY"),),
            "dependencies": ("kira.kse.introspection",),
            "evidence": (EvidenceTarget("kira/services/example.py", ("BehaviorService",)),),
            "steps": (PlanStepInput("Change the bounded service behavior and add a focused regression test.", "LOW"),),
        }
        values.update(overrides)
        return ChangeIntent(**values)

    def test_plan_is_bound_to_revision_hash_symbol_and_exact_path_scope(self) -> None:
        plan = self.planner.create_plan(self.intent(), self.snapshot, current_revision=self.revision, correlation_id="corr-test-1")
        self.assertEqual(plan.base_revision, self.revision)
        self.assertEqual(plan.evidence_refs[0].path, self.file.path)
        self.assertEqual(plan.evidence_refs[0].symbol, "BehaviorService")
        self.assertEqual(plan.evidence_refs[0].line, 10)
        self.assertEqual(plan.affected_paths, ("kira/services/example.py",))
        self.assertEqual(plan.required_approvals, ("OWNER_REVIEW_DIFF", "OWNER_APPROVAL_TO_COMMIT"))
        self.planner.validate_plan(plan, self.snapshot, current_revision=self.revision)

    def test_incomplete_or_stale_snapshot_blocks_planning(self) -> None:
        incomplete = IndexSnapshot(**{**self.snapshot.__dict__, "complete": False})
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            self.planner.create_plan(self.intent(), incomplete, current_revision=self.revision)
        with self.assertRaisesRegex(ValueError, "stale"):
            self.planner.create_plan(self.intent(), self.snapshot, current_revision="e" * 40)

    def test_missing_file_or_symbol_evidence_blocks_planning(self) -> None:
        with self.assertRaisesRegex(ValueError, "not present"):
            self.planner.create_plan(self.intent(evidence=(EvidenceTarget("kira/services/missing.py"),)), self.snapshot, current_revision=self.revision)
        with self.assertRaisesRegex(ValueError, "symbol is absent"):
            self.planner.create_plan(self.intent(evidence=(EvidenceTarget("kira/services/example.py", ("MissingService",)),)), self.snapshot, current_revision=self.revision)

    def test_modify_and_delete_require_direct_evidence(self) -> None:
        with self.assertRaisesRegex(ValueError, "direct source evidence"):
            self.planner.create_plan(
                self.intent(
                    authorized_paths=(AuthorizedPath("docs/ARCHITECTURE.md", "MODIFY"),),
                    evidence=(EvidenceTarget("kira/services/example.py"),),
                ),
                self.snapshot, current_revision=self.revision,
            )

    def test_add_requires_absent_target_and_tracked_parent(self) -> None:
        plan = self.planner.create_plan(
            self.intent(
                authorized_paths=(AuthorizedPath("docs/NEW_PLAN.md", "ADD"),),
                evidence=(EvidenceTarget("docs/ARCHITECTURE.md"),),
            ),
            self.snapshot, current_revision=self.revision,
        )
        self.assertEqual(plan.affected_paths, ("docs/NEW_PLAN.md",))
        with self.assertRaisesRegex(ValueError, "already exists"):
            self.planner.create_plan(
                self.intent(authorized_paths=(AuthorizedPath("docs/ARCHITECTURE.md", "ADD"),), evidence=(EvidenceTarget("docs/ARCHITECTURE.md"),)),
                self.snapshot, current_revision=self.revision,
            )
        with self.assertRaisesRegex(ValueError, "parent directory"):
            self.planner.create_plan(
                self.intent(authorized_paths=(AuthorizedPath("missing/NEW.py", "ADD"),)),
                self.snapshot, current_revision=self.revision,
            )

    def test_traversal_sensitive_and_protected_paths_are_rejected(self) -> None:
        for path in ("../outside.py", "/absolute.py", "kira\\escape.py", "kira/.env", "rust/kse-supervisor/src/main.rs"):
            with self.subTest(path=path):
                with self.assertRaises(ValueError):
                    self.planner.create_plan(
                        self.intent(authorized_paths=(AuthorizedPath(path, "ADD"),)),
                        self.snapshot, current_revision=self.revision,
                    )

    def test_git_metadata_windows_reserved_names_and_case_collisions_are_rejected(self) -> None:
        for path in (".git/config", "docs/CON", "docs/COM1.txt", "docs/trailing."):
            with self.subTest(path=path):
                with self.assertRaises(ValueError):
                    self.planner.create_plan(
                        self.intent(authorized_paths=(AuthorizedPath(path, "ADD"),)),
                        self.snapshot, current_revision=self.revision,
                    )
        with self.assertRaisesRegex(ValueError, "collides by case"):
            self.planner.create_plan(
                self.intent(authorized_paths=(AuthorizedPath("docs/architecture.md", "ADD"),)),
                self.snapshot, current_revision=self.revision,
            )

    def test_secret_material_is_rejected_from_plan_text(self) -> None:
        with self.assertRaisesRegex(ValueError, "secret material"):
            self.planner.create_plan(
                self.intent(goal="Use token=ghp_abcdefghijklmnopqrstuvwxyz123456 to fix this."),
                self.snapshot, current_revision=self.revision,
            )

    def test_plan_tampering_and_snapshot_substitution_are_rejected(self) -> None:
        plan = self.planner.create_plan(self.intent(), self.snapshot, current_revision=self.revision)
        tampered = type(plan)(**{**plan.__dict__, "goal": "Different goal."})
        with self.assertRaisesRegex(ValueError, "digest"):
            self.planner.validate_plan(tampered, self.snapshot, current_revision=self.revision)
        other = IndexSnapshot(**{**self.snapshot.__dict__, "snapshot_id": "f" * 64})
        with self.assertRaisesRegex(ValueError, "snapshot"):
            self.planner.validate_plan(plan, other, current_revision=self.revision)

    def test_plan_rejects_privileged_capabilities(self) -> None:
        with self.assertRaisesRegex(ValueError, "unsupported capability"):
            self.planner.create_plan(
                self.intent(steps=(PlanStepInput("Run an arbitrary command.", "HIGH", ("process.execute_bounded",)),)),
                self.snapshot, current_revision=self.revision,
            )

    def test_bounds_and_duplicate_paths_are_enforced(self) -> None:
        with self.assertRaisesRegex(ValueError, "duplicate path"):
            self.planner.create_plan(
                self.intent(authorized_paths=(
                    AuthorizedPath("kira/services/example.py", "MODIFY"),
                    AuthorizedPath("kira/services/example.py", "MODIFY"),
                )),
                self.snapshot, current_revision=self.revision,
            )
        with self.assertRaisesRegex(ValueError, "At least one acceptance check"):
            self.planner.create_plan(self.intent(acceptance_checks=()), self.snapshot, current_revision=self.revision)


if __name__ == "__main__":
    unittest.main()
