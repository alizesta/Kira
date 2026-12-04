import hashlib
from datetime import datetime, timedelta, timezone
from pathlib import Path

import pytest

from kira.kse.update_delivery import (
    ActiveUpdate,
    DeliveryStatus,
    NetworkState,
    StagedUpdateDeliveryService,
    UpdateActivationApproval,
    UpdateDeliveryError,
    VerifiedUpdateBundle,
)
from kira.kse.update_planner import (
    UpdateArtifact,
    UpdateClass,
    UpdateDisposition,
    UpdatePlanner,
)


CURRENT = "a" * 40
TARGET = "b" * 40
MANIFEST = hashlib.sha256(b"manifest").hexdigest()
SIGNATURE = hashlib.sha256(b"signature").hexdigest()
POLICY = hashlib.sha256(b"policy").hexdigest()
BUNDLE_ID = "kira-stable-42"


class Journal:
    def __init__(self, fail_event=None):
        self.events = []
        self.fail_event = fail_event

    def append(self, **kwargs):
        if kwargs["event_type"] == self.fail_event:
            raise OSError("audit unavailable")
        self.events.append(kwargs)


class BundleVerifier:
    def verify_staged_bundle(self, bundle_path):
        return VerifiedUpdateBundle(
            bundle_id=BUNDLE_ID,
            source_commit=TARGET,
            manifest_sha256=MANIFEST,
            signature_sha256=SIGNATURE,
            trust_policy_sha256=POLICY,
            channel="stable",
            release_version="1.2.3",
            sequence=42,
        )


class ApprovalVerifier:
    def __init__(self, accepted=True):
        self.accepted = accepted
        self.calls = 0

    def verify_and_consume(self, approval, plan, bundle):
        self.calls += 1
        return self.accepted


class Deployment:
    def __init__(self):
        self.calls = []

    def activate_staged_candidate(self, bundle_id):
        self.calls.append(bundle_id)
        return ActiveUpdate(bundle_id, TARGET, "C:/ProgramData/Kira/Versions/" + bundle_id)


def make_plan():
    artifact = UpdateArtifact(
        artifact_id="application:kira",
        update_class=UpdateClass.APPLICATION,
        name="Kira",
        current_version="1.2.2",
        target_version="1.2.3",
        source="local-staged-bundle",
        target_sha256=MANIFEST,
        size_bytes=4096,
        affected_files=("kira/main.py",),
        changelog="Reviewed stable release.",
        license_status="VERIFIED",
        security_status="ASSESSED",
        provenance_verified=True,
        allowlisted=True,
    )
    return UpdatePlanner().create_plan(
        plan_id="update:kira-42",
        current_revision=CURRENT,
        target_revision=TARGET,
        artifacts=(artifact,),
        available_disk_bytes=1024 * 1024,
        disk_safety_margin_bytes=4096,
        rollback_route="KSE-06 verified known-good release",
        changelog="Reviewed stable release.",
        created_at="2026-12-04T00:00:00Z",
    )


def make_approval(plan, *, bundle_id=BUNDLE_ID, expires=None):
    return UpdateActivationApproval(
        schema_version="1.0",
        approval_id="approval:update-42",
        purpose="APPLICATION_UPDATE_ACTIVATION",
        plan_id=plan.plan_id,
        plan_sha256=plan.plan_sha256,
        source_revision=plan.current_revision,
        target_revision=plan.target_revision,
        bundle_id=bundle_id,
        correlation_id="corr:update-42",
        expires_at=expires or (
            datetime.now(timezone.utc) + timedelta(minutes=5)
        ).isoformat(),
    )


def service(*, journal=None, approval_verifier=None, deployment=None):
    return StagedUpdateDeliveryService(
        bundle_verifier=BundleVerifier(),
        approval_verifier=approval_verifier or ApprovalVerifier(),
        deployment=deployment or Deployment(),
        audit_journal=journal or Journal(),
    )


def test_offline_delivery_uses_local_bundle_without_network_fetch(tmp_path):
    plan = make_plan()
    verifier = ApprovalVerifier()
    deployment = Deployment()
    journal = Journal()
    bundle_dir = tmp_path / "bundle"
    bundle_dir.mkdir()
    result = service(
        journal=journal, approval_verifier=verifier, deployment=deployment,
    ).deliver(
        plan=plan,
        bundle_path=bundle_dir,
        approval=make_approval(plan),
        network_state=NetworkState.OFFLINE,
        current_revision=CURRENT,
        correlation_id="corr:update-42",
    )
    assert result.status is DeliveryStatus.ACTIVATED_PENDING_HEALTH
    assert result.network_state is NetworkState.OFFLINE
    assert result.active_update.bundle_id == BUNDLE_ID
    assert deployment.calls == [BUNDLE_ID]
    assert verifier.calls == 1
    assert [e["event_type"] for e in journal.events] == [
        "UPDATE_ACTIVATION_APPROVAL_PRESENTED",
        "UPDATE_ACTIVATION_INTENT",
        "UPDATE_ACTIVATION_SUCCEEDED",
    ]


def test_stale_source_revision_blocks_before_verification(tmp_path):
    plan = make_plan()
    deployment = Deployment()
    result = service(deployment=deployment).deliver(
        plan=plan, bundle_path=tmp_path, approval=make_approval(plan),
        network_state=NetworkState.ONLINE, current_revision="c" * 40,
        correlation_id="corr:update-42",
    )
    assert result.status is DeliveryStatus.BLOCKED
    assert "STALE_SOURCE_REVISION" in result.reason_codes
    assert not deployment.calls


def test_missing_trusted_adapters_fail_closed(tmp_path):
    plan = make_plan()
    result = StagedUpdateDeliveryService().deliver(
        plan=plan, bundle_path=tmp_path, approval=make_approval(plan),
        network_state=NetworkState.UNKNOWN, current_revision=CURRENT,
        correlation_id="corr:update-42",
    )
    assert result.status is DeliveryStatus.BLOCKED
    assert "PROTECTED_BUNDLE_VERIFIER_UNAVAILABLE" in result.reason_codes
    assert "TRUSTED_OWNER_APPROVAL_VERIFIER_UNAVAILABLE" in result.reason_codes
    assert "KSE06_SUPERVISOR_ADAPTER_UNAVAILABLE" in result.reason_codes


def test_non_application_plan_is_rejected(tmp_path):
    plan = make_plan()
    artifact = UpdateArtifact(
        artifact_id="python-dependency:requests",
        update_class=UpdateClass.PYTHON_DEPENDENCY,
        name="requests",
        current_version="2.31.0",
        target_version="2.32.5",
        source="registry://approved",
        target_sha256="d" * 64,
        size_bytes=100,
        affected_files=("requirements.txt",),
        changelog="Upgrade.",
        provenance_verified=False,
        allowlisted=True,
    )
    dependency_plan = UpdatePlanner().create_plan(
        plan_id=plan.plan_id,
        current_revision=CURRENT,
        target_revision=TARGET,
        artifacts=(artifact,),
        available_disk_bytes=10000,
        disk_safety_margin_bytes=100,
        rollback_route="manual",
        changelog="Upgrade.",
        created_at="2026-12-04T00:00:00Z",
    )
    result = service().deliver(
        plan=dependency_plan, bundle_path=tmp_path,
        approval=make_approval(dependency_plan),
        network_state=NetworkState.ONLINE, current_revision=CURRENT,
        correlation_id="corr:update-42",
    )
    assert result.status is DeliveryStatus.BLOCKED
    assert "ONLY_SINGLE_APPLICATION_BUNDLE_SUPPORTED" in result.reason_codes


def test_mismatched_manifest_digest_blocks_before_owner_approval(tmp_path):
    plan = make_plan()

    class WrongBundleVerifier:
        def verify_staged_bundle(self, bundle_path):
            return VerifiedUpdateBundle(
                BUNDLE_ID, TARGET, "e" * 64, SIGNATURE, POLICY,
                "stable", "1.2.3", 42,
            )

    approval = ApprovalVerifier()
    svc = StagedUpdateDeliveryService(
        bundle_verifier=WrongBundleVerifier(),
        approval_verifier=approval,
        deployment=Deployment(),
        audit_journal=Journal(),
    )
    bundle_dir = tmp_path / "bundle"
    bundle_dir.mkdir()
    with pytest.raises(UpdateDeliveryError, match="manifest digest"):
        svc.deliver(
            plan=plan, bundle_path=bundle_dir, approval=make_approval(plan),
            network_state=NetworkState.ONLINE, current_revision=CURRENT,
            correlation_id="corr:update-42",
        )
    assert approval.calls == 0


def test_expired_or_mismatched_owner_approval_is_rejected(tmp_path):
    plan = make_plan()
    bundle_dir = tmp_path / "bundle"
    bundle_dir.mkdir()
    svc = service()
    expired = make_approval(
        plan, expires=(datetime.now(timezone.utc) - timedelta(minutes=1)).isoformat(),
    )
    with pytest.raises(UpdateDeliveryError, match="expired"):
        svc.deliver(
            plan=plan, bundle_path=bundle_dir, approval=expired,
            network_state=NetworkState.ONLINE, current_revision=CURRENT,
            correlation_id="corr:update-42",
        )
    wrong = make_approval(plan, bundle_id="another-bundle")
    with pytest.raises(UpdateDeliveryError, match="not bound"):
        svc.deliver(
            plan=plan, bundle_path=bundle_dir, approval=wrong,
            network_state=NetworkState.ONLINE, current_revision=CURRENT,
            correlation_id="corr:update-42",
        )


def test_rejected_owner_approval_never_calls_supervisor(tmp_path):
    plan = make_plan()
    deployment = Deployment()
    journal = Journal()
    bundle_dir = tmp_path / "bundle"
    bundle_dir.mkdir()
    svc = service(
        journal=journal, approval_verifier=ApprovalVerifier(False),
        deployment=deployment,
    )
    with pytest.raises(UpdateDeliveryError, match="rejected"):
        svc.deliver(
            plan=plan, bundle_path=bundle_dir, approval=make_approval(plan),
            network_state=NetworkState.ONLINE, current_revision=CURRENT,
            correlation_id="corr:update-42",
        )
    assert not deployment.calls
    assert journal.events[-1]["event_type"] == "UPDATE_ACTIVATION_APPROVAL_REJECTED"


def test_symlink_bundle_directory_is_rejected(tmp_path):
    plan = make_plan()
    target = tmp_path / "real"
    target.mkdir()
    link = tmp_path / "link"
    link.symlink_to(target, target_is_directory=True)
    with pytest.raises(UpdateDeliveryError, match="non-symlink"):
        service().deliver(
            plan=plan, bundle_path=link, approval=make_approval(plan),
            network_state=NetworkState.ONLINE, current_revision=CURRENT,
            correlation_id="corr:update-42",
        )


def test_supervisor_result_must_match_approved_target(tmp_path):
    plan = make_plan()

    class WrongDeployment:
        def activate_staged_candidate(self, bundle_id):
            return ActiveUpdate(bundle_id, "c" * 40, "unexpected")

    bundle_dir = tmp_path / "bundle"
    bundle_dir.mkdir()
    with pytest.raises(UpdateDeliveryError, match="does not match"):
        service(deployment=WrongDeployment()).deliver(
            plan=plan, bundle_path=bundle_dir, approval=make_approval(plan),
            network_state=NetworkState.ONLINE, current_revision=CURRENT,
            correlation_id="corr:update-42",
        )


def test_downgrade_requires_recovery_channel_and_dedicated_owner_approval(tmp_path):
    plan = make_plan()
    original_artifact = plan.artifacts[0]
    downgraded = UpdateArtifact(**{
        **original_artifact.__dict__,
        "current_version": "1.2.3",
        "target_version": "1.2.2",
    })
    downgrade_plan = UpdatePlanner().create_plan(
        plan_id="update:kira-downgrade",
        current_revision=CURRENT,
        target_revision=TARGET,
        artifacts=(downgraded,),
        available_disk_bytes=1024 * 1024,
        disk_safety_margin_bytes=4096,
        rollback_route="KSE-06 known-good rollback",
        changelog="Owner-requested recovery downgrade.",
        created_at="2026-12-04T00:00:00Z",
    )
    class RecoveryVerifier(BundleVerifier):
        def verify_staged_bundle(self, bundle_path):
            verified = super().verify_staged_bundle(bundle_path)
            return VerifiedUpdateBundle(
                verified.bundle_id, verified.source_commit, verified.manifest_sha256,
                verified.signature_sha256, verified.trust_policy_sha256,
                "recovery", "1.2.2", 41,
            )
    class RecoveryApprovalVerifier:
        def verify_and_consume(self, approval, plan, bundle):
            return approval.purpose == "RECOVERY_DOWNGRADE" and bundle.channel == "recovery"
    approval = UpdateActivationApproval(
        "1.0", "approval:recovery-1", "RECOVERY_DOWNGRADE",
        downgrade_plan.plan_id, downgrade_plan.plan_sha256,
        CURRENT, TARGET, BUNDLE_ID, "corr:update-42",
        (datetime.now(timezone.utc) + timedelta(minutes=5)).isoformat(),
    )
    bundle_dir = tmp_path / "recovery"
    bundle_dir.mkdir()
    result = StagedUpdateDeliveryService(
        bundle_verifier=RecoveryVerifier(),
        approval_verifier=RecoveryApprovalVerifier(),
        deployment=Deployment(),
        audit_journal=Journal(),
    ).deliver(
        plan=downgrade_plan, bundle_path=bundle_dir, approval=approval,
        network_state=NetworkState.OFFLINE, current_revision=CURRENT,
        correlation_id="corr:update-42",
    )
    assert result.status is DeliveryStatus.ACTIVATED_PENDING_HEALTH

def test_unknown_network_state_is_explicit_in_audit(tmp_path):
    plan = make_plan()
    journal = Journal()
    bundle_dir = tmp_path / "bundle"
    bundle_dir.mkdir()
    result = service(journal=journal).deliver(
        plan=plan, bundle_path=bundle_dir, approval=make_approval(plan),
        network_state=NetworkState.UNKNOWN, current_revision=CURRENT,
        correlation_id="corr:update-42",
    )
    assert result.status is DeliveryStatus.ACTIVE
    assert journal.events[0]["details"]["network_state"] == "UNKNOWN"
