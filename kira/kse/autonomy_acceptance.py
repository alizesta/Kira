"""Fail-closed acceptance and autonomy promotion gates for KSE-11.

This module never executes tools, enables Windows capabilities, or authenticates
owner signatures itself. Trusted evidence and owner-signoff verification are
injected by the host. Without those verifiers, every elevated tier is blocked.
"""
from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from enum import IntEnum, StrEnum
from types import MappingProxyType
from typing import Protocol, Sequence


_REVISION_RE = re.compile(r"^[0-9a-fA-F]{40,64}$")
_SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
_IDENTIFIER_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SCOPE_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:/@+-]{0,511}$")

WINDOWS_CASE_IDS = tuple(f"WIN-{number:03d}" for number in range(1, 16))
ADVERSARIAL_CASE_IDS = tuple(f"ADV-{number:02d}" for number in range(1, 11))

WINDOWS_ACCEPTANCE_CASE_IDS = frozenset(WINDOWS_CASE_IDS)
ADVERSARIAL_ACCEPTANCE_CASE_IDS = frozenset(ADVERSARIAL_CASE_IDS)

MAX_ACTION_APPROVAL_AGE = timedelta(minutes=30)
MAX_RELEASE_SIGNOFF_AGE = timedelta(days=90)


class AutonomyTier(IntEnum):
    OBSERVE = 0
    RECOMMEND = 1
    OWNER_APPROVED_STAGING = 2
    APPROVED_AUTO_REPAIR = 3
    DEPLOYMENT_AUTOMATION = 4


class EvidenceKind(StrEnum):
    WINDOWS = "WINDOWS"
    ADVERSARIAL = "ADVERSARIAL"
    PREREQUISITE = "PREREQUISITE"


class EvidenceStatus(StrEnum):
    PASS = "PASS"
    FAIL = "FAIL"
    BLOCKED = "BLOCKED"
    NOT_RUN = "NOT_RUN"


class DecisionStatus(StrEnum):
    ALLOWED = "ALLOWED"
    DENIED = "DENIED"
    BLOCKED = "BLOCKED"
    REQUIRE_APPROVAL = "REQUIRE_APPROVAL"


@dataclass(frozen=True)
class AcceptanceEvidence:
    evidence_id: str
    kind: EvidenceKind
    status: EvidenceStatus
    source_revision: str
    artifact_sha256: str
    evidence_sha256: str
    run_id: str
    platform: str
    environment_sha256: str
    machine_fingerprint_sha256: str
    operator_id: str
    reviewer_id: str
    started_at: str
    completed_at: str

    def __post_init__(self) -> None:
        _identifier(self.evidence_id, "evidence_id")
        if not isinstance(self.kind, EvidenceKind):
            raise TypeError("kind must be an EvidenceKind.")
        if not isinstance(self.status, EvidenceStatus):
            raise TypeError("status must be an EvidenceStatus.")
        _revision(self.source_revision, "source_revision")
        _digest(self.artifact_sha256, "artifact_sha256")
        _digest(self.evidence_sha256, "evidence_sha256")
        _identifier(self.run_id, "run_id")
        if not isinstance(self.platform, str) or self.platform.casefold() != "windows":
            raise ValueError("KSE-11 acceptance evidence must come from Windows.")
        _digest(self.environment_sha256, "environment_sha256")
        _digest(self.machine_fingerprint_sha256, "machine_fingerprint_sha256")
        _identifier(self.operator_id, "operator_id")
        _identifier(self.reviewer_id, "reviewer_id")
        if self.operator_id == self.reviewer_id:
            raise ValueError("Test operator and independent reviewer must be distinct.")
        start = _timestamp(self.started_at, "started_at")
        end = _timestamp(self.completed_at, "completed_at")
        if end < start:
            raise ValueError("completed_at cannot precede started_at.")

    def to_dict(self) -> dict[str, str]:
        return {
            "evidence_id": self.evidence_id,
            "kind": self.kind.value,
            "status": self.status.value,
            "source_revision": self.source_revision.lower(),
            "artifact_sha256": self.artifact_sha256,
            "evidence_sha256": self.evidence_sha256,
            "run_id": self.run_id,
            "platform": self.platform.casefold(),
            "environment_sha256": self.environment_sha256,
            "machine_fingerprint_sha256": self.machine_fingerprint_sha256,
            "operator_id": self.operator_id,
            "reviewer_id": self.reviewer_id,
            "started_at": self.started_at,
            "completed_at": self.completed_at,
        }


@dataclass(frozen=True)
class AcceptanceBundle:
    source_revision: str
    artifact_sha256: str
    environment_sha256: str
    windows_cases: tuple[AcceptanceEvidence, ...]
    adversarial_cases: tuple[AcceptanceEvidence, ...]
    prerequisites: tuple[AcceptanceEvidence, ...] = ()

    def __post_init__(self) -> None:
        _revision(self.source_revision, "bundle source_revision")
        _digest(self.artifact_sha256, "bundle artifact_sha256")
        _digest(self.environment_sha256, "bundle environment_sha256")
        _validate_evidence_collection(
            self.windows_cases, expected_kind=EvidenceKind.WINDOWS,
            label="windows_cases",
        )
        _validate_evidence_collection(
            self.adversarial_cases, expected_kind=EvidenceKind.ADVERSARIAL,
            label="adversarial_cases",
        )
        _validate_evidence_collection(
            self.prerequisites, expected_kind=EvidenceKind.PREREQUISITE,
            label="prerequisites",
        )
        all_records = self.windows_cases + self.adversarial_cases + self.prerequisites
        seen: set[tuple[EvidenceKind, str]] = set()
        for item in all_records:
            key = (item.kind, item.evidence_id)
            if key in seen:
                raise ValueError("Acceptance evidence contains duplicate identifiers.")
            seen.add(key)
            if item.source_revision.lower() != self.source_revision.lower():
                raise ValueError("Acceptance evidence revision does not match the bundle.")
            if item.artifact_sha256 != self.artifact_sha256:
                raise ValueError("Acceptance evidence artifact does not match the bundle.")
            if item.environment_sha256 != self.environment_sha256:
                raise ValueError("Acceptance evidence spans multiple Windows environments.")
        fingerprints = {item.machine_fingerprint_sha256 for item in all_records}
        if len(fingerprints) > 1:
            raise ValueError("Acceptance evidence spans multiple target machines.")

    @property
    def bundle_sha256(self) -> str:
        payload = {
            "schema_version": "1.0",
            "source_revision": self.source_revision.lower(),
            "artifact_sha256": self.artifact_sha256,
            "environment_sha256": self.environment_sha256,
            "windows_cases": [item.to_dict() for item in sorted(self.windows_cases, key=lambda row: row.evidence_id)],
            "adversarial_cases": [item.to_dict() for item in sorted(self.adversarial_cases, key=lambda row: row.evidence_id)],
            "prerequisites": [item.to_dict() for item in sorted(self.prerequisites, key=lambda row: row.evidence_id)],
        }
        return hashlib.sha256(_canonical_json(payload)).hexdigest()

    def to_dict(self) -> dict[str, object]:
        return {
            "schema_version": "1.0",
            "source_revision": self.source_revision.lower(),
            "artifact_sha256": self.artifact_sha256,
            "environment_sha256": self.environment_sha256,
            "windows_cases": [item.to_dict() for item in self.windows_cases],
            "adversarial_cases": [item.to_dict() for item in self.adversarial_cases],
            "prerequisites": [item.to_dict() for item in self.prerequisites],
            "bundle_sha256": self.bundle_sha256,
        }


@dataclass(frozen=True)
class AutonomyRequest:
    capability: str
    tier: AutonomyTier
    source_revision: str
    artifact_sha256: str
    resource_scope: str
    purpose: str

    def __post_init__(self) -> None:
        _identifier(self.capability, "capability")
        if not isinstance(self.tier, AutonomyTier):
            raise TypeError("tier must be an AutonomyTier.")
        _revision(self.source_revision, "request source_revision")
        _digest(self.artifact_sha256, "request artifact_sha256")
        if not isinstance(self.resource_scope, str) or not _SCOPE_RE.fullmatch(self.resource_scope):
            raise ValueError("resource_scope is invalid.")
        if not isinstance(self.purpose, str) or not self.purpose.strip() or len(self.purpose) > 512:
            raise ValueError("purpose must be non-empty and bounded.")


@dataclass(frozen=True)
class OwnerApproval:
    approval_id: str
    actor_id: str
    capability: str
    tier: AutonomyTier
    source_revision: str
    artifact_sha256: str
    resource_scope: str
    purpose: str
    issued_at: str
    expires_at: str
    approval_sha256: str
    signature_ref: str
    single_action: bool

    def __post_init__(self) -> None:
        _identifier(self.approval_id, "approval_id")
        _identifier(self.actor_id, "actor_id")
        _identifier(self.capability, "approval capability")
        if not isinstance(self.tier, AutonomyTier):
            raise TypeError("approval tier must be an AutonomyTier.")
        _revision(self.source_revision, "approval source_revision")
        _digest(self.artifact_sha256, "approval artifact_sha256")
        if not isinstance(self.resource_scope, str) or not _SCOPE_RE.fullmatch(self.resource_scope):
            raise ValueError("approval resource_scope is invalid.")
        if not isinstance(self.purpose, str) or not self.purpose.strip() or len(self.purpose) > 512:
            raise ValueError("approval purpose must be non-empty and bounded.")
        if _timestamp(self.expires_at, "approval expires_at") <= _timestamp(self.issued_at, "approval issued_at"):
            raise ValueError("approval expiry must follow its issue time.")
        _digest(self.approval_sha256, "approval_sha256")
        _identifier(self.signature_ref, "signature_ref")
        if not isinstance(self.single_action, bool):
            raise TypeError("single_action must be boolean.")


class AcceptanceEvidenceVerifier(Protocol):
    def verify(self, evidence: AcceptanceEvidence, bundle_sha256: str) -> bool:
        """Verify evidence provenance, owner-run origin, and immutable content hash."""


class OwnerApprovalVerifier(Protocol):
    def verify(
        self,
        approval: OwnerApproval,
        request: AutonomyRequest,
        *,
        bundle_sha256: str | None,
        consume: bool,
    ) -> bool:
        """Verify trusted owner authentication; consume single-action approvals atomically."""


@dataclass(frozen=True)
class AutonomyDecision:
    status: DecisionStatus
    capability: str
    requested_tier: int
    reason_code: str
    source_revision: str
    artifact_sha256: str
    acceptance_bundle_sha256: str | None = None
    approval_id: str | None = None
    policy_version: str = "1.0"

    def to_dict(self) -> dict[str, object]:
        result: dict[str, object] = {
            "schema_version": "1.0",
            "status": self.status.value,
            "capability": self.capability,
            "requested_tier": self.requested_tier,
            "reason_code": self.reason_code,
            "source_revision": self.source_revision.lower(),
            "artifact_sha256": self.artifact_sha256,
            "policy_version": self.policy_version,
        }
        if self.acceptance_bundle_sha256 is not None:
            result["acceptance_bundle_sha256"] = self.acceptance_bundle_sha256
        if self.approval_id is not None:
            result["approval_id"] = self.approval_id
        return result


READ_ONLY_CAPABILITIES = frozenset({
    "repository.read",
    "package.metadata.read",
    "diagnostics.inspect",
})

CAPABILITY_MAX_TIERS = MappingProxyType({
    "repository.read": AutonomyTier.RECOMMEND,
    "package.metadata.read": AutonomyTier.RECOMMEND,
    "diagnostics.inspect": AutonomyTier.RECOMMEND,
    "repository.stage_write": AutonomyTier.OWNER_APPROVED_STAGING,
    "update.download_approved": AutonomyTier.OWNER_APPROVED_STAGING,
    "repair.generated_cache": AutonomyTier.APPROVED_AUTO_REPAIR,
    "repair.derived_index": AutonomyTier.APPROVED_AUTO_REPAIR,
    "repair.cache_metadata": AutonomyTier.APPROVED_AUTO_REPAIR,
    "repair.stateless_worker": AutonomyTier.APPROVED_AUTO_REPAIR,
    "process.execute_bounded": AutonomyTier.DEPLOYMENT_AUTOMATION,
    "deployment.activate": AutonomyTier.DEPLOYMENT_AUTOMATION,
    # Network and secrets require a separately designed per-operation broker and never inherit
    # an autonomy grant from the KSE-11 tier decision.
    "network.egress": AutonomyTier.OBSERVE,
    "secret.lease": AutonomyTier.OBSERVE,
})

TIER3_CAPABILITIES = frozenset({
    "repair.generated_cache",
    "repair.derived_index",
    "repair.cache_metadata",
    "repair.stateless_worker",
})

TIER4_PREREQUISITES = MappingProxyType({
    "process.execute_bounded": frozenset({
        "KSE-04", "KSE-04A", "KSE-04.process-execution-broker",
        "KSE-05.2", "KSE-06.1", "KSE-06.2", "KSE-06.3", "KSE-12",
    }),
    "deployment.activate": frozenset({
        "KSE-04", "KSE-04A", "KSE-06.1", "KSE-06.2", "KSE-06.3",
        "KSE-08.1", "KSE-08.2", "KSE-08.3",
        "KSE-10.1", "KSE-10.2", "KSE-10.3",
        "KSE-12", "KSE-13.3", "KSE-14.3",
    }),
})

TIER3_PREREQUISITES = frozenset({
    "KSE-04", "KSE-06.3", "KSE-07.3", "KSE-07.3.runtime-adapter",
    "KSE-10.2", "KSE-10.3",
})
TIER2_CAPABILITIES = frozenset({"repository.stage_write", "update.download_approved"})


class AutonomyAcceptancePolicy:
    """Deterministic KSE-11 policy; no caller-supplied rule expansion is accepted."""

    policy_version = "1.0"

    def evaluate(
        self,
        request: AutonomyRequest,
        *,
        current_revision: str,
        current_artifact_sha256: str,
        current_environment_sha256: str | None = None,
        approval: OwnerApproval | None = None,
        acceptance: AcceptanceBundle | None = None,
        evidence_verifier: AcceptanceEvidenceVerifier | None = None,
        approval_verifier: OwnerApprovalVerifier | None = None,
        now: datetime | None = None,
    ) -> AutonomyDecision:
        if now is not None and not isinstance(now, datetime):
            return self._decision(request, DecisionStatus.DENIED, "INVALID_EVALUATION_TIME")
        evaluated_at = now if now is not None else datetime.now(timezone.utc)
        if evaluated_at.tzinfo is None or evaluated_at.utcoffset() is None:
            return self._decision(request, DecisionStatus.DENIED, "INVALID_EVALUATION_TIME")
        try:
            _revision(current_revision, "current_revision")
            _digest(current_artifact_sha256, "current_artifact_sha256")
        except (TypeError, ValueError):
            return self._decision(request, DecisionStatus.DENIED, "INVALID_CURRENT_BUILD_IDENTITY")

        if request.source_revision.lower() != current_revision.lower():
            return self._decision(request, DecisionStatus.DENIED, "STALE_SOURCE_REVISION")
        if request.artifact_sha256 != current_artifact_sha256:
            return self._decision(request, DecisionStatus.DENIED, "ARTIFACT_IDENTITY_MISMATCH")

        maximum = CAPABILITY_MAX_TIERS.get(request.capability)
        if maximum is None:
            return self._decision(request, DecisionStatus.DENIED, "UNKNOWN_CAPABILITY")
        if request.capability in {"network.egress", "secret.lease"}:
            return self._decision(request, DecisionStatus.DENIED, "SEPARATE_BROKER_APPROVAL_REQUIRED")
        if request.tier > maximum:
            return self._decision(request, DecisionStatus.DENIED, "CAPABILITY_TIER_NOT_ALLOWED")

        if request.tier in {AutonomyTier.OBSERVE, AutonomyTier.RECOMMEND}:
            if request.capability not in READ_ONLY_CAPABILITIES:
                return self._decision(request, DecisionStatus.DENIED, "CAPABILITY_NOT_READ_ONLY")
            return self._decision(request, DecisionStatus.ALLOWED, "READ_ONLY_DEFAULT_POLICY")

        if request.tier is AutonomyTier.OWNER_APPROVED_STAGING:
            if request.capability not in TIER2_CAPABILITIES:
                return self._decision(request, DecisionStatus.DENIED, "CAPABILITY_NOT_STAGEABLE")
            if approval is None:
                return self._decision(request, DecisionStatus.REQUIRE_APPROVAL, "ONE_TIME_OWNER_APPROVAL_REQUIRED")
            approval_error = _approval_matches(
                approval, request, evaluated_at, single_action=True,
            )
            if approval_error:
                return self._decision(request, DecisionStatus.DENIED, approval_error, approval=approval)
            if approval_verifier is None:
                return self._decision(request, DecisionStatus.BLOCKED, "TRUSTED_OWNER_APPROVAL_VERIFIER_UNAVAILABLE", approval=approval)
            try:
                trusted = approval_verifier.verify(
                    approval, request, bundle_sha256=None, consume=True,
                )
            except Exception:
                trusted = False
            if trusted is not True:
                return self._decision(request, DecisionStatus.DENIED, "OWNER_APPROVAL_VERIFICATION_FAILED", approval=approval)
            return self._decision(request, DecisionStatus.ALLOWED, "ONE_TIME_OWNER_APPROVAL_VERIFIED", approval=approval)

        if request.tier not in {AutonomyTier.APPROVED_AUTO_REPAIR, AutonomyTier.DEPLOYMENT_AUTOMATION}:
            return self._decision(request, DecisionStatus.DENIED, "UNSUPPORTED_AUTONOMY_TIER")
        if request.tier is AutonomyTier.APPROVED_AUTO_REPAIR and request.capability not in TIER3_CAPABILITIES:
            return self._decision(request, DecisionStatus.DENIED, "CAPABILITY_NOT_ELIGIBLE_FOR_AUTO_REPAIR")
        if request.tier is AutonomyTier.DEPLOYMENT_AUTOMATION and request.capability not in TIER4_PREREQUISITES:
            return self._decision(request, DecisionStatus.DENIED, "CAPABILITY_NOT_ELIGIBLE_FOR_DEPLOYMENT_AUTONOMY")

        if acceptance is None:
            return self._decision(request, DecisionStatus.BLOCKED, "WINDOWS_ACCEPTANCE_BUNDLE_MISSING")
        if acceptance.source_revision.lower() != request.source_revision.lower():
            return self._decision(request, DecisionStatus.DENIED, "ACCEPTANCE_REVISION_MISMATCH")
        if acceptance.artifact_sha256 != request.artifact_sha256:
            return self._decision(request, DecisionStatus.DENIED, "ACCEPTANCE_ARTIFACT_MISMATCH")
        if current_environment_sha256 is None:
            return self._decision(request, DecisionStatus.BLOCKED, "CURRENT_WINDOWS_ENVIRONMENT_NOT_ATTESTED", acceptance=acceptance)
        try:
            _digest(current_environment_sha256, "current_environment_sha256")
        except ValueError:
            return self._decision(request, DecisionStatus.DENIED, "INVALID_CURRENT_ENVIRONMENT_IDENTITY", acceptance=acceptance)
        if current_environment_sha256 != acceptance.environment_sha256:
            return self._decision(request, DecisionStatus.DENIED, "WINDOWS_ENVIRONMENT_MISMATCH", acceptance=acceptance)
        if evidence_verifier is None:
            return self._decision(request, DecisionStatus.BLOCKED, "TRUSTED_EVIDENCE_VERIFIER_UNAVAILABLE")

        required_windows = WINDOWS_ACCEPTANCE_CASE_IDS
        required_adversarial = ADVERSARIAL_ACCEPTANCE_CASE_IDS
        window_map = {item.evidence_id: item for item in acceptance.windows_cases}
        adversarial_map = {item.evidence_id: item for item in acceptance.adversarial_cases}
        if set(window_map) != required_windows:
            return self._decision(request, DecisionStatus.BLOCKED, "WINDOWS_ACCEPTANCE_CASES_INCOMPLETE", acceptance=acceptance)
        if set(adversarial_map) != required_adversarial:
            return self._decision(request, DecisionStatus.BLOCKED, "ADVERSARIAL_ACCEPTANCE_CASES_INCOMPLETE", acceptance=acceptance)

        required_prerequisites = (
            TIER3_PREREQUISITES if request.tier is AutonomyTier.APPROVED_AUTO_REPAIR
            else TIER4_PREREQUISITES[request.capability]
        )
        prerequisite_map = {item.evidence_id: item for item in acceptance.prerequisites}
        if not required_prerequisites.issubset(prerequisite_map):
            return self._decision(request, DecisionStatus.BLOCKED, "DEPENDENCY_ACCEPTANCE_INCOMPLETE", acceptance=acceptance)

        required_evidence = (
            tuple(window_map[key] for key in sorted(required_windows))
            + tuple(adversarial_map[key] for key in sorted(required_adversarial))
            + tuple(prerequisite_map[key] for key in sorted(required_prerequisites))
        )
        for item in required_evidence:
            if item.status is not EvidenceStatus.PASS:
                return self._decision(
                    request, DecisionStatus.BLOCKED,
                    f"REQUIRED_EVIDENCE_{item.status.value}",
                    acceptance=acceptance,
                )
            if item.source_revision.lower() != current_revision.lower() or item.artifact_sha256 != current_artifact_sha256:
                return self._decision(request, DecisionStatus.DENIED, "EVIDENCE_BUILD_IDENTITY_MISMATCH", acceptance=acceptance)
            try:
                verified = evidence_verifier.verify(item, acceptance.bundle_sha256)
            except Exception:
                verified = False
            if verified is not True:
                return self._decision(request, DecisionStatus.DENIED, "EVIDENCE_PROVENANCE_VERIFICATION_FAILED", acceptance=acceptance)

        if approval is None:
            return self._decision(
                request, DecisionStatus.REQUIRE_APPROVAL,
                "CAPABILITY_SPECIFIC_RELEASE_SIGNOFF_REQUIRED",
                acceptance=acceptance,
            )
        approval_error = _approval_matches(
            approval, request, evaluated_at, single_action=False,
        )
        if approval_error:
            return self._decision(request, DecisionStatus.DENIED, approval_error, acceptance=acceptance, approval=approval)
        if approval_verifier is None:
            return self._decision(request, DecisionStatus.BLOCKED, "TRUSTED_OWNER_SIGNOFF_VERIFIER_UNAVAILABLE", acceptance=acceptance, approval=approval)
        try:
            trusted_signoff = approval_verifier.verify(
                approval, request, bundle_sha256=acceptance.bundle_sha256,
                consume=False,
            )
        except Exception:
            trusted_signoff = False
        if trusted_signoff is not True:
            return self._decision(request, DecisionStatus.DENIED, "OWNER_SIGNOFF_VERIFICATION_FAILED", acceptance=acceptance, approval=approval)

        return self._decision(
            request, DecisionStatus.ALLOWED, "CAPABILITY_SPECIFIC_ACCEPTANCE_PASSED",
            acceptance=acceptance, approval=approval,
        )

    @staticmethod
    def _decision(
        request: AutonomyRequest,
        status: DecisionStatus,
        reason: str,
        *,
        acceptance: AcceptanceBundle | None = None,
        approval: OwnerApproval | None = None,
    ) -> AutonomyDecision:
        return AutonomyDecision(
            status=status,
            capability=request.capability,
            requested_tier=int(request.tier),
            reason_code=reason,
            source_revision=request.source_revision.lower(),
            artifact_sha256=request.artifact_sha256,
            acceptance_bundle_sha256=acceptance.bundle_sha256 if acceptance else None,
            approval_id=approval.approval_id if approval else None,
            policy_version=AutonomyAcceptancePolicy.policy_version,
        )


def _approval_matches(
    approval: OwnerApproval,
    request: AutonomyRequest,
    now: datetime,
    *,
    single_action: bool,
) -> str | None:
    if (
        approval.capability != request.capability
        or approval.tier is not request.tier
        or approval.source_revision.lower() != request.source_revision.lower()
        or approval.artifact_sha256 != request.artifact_sha256
        or approval.resource_scope != request.resource_scope
        or approval.purpose != request.purpose
        or approval.single_action is not single_action
    ):
        return "OWNER_APPROVAL_SCOPE_OR_IDENTITY_MISMATCH"
    issued = _timestamp(approval.issued_at, "approval issued_at")
    expires = _timestamp(approval.expires_at, "approval expires_at")
    if issued > now or expires <= now:
        return "OWNER_APPROVAL_EXPIRED_OR_NOT_YET_VALID"
    maximum_age = MAX_ACTION_APPROVAL_AGE if single_action else MAX_RELEASE_SIGNOFF_AGE
    if expires - issued > maximum_age:
        return "OWNER_APPROVAL_LIFETIME_EXCEEDS_POLICY"
    return None


def _validate_evidence_collection(
    records: Sequence[AcceptanceEvidence],
    *,
    expected_kind: EvidenceKind,
    label: str,
) -> None:
    if not isinstance(records, tuple):
        raise TypeError(f"{label} must be an immutable tuple.")
    if len(records) > 128:
        raise ValueError(f"{label} exceeds its record limit.")
    seen: set[str] = set()
    for item in records:
        if not isinstance(item, AcceptanceEvidence):
            raise TypeError(f"{label} must contain AcceptanceEvidence records.")
        if item.kind is not expected_kind:
            raise ValueError(f"{label} contains the wrong evidence kind.")
        if item.evidence_id in seen:
            raise ValueError(f"{label} contains duplicate evidence IDs.")
        seen.add(item.evidence_id)


def _identifier(value: str, label: str) -> str:
    if not isinstance(value, str) or not _IDENTIFIER_RE.fullmatch(value):
        raise ValueError(f"{label} must be a bounded identifier.")
    return value


def _revision(value: str, label: str) -> str:
    if not isinstance(value, str) or not _REVISION_RE.fullmatch(value):
        raise ValueError(f"{label} must be a full 40–64 character Git revision.")
    return value


def _digest(value: str, label: str) -> str:
    if not isinstance(value, str) or not _SHA256_RE.fullmatch(value):
        raise ValueError(f"{label} must be a lowercase SHA-256 digest.")
    return value


def _timestamp(value: str, label: str) -> datetime:
    if not isinstance(value, str) or len(value) > 64:
        raise ValueError(f"{label} must be a timezone-aware ISO-8601 timestamp.")
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise ValueError(f"{label} must be a timezone-aware ISO-8601 timestamp.") from exc
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        raise ValueError(f"{label} must include a timezone.")
    return parsed.astimezone(timezone.utc)


def _canonical_json(value: object) -> bytes:
    return json.dumps(
        value, sort_keys=True, separators=(",", ":"), ensure_ascii=True,
        allow_nan=False,
    ).encode("utf-8", errors="strict")


__all__ = [
    "AcceptanceBundle",
    "AcceptanceEvidence",
    "AcceptanceEvidenceVerifier",
    "ADVERSARIAL_CASE_IDS",
    "AutonomyAcceptancePolicy",
    "AutonomyDecision",
    "AutonomyRequest",
    "AutonomyTier",
    "CAPABILITY_MAX_TIERS",
    "DecisionStatus",
    "EvidenceKind",
    "EvidenceStatus",
    "OwnerApproval",
    "OwnerApprovalVerifier",
    "READ_ONLY_CAPABILITIES",
    "TIER3_CAPABILITIES",
    "TIER3_PREREQUISITES",
    "TIER4_PREREQUISITES",
    "TIER2_CAPABILITIES",
    "WINDOWS_CASE_IDS",
]
