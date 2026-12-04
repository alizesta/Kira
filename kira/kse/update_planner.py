"""Read-only update classification, inventory and approval planning for KSE-08.2.

This module plans updates only. It does not resolve, download, install, mutate,
activate or roll back artifacts. Execution belongs to separately approved KSE-08.3
and KSE-06 workflows.
"""
from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from typing import Iterable, Mapping, Sequence


class UpdatePlanError(ValueError):
    """An update request or inventory entry violates the KSE update contract."""


class UpdateClass(str, Enum):
    APPLICATION = "APPLICATION"
    PYTHON_DEPENDENCY = "PYTHON_DEPENDENCY"
    MODEL = "MODEL"
    SYSTEM_COMPONENT = "SYSTEM_COMPONENT"


class UpdateDisposition(str, Enum):
    PLAN_ONLY = "PLAN_ONLY"
    OWNER_APPROVAL_REQUIRED = "OWNER_APPROVAL_REQUIRED"
    BLOCKED = "BLOCKED"


_PROTECTED_NAMES = frozenset({
    "python", "cpython", "python-runtime", "rust", "rust-toolchain", "cargo",
    "gpu-driver", "graphics-driver", "os", "operating-system", "windows",
    "windows-update", "security-software", "antivirus", "global-path", "path",
    "system-path", "powershell", "system-powershell",
})
_NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.-]{0,127}$")
_VERSION_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9.+!_-]{0,127}$")
_SHA256_RE = re.compile(r"^[a-f0-9]{64}$")
_REQUIREMENT_RE = re.compile(
    r"^\s*([A-Za-z0-9][A-Za-z0-9_.-]*)\s*(\[[^\]]+\])?\s*"
    r"((?:===|==|~=|!=|<=|>=|<|>)[^;\s]+(?:\s*,\s*(?:===|==|~=|!=|<=|>=)[^;\s]+)*)?"
    r"\s*(?:;\s*(.+))?\s*$"
)


@dataclass(frozen=True)
class DependencyRecord:
    name: str
    normalized_name: str
    requirement: str
    group: str
    marker: str | None
    license_status: str = "UNVERIFIED"
    security_status: str = "NOT_ASSESSED"
    source_file: str = ""


@dataclass(frozen=True)
class UpdateArtifact:
    artifact_id: str
    update_class: UpdateClass
    name: str
    current_version: str
    target_version: str
    source: str
    target_sha256: str | None
    size_bytes: int
    affected_files: tuple[str, ...]
    migration_ids: tuple[str, ...] = ()
    changelog: str = ""
    license_status: str = "UNVERIFIED"
    security_status: str = "NOT_ASSESSED"
    provenance_verified: bool = False
    allowlisted: bool = False
    external_account_or_permission_change: bool = False


@dataclass(frozen=True)
class UpdatePolicy:
    max_artifacts: int = 64
    max_total_download_bytes: int = 20 * 1024 * 1024 * 1024
    require_hash_for_dependencies: bool = True
    require_hash_for_models: bool = True
    require_signed_provenance_for_application: bool = True
    block_protected_system_components: bool = True
    require_owner_approval_for_dependencies: bool = True
    require_owner_approval_for_models: bool = True
    require_owner_approval_for_application: bool = True


@dataclass(frozen=True)
class UpdatePlan:
    plan_id: str
    current_revision: str
    target_revision: str
    artifacts: tuple[UpdateArtifact, ...]
    disposition: UpdateDisposition
    required_approvals: tuple[str, ...]
    blocked_reasons: tuple[str, ...]
    risk_summary: tuple[str, ...]
    required_disk_bytes: int
    available_disk_bytes: int
    disk_safety_margin_bytes: int
    migrations: tuple[str, ...]
    rollback_route: str
    changelog: str
    created_at: str
    plan_sha256: str

    def digest_payload(self) -> str:
        payload = _plan_payload(self)
        return hashlib.sha256(
            json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
        ).hexdigest()

    def to_wire(self) -> dict[str, object]:
        """Return the strict v1 JSON-compatible update-plan record."""
        payload = _plan_payload(self)
        payload["schema_version"] = "1.0"
        payload["plan_sha256"] = self.plan_sha256
        return payload


def normalize_package_name(name: str) -> str:
    if not isinstance(name, str) or not _NAME_RE.fullmatch(name):
        raise UpdatePlanError("Dependency name is invalid.")
    return re.sub(r"[-_.]+", "-", name).lower()


def parse_dependency_file(path: Path, group: str) -> tuple[DependencyRecord, ...]:
    """Parse the repository's simple pinned/ranged requirement declarations.

    Editable/VCS/local path requirements are intentionally not accepted as an
    inventory source because their provenance cannot be inferred safely here.
    """
    if not isinstance(group, str) or not _NAME_RE.fullmatch(group):
        raise UpdatePlanError("Dependency group is invalid.")
    try:
        lines = Path(path).read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeDecodeError) as exc:
        raise UpdatePlanError(f"Cannot read dependency declaration {path}: {exc}") from exc
    records: list[DependencyRecord] = []
    seen: set[str] = set()
    for line_number, raw in enumerate(lines, 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith(("-", "git+", "http:", "https:", ".")):
            raise UpdatePlanError(f"Unsupported dependency source at {path}:{line_number}.")
        match = _REQUIREMENT_RE.fullmatch(line)
        if match is None:
            raise UpdatePlanError(f"Unsupported requirement syntax at {path}:{line_number}.")
        name, extras, specifier, marker = match.groups()
        if not specifier:
            raise UpdatePlanError(f"Unbounded dependency requirement at {path}:{line_number}.")
        if marker and not re.fullmatch(
            r"""(?:python_version|python_full_version|sys_platform|platform_system|platform_machine|os_name|implementation_name|implementation_version|platform_release|platform_version|extra)\s*(?:==|!=|<=|>=|<|>|in|not in)\s*(?:["'][^"']+["']|[A-Za-z0-9_.-]+)""",
            marker.strip(),
        ):
            raise UpdatePlanError(f"Unsupported environment marker at {path}:{line_number}.")
        normalized = normalize_package_name(name)
        if normalized in seen:
            raise UpdatePlanError(f"Duplicate dependency {normalized!r} in {path}.")
        seen.add(normalized)
        requirement = name + (extras or "") + (specifier or "")
        records.append(DependencyRecord(
            name=name,
            normalized_name=normalized,
            requirement=requirement,
            group=group,
            marker=marker.strip() if marker else None,
            source_file=Path(path).as_posix(),
        ))
    return tuple(records)


def load_dependency_inventory(root: Path) -> tuple[DependencyRecord, ...]:
    """Load declared dependency groups without resolving or installing packages."""
    root = Path(root).resolve()
    groups = (
        ("core", "requirements.txt"),
        ("system-optional", "requirements-system-optional.txt"),
        ("audio", "requirements-audio.txt"),
        ("ocr", "requirements-ocr.txt"),
        ("voice-local", "requirements-voice-local.txt"),
        ("voice-kitten", "requirements-voice-kitten.txt"),
        ("voice-kitten-engine", "requirements-voice-kitten-engine.txt"),
        ("development", "requirements-dev.txt"),
    )
    records: list[DependencyRecord] = []
    for group, relative in groups:
        path = root / relative
        if not path.is_file():
            if group in {"core"}:
                raise UpdatePlanError(f"Required dependency declaration is missing: {relative}.")
            continue
        records.extend(parse_dependency_file(path, group))
    by_name: dict[str, DependencyRecord] = {}
    for record in records:
        previous = by_name.get(record.normalized_name)
        if previous is not None:
            # A package can appear in several independently selected feature groups.
            # Preserve all group declarations as separate records for policy visibility.
            if previous.requirement != record.requirement:
                raise UpdatePlanError(
                    f"Conflicting declared constraints for {record.normalized_name}: "
                    f"{previous.requirement!r} vs {record.requirement!r}."
                )
        else:
            by_name[record.normalized_name] = record
    return tuple(records)


def _safe_relative_path(value: str) -> bool:
    if not isinstance(value, str) or not value or "\\" in value or value.startswith("/"):
        return False
    parts = value.split("/")
    return all(part not in {"", ".", ".."} for part in parts) and ":" not in parts[0]


def _validate_artifact(artifact: UpdateArtifact) -> None:
    if not isinstance(artifact, UpdateArtifact):
        raise UpdatePlanError("Every update artifact must be a typed UpdateArtifact.")
    for value, label in (
        (artifact.artifact_id, "artifact ID"),
        (artifact.name, "artifact name"),
        (artifact.source, "artifact source"),
        (artifact.current_version, "current version"),
        (artifact.target_version, "target version"),
    ):
        if not isinstance(value, str) or not value.strip() or len(value) > 2048:
            raise UpdatePlanError(f"{label} is missing or invalid.")
    if not _VERSION_RE.fullmatch(artifact.current_version) or not _VERSION_RE.fullmatch(artifact.target_version):
        raise UpdatePlanError("Artifact versions must be explicit version tokens.")
    if isinstance(artifact.size_bytes, bool) or not isinstance(artifact.size_bytes, int) or artifact.size_bytes < 0:
        raise UpdatePlanError("Artifact size must be a non-negative integer.")
    if len(artifact.affected_files) > 4096 or any(not _safe_relative_path(path) for path in artifact.affected_files):
        raise UpdatePlanError("Artifact contains an unsafe or excessive affected-file list.")
    if len(set(artifact.affected_files)) != len(artifact.affected_files):
        raise UpdatePlanError("Artifact affected-file list contains duplicates.")
    if len(artifact.migration_ids) > 128 or len(set(artifact.migration_ids)) != len(artifact.migration_ids):
        raise UpdatePlanError("Artifact migration identifiers are invalid.")
    if artifact.target_sha256 is not None and not _SHA256_RE.fullmatch(artifact.target_sha256):
        raise UpdatePlanError("Artifact target SHA-256 must be lowercase hexadecimal.")
    if not isinstance(artifact.update_class, UpdateClass):
        raise UpdatePlanError("Artifact update class is invalid.")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", artifact.artifact_id):
        raise UpdatePlanError("Artifact ID is invalid.")
    if artifact.update_class is not UpdateClass.SYSTEM_COMPONENT and not _NAME_RE.fullmatch(artifact.name):
        raise UpdatePlanError("Artifact name is invalid for its update class.")
    if not isinstance(artifact.affected_files, tuple) or not isinstance(artifact.migration_ids, tuple):
        raise UpdatePlanError("Affected paths and migration IDs must be immutable tuples.")
    if not isinstance(artifact.changelog, str) or len(artifact.changelog) > 100_000:
        raise UpdatePlanError("Artifact changelog is invalid or exceeds the size limit.")
    if artifact.license_status not in {"VERIFIED", "UNVERIFIED", "REVIEW_REQUIRED", "NOT_APPLICABLE"}:
        raise UpdatePlanError("Artifact license status is invalid.")
    if artifact.security_status not in {"ASSESSED", "NOT_ASSESSED", "REVIEW_REQUIRED", "NOT_APPLICABLE"}:
        raise UpdatePlanError("Artifact security status is invalid.")
    if any(type(value) is not bool for value in (
        artifact.provenance_verified, artifact.allowlisted,
        artifact.external_account_or_permission_change,
    )):
        raise UpdatePlanError("Artifact trust and approval flags must be booleans.")


def _plan_payload(plan: UpdatePlan) -> dict[str, object]:
    return {
        "plan_id": plan.plan_id,
        "current_revision": plan.current_revision,
        "target_revision": plan.target_revision,
        "artifacts": [
            {
                "artifact_id": a.artifact_id,
                "update_class": a.update_class.value,
                "name": a.name,
                "current_version": a.current_version,
                "target_version": a.target_version,
                "source": a.source,
                "target_sha256": a.target_sha256,
                "size_bytes": a.size_bytes,
                "affected_files": list(a.affected_files),
                "migration_ids": list(a.migration_ids),
                "changelog": a.changelog,
                "license_status": a.license_status,
                "security_status": a.security_status,
                "provenance_verified": a.provenance_verified,
                "allowlisted": a.allowlisted,
                "external_account_or_permission_change": a.external_account_or_permission_change,
            }
            for a in plan.artifacts
        ],
        "disposition": plan.disposition.value,
        "required_approvals": list(plan.required_approvals),
        "blocked_reasons": list(plan.blocked_reasons),
        "risk_summary": list(plan.risk_summary),
        "required_disk_bytes": plan.required_disk_bytes,
        "available_disk_bytes": plan.available_disk_bytes,
        "disk_safety_margin_bytes": plan.disk_safety_margin_bytes,
        "migrations": list(plan.migrations),
        "rollback_route": plan.rollback_route,
        "changelog": plan.changelog,
        "created_at": plan.created_at,
    }


class UpdatePlanner:
    """Create deterministic, non-executable plans for explicitly supplied artifacts."""

    def __init__(self, policy: UpdatePolicy | None = None) -> None:
        self.policy = policy or UpdatePolicy()

    def create_plan(
        self,
        *,
        plan_id: str,
        current_revision: str,
        target_revision: str,
        artifacts: Sequence[UpdateArtifact],
        available_disk_bytes: int,
        disk_safety_margin_bytes: int,
        rollback_route: str,
        changelog: str,
        created_at: str,
    ) -> UpdatePlan:
        if not plan_id or len(plan_id) > 128 or not current_revision or not target_revision:
            raise UpdatePlanError("Plan identity and source/target revisions are required.")
        if isinstance(available_disk_bytes, bool) or not isinstance(available_disk_bytes, int) or available_disk_bytes < 0:
            raise UpdatePlanError("Available disk capacity must be a non-negative integer.")
        if isinstance(disk_safety_margin_bytes, bool) or not isinstance(disk_safety_margin_bytes, int) or disk_safety_margin_bytes < 0:
            raise UpdatePlanError("Disk safety margin must be a non-negative integer.")
        if not rollback_route.strip() or not created_at.strip():
            raise UpdatePlanError("Rollback route and creation timestamp are required.")
        if not isinstance(changelog, str) or len(changelog) > 100_000:
            raise UpdatePlanError("Changelog is invalid or exceeds the size limit.")
        selected = tuple(artifacts)
        if not selected or len(selected) > self.policy.max_artifacts:
            raise UpdatePlanError("Update plan must contain a bounded, non-empty artifact set.")
        if len({item.artifact_id for item in selected}) != len(selected):
            raise UpdatePlanError("Update plan contains duplicate artifact IDs.")
        for artifact in selected:
            _validate_artifact(artifact)

        blocked: list[str] = []
        approvals: list[str] = []
        risks: list[str] = []
        migration_ids: list[str] = []
        for artifact in selected:
            normalized = (
                normalize_package_name(artifact.name)
                if artifact.update_class is not UpdateClass.SYSTEM_COMPONENT
                and _NAME_RE.fullmatch(artifact.name)
                else artifact.name.strip().lower().replace("_", "-").replace(" ", "-")
            )
            if artifact.update_class is UpdateClass.SYSTEM_COMPONENT or normalized in _PROTECTED_NAMES:
                if self.policy.block_protected_system_components:
                    blocked.append(f"PROTECTED_SYSTEM_COMPONENT:{artifact.name}")
            if artifact.update_class is UpdateClass.APPLICATION:
                if self.policy.require_signed_provenance_for_application and not artifact.provenance_verified:
                    blocked.append(f"UNVERIFIED_APPLICATION_PROVENANCE:{artifact.name}")
                if self.policy.require_owner_approval_for_application:
                    approvals.append("APPLICATION_RELEASE")
            elif artifact.update_class is UpdateClass.PYTHON_DEPENDENCY:
                if not artifact.allowlisted:
                    blocked.append(f"DEPENDENCY_NOT_ALLOWLISTED:{artifact.name}")
                if self.policy.require_hash_for_dependencies and not artifact.target_sha256:
                    blocked.append(f"DEPENDENCY_HASH_REQUIRED:{artifact.name}")
                if self.policy.require_owner_approval_for_dependencies:
                    approvals.append("DEPENDENCY_CHANGE")
            elif artifact.update_class is UpdateClass.MODEL:
                if not artifact.allowlisted:
                    blocked.append(f"MODEL_NOT_ALLOWLISTED:{artifact.name}")
                if self.policy.require_hash_for_models and not artifact.target_sha256:
                    blocked.append(f"MODEL_HASH_REQUIRED:{artifact.name}")
                if self.policy.require_owner_approval_for_models:
                    approvals.append("MODEL_DOWNLOAD")
            if artifact.external_account_or_permission_change:
                approvals.append("EXTERNAL_ACCOUNT_OR_PERMISSION_CHANGE")
            if artifact.license_status != "VERIFIED":
                risks.append(f"LICENSE_REVIEW_REQUIRED:{artifact.name}")
            if artifact.security_status != "ASSESSED":
                risks.append(f"SECURITY_REVIEW_REQUIRED:{artifact.name}")
            if artifact.migration_ids:
                risks.append(f"DATA_MIGRATION:{artifact.name}")
                migration_ids.extend(artifact.migration_ids)
            if not artifact.changelog.strip():
                risks.append(f"CHANGELOG_MISSING:{artifact.name}")

        required_bytes = sum(item.size_bytes for item in selected) + disk_safety_margin_bytes
        if required_bytes > self.policy.max_total_download_bytes + disk_safety_margin_bytes:
            blocked.append("UPDATE_SIZE_LIMIT_EXCEEDED")
        if required_bytes > available_disk_bytes:
            blocked.append("INSUFFICIENT_DISK_SPACE")
        if len(set(migration_ids)) != len(migration_ids):
            blocked.append("DUPLICATE_MIGRATION_ID")

        disposition = (
            UpdateDisposition.BLOCKED if blocked
            else UpdateDisposition.OWNER_APPROVAL_REQUIRED if approvals
            else UpdateDisposition.PLAN_ONLY
        )
        provisional = UpdatePlan(
            plan_id=plan_id,
            current_revision=current_revision,
            target_revision=target_revision,
            artifacts=selected,
            disposition=disposition,
            required_approvals=tuple(sorted(set(approvals))),
            blocked_reasons=tuple(sorted(set(blocked))),
            risk_summary=tuple(sorted(set(risks))),
            required_disk_bytes=required_bytes,
            available_disk_bytes=available_disk_bytes,
            disk_safety_margin_bytes=disk_safety_margin_bytes,
            migrations=tuple(migration_ids),
            rollback_route=rollback_route,
            changelog=changelog,
            created_at=created_at,
            plan_sha256="",
        )
        return UpdatePlan(**{
            **provisional.__dict__,
            "plan_sha256": provisional.digest_payload(),
        })
