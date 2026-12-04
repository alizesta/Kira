"""Regression tests for bounded, read-only KSE-13.1 review evidence handling."""
from __future__ import annotations

import json
import unittest
from pathlib import Path

from kira.kse.introspection import IndexSnapshot, IndexedFile
from kira.kse.self_review import ReviewCandidate, ReviewScope, SelfReviewService


REVISION = "a" * 40
FILE_HASH = "b" * 64
SNAPSHOT_ID = "c" * 64


def make_snapshot(*, complete: bool = True) -> IndexSnapshot:
    return IndexSnapshot(
        snapshot_id=SNAPSHOT_ID,
        source_revision=REVISION,
        index_version="1",
        scanned_at="2026-12-04T00:00:00+00:00",
        files=(IndexedFile(
            path="kira/sample.py",
            sha256=FILE_HASH,
            size_bytes=128,
            kind="python",
        ),),
        ownership=(),
        diagnostics=(),
        complete=complete,
    )


class SelfReviewServiceTests(unittest.TestCase):
    def setUp(self) -> None:
        self.service = SelfReviewService()
        self.snapshot = make_snapshot()
        self.scope = ReviewScope("ON_REQUEST", paths=("kira/sample.py",))

    def test_revision_matched_source_evidence_produces_likely_finding(self) -> None:
        report = self.service.build_report(
            self.snapshot,
            (ReviewCandidate(
                summary="Potential missing cancellation check.",
                severity="MEDIUM",
                confidence=0.82,
                source_path="kira/sample.py",
                line_start=10,
                line_end=14,
                file_sha256=FILE_HASH,
                status="CONFIRMED",
                affected_symbols=("run_task",),
            ),),
            self.scope,
            current_revision=REVISION,
            correlation_id="review:test",
        )
        payload = report.to_dict()
        finding = payload["findings"][0]
        self.assertEqual(report.status, "COMPLETE")
        self.assertTrue(report.read_only)
        self.assertEqual(finding["status"], "LIKELY")
        self.assertEqual(finding["source_revision"], REVISION)
        self.assertEqual(finding["evidence_refs"][0]["sha256"], FILE_HASH)
        self.assertEqual(finding["evidence_refs"][0]["uri"], "repo://kira/sample.py#L10-L14")
        self.assertEqual(finding["affected_symbols"], ["run_task"])

    def test_missing_or_mismatched_source_evidence_is_hypothesis(self) -> None:
        candidate = ReviewCandidate(
            summary="Possible stale cache invalidation.",
            severity="LOW",
            confidence=0.95,
            source_path="kira/sample.py",
            line_start=2,
            line_end=3,
            file_sha256="d" * 64,
        )
        report = self.service.build_report(
            self.snapshot, (candidate,), self.scope, current_revision=REVISION,
        )
        finding = report.findings[0]
        self.assertEqual(finding["status"], "HYPOTHESIS")
        self.assertLessEqual(finding["confidence"], 0.35)
        self.assertEqual(finding["evidence_refs"][0]["kind"], "event")
        self.assertIn("does not match", finding["failure_scenario"])

    def test_candidate_outside_review_scope_is_not_confirmed(self) -> None:
        candidate = ReviewCandidate(
            summary="Potential unsafe path join.",
            severity="HIGH",
            confidence=0.9,
            source_path="kira/other.py",
            line_start=1,
            line_end=2,
            file_sha256=FILE_HASH,
        )
        report = self.service.build_report(
            self.snapshot, (candidate,), self.scope, current_revision=REVISION,
        )
        self.assertEqual(report.findings[0]["status"], "HYPOTHESIS")

    def test_incomplete_index_or_missing_requested_path_marks_partial_coverage(self) -> None:
        incomplete = make_snapshot(complete=False)
        report = self.service.build_report(incomplete, (), self.scope, current_revision=REVISION)
        self.assertEqual(report.status, "PARTIAL")
        self.assertFalse(report.coverage_complete)
        missing_scope = ReviewScope("PROACTIVE_IDLE", paths=("kira/missing.py",))
        blocked = self.service.build_report(self.snapshot, (), missing_scope, current_revision=REVISION)
        self.assertEqual(blocked.status, "BLOCKED")

    def test_revision_mismatch_and_scope_overflow_are_rejected(self) -> None:
        with self.assertRaisesRegex(ValueError, "current source revision"):
            self.service.build_report(self.snapshot, (), self.scope, current_revision="e" * 40)
        with self.assertRaisesRegex(ValueError, "scope limit"):
            self.service.build_report(
                self.snapshot,
                tuple(
                    ReviewCandidate(summary=f"Candidate {i}", severity="LOW", confidence=0.2)
                    for i in range(2)
                ),
                ReviewScope("ON_REQUEST", max_findings=1),
                current_revision=REVISION,
            )

    def test_secret_like_values_are_redacted_from_finding_text(self) -> None:
        candidate = ReviewCandidate(
            summary="Failure with token=ghp_abcdefghijklmnopqrstuvwxyz123456",
            severity="LOW",
            confidence=0.4,
            failure_scenario="Observed secret=sk-abcdefghijklmnopqrstuvwxyz123456",
        )
        report = self.service.build_report(
            self.snapshot, (candidate,), self.scope, current_revision=REVISION,
        )
        serialized = repr(report.to_dict())
        self.assertNotIn("ghp_abcdefghijklmnopqrstuvwxyz123456", serialized)
        self.assertNotIn("sk-abcdefghijklmnopqrstuvwxyz123456", serialized)
        self.assertIn("[REDACTED]", serialized)

    def test_schema_declares_read_only_report_and_source_linked_findings(self) -> None:
        schema_path = Path(__file__).parents[2] / "kira" / "kse" / "schemas" / "v1" / "workflow.schema.json"
        schema = json.loads(schema_path.read_text(encoding="utf-8"))
        report = schema["$defs"]["SelfReviewReport"]
        self.assertIs(report["properties"]["read_only"]["const"], True)
        self.assertEqual(report["properties"]["findings"]["maxItems"], 100)
        finding = schema["$defs"]["DiagnosticFinding"]["properties"]
        self.assertIn("affected_paths", finding)
        self.assertIn("affected_symbols", finding)


if __name__ == "__main__":
    unittest.main()
