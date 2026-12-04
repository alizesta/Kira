from dataclasses import replace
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
    UpdateDownloadPolicy,
    BoundedHttpsUpdateDownloader,
    SupervisorProcessDeploymentAdapter,
    VerifiedUpdateBundle,
)
from kira.kse.update_planner import (
    UpdateArtifact,
    UpdateClass,
    UpdatePlanner,
)


CURRENT = "c" * 40
TARGET = "a" * 40
MANIFEST = "1" * 64
SIGNATURE = "2" * 64
POLICY = "3" * 64


@pytest.fixture(autouse=True)
def _staged_bundle(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    (tmp_path / "staging" / "bundle-kira").mkdir(parents=True)


def make_plan(*, target_sha=MANIFEST, target_version="1.2.3", provenance=True):
    artifact = UpdateArtifact(
        artifact_id="application:kira",
        update_class=UpdateClass.APPLICATION,
        name="Kira",
        current_version="1.2.2",
        target_version=target_version,
        source="release://stable",
        target_sha256=target_sha,
        size_bytes=1024,
        affected_files=("kira/__init__.py",),
        changelog="Reviewed application release.",
        provenance_verified=provenance,
        allowlisted=True,
    )
    return UpdatePlanner().create_plan(
        plan_id="update:kira-123",
        current_revision=CURRENT,
        target_revision=TARGET,
        artifacts=(artifact,),
        available_disk_bytes=1024 * 1024,
        disk_safety_margin_bytes=4096,
        rollback_route="KSE-06 known-good deployment journal",
        changelog="Kira 1.2.3",
        created_at="2026-12-04T00:00:00Z",
    )


def make_bundle(**overrides):
    values = {
        "bundle_id": "kira-1.2.3",
        "source_commit": TARGET,
        "manifest_sha256": MANIFEST,
        "signature_sha256": SIGNATURE,
        "trust_policy_sha256": POLICY,
        "channel": "stable",
        "release_version": "1.2.3",
        "sequence": 42,
    }
    values.update(overrides)
    return VerifiedUpdateBundle(**values)


def make_approval(plan, *, purpose="APPLICATION_UPDATE_ACTIVATION", bundle_id="kira-1.2.3"):
    expiry = (datetime.now(timezone.utc) + timedelta(minutes=5)).isoformat()
    return UpdateActivationApproval(
        schema_version="1.0",
        approval_id="owner-approval-42",
        purpose=purpose,
        plan_id=plan.plan_id,
        plan_sha256=plan.plan_sha256,
        source_revision=plan.current_revision,
        target_revision=plan.target_revision,
        bundle_id=bundle_id,
        correlation_id="workflow-42",
        expires_at=expiry,
    )


class BundleVerifier:
    def __init__(self, bundle=None):
        self.bundle = bundle or make_bundle()
        self.calls = []

    def verify_staged_bundle(self, path: Path):
        self.calls.append(path)
        return self.bundle


class ApprovalVerifier:
    def __init__(self, accepted=True):
        self.accepted = accepted
        self.calls = []

    def verify_and_consume(self, approval, plan, bundle):
        self.calls.append((approval, plan, bundle))
        return self.accepted


class Deployment:
    def __init__(self, active=None):
        self.active = active or ActiveUpdate("kira-1.2.3", TARGET, "versions/kira-1.2.3")
        self.calls = []

    def activate_staged_candidate(self, bundle_id):
        self.calls.append(bundle_id)
        return self.active


class Audit:
    def __init__(self, fail_on=None):
        self.events = []
        self.fail_on = fail_on

    def append(self, **event):
        if event["event_type"] == self.fail_on:
            raise OSError("audit storage unavailable")
        self.events.append(event)


def make_service(*, bundle=None, approval=True, active=None, audit_fail=None):
    verifier = BundleVerifier(bundle)
    owner = ApprovalVerifier(approval)
    deployment = Deployment(active)
    audit = Audit(audit_fail)
    service = StagedUpdateDeliveryService(
        bundle_verifier=verifier,
        approval_verifier=owner,
        deployment=deployment,
        audit_journal=audit,
    )
    return service, verifier, owner, deployment, audit


def deliver(service, plan=None, *, network=NetworkState.ONLINE, approval=None):
    plan = plan or make_plan()
    return service.deliver(
        plan=plan,
        bundle_path=Path("staging/bundle-kira"),
        approval=approval or make_approval(plan),
        network_state=network,
        current_revision=CURRENT,
        correlation_id="workflow-42",
    )


def test_verified_bundle_activates_only_after_consumed_owner_approval_and_audit():
    plan = make_plan(provenance=True)
    service, verifier, owner, deployment, audit = make_service()
    result = deliver(service, plan, network=NetworkState.OFFLINE)

    assert result.status is DeliveryStatus.ACTIVATED_PENDING_HEALTH
    assert result.network_state is NetworkState.OFFLINE
    assert result.active_update.bundle_id == "kira-1.2.3"
    assert verifier.calls == [Path("staging/bundle-kira")]
    assert len(owner.calls) == 1
    assert deployment.calls == ["kira-1.2.3"]
    assert [event["event_type"] for event in audit.events] == [
        "UPDATE_ACTIVATION_APPROVAL_PRESENTED",
        "UPDATE_ACTIVATION_INTENT",
        "UPDATE_ACTIVATION_SUCCEEDED",
    ]
    assert result.audit_recorded is True


def test_plan_digest_and_target_artifact_binding_are_enforced():
    service, _, _, deployment, _ = make_service()
    plan = make_plan()
    tampered = deliver(service, replace(plan, plan_sha256="0" * 64))
    assert tampered.status is DeliveryStatus.BLOCKED
    assert "UPDATE_PLAN_DIGEST_MISMATCH" in tampered.reason_codes
    assert deployment.calls == []

    service, _, _, deployment, _ = make_service(bundle=make_bundle(manifest_sha256="9" * 64))
    with pytest.raises(UpdateDeliveryError, match="manifest digest"):
        deliver(service, plan)
    assert deployment.calls == []


def test_release_version_and_allowlist_must_match_plan():
    plan = make_plan(target_version="1.2.3")
    service, _, _, deployment, _ = make_service(bundle=make_bundle(release_version="1.2.4"))
    with pytest.raises(UpdateDeliveryError, match="target version"):
        deliver(service, plan)
    assert deployment.calls == []


def test_owner_approval_is_consumed_before_supervisor_activation():
    plan = make_plan()
    service, _, owner, deployment, audit = make_service(approval=False)
    with pytest.raises(UpdateDeliveryError, match="rejected"):
        deliver(service, plan)
    assert len(owner.calls) == 1
    assert deployment.calls == []
    assert audit.events[-1]["event_type"] == "UPDATE_ACTIVATION_APPROVAL_REJECTED"


def test_audit_unavailable_blocks_activation_before_owner_approval():
    plan = make_plan()
    service, _, owner, deployment, _ = make_service(audit_fail="UPDATE_ACTIVATION_APPROVAL_PRESENTED")
    with pytest.raises(UpdateDeliveryError, match="reconciliation"):
        deliver(service, plan)
    assert owner.calls == []
    assert deployment.calls == []


def test_expired_or_mismatched_approval_is_rejected():
    plan = make_plan()
    service, _, _, deployment, _ = make_service()
    expired = replace(
        make_approval(plan),
        expires_at=(datetime.now(timezone.utc) - timedelta(seconds=1)).isoformat(),
    )
    with pytest.raises(UpdateDeliveryError, match="expired"):
        deliver(service, plan, approval=expired)
    assert deployment.calls == []

    wrong_bundle = make_approval(plan, bundle_id="other-bundle")
    with pytest.raises(UpdateDeliveryError, match="exact update plan and bundle"):
        deliver(service, plan, approval=wrong_bundle)
    assert deployment.calls == []


def test_supervisor_result_must_match_approved_bundle_and_revision():
    plan = make_plan()
    wrong_active = ActiveUpdate("different-bundle", TARGET, "versions/different")
    service, _, _, deployment, _ = make_service(active=wrong_active)
    with pytest.raises(UpdateDeliveryError, match="does not match"):
        deliver(service, plan)
    assert deployment.calls == ["kira-1.2.3"]


def test_missing_security_adapters_fail_closed():
    service = StagedUpdateDeliveryService()
    result = deliver(service)
    assert result.status is DeliveryStatus.BLOCKED
    assert "PROTECTED_BUNDLE_VERIFIER_UNAVAILABLE" in result.reason_codes
    assert "KSE06_SUPERVISOR_ADAPTER_UNAVAILABLE" in result.reason_codes


def test_recovery_downgrade_requires_recovery_channel_and_distinct_owner_purpose():
    plan = make_plan(target_version="1.2.1")
    service, _, _, deployment, _ = make_service(
        bundle=make_bundle(channel="stable", release_version="1.2.1")
    )
    approval = make_approval(plan, purpose="RECOVERY_DOWNGRADE")
    with pytest.raises(UpdateDeliveryError, match="Recovery-channel"):
        deliver(service, plan, approval=approval)
    assert deployment.calls == []



def test_bounded_downloader_stages_hash_checked_bundle_with_exact_supervisor_layout(tmp_path, monkeypatch):
    import hashlib
    import json

    payload = b"source payload"
    manifest = {
        "schema_version": "1.0",
        "bundle_id": "kira-download-1",
        "source_commit": TARGET,
        "created_at": "2026-12-04T00:00:00Z",
        "files": [{
            "path": "kira/module.py",
            "length": len(payload),
            "sha256": hashlib.sha256(payload).hexdigest(),
        }],
    }
    base = "https://updates.example.test/release/"
    responses = {
        base + "manifest.json": json.dumps(manifest).encode(),
        base + "manifest.signature.json": b'{"signature":"detached"}',
        base + "kira/module.py": payload,
    }
    downloader = BoundedHttpsUpdateDownloader(
        tmp_path / "Staging",
        policy=UpdateDownloadPolicy(allowed_hosts=("updates.example.test",), retries=0),
    )
    monkeypatch.setattr(downloader, "_fetch", lambda url, limit: responses[url])
    result = downloader.download(
        base_url=base,
        validation_report=b'{"owner":"local"}',
    )
    assert result.network_state is NetworkState.ONLINE
    assert result.file_count == 1
    assert (result.staging_path / "manifest.json").is_file()
    assert (result.staging_path / "manifest.signature.json").is_file()
    assert (result.staging_path / "validation-report.json").read_bytes() == b'{"owner":"local"}'
    assert (result.staging_path / "kira" / "module.py").read_bytes() == payload


def test_bounded_downloader_rejects_tampered_file_and_removes_partial_stage(tmp_path, monkeypatch):
    import hashlib
    import json

    payload = b"expected"
    manifest = {
        "schema_version": "1.0",
        "bundle_id": "kira-download-2",
        "source_commit": TARGET,
        "created_at": "2026-12-04T00:00:00Z",
        "files": [{
            "path": "kira/module.py",
            "length": len(payload),
            "sha256": hashlib.sha256(payload).hexdigest(),
        }],
    }
    base = "https://updates.example.test/release/"
    responses = {
        base + "manifest.json": json.dumps(manifest).encode(),
        base + "manifest.signature.json": b"signature",
        base + "kira/module.py": b"tampered",
    }
    downloader = BoundedHttpsUpdateDownloader(
        tmp_path / "Staging",
        policy=UpdateDownloadPolicy(allowed_hosts=("updates.example.test",), retries=0),
    )
    monkeypatch.setattr(downloader, "_fetch", lambda url, limit: responses[url])
    with pytest.raises(UpdateDeliveryError, match="SHA-256"):
        downloader.download(base_url=base, validation_report=b"owner report")
    assert not list((tmp_path / "Staging").glob("bundle-*"))
    assert not list((tmp_path / "Staging").glob(".kse-download-*"))


def test_bounded_downloader_rejects_redirect_hosts_and_path_traversal(tmp_path, monkeypatch):
    import json

    base = "https://updates.example.test/release/"
    downloader = BoundedHttpsUpdateDownloader(
        tmp_path / "Staging",
        policy=UpdateDownloadPolicy(allowed_hosts=("updates.example.test",), retries=0),
    )
    with pytest.raises(UpdateDeliveryError, match="allowlisted"):
        downloader.download(
            base_url="https://evil.example/release/",
            validation_report=b"owner report",
        )
    manifest = {
        "schema_version": "1.0",
        "bundle_id": "kira-download-3",
        "source_commit": TARGET,
        "created_at": "2026-12-04T00:00:00Z",
        "files": [{"path": "../escape", "length": 1, "sha256": "a" * 64}],
    }
    responses = {
        base + "manifest.json": json.dumps(manifest).encode(),
        base + "manifest.signature.json": b"signature",
    }
    monkeypatch.setattr(downloader, "_fetch", lambda url, limit: responses[url])
    with pytest.raises(UpdateDeliveryError, match="unsafe relative path"):
        downloader.download(base_url=base, validation_report=b"owner report")


def test_download_policy_hard_caps_retries_and_host_allowlist():
    with pytest.raises(ValueError, match="retry count"):
        UpdateDownloadPolicy(allowed_hosts=("updates.example.test",), retries=6)
    with pytest.raises(ValueError, match="hostname allowlist"):
        UpdateDownloadPolicy(allowed_hosts=("*",))


def test_supervisor_adapter_uses_argument_vector_and_checks_active_version(tmp_path, monkeypatch):
    import json
    import subprocess

    executable = tmp_path / "kse-supervisor.exe"
    executable.write_bytes(b"stub")
    calls = []

    def fake_run(args, **kwargs):
        calls.append((args, kwargs))
        return subprocess.CompletedProcess(
            args, 0,
            stdout=json.dumps({"result": {"active_version": {
                "bundle_id": "kira-1.2.3",
                "source_commit": TARGET,
                "path": "C:/ProgramData/KiraKSE/Versions/kira-1.2.3",
            }}}),
            stderr="",
        )

    monkeypatch.setattr(subprocess, "run", fake_run)
    adapter = SupervisorProcessDeploymentAdapter(executable)
    active = adapter.activate_staged_candidate("kira-1.2.3")
    assert active.bundle_id == "kira-1.2.3"
    assert calls[0][0] == [str(executable), "client-activate", "kira-1.2.3"]
    assert calls[0][1]["shell"] is False
