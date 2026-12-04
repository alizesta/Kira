from pathlib import Path

import pytest

from kira.kse.update_planner import (
    DependencyRecord,
    UpdateArtifact,
    UpdateClass,
    UpdateDisposition,
    UpdatePlanError,
    UpdatePlanner,
    load_dependency_inventory,
    parse_dependency_file,
)


def artifact(
    *,
    update_class=UpdateClass.PYTHON_DEPENDENCY,
    name="requests",
    current="2.31.0",
    target="2.32.5",
    size=1024,
    digest="a" * 64,
    allowlisted=True,
    provenance=False,
    migrations=(),
    license_status="VERIFIED",
    security_status="ASSESSED",
    external_change=False,
):
    return UpdateArtifact(
        artifact_id=f"{update_class.value.lower()}:{name}",
        update_class=update_class,
        name=name,
        current_version=current,
        target_version=target,
        source="registry://approved",
        target_sha256=digest,
        size_bytes=size,
        affected_files=("kira/example.py",),
        migration_ids=migrations,
        changelog="Security and compatibility fixes.",
        license_status=license_status,
        security_status=security_status,
        provenance_verified=provenance,
        allowlisted=allowlisted,
        external_account_or_permission_change=external_change,
    )


def make_plan(*items, available=10_000, margin=512):
    return UpdatePlanner().create_plan(
        plan_id="update:sample-1",
        current_revision="a" * 40,
        target_revision="b" * 40,
        artifacts=items,
        available_disk_bytes=available,
        disk_safety_margin_bytes=margin,
        rollback_route="KSE-06: restore previous immutable release",
        changelog="Reviewed release notes.",
        created_at="2026-12-04T12:00:00Z",
    )


def test_dependency_requirement_parser_preserves_groups_markers_and_ranges(tmp_path):
    requirements = tmp_path / "requirements-audio.txt"
    requirements.write_text(
        "# optional audio\nsounddevice>=0.5.6,<0.6\n"
        "PyAudioWPatch>=0.2.12.9,<0.3; platform_system == \"Windows\"\n",
        encoding="utf-8",
    )
    records = parse_dependency_file(requirements, "audio")
    assert len(records) == 2
    assert records[0].normalized_name == "sounddevice"
    assert records[0].requirement == "sounddevice>=0.5.6,<0.6"
    assert records[0].marker is None
    assert records[1].normalized_name == "pyaudiowpatch"
    assert records[1].marker == 'platform_system == "Windows"'
    assert records[0].license_status == "UNVERIFIED"
    assert records[0].security_status == "NOT_ASSESSED"


@pytest.mark.parametrize(
    "line",
    [
        "-e git+https://example.invalid/repo",
        "git+https://example.invalid/repo",
        "../local-package",
        "requests @ https://example.invalid/requests.whl",
        "requests",
        "requests>=1; python_version >=",
    ],
)
def test_dependency_parser_rejects_unverifiable_or_unsupported_sources(tmp_path, line):
    requirements = tmp_path / "requirements.txt"
    requirements.write_text(line + "\n", encoding="utf-8")
    with pytest.raises(UpdatePlanError):
        parse_dependency_file(requirements, "core")


def test_dependency_inventory_loads_known_groups_and_keeps_license_unknown():
    root = Path(__file__).resolve().parents[2]
    inventory = load_dependency_inventory(root)
    assert inventory
    assert any(item.normalized_name == "pyside6" and item.group == "core" for item in inventory)
    assert any(item.normalized_name == "piper-tts" and item.group == "voice-local" for item in inventory)
    assert all(item.license_status == "UNVERIFIED" for item in inventory)
    assert all(item.security_status == "NOT_ASSESSED" for item in inventory)


def test_python_dependency_plan_requires_owner_approval_and_exact_hash():
    plan = make_plan(artifact())
    assert plan.disposition is UpdateDisposition.OWNER_APPROVAL_REQUIRED
    assert "DEPENDENCY_CHANGE" in plan.required_approvals
    assert plan.required_disk_bytes == 1536
    assert len(plan.plan_sha256) == 64
    assert plan.plan_sha256 == plan.digest_payload()


def test_missing_dependency_hash_blocks_plan():
    plan = make_plan(artifact(digest=None))
    assert plan.disposition is UpdateDisposition.BLOCKED
    assert "DEPENDENCY_HASH_REQUIRED:requests" in plan.blocked_reasons


def test_dependency_outside_allowlist_is_blocked():
    plan = make_plan(artifact(allowlisted=False))
    assert "DEPENDENCY_NOT_ALLOWLISTED:requests" in plan.blocked_reasons


def test_model_download_has_separate_approval_class():
    plan = make_plan(artifact(
        update_class=UpdateClass.MODEL,
        name="qwen3.5-4b",
    ))
    assert plan.disposition is UpdateDisposition.OWNER_APPROVAL_REQUIRED
    assert plan.required_approvals == ("MODEL_DOWNLOAD",)


def test_model_without_hash_is_blocked():
    plan = make_plan(artifact(
        update_class=UpdateClass.MODEL,
        name="qwen3.5-4b",
        digest=None,
    ))
    assert "MODEL_HASH_REQUIRED:qwen3.5-4b" in plan.blocked_reasons


def test_application_requires_verified_signed_provenance_and_owner_approval():
    plan = make_plan(artifact(
        update_class=UpdateClass.APPLICATION,
        name="Kira",
        provenance=False,
    ))
    assert plan.disposition is UpdateDisposition.BLOCKED
    assert "UNVERIFIED_APPLICATION_PROVENANCE:Kira" in plan.blocked_reasons
    assert "APPLICATION_RELEASE" in plan.required_approvals


def test_verified_application_still_requires_explicit_approval():
    plan = make_plan(artifact(
        update_class=UpdateClass.APPLICATION,
        name="Kira",
        provenance=True,
    ))
    assert plan.disposition is UpdateDisposition.OWNER_APPROVAL_REQUIRED
    assert plan.required_approvals == ("APPLICATION_RELEASE",)


@pytest.mark.parametrize(
    "name",
    ["python", "Python-Runtime", "rust-toolchain", "cargo", "gpu-driver", "global-path", "windows-update"],
)
def test_protected_system_components_are_blocked(name):
    plan = make_plan(artifact(
        update_class=UpdateClass.SYSTEM_COMPONENT,
        name=name,
    ))
    assert plan.disposition is UpdateDisposition.BLOCKED
    assert f"PROTECTED_SYSTEM_COMPONENT:{name}" in plan.blocked_reasons


def test_external_account_or_permission_changes_require_separate_approval():
    plan = make_plan(artifact(external_change=True))
    assert "EXTERNAL_ACCOUNT_OR_PERMISSION_CHANGE" in plan.required_approvals


def test_disk_shortage_blocks_plan_with_margin_included():
    plan = make_plan(artifact(size=1024), available=1500, margin=512)
    assert plan.required_disk_bytes == 1536
    assert "INSUFFICIENT_DISK_SPACE" in plan.blocked_reasons


def test_migration_and_missing_metadata_are_explicit_risks():
    plan = make_plan(artifact(
        migrations=("migration:users-v2",),
        license_status="UNVERIFIED",
        security_status="NOT_ASSESSED",
    ))
    assert "migration:users-v2" in plan.migrations
    assert "DATA_MIGRATION:requests" in plan.risk_summary
    assert "LICENSE_REVIEW_REQUIRED:requests" in plan.risk_summary
    assert "SECURITY_REVIEW_REQUIRED:requests" in plan.risk_summary


def test_duplicate_artifact_ids_and_unsafe_paths_are_rejected():
    item = artifact()
    with pytest.raises(UpdatePlanError, match="duplicate artifact"):
        make_plan(item, item)
    with pytest.raises(UpdatePlanError, match="unsafe"):
        make_plan(UpdateArtifact(**{
            **item.__dict__,
            "affected_files": ("../secrets.env",),
        }))


def test_wire_record_contains_schema_version_and_digest():
    plan = make_plan(artifact())
    wire = plan.to_wire()
    assert wire["schema_version"] == "1.0"
    assert wire["plan_sha256"] == plan.plan_sha256
    assert wire["artifacts"][0]["update_class"] == "PYTHON_DEPENDENCY"
    assert wire["required_disk_bytes"] == 1536


def test_artifact_rejects_mutable_scope_and_untrusted_flag_types():
    item = artifact()
    with pytest.raises(UpdatePlanError, match="immutable tuples"):
        make_plan(UpdateArtifact(**{**item.__dict__, "affected_files": ["kira/example.py"]}))
    with pytest.raises(UpdatePlanError, match="must be booleans"):
        make_plan(UpdateArtifact(**{**item.__dict__, "allowlisted": 1}))
    with pytest.raises(UpdatePlanError, match="license status"):
        make_plan(UpdateArtifact(**{**item.__dict__, "license_status": "SAFE"}))


def test_update_plan_is_read_only_and_deterministic():
    item = artifact()
    first = make_plan(item)
    second = make_plan(item)
    assert first.plan_sha256 == second.plan_sha256
    assert first.disposition is UpdateDisposition.OWNER_APPROVAL_REQUIRED
    assert not hasattr(UpdatePlanner, "execute")
    assert not hasattr(UpdatePlanner, "install")
