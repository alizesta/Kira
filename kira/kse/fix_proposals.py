"""Approval-gated repair proposals built strictly on the KSE-05 planner/stager.

This module creates evidence-bound proposals and, after a trusted one-time owner
approval, stages a patch in a caller-provisioned worktree. It never executes code,
changes the live repository, activates a release, or commits to GitHub.
"""
from __future__ import annotations

import hashlib
import json
import math
import re
import uuid
from dataclasses import dataclass, replace
from datetime import datetime, timezone
from typing import Any, Callable, Literal, Mapping, Protocol, TypedDict

from .change_planner import ChangeIntent, SelfChangePlan, SelfChangePlanner
from .introspection import IndexSnapshot
from .review_validation import FindingAssessment, ReviewValidationReport
from .staged_patch import StagedPatchArtifact, StagedPatchError, StagedPatchService

FixProposalMode = Literal["REPORT_ONLY", "OWNER_APPROVED_STAGING"]
FixProposalStatus = Literal["REPORT_ONLY", "AWAITING_STAGE_APPROVAL", "STAGED"]

_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA256_RE = re.compile(r"^[a-fA-F0-9]{64}$")
_REVISION_RE = re.compile(r"^[a-fA-F0-9]{7,64}$")
_SOURCE_URI_RE = re.compile(r"^repo://(.+)#L([1-9][0-9]*)-L([1-9][0-9]*)$")
_MAX_FINDINGS = 16
_MAX_PATHS = 8
_MAX_REASON_CODES = 16
_MIN_CONFIDENCE = 0.85
_MAX_AUTOMATION_PRIORITY_SCORE = 70.0


class FixProposalError(RuntimeError):
    """A proposal, approval, audit, or staging operation was rejected."""


class FixProposalWire(TypedDict):
    schema_version: Literal["1.0"]
    proposal_id: str
    validation_report_id: str
    source_revision: str
    finding_fingerprint: str
    finding_ids: list[str]
    severity: str
    confidence: float
    priority: str
    priority_score: float
    mode: FixProposalMode
    status: FixProposalStatus
    reason_codes: list[str]
    plan: dict[str, Any] | None
    plan_sha256: str | None
    patch_id: str | None
    patch_sha256: str | None
    staged_paths: list[str]
    correlation_id: str
    created_at: str
    updated_at: str
    audit_recorded: bool
    automatic_execution_enabled: Literal[False]
    proposal_sha256: str


class FixStageApprovalWire(TypedDict):
    schema_version: Literal["1.0"]
    approval_id: str
    purpose: Literal["FIX_STAGE"]
    proposal_id: str
    proposal_sha256: str
    plan_sha256: str
    source_revision: str
    correlation_id: str
    expires_at: str


class FixStageApprovalVerifier(Protocol):
    """Trusted owner-approval verifier; it must authenticate and consume once."""

    def verify_and_consume(
        self, approval: Mapping[str, Any], proposal: "FixProposal",
    ) -> bool:
        ...


class FixProposalAuditJournal(Protocol):
    """The KSE-05.3 append-only audit surface used for proposal/stage evidence."""

    def append(
        self,
        *,
        event_type: str,
        correlation_id: str,
        source_revision: str,
        patch_sha256s: tuple[str, ...] = (),
        details: Mapping[str, Any] | None = None,
    ) -> Any:
        ...


@dataclass(frozen=True)
class FixProposalPolicy:
    """Conservative default tier policy; automatic fixes are intentionally absent."""

    min_confirmation_confidence: float = _MIN_CONFIDENCE
    max_priority_score_for_staging: float = _MAX_AUTOMATION_PRIORITY_SCORE
    max_paths: int = _MAX_PATHS
    max_stage_files: int = _MAX_PATHS

    def __post_init__(self) -> None:
        for label, value in (
            ("min_confirmation_confidence", self.min_confirmation_confidence),
            ("max_priority_score_for_staging", self.max_priority_score_for_staging),
        ):
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise ValueError(f"{label} must be numeric.")
            if not math.isfinite(float(value)) or not 0.0 <= float(value) <= 100.0:
                raise ValueError(f"{label} must be finite and within its supported range.")
        if self.min_confirmation_confidence > 1.0:
            raise ValueError("min_confirmation_confidence cannot exceed 1.0.")
        if (
            isinstance(self.max_paths, bool) or not isinstance(self.max_paths, int)
            or not 1 <= self.max_paths <= _MAX_PATHS
        ):
            raise ValueError(f"max_paths must be an integer between 1 and {_MAX_PATHS}.")
        if (
            isinstance(self.max_stage_files, bool) or not isinstance(self.max_stage_files, int)
            or not 1 <= self.max_stage_files <= _MAX_PATHS
        ):
            raise ValueError(f"max_stage_files must be between 1 and {_MAX_PATHS}.")


@dataclass(frozen=True)
class FixProposal:
    """Immutable, revision-bound recommendation; not a capability grant."""

    proposal_id: str
    validation_report_id: str
    source_revision: str
    finding_fingerprint: str
    finding_ids: tuple[str, ...]
    severity: str
    confidence: float
    priority: str
    priority_score: float
    mode: FixProposalMode
    status: FixProposalStatus
    reason_codes: tuple[str, ...]
    plan: SelfChangePlan | None
    patch_id: str | None
    patch_sha256: str | None
    staged_paths: tuple[str, ...]
    correlation_id: str
    created_at: str
    updated_at: str
    audit_recorded: bool
    automatic_execution_enabled: bool
    proposal_sha256: str = ""

    def __post_init__(self) -> None:
        for label, value in (
            ("proposal_id", self.proposal_id),
            ("validation_report_id", self.validation_report_id),
            ("correlation_id", self.correlation_id),
        ):
            if not isinstance(value, str) or not _ID_RE.fullmatch(value):
                raise ValueError(f"{label} must be a bounded identifier.")
        if not _REVISION_RE.fullmatch(self.source_revision or ""):
            raise ValueError("Proposal source revision is invalid.")
        if not _SHA256_RE.fullmatch(self.finding_fingerprint or ""):
            raise ValueError("Finding fingerprint must be a SHA-256 digest.")
        if not self.finding_ids or len(self.finding_ids) > _MAX_FINDINGS:
            raise ValueError("Proposal finding IDs are missing or exceed the bound.")
        if len(set(self.finding_ids)) != len(self.finding_ids):
            raise ValueError("Proposal finding IDs must be unique.")
        if any(not _ID_RE.fullmatch(item or "") for item in self.finding_ids):
            raise ValueError("Proposal contains an invalid finding ID.")
        if self.severity not in {"CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"}:
            raise ValueError("Proposal severity is invalid.")
        if self.priority not in {"P0", "P1", "P2", "P3"}:
            raise ValueError("Proposal priority is invalid.")
        if (
            isinstance(self.confidence, bool)
            or not isinstance(self.confidence, (int, float))
            or not math.isfinite(float(self.confidence))
            or not 0.0 <= float(self.confidence) <= 1.0
        ):
            raise ValueError("Proposal confidence is invalid.")
        if (
            isinstance(self.priority_score, bool)
            or not isinstance(self.priority_score, (int, float))
            or not math.isfinite(float(self.priority_score))
            or not 0.0 <= float(self.priority_score) <= 100.0
        ):
            raise ValueError("Proposal priority score is invalid.")
        if self.mode not in {"REPORT_ONLY", "OWNER_APPROVED_STAGING"}:
            raise ValueError("Unsupported proposal mode.")
        if self.status not in {"REPORT_ONLY", "AWAITING_STAGE_APPROVAL", "STAGED"}:
            raise ValueError("Unsupported proposal status.")
        if len(self.reason_codes) > _MAX_REASON_CODES or any(
            not re.fullmatch(r"[A-Z][A-Z0-9_]{0,63}", item or "")
            for item in self.reason_codes
        ):
            raise ValueError("Proposal reason codes are invalid.")
        if not isinstance(self.audit_recorded, bool):
            raise TypeError("audit_recorded must be boolean.")
        if self.automatic_execution_enabled is not False:
            raise ValueError("KSE-13.3 does not enable automatic fix execution.")
        if len(set(self.reason_codes)) != len(self.reason_codes):
            raise ValueError("Proposal reason codes must be unique.")
        if len(set(self.staged_paths)) != len(self.staged_paths):
            raise ValueError("Staged paths must be unique.")
        for path in self.staged_paths:
            if (
                not isinstance(path, str) or not path or path.startswith("/")
                or "\\" in path or ":" in path
                or any(part in {"", ".", ".."} for part in path.split("/"))
            ):
                raise ValueError("Staged path is not a safe repository-relative path.")
        if self.mode == "REPORT_ONLY" and (
            self.plan is not None or self.status != "REPORT_ONLY"
        ):
            raise ValueError("Report-only proposals cannot carry a change plan.")
        if self.mode == "OWNER_APPROVED_STAGING" and self.plan is None:
            raise ValueError("Staging proposals require a KSE-05 change plan.")
        if self.status in {"AWAITING_STAGE_APPROVAL", "STAGED"} and (
            self.mode != "OWNER_APPROVED_STAGING" or not self.audit_recorded
        ):
            raise ValueError("Staging status requires an audited owner-approval proposal.")
        if self.status == "STAGED" and (
            not _SHA256_RE.fullmatch(self.patch_sha256 or "")
            or not re.fullmatch(r"patch-[0-9a-f]{32}", self.patch_id or "")
            or not self.staged_paths
            or self.plan is None
            or set(self.staged_paths) != {item.path for item in self.plan.path_operations}
        ):
            raise ValueError("Staged proposal is missing its patch identity.")
        if self.status != "STAGED" and (
            self.patch_id is not None or self.patch_sha256 is not None or self.staged_paths
        ):
            raise ValueError("Unstaged proposal cannot carry staged patch metadata.")
        if self.plan is not None and self.plan.base_revision != self.source_revision:
            raise ValueError("Proposal plan revision differs from proposal revision.")
        for label, value in (("created_at", self.created_at), ("updated_at", self.updated_at)):
            _parse_utc_timestamp(value, label)

        expected = self._digest_payload()
        if self.proposal_sha256 and self.proposal_sha256 != expected:
            raise ValueError("Fix proposal digest verification failed.")
        if not self.proposal_sha256:
            object.__setattr__(self, "proposal_sha256", expected)

    def _digest_payload(self) -> str:
        encoded = json.dumps(
            self._payload(), ensure_ascii=False, sort_keys=True,
            separators=(",", ":"), allow_nan=False,
        ).encode("utf-8")
        return hashlib.sha256(encoded).hexdigest()

    def _payload(self) -> dict[str, Any]:
        return {
            "schema_version": "1.0",
            "proposal_id": self.proposal_id,
            "validation_report_id": self.validation_report_id,
            "source_revision": self.source_revision,
            "finding_fingerprint": self.finding_fingerprint,
            "finding_ids": list(self.finding_ids),
            "severity": self.severity,
            "confidence": round(float(self.confidence), 6),
            "priority": self.priority,
            "priority_score": round(float(self.priority_score), 4),
            "mode": self.mode,
            "status": self.status,
            "reason_codes": list(self.reason_codes),
            "plan": self.plan.to_dict() if self.plan is not None else None,
            "plan_sha256": self.plan.plan_sha256 if self.plan is not None else None,
            "patch_id": self.patch_id,
            "patch_sha256": self.patch_sha256,
            "staged_paths": list(self.staged_paths),
            "correlation_id": self.correlation_id,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "audit_recorded": self.audit_recorded,
            "automatic_execution_enabled": False,
        }

    def to_dict(self) -> FixProposalWire:
        result = self._payload()
        result["proposal_sha256"] = self.proposal_sha256
        return result  # type: ignore[return-value]


@dataclass(frozen=True)
class StagedFixProposal:
    proposal: FixProposal
    artifact: StagedPatchArtifact


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _parse_utc_timestamp(value: str, label: str) -> datetime:
    if not isinstance(value, str) or not value or len(value) > 64:
        raise ValueError(f"{label} must be an ISO-8601 timestamp.")
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise ValueError(f"{label} must be an ISO-8601 timestamp.") from exc
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        raise ValueError(f"{label} must include a timezone.")
    return parsed.astimezone(timezone.utc)


def _identifier(value: Any, label: str) -> str:
    candidate = str(value or "")
    if not _ID_RE.fullmatch(candidate):
        raise FixProposalError(f"{label} is invalid.")
    return candidate


class FixProposalService:
    """Create report-only or owner-approved staging proposals from trusted findings."""

    def __init__(
        self,
        planner: SelfChangePlanner | None = None,
        patch_service: StagedPatchService | None = None,
        *,
        policy: FixProposalPolicy | None = None,
        assessment_verifier: Callable[
            [ReviewValidationReport, FindingAssessment, IndexSnapshot], bool
        ] | None = None,
        stage_approval_verifier: FixStageApprovalVerifier | None = None,
        audit_journal: FixProposalAuditJournal | None = None,
    ) -> None:
        self.planner = planner or SelfChangePlanner()
        self.patch_service = patch_service or StagedPatchService(self.planner)
        self.policy = policy or FixProposalPolicy()
        if assessment_verifier is not None and not callable(assessment_verifier):
            raise TypeError("assessment_verifier must be callable.")
        if stage_approval_verifier is not None and not callable(
            getattr(stage_approval_verifier, "verify_and_consume", None)
        ):
            raise TypeError("stage_approval_verifier must implement verify_and_consume().")
        if audit_journal is not None and not callable(getattr(audit_journal, "append", None)):
            raise TypeError("audit_journal must implement append().")
        self.assessment_verifier = assessment_verifier
        self.stage_approval_verifier = stage_approval_verifier
        self.audit_journal = audit_journal

    def create_proposal(
        self,
        report: ReviewValidationReport,
        assessment: FindingAssessment,
        intent: ChangeIntent | None,
        snapshot: IndexSnapshot,
        *,
        current_revision: str,
        correlation_id: str | None = None,
    ) -> FixProposal:
        """Create a bounded KSE-05 plan only when all conservative gates pass."""
        if not isinstance(report, ReviewValidationReport):
            raise TypeError("report must be a KSE-13.2 ReviewValidationReport.")
        if not isinstance(assessment, FindingAssessment):
            raise TypeError("assessment must be a KSE-13.2 FindingAssessment.")
        if not isinstance(snapshot, IndexSnapshot):
            raise TypeError("snapshot must be a KSE-02 IndexSnapshot.")
        if not _REVISION_RE.fullmatch(current_revision or ""):
            raise ValueError("Current source revision is invalid.")
        _identifier(report.report_id, "validation report ID")
        _identifier(report.correlation_id, "validation report correlation ID")
        if (
            report.source_revision != current_revision
            or snapshot.source_revision != current_revision
            or not snapshot.complete
        ):
            raise ValueError("Fix proposals require a complete, current source snapshot.")
        if correlation_id is not None and correlation_id != report.correlation_id:
            raise ValueError("Proposal correlation must match the validated review report.")
        if len(report.assessments) > 100:
            raise ValueError("Review validation report exceeds the supported assessment count.")
        matches = [item for item in report.assessments if item.fingerprint == assessment.fingerprint]
        if len(matches) != 1 or matches[0] != assessment:
            raise ValueError("Assessment is not uniquely present in the supplied validation report.")

        proposal_id = f"fix-proposal:{uuid.uuid4().hex}"
        now = _now()
        reasons = self._eligibility_reasons(report, assessment, snapshot)
        plan: SelfChangePlan | None = None
        if not reasons and intent is None:
            reasons.append("CHANGE_INTENT_MISSING")
        if not reasons and intent is not None:
            try:
                plan = self._build_plan(
                    assessment, intent, snapshot,
                    current_revision=current_revision,
                    correlation_id=report.correlation_id,
                )
            except (TypeError, ValueError) as exc:
                # Planner rejection is deliberately surfaced as a reason, not weakened.
                _ = exc
                reasons.append("KSE05_PLAN_REJECTED")

        mode: FixProposalMode = (
            "OWNER_APPROVED_STAGING" if plan is not None and not reasons else "REPORT_ONLY"
        )
        status: FixProposalStatus = (
            "AWAITING_STAGE_APPROVAL" if mode == "OWNER_APPROVED_STAGING" else "REPORT_ONLY"
        )
        reason_codes = tuple(reasons) if reasons else ("OWNER_APPROVAL_REQUIRED",)
        candidate = FixProposal(
            proposal_id=proposal_id,
            validation_report_id=report.report_id,
            source_revision=current_revision,
            finding_fingerprint=assessment.fingerprint,
            finding_ids=tuple(assessment.finding_ids),
            severity=assessment.severity,
            confidence=float(assessment.confidence),
            priority=assessment.priority,
            priority_score=float(assessment.priority_score),
            mode=mode,
            status=status,
            reason_codes=reason_codes,
            plan=plan,
            patch_id=None,
            patch_sha256=None,
            staged_paths=(),
            correlation_id=report.correlation_id,
            created_at=now,
            updated_at=now,
            audit_recorded=True,
            automatic_execution_enabled=False,
        )
        if self.audit_journal is not None:
            try:
                self._append_audit(
                    "FIX_PROPOSAL_CREATED",
                    correlation_id=report.correlation_id,
                    source_revision=current_revision,
                    details={
                        "proposal_id": proposal_id,
                        "proposal_sha256": candidate.proposal_sha256,
                        "validation_report_id": report.report_id,
                        "finding_fingerprint": assessment.fingerprint,
                        "finding_ids": list(assessment.finding_ids),
                        "mode": mode,
                        "status": status,
                        "plan_sha256": plan.plan_sha256 if plan is not None else None,
                        "path_count": len(plan.affected_paths) if plan is not None else 0,
                    },
                )
            except FixProposalError:
                reasons.append("AUDIT_JOURNAL_UNAVAILABLE")
            else:
                return candidate
        elif mode == "OWNER_APPROVED_STAGING":
            reasons.append("AUDIT_JOURNAL_UNAVAILABLE")

        return FixProposal(
            proposal_id=proposal_id,
            validation_report_id=report.report_id,
            source_revision=current_revision,
            finding_fingerprint=assessment.fingerprint,
            finding_ids=tuple(assessment.finding_ids),
            severity=assessment.severity,
            confidence=float(assessment.confidence),
            priority=assessment.priority,
            priority_score=float(assessment.priority_score),
            mode="REPORT_ONLY",
            status="REPORT_ONLY",
            reason_codes=tuple(reasons[:_MAX_REASON_CODES]) if reasons else ("AUDIT_JOURNAL_UNAVAILABLE",),
            plan=None,
            patch_id=None,
            patch_sha256=None,
            staged_paths=(),
            correlation_id=report.correlation_id,
            created_at=now,
            updated_at=now,
            audit_recorded=False,
            automatic_execution_enabled=False,
        )

    def stage_approved_proposal(
        self,
        proposal: FixProposal,
        approval: Mapping[str, Any],
        changes: Mapping[str, str],
        *,
        snapshot: IndexSnapshot,
        repository_root: str,
        staging_worktree: str,
        current_revision: str,
        staging_revision: str,
    ) -> StagedFixProposal:
        """Consume one trusted owner approval, then stage via KSE-05.2 only."""
        self._validate_proposal(proposal, snapshot, current_revision)
        if (
            proposal.mode != "OWNER_APPROVED_STAGING"
            or proposal.status != "AWAITING_STAGE_APPROVAL"
            or proposal.plan is None
            or not proposal.audit_recorded
        ):
            raise FixProposalError("Proposal is not eligible for owner-approved staging.")
        if self.audit_journal is None or self.stage_approval_verifier is None:
            raise FixProposalError("Trusted approval verifier and durable audit journal are required.")
        if not isinstance(changes, Mapping) or not changes:
            raise FixProposalError("Staged changes must be a non-empty path-to-content mapping.")
        expected_paths = {item.path for item in proposal.plan.path_operations}
        if set(changes) != expected_paths or any(not isinstance(value, str) for value in changes.values()):
            raise FixProposalError("Staged patch paths must exactly match the proposal plan.")
        if len(changes) > self.policy.max_stage_files:
            raise FixProposalError("Staged patch exceeds the configured file-count limit.")

        approval_id = self._validate_stage_approval(approval, proposal)
        self._append_audit(
            "FIX_STAGE_APPROVAL_PRESENTED",
            correlation_id=proposal.correlation_id,
            source_revision=proposal.source_revision,
            details={
                "proposal_id": proposal.proposal_id,
                "approval_id": approval_id,
                "plan_sha256": proposal.plan.plan_sha256,
            },
        )
        try:
            accepted = bool(self.stage_approval_verifier.verify_and_consume(approval, proposal))
        except Exception:
            accepted = False
        if not accepted:
            self._append_audit(
                "FIX_STAGE_APPROVAL_REJECTED",
                correlation_id=proposal.correlation_id,
                source_revision=proposal.source_revision,
                details={"proposal_id": proposal.proposal_id, "approval_id": approval_id},
            )
            raise FixProposalError("Owner staging approval was not authenticated or was already consumed.")

        self._append_audit(
            "FIX_STAGE_INTENT",
            correlation_id=proposal.correlation_id,
            source_revision=proposal.source_revision,
            details={
                "proposal_id": proposal.proposal_id,
                "plan_sha256": proposal.plan.plan_sha256,
                "approval_id": approval_id,
                "paths": sorted(expected_paths),
            },
        )
        artifact: StagedPatchArtifact | None = None
        try:
            artifact = self.patch_service.prepare_patch(
                proposal.plan,
                snapshot,
                changes,
                repository_root=repository_root,
                staging_worktree=staging_worktree,
                current_revision=current_revision,
                staging_revision=staging_revision,
                correlation_id=proposal.correlation_id,
            )
            self.patch_service.verify_artifact(artifact)
            updated = replace(
                proposal,
                status="STAGED",
                reason_codes=("DIFF_REVIEW_AND_KSE12_COMMIT_APPROVAL_REQUIRED",),
                patch_id=artifact.manifest.patch_id,
                patch_sha256=artifact.patch_sha256,
                staged_paths=tuple(item.path for item in artifact.manifest.files),
                updated_at=_now(),
                proposal_sha256="",
            )
            self._append_audit(
                "FIX_PATCH_STAGED",
                correlation_id=proposal.correlation_id,
                source_revision=proposal.source_revision,
                patch_sha256s=(artifact.patch_sha256,),
                details={
                    "proposal_id": proposal.proposal_id,
                    "approval_id": approval_id,
                    "plan_sha256": proposal.plan.plan_sha256,
                    "staged_proposal_sha256": updated.proposal_sha256,
                    "patch_id": artifact.manifest.patch_id,
                    "path_count": len(artifact.manifest.files),
                    "paths": [item.path for item in artifact.manifest.files],
                    "diff_preview_sha256": hashlib.sha256(
                        artifact.diff_preview.encode("utf-8")
                    ).hexdigest(),
                },
            )
        except Exception as exc:
            cleanup_ok = True
            if artifact is not None:
                try:
                    cleanup_ok = self.patch_service.cleanup_patch(
                        artifact.manifest.patch_id,
                        staging_worktree=staging_worktree,
                        expected_patch_sha256=artifact.patch_sha256,
                    )
                except Exception:
                    cleanup_ok = False
            try:
                self._append_audit(
                    "FIX_STAGE_FAILED",
                    correlation_id=proposal.correlation_id,
                    source_revision=proposal.source_revision,
                    details={
                        "proposal_id": proposal.proposal_id,
                        "plan_sha256": proposal.plan.plan_sha256,
                        "cleanup_succeeded": cleanup_ok,
                    },
                )
            except FixProposalError as audit_exc:
                raise FixProposalError(
                    "Staging failed and its final audit record is unavailable; inspect the isolated staging worktree."
                ) from audit_exc
            if not cleanup_ok:
                raise FixProposalError(
                    "Staging audit failed and the partial patch could not be safely cleaned."
                ) from exc
            if isinstance(exc, (FixProposalError, StagedPatchError)):
                raise FixProposalError("Owner-approved staging failed; no commit or activation was attempted.") from exc
            raise FixProposalError("Owner-approved staging failed; no commit or activation was attempted.") from exc

        return StagedFixProposal(proposal=updated, artifact=artifact)

    def _eligibility_reasons(
        self,
        report: ReviewValidationReport,
        assessment: FindingAssessment,
        snapshot: IndexSnapshot,
    ) -> list[str]:
        reasons: list[str] = []
        if report.status != "COMPLETE":
            reasons.append("REVIEW_COVERAGE_INCOMPLETE")
        if assessment.status != "CONFIRMED":
            reasons.append("FINDING_NOT_CONFIRMED")
        if assessment.severity != "LOW":
            reasons.append("SEVERITY_REQUIRES_MANUAL_REVIEW")
        if assessment.priority not in {"P2", "P3"} or assessment.priority_score >= self.policy.max_priority_score_for_staging:
            reasons.append("PRIORITY_REQUIRES_MANUAL_REVIEW")
        if assessment.confidence < self.policy.min_confirmation_confidence:
            reasons.append("CONFIDENCE_BELOW_STAGING_THRESHOLD")
        if assessment.conflicting_evidence:
            reasons.append("CONTRADICTORY_EVIDENCE_PRESENT")
        evidence_types = set(assessment.evidence_types)
        if "SOURCE" not in evidence_types:
            reasons.append("SOURCE_EVIDENCE_MISSING")
        if not evidence_types.intersection({"TEST_RESULT", "FAULT"}):
            reasons.append("INDEPENDENT_CORROBORATION_MISSING")
        if self.assessment_verifier is None:
            reasons.append("TRUSTED_ASSESSMENT_VERIFIER_UNAVAILABLE")
        else:
            try:
                verified = bool(self.assessment_verifier(report, assessment, snapshot))
            except Exception:
                verified = False
            if not verified:
                reasons.append("TRUSTED_ASSESSMENT_VERIFIER_REJECTED")
        source_paths = self._verified_source_paths(assessment, snapshot, report.source_revision)
        if not source_paths:
            reasons.append("SOURCE_ANCHOR_UNVERIFIED")
        if not assessment.affected_paths or len(assessment.affected_paths) > self.policy.max_paths:
            reasons.append("AFFECTED_PATH_SCOPE_INVALID")
        if not assessment.finding_ids or len(assessment.finding_ids) > _MAX_FINDINGS:
            reasons.append("FINDING_ID_SCOPE_INVALID")
        return reasons

    def _build_plan(
        self,
        assessment: FindingAssessment,
        intent: ChangeIntent,
        snapshot: IndexSnapshot,
        *,
        current_revision: str,
        correlation_id: str,
    ) -> SelfChangePlan:
        if not isinstance(intent, ChangeIntent):
            raise TypeError("intent must be a KSE-05 ChangeIntent.")
        if not intent.authorized_paths or len(intent.authorized_paths) > self.policy.max_paths:
            raise ValueError("Intent path scope is empty or too large.")
        finding_paths = set(assessment.affected_paths)
        source_paths = self._verified_source_paths(assessment, snapshot, current_revision)
        planned_paths: set[str] = set()
        for operation in intent.authorized_paths:
            if operation.operation != "MODIFY":
                raise ValueError("KSE-13.3 staging only permits low-risk MODIFY operations.")
            if operation.path not in finding_paths or operation.path not in source_paths:
                raise ValueError("Plan path is outside the verified finding source scope.")
            planned_paths.add(operation.path)
        if len(planned_paths) != len(intent.authorized_paths):
            raise ValueError("Plan contains duplicate or invalid paths.")
        evidence_paths = {item.path for item in intent.evidence}
        if not planned_paths.issubset(evidence_paths):
            raise ValueError("Every planned target requires direct KSE-05 source evidence.")
        if not intent.steps or len(intent.steps) > 8 or any(step.risk != "LOW" for step in intent.steps):
            raise ValueError("Only bounded LOW-risk proposal steps may be staged.")
        plan = self.planner.create_plan(
            intent,
            snapshot,
            current_revision=current_revision,
            correlation_id=correlation_id,
        )
        if (
            plan.base_revision != current_revision
            or not set(plan.affected_paths).issubset(finding_paths)
            or any(item.operation != "MODIFY" for item in plan.path_operations)
            or len(plan.path_operations) > self.policy.max_paths
        ):
            raise ValueError("KSE-05 plan does not match the verified finding scope.")
        self.planner.validate_plan(plan, snapshot, current_revision=current_revision)
        return plan

    @staticmethod
    def _verified_source_paths(
        assessment: FindingAssessment,
        snapshot: IndexSnapshot,
        revision: str,
    ) -> set[str]:
        indexed = {item.path: item for item in snapshot.files}
        if len(indexed) != len(snapshot.files):
            return set()
        affected = set(assessment.affected_paths)
        verified: set[str] = set()
        for reference in assessment.evidence_refs:
            if reference.get("kind") != "file" or reference.get("revision") != revision:
                continue
            match = _SOURCE_URI_RE.fullmatch(str(reference.get("uri") or ""))
            if match is None:
                continue
            path, first, last = match.groups()
            source = indexed.get(path)
            if (
                source is None
                or path not in affected
                or not _SHA256_RE.fullmatch(str(reference.get("sha256") or ""))
                or source.sha256.lower() != str(reference["sha256"]).lower()
                or int(last) < int(first)
                or int(last) - int(first) > 500
            ):
                continue
            verified.add(path)
        return verified

    def _validate_proposal(
        self,
        proposal: FixProposal,
        snapshot: IndexSnapshot,
        current_revision: str,
    ) -> None:
        if not isinstance(proposal, FixProposal):
            raise TypeError("proposal must be a FixProposal.")
        if not isinstance(snapshot, IndexSnapshot):
            raise TypeError("snapshot must be a KSE-02 IndexSnapshot.")
        if not _REVISION_RE.fullmatch(current_revision or ""):
            raise FixProposalError("Current source revision is invalid.")
        if (
            current_revision != proposal.source_revision
            or snapshot.source_revision != proposal.source_revision
            or not snapshot.complete
        ):
            raise FixProposalError("Proposal or index snapshot is stale or incomplete.")
        if proposal._digest_payload() != proposal.proposal_sha256:
            raise FixProposalError("Proposal digest verification failed.")
        if proposal.plan is not None:
            self.planner.validate_plan(proposal.plan, snapshot, current_revision=current_revision)

    @staticmethod
    def _validate_stage_approval(
        approval: Mapping[str, Any],
        proposal: FixProposal,
    ) -> str:
        if not isinstance(approval, Mapping):
            raise FixProposalError("A trusted owner stage approval is required.")
        if set(approval) != {
            "schema_version", "approval_id", "purpose", "proposal_id",
            "proposal_sha256", "plan_sha256", "source_revision",
            "correlation_id", "expires_at",
        }:
            raise FixProposalError("Owner approval does not match the strict v1 approval contract.")
        if (
            approval.get("schema_version") != "1.0"
            or approval.get("purpose") != "FIX_STAGE"
            or approval.get("proposal_id") != proposal.proposal_id
            or approval.get("proposal_sha256") != proposal.proposal_sha256
            or approval.get("plan_sha256") != (proposal.plan.plan_sha256 if proposal.plan else None)
            or approval.get("source_revision") != proposal.source_revision
            or approval.get("correlation_id") != proposal.correlation_id
        ):
            raise FixProposalError("Owner approval is not bound to this exact proposal, plan, revision and workflow.")
        approval_id = _identifier(approval.get("approval_id"), "approval_id")
        expires = _parse_utc_timestamp(approval.get("expires_at"), "approval expiry")
        if expires <= datetime.now(timezone.utc):
            raise FixProposalError("Owner staging approval has expired.")
        return approval_id

    def _append_audit(
        self,
        event_type: str,
        *,
        correlation_id: str,
        source_revision: str,
        patch_sha256s: tuple[str, ...] = (),
        details: Mapping[str, Any],
    ) -> Any:
        if self.audit_journal is None:
            raise FixProposalError("Durable KSE-05.3 audit is unavailable.")
        try:
            return self.audit_journal.append(
                event_type=event_type,
                correlation_id=correlation_id,
                source_revision=source_revision,
                patch_sha256s=patch_sha256s,
                details=details,
            )
        except Exception as exc:
            raise FixProposalError("KSE-05.3 audit append failed; protected staging is blocked.") from exc


__all__ = [
    "FixProposal",
    "FixProposalAuditJournal",
    "FixProposalError",
    "FixProposalMode",
    "FixProposalPolicy",
    "FixProposalService",
    "FixProposalStatus",
    "FixProposalWire",
    "FixStageApprovalVerifier",
    "FixStageApprovalWire",
    "StagedFixProposal",
]
