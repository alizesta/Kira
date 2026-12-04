"""Regression tests for KSE-13.2 evidence validation, deduplication and priority."""
from __future__ import annotations

import unittest

from kira.kse.introspection import IndexSnapshot, IndexedFile
from kira.kse.review_validation import (
    FindingValidationService,
    ReviewEvidence,
    RiskFactors,
)
from kira.kse.self_review import ReviewCandidate, ReviewScope, SelfReviewService


REVISION = "a" * 40
FILE_HASH = "b" * 64
SNAPSHOT_ID = "c" * 64


def snapshot() -> IndexSnapshot:
    return IndexSnapshot(
        snapshot_id=SNAPSHOT_ID,
        source_revision=REVISION,
        index_version="1",
        scanned_at="2026-12-04T00:00:00+00:00",
        files=(IndexedFile("kira/sample.py", FILE_HASH, 128, "python"),),
        ownership=(),
        diagnostics=(),
        complete=True,
    )


def source_report(*candidates: ReviewCandidate):
    index = snapshot()
    scope = ReviewScope("ON_REQUEST", paths=("kira/sample.py",))
    report = SelfReviewService().build_report(
        index, candidates, scope, current_revision=REVISION,
    )
    return index, report


def make_test_evidence() -> ReviewEvidence:
    return ReviewEvidence(
        ref_id="test:run-1",
        kind="validation",
        revision=REVISION,
        sha256="d" * 64,
        uri="validation://run/1",
        evidence_type="TEST_RESULT",
        relation="SUPPORTS",
    )


class FindingValidationTests(unittest.TestCase):
    def test_source_only_finding_remains_likely_not_confirmed(self) -> None:
        index, report = source_report(ReviewCandidate(
            summary="Potential cancellation leak.",
            severity="HIGH",
            confidence=0.82,
            source_path="kira/sample.py",
            line_start=10,
            line_end=14,
            file_sha256=FILE_HASH,
            status="LIKELY",
            affected_symbols=("run_task",),
        ))
        result = FindingValidationService().assess(
            report, index, current_revision=REVISION,
        )
        assessment = result.assessments[0]
        self.assertEqual(assessment.status, "LIKELY")
        self.assertIn("SOURCE", assessment.evidence_types)
        self.assertNotIn("TEST_RESULT", assessment.evidence_types)

    def test_confirmation_requires_independently_verified_test_or_fault_evidence(self) -> None:
        index, report = source_report(ReviewCandidate(
            summary="Potential cancellation leak.",
            severity="HIGH",
            confidence=0.82,
            source_path="kira/sample.py",
            line_start=10,
            line_end=14,
            file_sha256=FILE_HASH,
            status="LIKELY",
        ))
        finding_id = report.findings[0]["finding_id"]
        verifier = lambda evidence, _snapshot, _finding: evidence.uri == "validation://run/1"
        result = FindingValidationService(verifier).assess(
            report,
            index,
            evidence_by_finding={finding_id: (make_test_evidence(),)},
            current_revision=REVISION,
        )
        self.assertEqual(result.assessments[0].status, "CONFIRMED")
        self.assertIn("INDEPENDENT_TEST_OR_FAULT_SUPPORT", result.assessments[0].rationale)
        self.assertEqual(result.ignored_evidence_count, 0)

    def test_existing_test_source_is_not_mistaken_for_an_executed_test_result(self) -> None:
        index, report = source_report(ReviewCandidate(
            summary="Potential cancellation leak.",
            severity="HIGH",
            confidence=0.82,
            source_path="kira/sample.py",
            line_start=10,
            line_end=14,
            file_sha256=FILE_HASH,
        ))
        finding_id = report.findings[0]["finding_id"]
        test_source = ReviewEvidence(
            ref_id="file:test-source",
            kind="file",
            revision=REVISION,
            sha256="e" * 64,
            uri="repo://tests/test_sample.py#L20-L28",
            evidence_type="TEST_SOURCE",
            relation="SUPPORTS",
        )
        verifier = lambda _evidence, _snapshot, _finding: True
        result = FindingValidationService(verifier).assess(
            report,
            index,
            evidence_by_finding={finding_id: (test_source,)},
            current_revision=REVISION,
        )
        self.assertEqual(result.assessments[0].status, "LIKELY")
        self.assertIn("TEST_SOURCE", result.assessments[0].evidence_types)
        self.assertNotIn("TEST_RESULT", result.assessments[0].evidence_types)

    def test_unverified_or_untrusted_corroboration_is_ignored(self) -> None:
        index, report = source_report(ReviewCandidate(
            summary="Potential cancellation leak.",
            severity="HIGH",
            confidence=0.82,
            source_path="kira/sample.py",
            line_start=10,
            line_end=14,
            file_sha256=FILE_HASH,
        ))
        finding_id = report.findings[0]["finding_id"]
        result = FindingValidationService().assess(
            report,
            index,
            evidence_by_finding={finding_id: (make_test_evidence(),)},
            current_revision=REVISION,
        )
        self.assertEqual(result.assessments[0].status, "LIKELY")
        self.assertEqual(result.ignored_evidence_count, 1)
        self.assertNotIn("TEST_RESULT", result.assessments[0].evidence_types)

    def test_correlated_findings_merge_and_keep_all_evidence_and_ids(self) -> None:
        index, report = source_report(
            ReviewCandidate(
                summary="Potential cancellation leak.",
                severity="HIGH",
                confidence=0.7,
                source_path="kira/sample.py",
                line_start=10,
                line_end=14,
                file_sha256=FILE_HASH,
                affected_symbols=("run_task",),
            ),
            ReviewCandidate(
                summary="Potential cancellation leak.",
                severity="HIGH",
                confidence=0.8,
                source_path="kira/sample.py",
                line_start=12,
                line_end=16,
                file_sha256=FILE_HASH,
                affected_symbols=("run_task",),
            ),
        )
        result = FindingValidationService().assess(
            report, index, current_revision=REVISION,
        )
        self.assertEqual(result.input_finding_count, 2)
        self.assertEqual(result.deduplicated_finding_count, 1)
        self.assertEqual(len(result.assessments), 1)
        self.assertEqual(len(result.assessments[0].finding_ids), 2)
        self.assertEqual(len(result.assessments[0].evidence_refs), 2)
        self.assertIn("CORRELATED_DUPLICATES_MERGED", result.assessments[0].rationale)

    def test_contradictory_evidence_downgrades_and_is_reported(self) -> None:
        index, report = source_report(ReviewCandidate(
            summary="Potential cancellation leak.",
            severity="MEDIUM",
            confidence=0.8,
            source_path="kira/sample.py",
            line_start=10,
            line_end=14,
            file_sha256=FILE_HASH,
        ))
        finding_id = report.findings[0]["finding_id"]
        support = make_test_evidence()
        contradiction = ReviewEvidence(
            ref_id="fault:counter-1",
            kind="event",
            revision=REVISION,
            sha256="e" * 64,
            uri="event://counter-evidence/1",
            evidence_type="FAULT",
            relation="CONTRADICTS",
        )
        verifier = lambda _evidence, _snapshot, _finding: True
        result = FindingValidationService(verifier).assess(
            report,
            index,
            evidence_by_finding={finding_id: (support, contradiction)},
            current_revision=REVISION,
        )
        assessment = result.assessments[0]
        self.assertEqual(assessment.status, "LIKELY")
        self.assertTrue(assessment.conflicting_evidence)
        self.assertIn("CONTRADICTING_EVIDENCE_PRESENT", assessment.rationale)

    def test_no_source_anchor_cannot_be_confirmed_even_with_test_result(self) -> None:
        index, report = source_report(ReviewCandidate(
            summary="Possible race in an unknown call site.",
            severity="CRITICAL",
            confidence=0.99,
        ))
        finding_id = report.findings[0]["finding_id"]
        verifier = lambda _evidence, _snapshot, _finding: True
        result = FindingValidationService(verifier).assess(
            report,
            index,
            evidence_by_finding={finding_id: (make_test_evidence(),)},
            current_revision=REVISION,
        )
        self.assertEqual(result.assessments[0].status, "HYPOTHESIS")
        self.assertLessEqual(result.assessments[0].confidence, 0.35)

    def test_revision_mismatch_is_rejected(self) -> None:
        index, report = source_report()
        with self.assertRaisesRegex(ValueError, "current source revision"):
            FindingValidationService().assess(
                report, index, current_revision="f" * 40,
            )

    def test_priority_uses_impact_exploitability_confidence_and_regression_risk(self) -> None:
        index, report = source_report(
            ReviewCandidate(
                summary="Critical remotely reachable issue.",
                severity="CRITICAL",
                confidence=0.9,
                source_path="kira/sample.py",
                line_start=10,
                line_end=14,
                file_sha256=FILE_HASH,
            ),
            ReviewCandidate(
                summary="Minor local formatting concern.",
                severity="LOW",
                confidence=0.4,
                source_path="kira/sample.py",
                line_start=20,
                line_end=22,
                file_sha256=FILE_HASH,
            ),
        )
        risks = {
            report.findings[0]["finding_id"]: RiskFactors(1.0, 1.0, 0.9),
            report.findings[1]["finding_id"]: RiskFactors(0.1, 0.1, 0.1),
        }
        result = FindingValidationService().assess(
            report, index, risk_by_finding=risks, current_revision=REVISION,
        )
        self.assertEqual(result.assessments[0].severity, "CRITICAL")
        self.assertGreater(result.assessments[0].priority_score, result.assessments[1].priority_score)
        self.assertEqual(result.assessments[0].priority, "P0")

    def test_snapshot_mismatch_and_unknown_finding_evidence_are_rejected(self) -> None:
        index, report = source_report(ReviewCandidate(
            summary="Potential cache issue.",
            severity="LOW",
            confidence=0.3,
            source_path="kira/sample.py",
            line_start=1,
            line_end=2,
            file_sha256=FILE_HASH,
        ))
        bad_snapshot = IndexSnapshot(
            snapshot_id="f" * 64,
            source_revision=REVISION,
            index_version="1",
            scanned_at="2026-12-04T00:00:00+00:00",
            files=index.files,
            ownership=(),
            diagnostics=(),
            complete=True,
        )
        with self.assertRaisesRegex(ValueError, "snapshot do not match"):
            FindingValidationService().assess(
                report, bad_snapshot, current_revision=REVISION,
            )
        with self.assertRaisesRegex(ValueError, "unknown finding IDs"):
            FindingValidationService().assess(
                report,
                index,
                evidence_by_finding={"unknown": (make_test_evidence(),)},
                current_revision=REVISION,
            )


if __name__ == "__main__":
    unittest.main()
