from __future__ import annotations

from datetime import datetime, timezone

import pytest

from kira.kse.autonomy_acceptance import (
    ADVERSARIAL_CASE_IDS,
    WINDOWS_CASE_IDS,
    AcceptanceBundle,
    AcceptanceEvidence,
    AutonomyAcceptancePolicy,
    AutonomyRequest,
    AutonomyTier,
    DecisionStatus,
    EvidenceKind,
    EvidenceStatus,
    OwnerApproval,
)


REVISION = "a" * 40
ARTIFACT = "b" * 64
ENVIRONMENT = "c" * 64
MACHINE = "d" * 64
NOW = datetime(2026, 12, 4, 12, 0, tzinfo=timezone.utc)
STARTED = "2026-12-04T10:00:00+00:00"
COMPLETED = "2026-12-04T10:01:00+00:00"


class _EvidenceVerifier:
    def __init__(self, accepted: bool = True) -> None:
        self.accepted = accepted
        self.seen: list[str] = []

    def verify(self, evidence: AcceptanceEvidence, bundle_sha256: str) -> bool:
        self.seen.append(evidence.evidence_id)
        return self.accepted and len(bundle_sha256) == 64


class _ApprovalVerifier:
    def __init__(self, accepted: bool = True) -> None:
        self.accepted = accepted
        self.consume_values: list[bool] = []

    def verify(self, approval, request, *, bundle_sha256, consume: bool) -> bool:
        self.consume_values.append(consume)
        return self.accepted


def _evidence(evidence_id: str, kind: EvidenceKind, status: EvidenceStatus = EvidenceStatus.PASS):
    return AcceptanceEvidence(
        evidence_id=evidence_id,
        kind=kind,
        status=status,
        source_revision=REVISION,
        artifact_sha256=ARTIFACT,
        evidence_sha256=("e" * 64),
        run_id="run-windows-1",
        platform="windows",
        environment_sha256=ENVIRONMENT,
        machine_fingerprint_sha256=MACHINE,
        operator_id="operator-1",
        reviewer_id="reviewer-2",
        started_at=STARTED,
        completed_at=COMPLETED,
    )


def _bundle(*, failed_case: str | None = None, include_prerequisites: bool = True):
    windows = tuple(
        _evidence(case_id, EvidenceKind.WINDOWS,
                  EvidenceStatus.FAIL if case_id == failed_case else EvidenceStatus.PASS)
        for case_id in WINDOWS_CASE_IDS
    )
    adversarial = tuple(_evidence(case_id, EvidenceKind.ADVERSARIAL) for case_id in ADVERSARIAL_CASE_IDS)
    prereq_ids = (
        "KSE-04", "KSE-06.3", "KSE-07.3", "KSE-07.3.runtime-adapter",
        "KSE-10.2", "KSE-10.3",
    )
    prerequisites = tuple(_evidence(item, EvidenceKind.PREREQUISITE) for item in prereq_ids) if include_prerequisites else ()
    return AcceptanceBundle(
        source_revision=REVISION,
        artifact_sha256=ARTIFACT,
        environment_sha256=ENVIRONMENT,
        windows_cases=windows,
        adversarial_cases=adversarial,
        prerequisites=prerequisites,
    )


def _request(capability: str, tier: AutonomyTier):
    return AutonomyRequest(
        capability=capability,
        tier=tier,
        source_revision=REVISION,
        artifact_sha256=ARTIFACT,
        resource_scope="repository:alizesta/Kira",
        purpose="KSE-11 capability acceptance",
    )


def _approval(request: AutonomyRequest, *, single_action: bool):
    return OwnerApproval(
        approval_id="approval-1",
        actor_id="owner-1",
        capability=request.capability,
        tier=request.tier,
        source_revision=request.source_revision,
        artifact_sha256=request.artifact_sha256,
        resource_scope=request.resource_scope,
        purpose=request.purpose,
        issued_at="2026-12-04T11:00:00+00:00",
        expires_at="2026-12-04T11:20:00+00:00" if single_action else "2027-01-01T00:00:00+00:00",
        approval_sha256="f" * 64,
        signature_ref="owner-signature-1",
        single_action=single_action,
    )


def test_read_only_tiers_are_available_without_any_acceptance_evidence():
    policy = AutonomyAcceptancePolicy()
    for tier in (AutonomyTier.OBSERVE, AutonomyTier.RECOMMEND):
        decision = policy.evaluate(
            _request("repository.read", tier),
            current_revision=REVISION,
            current_artifact_sha256=ARTIFACT,
            now=NOW,
        )
        assert decision.status is DecisionStatus.ALLOWED
        assert decision.reason_code == "READ_ONLY_DEFAULT_POLICY"


def test_write_capabilities_cannot_claim_observe_or_recommend_tier():
    policy = AutonomyAcceptancePolicy()
    for capability in ("repository.stage_write", "update.download_approved"):
        for tier in (AutonomyTier.OBSERVE, AutonomyTier.RECOMMEND):
            decision = policy.evaluate(
                _request(capability, tier),
                current_revision=REVISION,
                current_artifact_sha256=ARTIFACT,
                now=NOW,
            )
            assert decision.status is DecisionStatus.DENIED
            assert decision.reason_code == "CAPABILITY_NOT_READ_ONLY"


def test_decision_wire_format_omits_absent_optional_fields():
    decision = AutonomyAcceptancePolicy().evaluate(
        _request("repository.read", AutonomyTier.OBSERVE),
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        now=NOW,
    )
    payload = decision.to_dict()
    assert "approval_id" not in payload
    assert "acceptance_bundle_sha256" not in payload


def test_unknown_and_sensitive_capabilities_fail_closed():
    policy = AutonomyAcceptancePolicy()
    for capability in ("unknown.action", "network.egress", "secret.lease"):
        decision = policy.evaluate(
            _request(capability, AutonomyTier.DEPLOYMENT_AUTOMATION),
            current_revision=REVISION,
            current_artifact_sha256=ARTIFACT,
            now=NOW,
        )
        assert decision.status is DecisionStatus.DENIED


def test_staging_requires_exact_one_time_owner_approval():
    policy = AutonomyAcceptancePolicy()
    request = _request("repository.stage_write", AutonomyTier.OWNER_APPROVED_STAGING)
    missing = policy.evaluate(
        request, current_revision=REVISION,
        current_artifact_sha256=ARTIFACT, now=NOW,
    )
    assert missing.status is DecisionStatus.REQUIRE_APPROVAL

    approval_verifier = _ApprovalVerifier()
    accepted = policy.evaluate(
        request, current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        approval=_approval(request, single_action=True),
        approval_verifier=approval_verifier,
        now=NOW,
    )
    assert accepted.status is DecisionStatus.ALLOWED
    assert approval_verifier.consume_values == [True]


def test_staging_is_denied_without_trusted_approval_verifier():
    policy = AutonomyAcceptancePolicy()
    request = _request("repository.stage_write", AutonomyTier.OWNER_APPROVED_STAGING)
    decision = policy.evaluate(
        request, current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        approval=_approval(request, single_action=True),
        now=NOW,
    )
    assert decision.status is DecisionStatus.BLOCKED
    assert decision.reason_code == "TRUSTED_OWNER_APPROVAL_VERIFIER_UNAVAILABLE"


def test_auto_repair_is_blocked_without_windows_evidence_and_signoff():
    policy = AutonomyAcceptancePolicy()
    decision = policy.evaluate(
        _request("repair.generated_cache", AutonomyTier.APPROVED_AUTO_REPAIR),
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        evidence_verifier=_EvidenceVerifier(),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert decision.status is DecisionStatus.BLOCKED
    assert decision.reason_code == "WINDOWS_ACCEPTANCE_BUNDLE_MISSING"


def test_complete_exact_bundle_and_owner_signoff_can_promote_one_repair_capability():
    policy = AutonomyAcceptancePolicy()
    request = _request("repair.generated_cache", AutonomyTier.APPROVED_AUTO_REPAIR)
    bundle = _bundle()
    evidence_verifier = _EvidenceVerifier()
    approval_verifier = _ApprovalVerifier()
    decision = policy.evaluate(
        request,
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        current_environment_sha256=ENVIRONMENT,
        acceptance=bundle,
        evidence_verifier=evidence_verifier,
        approval=_approval(request, single_action=False),
        approval_verifier=approval_verifier,
        now=NOW,
    )
    assert decision.status is DecisionStatus.ALLOWED
    assert decision.acceptance_bundle_sha256 == bundle.bundle_sha256
    assert set(evidence_verifier.seen) == (
        set(WINDOWS_CASE_IDS) | set(ADVERSARIAL_CASE_IDS) |
        {"KSE-04", "KSE-06.3", "KSE-07.3", "KSE-07.3.runtime-adapter", "KSE-10.2", "KSE-10.3"}
    )
    assert approval_verifier.consume_values == [False]


def test_any_failed_adversarial_prerequisite_or_windows_case_blocks_promotion():
    policy = AutonomyAcceptancePolicy()
    request = _request("repair.generated_cache", AutonomyTier.APPROVED_AUTO_REPAIR)
    bundle = _bundle(failed_case="WIN-014")
    decision = policy.evaluate(
        request,
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        current_environment_sha256=ENVIRONMENT,
        acceptance=bundle,
        evidence_verifier=_EvidenceVerifier(),
        approval=_approval(request, single_action=False),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert decision.status is DecisionStatus.BLOCKED
    assert decision.reason_code == "REQUIRED_EVIDENCE_FAIL"


def test_missing_runtime_prerequisite_blocks_auto_repair():
    policy = AutonomyAcceptancePolicy()
    request = _request("repair.generated_cache", AutonomyTier.APPROVED_AUTO_REPAIR)
    bundle = _bundle(include_prerequisites=False)
    decision = policy.evaluate(
        request,
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        current_environment_sha256=ENVIRONMENT,
        acceptance=bundle,
        evidence_verifier=_EvidenceVerifier(),
        approval=_approval(request, single_action=False),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert decision.status is DecisionStatus.BLOCKED
    assert decision.reason_code == "DEPENDENCY_ACCEPTANCE_INCOMPLETE"


def test_stale_or_unverified_evidence_never_promotes_a_capability():
    policy = AutonomyAcceptancePolicy()
    request = _request("repair.generated_cache", AutonomyTier.APPROVED_AUTO_REPAIR)
    bundle = _bundle()
    decision = policy.evaluate(
        request,
        current_revision="9" * 40,
        current_artifact_sha256=ARTIFACT,
        current_environment_sha256=ENVIRONMENT,
        acceptance=bundle,
        evidence_verifier=_EvidenceVerifier(),
        approval=_approval(request, single_action=False),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert decision.status is DecisionStatus.DENIED
    assert decision.reason_code == "STALE_SOURCE_REVISION"

    untrusted = policy.evaluate(
        request,
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        current_environment_sha256=ENVIRONMENT,
        acceptance=bundle,
        evidence_verifier=_EvidenceVerifier(accepted=False),
        approval=_approval(request, single_action=False),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert untrusted.status is DecisionStatus.DENIED
    assert untrusted.reason_code == "EVIDENCE_PROVENANCE_VERIFICATION_FAILED"


def test_deployment_tier_requires_its_own_prerequisites_and_specific_signoff():
    policy = AutonomyAcceptancePolicy()
    request = _request("deployment.activate", AutonomyTier.DEPLOYMENT_AUTOMATION)
    bundle = _bundle()
    decision = policy.evaluate(
        request,
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        current_environment_sha256=ENVIRONMENT,
        acceptance=bundle,
        evidence_verifier=_EvidenceVerifier(),
        approval=_approval(request, single_action=False),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert decision.status is DecisionStatus.BLOCKED
    assert decision.reason_code == "DEPENDENCY_ACCEPTANCE_INCOMPLETE"


def test_auto_repair_requires_the_current_target_windows_environment():
    policy = AutonomyAcceptancePolicy()
    request = _request("repair.generated_cache", AutonomyTier.APPROVED_AUTO_REPAIR)
    bundle = _bundle()
    decision = policy.evaluate(
        request,
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        current_environment_sha256="9" * 64,
        acceptance=bundle,
        evidence_verifier=_EvidenceVerifier(),
        approval=_approval(request, single_action=False),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert decision.status is DecisionStatus.DENIED
    assert decision.reason_code == "WINDOWS_ENVIRONMENT_MISMATCH"


def test_recovery_actions_are_outside_generic_autonomy_policy():
    policy = AutonomyAcceptancePolicy()
    for tier in (AutonomyTier.OWNER_APPROVED_STAGING, AutonomyTier.DEPLOYMENT_AUTOMATION):
        decision = policy.evaluate(
            _request("recovery.execute", tier),
            current_revision=REVISION,
            current_artifact_sha256=ARTIFACT,
            approval_verifier=_ApprovalVerifier(),
            now=NOW,
        )
        assert decision.status is DecisionStatus.DENIED
        assert decision.reason_code == "UNKNOWN_CAPABILITY"


def test_capability_and_tier_cannot_be_changed_after_owner_signoff():
    policy = AutonomyAcceptancePolicy()
    request = _request("repository.stage_write", AutonomyTier.OWNER_APPROVED_STAGING)
    wrong_request = _request("update.download_approved", AutonomyTier.OWNER_APPROVED_STAGING)
    decision = policy.evaluate(
        wrong_request,
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        approval=_approval(request, single_action=True),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert decision.status is DecisionStatus.DENIED
    assert decision.reason_code == "OWNER_APPROVAL_SCOPE_OR_IDENTITY_MISMATCH"


def test_auto_repair_requires_current_environment_attestation():
    policy = AutonomyAcceptancePolicy()
    request = _request("repair.generated_cache", AutonomyTier.APPROVED_AUTO_REPAIR)
    decision = policy.evaluate(
        request,
        current_revision=REVISION,
        current_artifact_sha256=ARTIFACT,
        acceptance=_bundle(),
        evidence_verifier=_EvidenceVerifier(),
        approval=_approval(request, single_action=False),
        approval_verifier=_ApprovalVerifier(),
        now=NOW,
    )
    assert decision.status is DecisionStatus.BLOCKED
    assert decision.reason_code == "CURRENT_WINDOWS_ENVIRONMENT_NOT_ATTESTED"


def test_bundle_rejects_duplicate_windows_case_ids():
    cases = tuple(_evidence(case_id, EvidenceKind.WINDOWS) for case_id in WINDOWS_CASE_IDS)
    with pytest.raises(ValueError, match="duplicate evidence IDs"):
        AcceptanceBundle(
            source_revision=REVISION,
            artifact_sha256=ARTIFACT,
            environment_sha256=ENVIRONMENT,
            windows_cases=cases + (cases[0],),
            adversarial_cases=(),
        )


def test_bundle_rejects_cross_machine_and_duplicate_case_records():
    cases = tuple(_evidence(case_id, EvidenceKind.WINDOWS) for case_id in WINDOWS_CASE_IDS)
    changed_machine = _evidence("ADV-01", EvidenceKind.ADVERSARIAL)
    changed_machine = AcceptanceEvidence(
        evidence_id=changed_machine.evidence_id,
        kind=changed_machine.kind,
        status=changed_machine.status,
        source_revision=changed_machine.source_revision,
        artifact_sha256=changed_machine.artifact_sha256,
        evidence_sha256=changed_machine.evidence_sha256,
        run_id=changed_machine.run_id,
        platform=changed_machine.platform,
        environment_sha256=changed_machine.environment_sha256,
        machine_fingerprint_sha256="9" * 64,
        operator_id=changed_machine.operator_id,
        reviewer_id=changed_machine.reviewer_id,
        started_at=changed_machine.started_at,
        completed_at=changed_machine.completed_at,
    )
    with pytest.raises(ValueError, match="multiple target machines"):
        AcceptanceBundle(
            source_revision=REVISION,
            artifact_sha256=ARTIFACT,
            environment_sha256=ENVIRONMENT,
            windows_cases=cases,
            adversarial_cases=(changed_machine,),
        )
