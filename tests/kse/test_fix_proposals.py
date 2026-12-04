"""Owner-run security tests for KSE-13.3 approval-gated fix proposals."""
from __future__ import annotations

import hashlib
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path

from kira.kse.change_planner import (
    AuthorizedPath,
    ChangeIntent,
    EvidenceTarget,
    PlanStepInput,
    SelfChangePlanner,
)
from kira.kse.fix_proposals import (
    FixProposalError,
    FixProposalService,
)
from kira.kse.introspection import IndexSnapshot, IndexedFile
from kira.kse.review_validation import (
    FindingAssessment,
    ReviewValidationReport,
)
from kira.kse.staged_patch import StagedPatchService


REVISION = "a" * 40
SOURCE_TEXT = "def value():\n    return 1\n"
SOURCE_SHA = hashlib.sha256(SOURCE_TEXT.encode("utf-8")).hexdigest()
SNAPSHOT_ID = "b" * 64
TEST_RESULT_SHA = "c" * 64
FINGERPRINT = "d" * 64


class _AuditJournal:
    def __init__(self, *, fail_on: str | None = None) -> None:
        self.events: list[dict[str, object]] = []
        self.fail_on = fail_on

    def append(self, **kwargs):
        if kwargs["event_type"] == self.fail_on:
            raise OSError("simulated audit failure")
        self.events.append(kwargs)
        return kwargs


class _AssessmentVerifier:
    def __init__(self, accepted: bool = True) -> None:
        self.accepted = accepted
        self.calls = 0

    def __call__(self, report, assessment, snapshot) -> bool:
        self.calls += 1
        return self.accepted


class _StageApprovalVerifier:
    def __init__(self, accepted: bool = True) -> None:
        self.accepted = accepted
        self.calls = 0

    def verify_and_consume(self, approval, proposal) -> bool:
        self.calls += 1
        if not self.accepted:
            return False
        return (
            approval.get("proposal_id") == proposal.proposal_id
            and approval.get("plan_sha256") == proposal.plan.plan_sha256
            and approval.get("source_revision") == proposal.source_revision
        )


def _snapshot() -> IndexSnapshot:
    return IndexSnapshot(
        snapshot_id=SNAPSHOT_ID,
        source_revision=REVISION,
        index_version="1",
        scanned_at="2026-12-04T00:00:00+00:00",
        files=(
            IndexedFile(
                path="kira/sample.py",
                sha256=SOURCE_SHA,
                size_bytes=len(SOURCE_TEXT.encode("utf-8")),
                kind="python",
            ),
        ),
        ownership=(),
        diagnostics=(),
        complete=True,
    )


def _report(*, status: str = "CONFIRMED") -> tuple[ReviewValidationReport, FindingAssessment]:
    assessment = FindingAssessment(
        fingerprint=FINGERPRINT,
        finding_ids=("finding:sample-1",),
        status=status,
        severity="LOW",
        confidence=0.94,
        priority_score=32.0,
        priority="P3",
        evidence_refs=(
            {
                "ref_id": "source:sample-1",
                "kind": "file",
                "revision": REVISION,
                "sha256": SOURCE_SHA,
                "uri": "repo://kira/sample.py#L1-L2",
            },
            {
                "ref_id": "test:sample-1",
                "kind": "validation",
                "revision": REVISION,
                "sha256": TEST_RESULT_SHA,
                "uri": "validation://run/sample-1",
            },
        ),
        evidence_types=("SOURCE", "TEST_RESULT"),
        affected_paths=("kira/sample.py",),
        affected_symbols=("value",),
        conflicting_evidence=False,
        rationale=("SOURCE_REVISION_MATCHED", "INDEPENDENT_TEST_OR_FAULT_SUPPORT"),
    )
    report = ReviewValidationReport(
        report_id="review-validation:sample-1",
        source_revision=REVISION,
        source_review_id="review:sample-1",
        status="COMPLETE",
        assessments=(assessment,),
        input_finding_count=1,
        deduplicated_finding_count=0,
        correlation_id="corr:fix-sample-1",
        created_at="2026-12-04T00:00:00+00:00",
        ignored_evidence_count=0,
    )
    return report, assessment


def _intent() -> ChangeIntent:
    return ChangeIntent(
        goal="Correct the deterministic sample result.",
        expected_behavior="The value function returns two.",
        non_goals=("No public API changes.",),
        compatibility_risks=("Callers may depend on the current return value.",),
        acceptance_checks=(
            "Add a focused regression test for the corrected return value.",
            "Preserve the public function signature.",
        ),
        rollback_impact="Revert the single source-file patch; no data migration is involved.",
        authorized_paths=(AuthorizedPath("kira/sample.py", "MODIFY"),),
        dependencies=("stdlib",),
        evidence=(EvidenceTarget("kira/sample.py"),),
        steps=(
            PlanStepInput(
                "Make the one-line return-value correction and add a focused regression test.",
                "LOW",
            ),
        ),
    )


def _approval(proposal) -> dict[str, str]:
    return {
        "schema_version": "1.0",
        "approval_id": "approval:fix-stage-1",
        "purpose": "FIX_STAGE",
        "proposal_id": proposal.proposal_id,
        "proposal_sha256": proposal.proposal_sha256,
        "plan_sha256": proposal.plan.plan_sha256,
        "source_revision": proposal.source_revision,
        "correlation_id": proposal.correlation_id,
        "expires_at": (datetime.now(timezone.utc) + timedelta(minutes=5)).isoformat(),
    }


class FixProposalServiceTests(unittest.TestCase):
    def setUp(self) -> None:
        self.snapshot = _snapshot()
        self.report, self.assessment = _report()
        self.journal = _AuditJournal()
        self.assessment_verifier = _AssessmentVerifier()
        self.approval_verifier = _StageApprovalVerifier()
        self.service = FixProposalService(
            planner=SelfChangePlanner(),
            assessment_verifier=self.assessment_verifier,
            stage_approval_verifier=self.approval_verifier,
            audit_journal=self.journal,
        )

    def create(self, *, assessment=None, intent=None):
        return self.service.create_proposal(
            self.report,
            assessment or self.assessment,
            _intent() if intent is None else intent,
            self.snapshot,
            current_revision=REVISION,
        )

    def test_confirmed_low_risk_finding_creates_hashed_owner_approval_proposal(self) -> None:
        proposal = self.create()
        self.assertEqual(proposal.mode, "OWNER_APPROVED_STAGING")
        self.assertEqual(proposal.status, "AWAITING_STAGE_APPROVAL")
        self.assertIsNotNone(proposal.plan)
        self.assertTrue(proposal.audit_recorded)
        self.assertFalse(proposal.automatic_execution_enabled)
        self.assertEqual(proposal.reason_codes, ("OWNER_APPROVAL_REQUIRED",))
        self.assertEqual(self.journal.events[0]["event_type"], "FIX_PROPOSAL_CREATED")
        self.assertEqual(
            self.journal.events[0]["details"]["plan_sha256"],
            proposal.plan.plan_sha256,
        )
        self.assertEqual(
            self.journal.events[0]["details"]["proposal_sha256"],
            proposal.proposal_sha256,
        )
        self.assertEqual(proposal._digest_payload(), proposal.proposal_sha256)

    def test_unconfirmed_or_high_risk_findings_remain_report_only(self) -> None:
        unconfirmed_report, unconfirmed = _report(status="LIKELY")
        proposal = self.service.create_proposal(
            unconfirmed_report, unconfirmed, _intent(), self.snapshot,
            current_revision=REVISION,
        )
        self.assertEqual(proposal.mode, "REPORT_ONLY")
        self.assertEqual(proposal.status, "REPORT_ONLY")
        self.assertIsNone(proposal.plan)
        self.assertIn("FINDING_NOT_CONFIRMED", proposal.reason_codes)

        high = FindingAssessment(**{
            **self.assessment.__dict__,
            "severity": "HIGH",
        })
        high_report = ReviewValidationReport(**{
            **self.report.__dict__,
            "assessments": (high,),
        })
        proposal = self.service.create_proposal(
            high_report, high, _intent(), self.snapshot,
            current_revision=REVISION,
        )
        self.assertEqual(proposal.status, "REPORT_ONLY")
        self.assertIn("SEVERITY_REQUIRES_MANUAL_REVIEW", proposal.reason_codes)

    def test_missing_trusted_assessment_verifier_fails_closed(self) -> None:
        service = FixProposalService(audit_journal=self.journal)
        proposal = service.create_proposal(
            self.report,
            self.assessment,
            _intent(),
            self.snapshot,
            current_revision=REVISION,
        )
        self.assertEqual(proposal.status, "REPORT_ONLY")
        self.assertIsNone(proposal.plan)
        self.assertIn("TRUSTED_ASSESSMENT_VERIFIER_UNAVAILABLE", proposal.reason_codes)

    def test_assessment_verifier_rejection_fails_closed(self) -> None:
        service = FixProposalService(
            assessment_verifier=_AssessmentVerifier(False),
            audit_journal=self.journal,
        )
        proposal = service.create_proposal(
            self.report, self.assessment, _intent(), self.snapshot,
            current_revision=REVISION,
        )
        self.assertEqual(proposal.status, "REPORT_ONLY")
        self.assertIn("TRUSTED_ASSESSMENT_VERIFIER_REJECTED", proposal.reason_codes)

    def test_audit_unavailable_prevents_staging_proposal(self) -> None:
        broken_journal = _AuditJournal(fail_on="FIX_PROPOSAL_CREATED")
        service = FixProposalService(
            assessment_verifier=self.assessment_verifier,
            audit_journal=broken_journal,
        )
        proposal = service.create_proposal(
            self.report, self.assessment, _intent(), self.snapshot,
            current_revision=REVISION,
        )
        self.assertEqual(proposal.status, "REPORT_ONLY")
        self.assertIsNone(proposal.plan)
        self.assertFalse(proposal.audit_recorded)
        self.assertIn("AUDIT_JOURNAL_UNAVAILABLE", proposal.reason_codes)

    def test_plan_outside_finding_scope_is_report_only(self) -> None:
        intent = ChangeIntent(**{
            **_intent().__dict__,
            "authorized_paths": (AuthorizedPath("docs/ARCHITECTURE.md", "MODIFY"),),
            "evidence": (EvidenceTarget("kira/sample.py"),),
        })
        proposal = self.create(intent=intent)
        self.assertEqual(proposal.status, "REPORT_ONLY")
        self.assertIn("KSE05_PLAN_REJECTED", proposal.reason_codes)

    def test_approval_bound_to_different_plan_is_rejected_before_consumption(self) -> None:
        proposal = self.create()
        approval = _approval(proposal)
        approval["plan_sha256"] = "e" * 64
        with self.assertRaisesRegex(FixProposalError, "not bound"):
            self.service.stage_approved_proposal(
                proposal, approval, {"kira/sample.py": "def value():\n    return 2\n"},
                snapshot=self.snapshot,
                repository_root="unused",
                staging_worktree="unused",
                current_revision=REVISION,
                staging_revision=REVISION,
            )
        self.assertEqual(self.approval_verifier.calls, 0)

    def test_approval_bound_to_different_proposal_digest_is_rejected(self) -> None:
        proposal = self.create()
        approval = _approval(proposal)
        approval["proposal_sha256"] = "e" * 64
        with self.assertRaisesRegex(FixProposalError, "not bound"):
            self.service.stage_approved_proposal(
                proposal, approval, {"kira/sample.py": "def value():\n    return 2\n"},
                snapshot=self.snapshot,
                repository_root="unused",
                staging_worktree="unused",
                current_revision=REVISION,
                staging_revision=REVISION,
            )
        self.assertEqual(self.approval_verifier.calls, 0)

    def test_expired_approval_is_rejected(self) -> None:
        proposal = self.create()
        approval = _approval(proposal)
        approval["expires_at"] = (
            datetime.now(timezone.utc) - timedelta(minutes=1)
        ).isoformat()
        with self.assertRaisesRegex(FixProposalError, "expired"):
            self.service.stage_approved_proposal(
                proposal, approval, {"kira/sample.py": "def value():\n    return 2\n"},
                snapshot=self.snapshot,
                repository_root="unused",
                staging_worktree="unused",
                current_revision=REVISION,
                staging_revision=REVISION,
            )
        self.assertEqual(self.approval_verifier.calls, 0)

    def test_invalid_owner_approval_is_rejected_and_audited(self) -> None:
        proposal = self.create()
        self.approval_verifier.accepted = False
        with self.assertRaisesRegex(FixProposalError, "not authenticated"):
            self.service.stage_approved_proposal(
                proposal, _approval(proposal),
                {"kira/sample.py": "def value():\n    return 2\n"},
                snapshot=self.snapshot,
                repository_root="unused",
                staging_worktree="unused",
                current_revision=REVISION,
                staging_revision=REVISION,
            )
        event_types = [item["event_type"] for item in self.journal.events]
        self.assertIn("FIX_STAGE_APPROVAL_PRESENTED", event_types)
        self.assertIn("FIX_STAGE_APPROVAL_REJECTED", event_types)

    def test_successful_owner_approved_staging_is_audited_and_keeps_live_source_unchanged(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            repository = root / "live"
            staging = root / "staging"
            source = repository / "kira" / "sample.py"
            source.parent.mkdir(parents=True)
            source.write_text(SOURCE_TEXT, encoding="utf-8")
            staging.mkdir()
            (staging / ".git").mkdir()
            (staging / ".git" / "HEAD").write_text(
                "ref: refs/heads/fix-staging\n", encoding="utf-8",
            )

            real_patch_service = StagedPatchService(SelfChangePlanner())
            service = FixProposalService(
                planner=SelfChangePlanner(),
                patch_service=real_patch_service,
                assessment_verifier=self.assessment_verifier,
                stage_approval_verifier=self.approval_verifier,
                audit_journal=self.journal,
            )
            proposal = service.create_proposal(
                self.report, self.assessment, _intent(), self.snapshot,
                current_revision=REVISION,
            )
            staged = service.stage_approved_proposal(
                proposal,
                _approval(proposal),
                {"kira/sample.py": "def value():\n    return 2\n"},
                snapshot=self.snapshot,
                repository_root=str(repository),
                staging_worktree=str(staging),
                current_revision=REVISION,
                staging_revision=REVISION,
            )
            self.assertEqual(staged.proposal.status, "STAGED")
            self.assertEqual(staged.proposal.patch_sha256, staged.artifact.patch_sha256)
            self.assertEqual(staged.proposal.staged_paths, ("kira/sample.py",))
            self.assertFalse(staged.proposal.automatic_execution_enabled)
            self.assertEqual(source.read_text(encoding="utf-8"), SOURCE_TEXT)
            self.assertTrue(Path(staged.artifact.export_path).is_file())
            event_types = [item["event_type"] for item in self.journal.events]
            self.assertIn("FIX_STAGE_INTENT", event_types)
            self.assertIn("FIX_PATCH_STAGED", event_types)
            self.assertEqual(self.approval_verifier.calls, 1)

    def test_final_stage_audit_failure_cleans_isolated_patch(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            repository = root / "live"
            staging = root / "staging"
            source = repository / "kira" / "sample.py"
            source.parent.mkdir(parents=True)
            source.write_text(SOURCE_TEXT, encoding="utf-8")
            staging.mkdir()
            (staging / ".git").mkdir()
            (staging / ".git" / "HEAD").write_text(
                "ref: refs/heads/fix-staging\\n", encoding="utf-8",
            )
            journal = _AuditJournal(fail_on="FIX_PATCH_STAGED")
            service = FixProposalService(
                planner=SelfChangePlanner(),
                patch_service=StagedPatchService(SelfChangePlanner()),
                assessment_verifier=self.assessment_verifier,
                stage_approval_verifier=self.approval_verifier,
                audit_journal=journal,
            )
            proposal = service.create_proposal(
                self.report, self.assessment, _intent(), self.snapshot,
                current_revision=REVISION,
            )
            with self.assertRaisesRegex(FixProposalError, "no commit or activation"):
                service.stage_approved_proposal(
                    proposal,
                    _approval(proposal),
                    {"kira/sample.py": "def value():\\n    return 2\\n"},
                    snapshot=self.snapshot,
                    repository_root=str(repository),
                    staging_worktree=str(staging),
                    current_revision=REVISION,
                    staging_revision=REVISION,
                )
            patch_root = staging / ".kse" / "staged-patches"
            self.assertEqual(
                tuple(patch_root.iterdir()) if patch_root.exists() else (),
                (),
            )
            self.assertEqual(source.read_text(encoding="utf-8"), SOURCE_TEXT)
            failed = [item for item in journal.events if item["event_type"] == "FIX_STAGE_FAILED"]
            self.assertEqual(len(failed), 1)
            self.assertTrue(failed[0]["details"]["cleanup_succeeded"])

    def test_stale_revision_blocks_staging_before_approval(self) -> None:
        proposal = self.create()
        with self.assertRaisesRegex(FixProposalError, "stale or incomplete"):
            self.service.stage_approved_proposal(
                proposal,
                _approval(proposal),
                {"kira/sample.py": "def value():\n    return 2\n"},
                snapshot=self.snapshot,
                repository_root="unused",
                staging_worktree="unused",
                current_revision="f" * 40,
                staging_revision="f" * 40,
            )
        self.assertEqual(self.approval_verifier.calls, 0)


if __name__ == "__main__":
    unittest.main()
