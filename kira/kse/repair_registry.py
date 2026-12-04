"""Typed, allowlisted repair planning for KSE-07.2.

This module creates immutable repair plans; it never executes handlers, deletes
files, restarts processes, mutates configuration, or grants capabilities.
Runtime enforcement and action execution belong to KSE-07.3.
"""
from __future__ import annotations

import hashlib
import json
import math
import re
import uuid
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from enum import Enum
from types import MappingProxyType
from typing import Any, Mapping, Sequence

from .migration import (
    MigrationBackupEvidence,
    MigrationRecord,
    MigrationRisk,
    MigrationState,
    RollbackStrategy as MigrationRollbackStrategy,
)
from .repair_policy import (
    FaultSignature,
    RepairEvidence,
    RepairAssessment,
    REPAIR_POLICIES,
    assess_fault,
)

_IDENTIFIER_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_REVISION_RE = re.compile(r"^(?:[a-fA-F0-9]{40}|[a-fA-F0-9]{64})$")
_SHA256_RE = re.compile(r"^[a-fA-F0-9]{64}$")
_SECRET_RE = re.compile(r"(?i)(secret|credential|password|token|api[_-]?key|private[_-]?key)")
_PROTECTED_SCOPE_RE = re.compile(
    r"(?i)(user[_-]?(?:authored|content|preferences|data)|conversation(?:[_-]?history)?|"
    r"chat[_-]?history|character(?:[_-]?(?:identity|personality|preferences|memory|data))?|"
    r"memory[_-]?(?:index|store|db)|provider[_-]?secret)"
)


class RepairAction(str, Enum):
    REBUILD_GENERATED_CACHE = "REBUILD_GENERATED_CACHE"
    REBUILD_DERIVED_INDEX = "REBUILD_DERIVED_INDEX"
    RECREATE_CACHE_METADATA = "RECREATE_CACHE_METADATA"
    RESTART_STATELESS_WORKER = "RESTART_STATELESS_WORKER"
    MIGRATE_APPLICATION_CONFIG_SCHEMA = "MIGRATE_APPLICATION_CONFIG_SCHEMA"


class RepairTargetType(str, Enum):
    GENERATED_CACHE = "GENERATED_CACHE"
    DERIVED_INDEX = "DERIVED_INDEX"
    NONSECRET_CACHE_METADATA = "NONSECRET_CACHE_METADATA"
    STATELESS_WORKER = "STATELESS_WORKER"
    NONSECRET_APPLICATION_CONFIGURATION = "NONSECRET_APPLICATION_CONFIGURATION"


class RepairBackupPolicy(str, Enum):
    NOT_REQUIRED_REGENERABLE = "NOT_REQUIRED_REGENERABLE"
    NOT_APPLICABLE_STATELESS = "NOT_APPLICABLE_STATELESS"
    VERIFIED_BACKUP_REQUIRED = "VERIFIED_BACKUP_REQUIRED"


class RepairRollbackStrategy(str, Enum):
    DISCARD_PARTIAL_OUTPUT = "DISCARD_PARTIAL_OUTPUT"
    RESTORE_PREVIOUS_GENERATION = "RESTORE_PREVIOUS_GENERATION"
    STOP_RESTARTED_WORKER = "STOP_RESTARTED_WORKER"
    RESTORE_VERIFIED_BACKUP = "RESTORE_VERIFIED_BACKUP"


class RepairTransactionMode(str, Enum):
    IDEMPOTENT = "IDEMPOTENT"
    ATOMIC_GENERATION_SWAP = "ATOMIC_GENERATION_SWAP"
    BOUNDED_RESTART = "BOUNDED_RESTART"
    TRANSACTIONAL = "TRANSACTIONAL"


class RepairPlanState(str, Enum):
    PLANNED = "PLANNED"
    AWAITING_OWNER_APPROVAL = "AWAITING_OWNER_APPROVAL"


@dataclass(frozen=True)
class RepairTargetScope:
    """Logical target identity; physical paths are resolved only by KSE-07.3."""

    resource_type: RepairTargetType
    resource_id: str

    def __post_init__(self) -> None:
        if not isinstance(self.resource_type, RepairTargetType):
            raise TypeError("resource_type must be a RepairTargetType.")
        resource_id = str(self.resource_id or "").strip()
        if (
            not _IDENTIFIER_RE.fullmatch(resource_id)
            or _SECRET_RE.search(resource_id)
            or _PROTECTED_SCOPE_RE.search(resource_id)
        ):
            raise ValueError("resource_id must be a bounded logical identifier outside protected user/character data.")
        object.__setattr__(self, "resource_id", resource_id)

    def to_dict(self) -> dict[str, str]:
        return {"resource_type": self.resource_type.value, "resource_id": self.resource_id}


@dataclass(frozen=True)
class RepairBackupEvidence:
    """Bounded metadata receipt for a backup already created and restore-tested."""

    backup_id: str
    resource_type: RepairTargetType
    resource_id: str
    sha256: str
    byte_count: int
    file_count: int
    integrity_verified: bool
    restore_tested: bool
    evidence_ref: str
    created_at: str

    def __post_init__(self) -> None:
        backup_id = str(self.backup_id or "").strip()
        resource_id = str(self.resource_id or "").strip()
        evidence_ref = str(self.evidence_ref or "").strip()
        digest = str(self.sha256 or "").strip().lower()
        if not _IDENTIFIER_RE.fullmatch(backup_id):
            raise ValueError("backup_id must be a bounded identifier.")
        if not isinstance(self.resource_type, RepairTargetType):
            raise TypeError("resource_type must be a RepairTargetType.")
        if (
            not _IDENTIFIER_RE.fullmatch(resource_id)
            or _SECRET_RE.search(resource_id)
            or _PROTECTED_SCOPE_RE.search(resource_id)
        ):
            raise ValueError("backup resource_id must be outside protected user/character data.")
        if not _SHA256_RE.fullmatch(digest):
            raise ValueError("backup sha256 must be a SHA-256 digest.")
        for label, count in (("byte_count", self.byte_count), ("file_count", self.file_count)):
            if isinstance(count, bool) or not isinstance(count, int) or count <= 0:
                raise ValueError(f"{label} must be a positive integer.")
        if not isinstance(self.integrity_verified, bool) or not isinstance(self.restore_tested, bool):
            raise TypeError("backup verification flags must be booleans.")
        if not evidence_ref or len(evidence_ref) > 512 or _SECRET_RE.search(evidence_ref):
            raise ValueError("evidence_ref must be bounded non-secret metadata.")
        _parse_timestamp(self.created_at, "backup created_at")
        object.__setattr__(self, "backup_id", backup_id)
        object.__setattr__(self, "resource_id", resource_id)
        object.__setattr__(self, "sha256", digest)
        object.__setattr__(self, "evidence_ref", evidence_ref)

    @property
    def restorable(self) -> bool:
        return self.integrity_verified and self.restore_tested

    def to_dict(self) -> dict[str, Any]:
        return {
            "backup_id": self.backup_id,
            "resource_type": self.resource_type.value,
            "resource_id": self.resource_id,
            "sha256": self.sha256,
            "byte_count": self.byte_count,
            "file_count": self.file_count,
            "integrity_verified": self.integrity_verified,
            "restore_tested": self.restore_tested,
            "evidence_ref": self.evidence_ref,
            "created_at": self.created_at,
        }


@dataclass(frozen=True)
class RepairHandlerSpec:
    """Declarative allowlist entry. It contains no callable or executable string."""

    handler_id: str
    fault_class: str
    action: RepairAction
    target_type: RepairTargetType
    backup_policy: RepairBackupPolicy
    validation_checks: tuple[str, ...]
    rollback_strategy: RepairRollbackStrategy
    transaction_mode: RepairTransactionMode
    owner_approval_required: bool
    max_attempts: int = 1

    def __post_init__(self) -> None:
        if not _IDENTIFIER_RE.fullmatch(self.handler_id or ""):
            raise ValueError("handler_id must be a bounded identifier.")
        if self.fault_class not in REPAIR_POLICIES:
            raise ValueError("handler fault_class is not present in the KSE-07.1 taxonomy.")
        for name, enum_type in (
            ("action", RepairAction),
            ("target_type", RepairTargetType),
            ("backup_policy", RepairBackupPolicy),
            ("rollback_strategy", RepairRollbackStrategy),
            ("transaction_mode", RepairTransactionMode),
        ):
            if not isinstance(getattr(self, name), enum_type):
                raise TypeError(f"{name} has an unsupported type.")
        if not self.validation_checks or len(self.validation_checks) > 16:
            raise ValueError("Each repair handler must define 1..16 post-validation checks.")
        if len(set(self.validation_checks)) != len(self.validation_checks):
            raise ValueError("Repair handler validation checks must be unique.")
        for check in self.validation_checks:
            if not _IDENTIFIER_RE.fullmatch(check):
                raise ValueError("Validation check IDs must be bounded identifiers.")
        if not isinstance(self.owner_approval_required, bool):
            raise TypeError("owner_approval_required must be boolean.")
        if isinstance(self.max_attempts, bool) or not isinstance(self.max_attempts, int) or self.max_attempts != 1:
            raise ValueError("Initial repair handlers are single-attempt only.")

    def to_dict(self) -> dict[str, Any]:
        return {
            "handler_id": self.handler_id,
            "fault_class": self.fault_class,
            "action": self.action.value,
            "target_type": self.target_type.value,
            "backup_policy": self.backup_policy.value,
            "validation_checks": list(self.validation_checks),
            "rollback_strategy": self.rollback_strategy.value,
            "transaction_mode": self.transaction_mode.value,
            "owner_approval_required": self.owner_approval_required,
            "max_attempts": self.max_attempts,
        }


_BUILTIN_HANDLERS = (
    RepairHandlerSpec(
        "repair.cache.rebuild-generated.v1",
        "GENERATED_CACHE_CORRUPT",
        RepairAction.REBUILD_GENERATED_CACHE,
        RepairTargetType.GENERATED_CACHE,
        RepairBackupPolicy.NOT_REQUIRED_REGENERABLE,
        ("cache.integrity_after_rebuild", "cache.source_available"),
        RepairRollbackStrategy.DISCARD_PARTIAL_OUTPUT,
        RepairTransactionMode.IDEMPOTENT,
        False,
    ),
    RepairHandlerSpec(
        "repair.index.rebuild-derived.v1",
        "DERIVED_INDEX_STALE",
        RepairAction.REBUILD_DERIVED_INDEX,
        RepairTargetType.DERIVED_INDEX,
        RepairBackupPolicy.NOT_REQUIRED_REGENERABLE,
        ("index.integrity_after_rebuild", "index.revision_matches_source"),
        RepairRollbackStrategy.RESTORE_PREVIOUS_GENERATION,
        RepairTransactionMode.ATOMIC_GENERATION_SWAP,
        False,
    ),
    RepairHandlerSpec(
        "repair.cache-metadata.recreate.v1",
        "CACHE_METADATA_INVALID",
        RepairAction.RECREATE_CACHE_METADATA,
        RepairTargetType.NONSECRET_CACHE_METADATA,
        RepairBackupPolicy.VERIFIED_BACKUP_REQUIRED,
        ("cache_metadata.schema_valid", "cache_metadata.secret_scan_clear"),
        RepairRollbackStrategy.RESTORE_VERIFIED_BACKUP,
        RepairTransactionMode.TRANSACTIONAL,
        False,
    ),
    RepairHandlerSpec(
        "repair.worker.restart-stateless.v1",
        "WORKER_CRASH_RECOVERABLE",
        RepairAction.RESTART_STATELESS_WORKER,
        RepairTargetType.STATELESS_WORKER,
        RepairBackupPolicy.NOT_APPLICABLE_STATELESS,
        ("worker.health_after_restart", "worker.no_unknown_outcome"),
        RepairRollbackStrategy.STOP_RESTARTED_WORKER,
        RepairTransactionMode.BOUNDED_RESTART,
        False,
    ),
    RepairHandlerSpec(
        "repair.config.migrate-schema.v1",
        "CONFIG_SCHEMA_MISMATCH",
        RepairAction.MIGRATE_APPLICATION_CONFIG_SCHEMA,
        RepairTargetType.NONSECRET_APPLICATION_CONFIGURATION,
        RepairBackupPolicy.VERIFIED_BACKUP_REQUIRED,
        (
            "config.target_schema_valid",
            "config.preferences_unchanged",
            "config.secrets_unchanged",
        ),
        RepairRollbackStrategy.RESTORE_VERIFIED_BACKUP,
        RepairTransactionMode.TRANSACTIONAL,
        True,
    ),
)
_BUILTINS_BY_ID: Mapping[str, RepairHandlerSpec] = MappingProxyType({
    item.handler_id: item for item in _BUILTIN_HANDLERS
})
_BUILTINS_BY_FAULT: Mapping[str, RepairHandlerSpec] = MappingProxyType({
    item.fault_class: item for item in _BUILTIN_HANDLERS
})


def _parse_timestamp(value: str, label: str) -> datetime:
    candidate = str(value or "").strip()
    if not re.fullmatch(
        r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})",
        candidate,
    ):
        raise ValueError(f"{label} must be RFC 3339 with an explicit timezone.")
    try:
        parsed = datetime.fromisoformat(candidate.replace("Z", "+00:00"))
    except ValueError as exc:
        raise ValueError(f"{label} must be a valid timestamp.") from exc
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        raise ValueError(f"{label} must include a timezone.")
    return parsed.astimezone(timezone.utc)


def _canonical_sha256(value: Mapping[str, Any]) -> str:
    encoded = json.dumps(
        value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False,
    ).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def _validate_fault(fault: FaultSignature) -> None:
    if not isinstance(fault, FaultSignature):
        raise TypeError("fault must be a FaultSignature.")
    if not _IDENTIFIER_RE.fullmatch(str(fault.fault_id or "")):
        raise ValueError("fault_id must be a bounded identifier.")
    if not _IDENTIFIER_RE.fullmatch(str(fault.component_id or "")):
        raise ValueError("component_id must be a bounded identifier.")
    if not _IDENTIFIER_RE.fullmatch(str(fault.reason_code or "")):
        raise ValueError("reason_code must be a bounded identifier.")
    if isinstance(fault.confidence, bool) or not isinstance(fault.confidence, (int, float)):
        raise ValueError("fault confidence must be numeric.")
    if not math.isfinite(float(fault.confidence)) or not 0 <= float(fault.confidence) <= 1:
        raise ValueError("fault confidence must be finite and between zero and one.")
    if isinstance(fault.occurrence_count, bool) or not isinstance(fault.occurrence_count, int) or fault.occurrence_count < 0:
        raise ValueError("fault occurrence_count must be a non-negative integer.")
    if not isinstance(fault.active, bool):
        raise ValueError("fault active must be boolean.")
    if _SECRET_RE.search(fault.component_id):
        raise ValueError("component_id must not encode secrets or credentials.")


def _validate_evidence(fault: FaultSignature, evidence: Sequence[RepairEvidence]) -> tuple[RepairEvidence, ...]:
    if not isinstance(evidence, (tuple, list)) or not evidence or len(evidence) > 32:
        raise ValueError("Repair plans require 1..32 evidence items.")
    normalized = tuple(evidence)
    seen: set[str] = set()
    for item in normalized:
        if not isinstance(item, RepairEvidence):
            raise TypeError("evidence entries must be RepairEvidence.")
        if item.fault_id != fault.fault_id:
            raise ValueError("evidence fault_id does not match the planned fault.")
        if not _IDENTIFIER_RE.fullmatch(str(item.evidence_type or "")):
            raise ValueError("evidence_type must be a bounded identifier.")
        if not _SHA256_RE.fullmatch(str(item.sha256 or "")):
            raise ValueError("evidence sha256 must be a SHA-256 digest.")
        if not isinstance(item.reproducible, bool):
            raise ValueError("evidence reproducible must be boolean.")
        if item.evidence_type in seen:
            raise ValueError("Duplicate evidence types are not allowed.")
        seen.add(item.evidence_type)
    return normalized


@dataclass(frozen=True)
class RepairPlan:
    plan_id: str
    handler_id: str
    fault: FaultSignature
    action: RepairAction
    target_scope: RepairTargetScope
    source_revision: str
    evidence: tuple[RepairEvidence, ...]
    required_preconditions: tuple[str, ...]
    satisfied_preconditions: tuple[str, ...]
    backup_policy: RepairBackupPolicy
    backup_evidence: RepairBackupEvidence | None
    validation_checks: tuple[str, ...]
    rollback_strategy: RepairRollbackStrategy
    transaction_mode: RepairTransactionMode
    owner_approval_required: bool
    state: RepairPlanState
    created_at: str
    expires_at: str
    correlation_id: str

    def __post_init__(self) -> None:
        if not _IDENTIFIER_RE.fullmatch(self.plan_id or ""):
            raise ValueError("plan_id must be a bounded identifier.")
        spec = _BUILTINS_BY_ID.get(self.handler_id)
        if spec is None:
            raise ValueError("Repair plan references a handler outside the immutable allowlist.")
        _validate_fault(self.fault)
        if not isinstance(self.action, RepairAction) or self.action is not spec.action:
            raise ValueError("repair action does not match its allowlisted handler.")
        if self.fault.reason_code not in REPAIR_POLICIES[spec.fault_class].reason_codes:
            raise ValueError("fault reason does not match the selected handler.")
        if not isinstance(self.target_scope, RepairTargetScope) or self.target_scope.resource_type is not spec.target_type:
            raise ValueError("repair target scope is outside the handler allowlist.")
        revision = str(self.source_revision or "").strip().lower()
        if not _REVISION_RE.fullmatch(revision):
            raise ValueError("source_revision must be a full Git commit identifier.")
        object.__setattr__(self, "source_revision", revision)
        if not isinstance(self.evidence, tuple):
            raise TypeError("evidence must be an immutable tuple.")
        normalized = _validate_evidence(self.fault, self.evidence)
        object.__setattr__(self, "evidence", normalized)
        for field_name in ("required_preconditions", "satisfied_preconditions", "validation_checks"):
            values = getattr(self, field_name)
            if not isinstance(values, tuple) or len(values) > 32 or len(set(values)) != len(values):
                raise ValueError(f"{field_name} must be a bounded unique tuple.")
            if any(not _IDENTIFIER_RE.fullmatch(str(value or "")) for value in values):
                raise ValueError(f"{field_name} contains an invalid identifier.")
        if set(self.satisfied_preconditions) - set(self.required_preconditions):
            raise ValueError("satisfied_preconditions cannot contain unknown preconditions.")
        if self.required_preconditions != tuple(sorted(REPAIR_POLICIES[spec.fault_class].preconditions)):
            raise ValueError("required_preconditions differ from the KSE-07.1 fault policy.")
        if self.validation_checks != spec.validation_checks:
            raise ValueError("validation checks differ from the immutable handler definition.")
        for name, enum_type in (
            ("backup_policy", RepairBackupPolicy),
            ("rollback_strategy", RepairRollbackStrategy),
            ("transaction_mode", RepairTransactionMode),
            ("state", RepairPlanState),
        ):
            if not isinstance(getattr(self, name), enum_type):
                raise TypeError(f"{name} has an unsupported type.")
        if self.backup_policy is not spec.backup_policy or self.rollback_strategy is not spec.rollback_strategy or self.transaction_mode is not spec.transaction_mode:
            raise ValueError("backup, rollback or transaction strategy differs from the handler allowlist.")
        if self.owner_approval_required is not spec.owner_approval_required:
            raise ValueError("owner approval requirement differs from the handler allowlist.")
        if self.backup_policy is RepairBackupPolicy.VERIFIED_BACKUP_REQUIRED:
            if self.backup_evidence is None or not self.backup_evidence.restorable:
                raise ValueError("This repair plan requires an integrity-verified, restore-tested backup.")
            if (
                self.backup_evidence.resource_type is not self.target_scope.resource_type
                or self.backup_evidence.resource_id != self.target_scope.resource_id
            ):
                raise ValueError("backup evidence does not match the exact repair target.")
        elif self.backup_evidence is not None:
            raise ValueError("This repair handler must not attach an unnecessary backup.")
        if self.owner_approval_required:
            if self.state is not RepairPlanState.AWAITING_OWNER_APPROVAL:
                raise ValueError("Owner-gated repair plans must remain awaiting approval.")
            if "owner_approved" in self.satisfied_preconditions:
                raise ValueError("A caller assertion cannot satisfy owner_approval.")
        elif self.state is not RepairPlanState.PLANNED:
            raise ValueError("Non-owner-gated repair plans must be PLANNED.")
        created = _parse_timestamp(self.created_at, "created_at")
        expires = _parse_timestamp(self.expires_at, "expires_at")
        if expires <= created or expires - created > timedelta(hours=1):
            raise ValueError("repair plan expiry must be within one hour after creation.")
        if not _IDENTIFIER_RE.fullmatch(self.correlation_id or ""):
            raise ValueError("correlation_id must be a bounded identifier.")
        assessment = assess_fault(
            self.fault, self.evidence,
            self.satisfied_preconditions,
        )
        if self.owner_approval_required:
            if assessment.decision != "REPORT_ONLY" or assessment.reasons != ("UNMET_PRECONDITION:owner_approved",):
                raise ValueError("Owner-gated repair plan has unresolved fault evidence or safety preconditions.")
        elif assessment.decision != "REPAIR_ELIGIBLE":
            raise ValueError("Repair plan is not eligible under KSE-07.1 evidence thresholds.")

    @classmethod
    def from_dict(cls, value: Mapping[str, Any]) -> "RepairPlan":
        return repair_plan_from_dict(value)

    def to_dict_without_digest(self) -> dict[str, Any]:
        return {
            "schema_version": "1.0",
            "plan_id": self.plan_id,
            "handler_id": self.handler_id,
            "fault": {
                "fault_id": self.fault.fault_id,
                "component_id": self.fault.component_id,
                "reason_code": self.fault.reason_code,
                "confidence": float(self.fault.confidence),
                "occurrence_count": self.fault.occurrence_count,
                "active": self.fault.active,
            },
            "fault_class": _BUILTINS_BY_ID[self.handler_id].fault_class,
            "action": self.action.value,
            "target_scope": self.target_scope.to_dict(),
            "source_revision": self.source_revision,
            "evidence": [
                {
                    "fault_id": item.fault_id,
                    "evidence_type": item.evidence_type,
                    "sha256": item.sha256.lower(),
                    "reproducible": item.reproducible,
                }
                for item in self.evidence
            ],
            "required_preconditions": list(self.required_preconditions),
            "satisfied_preconditions": list(self.satisfied_preconditions),
            "backup_policy": self.backup_policy.value,
            "backup_evidence": None if self.backup_evidence is None else self.backup_evidence.to_dict(),
            "validation_checks": list(self.validation_checks),
            "rollback_strategy": self.rollback_strategy.value,
            "transaction_mode": self.transaction_mode.value,
            "owner_approval_required": self.owner_approval_required,
            "state": self.state.value,
            "created_at": self.created_at,
            "expires_at": self.expires_at,
            "correlation_id": self.correlation_id,
        }

    @property
    def plan_sha256(self) -> str:
        return _canonical_sha256(self.to_dict_without_digest())

    def to_dict(self) -> dict[str, Any]:
        result = self.to_dict_without_digest()
        result["plan_sha256"] = self.plan_sha256
        return result


def repair_plan_from_dict(value: Mapping[str, Any]) -> RepairPlan:
    """Hydrate a serialized plan only after strict shape, allowlist and digest checks."""
    required = {
        "schema_version", "plan_id", "handler_id", "fault", "fault_class", "action",
        "target_scope", "source_revision", "evidence", "required_preconditions",
        "satisfied_preconditions", "backup_policy", "backup_evidence",
        "validation_checks", "rollback_strategy", "transaction_mode",
        "owner_approval_required", "state", "created_at", "expires_at",
        "correlation_id", "plan_sha256",
    }
    if not isinstance(value, Mapping) or set(value) != required:
        raise ValueError("repair plan payload has an invalid shape.")
    if value["schema_version"] != "1.0":
        raise ValueError("repair plan schema version is unsupported.")

    fault_data = value["fault"]
    if not isinstance(fault_data, Mapping) or set(fault_data) != {
        "fault_id", "component_id", "reason_code", "confidence", "occurrence_count", "active",
    }:
        raise ValueError("repair plan fault signature has an invalid shape.")
    fault = FaultSignature(**dict(fault_data))

    target_data = value["target_scope"]
    if not isinstance(target_data, Mapping) or set(target_data) != {"resource_type", "resource_id"}:
        raise ValueError("repair plan target scope has an invalid shape.")
    target = RepairTargetScope(
        RepairTargetType(target_data["resource_type"]),
        target_data["resource_id"],
    )

    evidence_data = value["evidence"]
    if not isinstance(evidence_data, list) or any(
        not isinstance(item, Mapping)
        or set(item) != {"fault_id", "evidence_type", "sha256", "reproducible"}
        for item in evidence_data
    ):
        raise ValueError("repair plan evidence has an invalid shape.")
    evidence = tuple(RepairEvidence(**dict(item)) for item in evidence_data)

    backup_data = value["backup_evidence"]
    backup = None
    if backup_data is not None:
        if not isinstance(backup_data, Mapping) or set(backup_data) != {
            "backup_id", "resource_type", "resource_id", "sha256", "byte_count",
            "file_count", "integrity_verified", "restore_tested", "evidence_ref", "created_at",
        }:
            raise ValueError("repair plan backup evidence has an invalid shape.")
        backup_values = dict(backup_data)
        backup_values["resource_type"] = RepairTargetType(backup_values["resource_type"])
        backup = RepairBackupEvidence(**backup_values)

    handler = _BUILTINS_BY_ID.get(value["handler_id"])
    if handler is None:
        raise ValueError("repair plan handler is not allowlisted.")
    if value["fault_class"] != handler.fault_class:
        raise ValueError("repair plan fault class differs from its allowlisted handler.")
    if value["action"] != handler.action.value:
        raise ValueError("repair plan action differs from its allowlisted handler.")

    plan = RepairPlan(
        plan_id=value["plan_id"],
        handler_id=value["handler_id"],
        fault=fault,
        action=RepairAction(value["action"]),
        target_scope=target,
        source_revision=value["source_revision"],
        evidence=evidence,
        required_preconditions=tuple(value["required_preconditions"]),
        satisfied_preconditions=tuple(value["satisfied_preconditions"]),
        backup_policy=RepairBackupPolicy(value["backup_policy"]),
        backup_evidence=backup,
        validation_checks=tuple(value["validation_checks"]),
        rollback_strategy=RepairRollbackStrategy(value["rollback_strategy"]),
        transaction_mode=RepairTransactionMode(value["transaction_mode"]),
        owner_approval_required=value["owner_approval_required"],
        state=RepairPlanState(value["state"]),
        created_at=value["created_at"],
        expires_at=value["expires_at"],
        correlation_id=value["correlation_id"],
    )
    if value["plan_sha256"] != plan.plan_sha256:
        raise ValueError("repair plan SHA-256 does not match its canonical payload.")
    return plan


class RepairPlanRejected(ValueError):
    def __init__(self, assessment: RepairAssessment):
        self.assessment = assessment
        message = "; ".join(assessment.reasons) or "repair plan rejected"
        super().__init__(message)


class RepairRegistry:
    """Immutable built-in repair allowlist and evidence-gated plan builder."""

    def __init__(self) -> None:
        self._handlers = _BUILTINS_BY_ID

    @property
    def handlers(self) -> tuple[RepairHandlerSpec, ...]:
        return tuple(self._handlers.values())

    def get_handler(self, handler_id: str) -> RepairHandlerSpec:
        try:
            return self._handlers[handler_id]
        except KeyError as exc:
            raise KeyError(f"Repair handler is not allowlisted: {handler_id}") from exc

    def for_fault_class(self, fault_class: str) -> RepairHandlerSpec:
        try:
            return _BUILTINS_BY_FAULT[fault_class]
        except KeyError as exc:
            raise KeyError(f"No allowlisted repair handler for fault class: {fault_class}") from exc

    def build_plan(
        self,
        *,
        fault: FaultSignature,
        evidence: Sequence[RepairEvidence],
        satisfied_preconditions: Sequence[str],
        target_scope: RepairTargetScope,
        source_revision: str,
        correlation_id: str,
        backup_evidence: RepairBackupEvidence | None = None,
        migration_record: MigrationRecord | None = None,
        ttl_minutes: int = 30,
    ) -> RepairPlan:
        _validate_fault(fault)
        try:
            fault_class = _fault_class_for_reason(fault.reason_code)
        except KeyError:
            if not isinstance(evidence, (tuple, list)):
                raise TypeError("evidence must be a tuple or list.")
            unknown_evidence = _validate_evidence(fault, evidence) if evidence else ()
            raise RepairPlanRejected(assess_fault(fault, unknown_evidence, ()))
        normalized_evidence = _validate_evidence(fault, evidence)
        handler = self.for_fault_class(fault_class)
        if not isinstance(target_scope, RepairTargetScope):
            raise TypeError("target_scope must be RepairTargetScope.")
        if target_scope.resource_type is not handler.target_type:
            raise ValueError("target_scope does not match the allowlisted handler.")
        revision = str(source_revision or "").strip().lower()
        if not _REVISION_RE.fullmatch(revision):
            raise ValueError("source_revision must be a full Git commit identifier.")
        if not isinstance(ttl_minutes, int) or isinstance(ttl_minutes, bool) or not 1 <= ttl_minutes <= 60:
            raise ValueError("ttl_minutes must be between 1 and 60.")
        if not isinstance(satisfied_preconditions, (tuple, list)) or len(satisfied_preconditions) > 32:
            raise ValueError("satisfied_preconditions must be a bounded tuple or list.")
        preconditions = tuple(sorted(set(str(item) for item in satisfied_preconditions)))
        if any(not _IDENTIFIER_RE.fullmatch(item) for item in preconditions):
            raise ValueError("satisfied_preconditions contains an invalid identifier.")
        # Owner approval is never accepted as a caller-supplied precondition.
        preconditions = tuple(item for item in preconditions if item != "owner_approved")

        if handler.fault_class == "CONFIG_SCHEMA_MISMATCH":
            if backup_evidence is not None:
                raise ValueError("CONFIG_SCHEMA_MISMATCH backup evidence must come from KSE-06 MigrationRecord.")
            backup_evidence = _backup_from_migration(migration_record, target_scope, revision)
            preconditions = tuple(sorted(set(preconditions) | {"migration_reversible", "backup_verified"}))
            assessment = assess_fault(fault, normalized_evidence, preconditions)
            if assessment.decision != "REPORT_ONLY" or assessment.reasons != ("UNMET_PRECONDITION:owner_approved",):
                raise RepairPlanRejected(assessment)
            state = RepairPlanState.AWAITING_OWNER_APPROVAL
        else:
            if migration_record is not None:
                raise ValueError("migration_record is valid only for CONFIG_SCHEMA_MISMATCH.")
            assessment = assess_fault(fault, normalized_evidence, preconditions)
            if assessment.decision != "REPAIR_ELIGIBLE":
                raise RepairPlanRejected(assessment)
            state = RepairPlanState.PLANNED

        if handler.backup_policy is RepairBackupPolicy.VERIFIED_BACKUP_REQUIRED:
            if backup_evidence is None or not backup_evidence.restorable:
                raise ValueError("A restore-tested backup receipt is required before a repair plan is admitted.")
            if (
                backup_evidence.resource_type is not target_scope.resource_type
                or backup_evidence.resource_id != target_scope.resource_id
            ):
                raise ValueError("Backup receipt does not match the exact target.")
        elif backup_evidence is not None:
            raise ValueError("This repair handler does not accept a backup receipt.")

        now = datetime.now(timezone.utc)
        return RepairPlan(
            plan_id=f"repair:{uuid.uuid4().hex}",
            handler_id=handler.handler_id,
            fault=fault,
            action=handler.action,
            target_scope=target_scope,
            source_revision=revision,
            evidence=normalized_evidence,
            required_preconditions=tuple(sorted(REPAIR_POLICIES[handler.fault_class].preconditions)),
            satisfied_preconditions=preconditions,
            backup_policy=handler.backup_policy,
            backup_evidence=backup_evidence,
            validation_checks=handler.validation_checks,
            rollback_strategy=handler.rollback_strategy,
            transaction_mode=handler.transaction_mode,
            owner_approval_required=handler.owner_approval_required,
            state=state,
            created_at=now.isoformat(timespec="seconds"),
            expires_at=(now + timedelta(minutes=ttl_minutes)).isoformat(timespec="seconds"),
            correlation_id=correlation_id,
        )


def _fault_class_for_reason(reason_code: str) -> str:
    matches = [policy.fault_class for policy in REPAIR_POLICIES.values() if reason_code in policy.reason_codes]
    if len(matches) != 1:
        raise KeyError("Fault reason does not map to exactly one registered KSE-07.1 class.")
    return matches[0]


def _backup_from_migration(
    record: MigrationRecord | None,
    target: RepairTargetScope,
    source_revision: str,
) -> RepairBackupEvidence:
    if not isinstance(record, MigrationRecord):
        raise ValueError("CONFIG_SCHEMA_MISMATCH requires a KSE-06 migration record.")
    plan = record.plan
    backup: MigrationBackupEvidence | None = record.backup
    if (
        record.state is not MigrationState.READY
        or plan.risk is not MigrationRisk.REVERSIBLE
        or plan.rollback_strategy is not MigrationRollbackStrategy.VERIFIED_BACKUP
        or plan.data_scope != ("application_metadata",)
        or plan.character_id is not None
        or plan.source_revision != source_revision
        or plan.store_id != target.resource_id
        or backup is None
        or backup.migration_id != plan.migration_id
        or backup.store_id != plan.store_id
        or backup.source_schema_version != plan.source_schema_version
        or backup.data_scope != plan.data_scope
        or not backup.integrity_verified
        or not backup.restore_tested
    ):
        raise ValueError(
            "CONFIG_SCHEMA_MISMATCH requires a READY reversible application_metadata migration "
            "with exact restore-tested backup evidence and matching source revision/store."
        )
    return RepairBackupEvidence(
        backup_id=backup.backup_id,
        resource_type=target.resource_type,
        resource_id=target.resource_id,
        sha256=backup.sha256,
        byte_count=backup.byte_count,
        file_count=backup.file_count,
        integrity_verified=backup.integrity_verified,
        restore_tested=backup.restore_tested,
        evidence_ref=backup.evidence_ref,
        created_at=backup.created_at,
    )


__all__ = [
    "RepairAction",
    "RepairBackupEvidence",
    "RepairBackupPolicy",
    "RepairHandlerSpec",
    "RepairPlan",
    "RepairPlanRejected",
    "RepairPlanState",
    "repair_plan_from_dict",
    "RepairRegistry",
    "RepairRollbackStrategy",
    "RepairTargetScope",
    "RepairTargetType",
    "RepairTransactionMode",
]
