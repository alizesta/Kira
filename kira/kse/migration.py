"""Fail-closed data-migration planning and recovery protocol for KSE-06.3.

This module owns policy and lifecycle transitions only. It never opens user
files, runs SQL, invokes migration callbacks, restores backups, or grants
capabilities. A separately authorized adapter must perform each side effect
and return evidence to this coordinator.
"""
from __future__ import annotations

import hashlib
import json
import re
import uuid
from dataclasses import dataclass, replace
from datetime import datetime, timezone
from enum import Enum
from typing import Any, Mapping


_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SCOPE_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:_-]{0,127}$")
_CODE_RE = re.compile(r"^[A-Z][A-Z0-9_]{0,127}$")
_VERSION_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._+-]{0,63}$")
_SHA256_RE = re.compile(r"^[a-fA-F0-9]{64}$")
_SECRET_SCOPE_RE = re.compile(r"(?i)((?<!non)(?<!non_)(?<!non-)secret|credential|password|token|api[_-]?key|private[_-]?key)")
_CHARACTER_IDS = frozenset({"kira", "ren", "mika"})


class MigrationRisk(str, Enum):
    REVERSIBLE = "REVERSIBLE"
    DESTRUCTIVE = "DESTRUCTIVE"
    IRREVERSIBLE = "IRREVERSIBLE"


class TransactionMode(str, Enum):
    TRANSACTIONAL = "TRANSACTIONAL"
    IDEMPOTENT = "IDEMPOTENT"


class RollbackStrategy(str, Enum):
    VERIFIED_BACKUP = "VERIFIED_BACKUP"
    COMPENSATING_MIGRATION = "COMPENSATING_MIGRATION"


class MigrationState(str, Enum):
    BACKUP_REQUIRED = "BACKUP_REQUIRED"
    AWAITING_APPROVAL = "AWAITING_APPROVAL"
    READY = "READY"
    APPLYING = "APPLYING"
    APPLIED = "APPLIED"
    VERIFIED = "VERIFIED"
    ROLLBACK_PENDING = "ROLLBACK_PENDING"
    ROLLED_BACK = "ROLLED_BACK"
    FAILED = "FAILED"
    BLOCKED = "BLOCKED"


class RollbackResult(str, Enum):
    RESTORED = "RESTORED"
    PARTIAL = "PARTIAL"
    FAILED = "FAILED"


def _identifier(value: str, label: str) -> str:
    candidate = str(value or "").strip()
    if not _ID_RE.fullmatch(candidate):
        raise ValueError(f"{label} must be a bounded identifier.")
    return candidate


def _version(value: str, label: str) -> str:
    candidate = str(value or "").strip()
    if not _VERSION_RE.fullmatch(candidate):
        raise ValueError(f"{label} must be a bounded schema version.")
    return candidate


def _digest(value: str, label: str) -> str:
    candidate = str(value or "").strip().lower()
    if not _SHA256_RE.fullmatch(candidate):
        raise ValueError(f"{label} must be a SHA-256 digest.")
    return candidate


def _scope(values: tuple[str, ...], label: str = "data_scope") -> tuple[str, ...]:
    if not isinstance(values, (tuple, list)) or not values or len(values) > 32:
        raise ValueError(f"{label} must contain between 1 and 32 entries.")
    normalized = []
    for value in values:
        item = str(value or "").strip()
        if not _SCOPE_RE.fullmatch(item):
            raise ValueError(f"{label} entries must be bounded scope identifiers.")
        if _SECRET_SCOPE_RE.search(item):
            raise ValueError("Credentials and secret-bearing data are outside migration scope.")
        normalized.append(item)
    if len({item.casefold() for item in normalized}) != len(normalized):
        raise ValueError(f"{label} must not contain duplicates.")
    return tuple(sorted(normalized, key=str.casefold))


def _timestamp(value: str, label: str) -> datetime:
    candidate = str(value or "").strip()
    try:
        parsed = datetime.fromisoformat(candidate.replace("Z", "+00:00"))
    except ValueError as exc:
        raise ValueError(f"{label} must be an RFC 3339 timestamp.") from exc
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        raise ValueError(f"{label} must include an explicit timezone.")
    return parsed.astimezone(timezone.utc)


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _safe_reference(value: str, label: str = "evidence_ref") -> str:
    candidate = str(value or "").strip()
    if not candidate or len(candidate) > 512 or any(ord(char) < 32 for char in candidate):
        raise ValueError(f"{label} must be non-empty bounded reference metadata.")
    if _SECRET_SCOPE_RE.search(candidate):
        raise ValueError(f"{label} must not contain secret-bearing labels.")
    return candidate


@dataclass(frozen=True)
class MigrationPlan:
    migration_id: str
    store_id: str
    source_schema_version: str
    target_schema_version: str
    source_revision: str
    data_scope: tuple[str, ...]
    risk: MigrationRisk
    transaction_mode: TransactionMode
    rollback_strategy: RollbackStrategy
    character_id: str | None = None

    def __post_init__(self) -> None:
        object.__setattr__(self, "migration_id", _identifier(self.migration_id, "migration_id"))
        object.__setattr__(self, "store_id", _identifier(self.store_id, "store_id"))
        object.__setattr__(
            self, "source_schema_version",
            _version(self.source_schema_version, "source_schema_version"),
        )
        object.__setattr__(
            self, "target_schema_version",
            _version(self.target_schema_version, "target_schema_version"),
        )
        if self.source_schema_version == self.target_schema_version:
            raise ValueError("A migration must change the schema version.")
        revision = str(self.source_revision or "").strip()
        if len(revision) not in (40, 64) or not re.fullmatch(r"[a-fA-F0-9]+", revision):
            raise ValueError("source_revision must be a full Git commit identifier.")
        object.__setattr__(self, "source_revision", revision.lower())
        object.__setattr__(self, "data_scope", _scope(self.data_scope))
        if not isinstance(self.risk, MigrationRisk):
            raise TypeError("risk must be a MigrationRisk.")
        if not isinstance(self.transaction_mode, TransactionMode):
            raise TypeError("transaction_mode must be a TransactionMode.")
        if not isinstance(self.rollback_strategy, RollbackStrategy):
            raise TypeError("rollback_strategy must be a RollbackStrategy.")

        character_scoped = any(
            item == "character_data" or item.startswith("character_")
            for item in self.data_scope
        )
        if character_scoped:
            if self.character_id not in _CHARACTER_IDS:
                raise ValueError("Character-scoped migrations require one explicit character_id.")
        elif self.character_id is not None:
            raise ValueError("character_id is valid only for a character-scoped migration.")

    @property
    def owner_approval_required(self) -> bool:
        # Application metadata may be migrated without an interactive approval
        # only when the change is reversible; user/character data is always gated.
        return (
            self.risk is not MigrationRisk.REVERSIBLE
            or any(item != "application_metadata" for item in self.data_scope)
        )

    def to_dict(self) -> dict[str, object]:
        result: dict[str, object] = {
            "migration_id": self.migration_id,
            "store_id": self.store_id,
            "source_schema_version": self.source_schema_version,
            "target_schema_version": self.target_schema_version,
            "source_revision": self.source_revision,
            "data_scope": list(self.data_scope),
            "risk": self.risk.value,
            "transaction_mode": self.transaction_mode.value,
            "rollback_strategy": self.rollback_strategy.value,
            "owner_approval_required": self.owner_approval_required,
        }
        if self.character_id is not None:
            result["character_id"] = self.character_id
        return result

    @property
    def plan_sha256(self) -> str:
        payload = json.dumps(
            self.to_dict(), sort_keys=True, separators=(",", ":"), ensure_ascii=True,
            allow_nan=False,
        ).encode("utf-8")
        return hashlib.sha256(payload).hexdigest()


@dataclass(frozen=True)
class MigrationBackupEvidence:
    backup_id: str
    migration_id: str
    store_id: str
    source_schema_version: str
    data_scope: tuple[str, ...]
    sha256: str
    byte_count: int
    file_count: int
    integrity_verified: bool
    restore_tested: bool
    evidence_ref: str
    created_at: str

    def __post_init__(self) -> None:
        object.__setattr__(self, "backup_id", _identifier(self.backup_id, "backup_id"))
        object.__setattr__(self, "migration_id", _identifier(self.migration_id, "migration_id"))
        object.__setattr__(self, "store_id", _identifier(self.store_id, "store_id"))
        object.__setattr__(
            self, "source_schema_version",
            _version(self.source_schema_version, "source_schema_version"),
        )
        object.__setattr__(self, "data_scope", _scope(self.data_scope))
        object.__setattr__(self, "sha256", _digest(self.sha256, "backup sha256"))
        for name, value in (("byte_count", self.byte_count), ("file_count", self.file_count)):
            if isinstance(value, bool) or not isinstance(value, int) or value <= 0:
                raise ValueError(f"{name} must be a positive integer.")
        if not isinstance(self.integrity_verified, bool) or not isinstance(self.restore_tested, bool):
            raise TypeError("backup verification flags must be booleans.")
        object.__setattr__(self, "evidence_ref", _safe_reference(self.evidence_ref))
        _timestamp(self.created_at, "created_at")


@dataclass(frozen=True)
class MigrationApproval:
    approval_id: str
    plan_sha256: str
    approver_id: str
    approved: bool
    issued_at: str
    expires_at: str

    def __post_init__(self) -> None:
        object.__setattr__(self, "approval_id", _identifier(self.approval_id, "approval_id"))
        object.__setattr__(self, "plan_sha256", _digest(self.plan_sha256, "approval plan_sha256"))
        approver = _identifier(self.approver_id, "approver_id")
        if approver.casefold() in {"model", "assistant", "agent", "kira"}:
            raise ValueError("A model or agent cannot act as migration approver.")
        object.__setattr__(self, "approver_id", approver)
        if not isinstance(self.approved, bool):
            raise TypeError("approved must be a boolean.")
        issued = _timestamp(self.issued_at, "issued_at")
        expires = _timestamp(self.expires_at, "expires_at")
        if expires <= issued:
            raise ValueError("Approval expiry must be later than issue time.")


@dataclass(frozen=True)
class MigrationRollbackEvidence:
    rollback_id: str
    migration_id: str
    plan_sha256: str
    backup_id: str
    result: RollbackResult
    restored_sha256: str | None
    evidence_ref: str
    out_of_scope_unchanged: bool
    created_at: str

    def __post_init__(self) -> None:
        object.__setattr__(self, "rollback_id", _identifier(self.rollback_id, "rollback_id"))
        object.__setattr__(self, "migration_id", _identifier(self.migration_id, "migration_id"))
        object.__setattr__(self, "plan_sha256", _digest(self.plan_sha256, "rollback plan_sha256"))
        object.__setattr__(self, "backup_id", _identifier(self.backup_id, "backup_id"))
        if not isinstance(self.result, RollbackResult):
            raise TypeError("result must be a RollbackResult.")
        if self.restored_sha256 is not None:
            object.__setattr__(
                self, "restored_sha256",
                _digest(self.restored_sha256, "restored_sha256"),
            )
        object.__setattr__(self, "evidence_ref", _safe_reference(self.evidence_ref))
        if not isinstance(self.out_of_scope_unchanged, bool):
            raise TypeError("out_of_scope_unchanged must be a boolean.")
        _timestamp(self.created_at, "created_at")


@dataclass(frozen=True)
class MigrationRecord:
    plan: MigrationPlan
    state: MigrationState
    correlation_id: str
    created_at: str
    updated_at: str
    backup: MigrationBackupEvidence | None = None
    approval: MigrationApproval | None = None
    before_sha256: str | None = None
    after_sha256: str | None = None
    verification_ref: str | None = None
    rollback: MigrationRollbackEvidence | None = None
    failure_code: str | None = None

    def __post_init__(self) -> None:
        if not isinstance(self.plan, MigrationPlan):
            raise TypeError("plan must be a MigrationPlan.")
        if not isinstance(self.state, MigrationState):
            raise TypeError("state must be a MigrationState.")
        object.__setattr__(self, "correlation_id", _identifier(self.correlation_id, "correlation_id"))
        _timestamp(self.created_at, "created_at")
        _timestamp(self.updated_at, "updated_at")
        if self.before_sha256 is not None:
            object.__setattr__(self, "before_sha256", _digest(self.before_sha256, "before_sha256"))
        if self.after_sha256 is not None:
            object.__setattr__(self, "after_sha256", _digest(self.after_sha256, "after_sha256"))
        if self.verification_ref is not None:
            object.__setattr__(self, "verification_ref", _safe_reference(self.verification_ref))
        if self.failure_code is not None:
            code = str(self.failure_code or "").strip()
            if not _CODE_RE.fullmatch(code):
                raise ValueError("failure_code must be a bounded uppercase code.")
            object.__setattr__(self, "failure_code", code)

    @classmethod
    def from_dict(cls, value: Mapping[str, Any]) -> "MigrationRecord":
        return migration_record_from_dict(value)

    def to_dict(self) -> dict[str, object]:
        return {
            "schema_version": "1.0",
            "plan": self.plan.to_dict(),
            "plan_sha256": self.plan.plan_sha256,
            "state": self.state.value,
            "correlation_id": self.correlation_id,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "backup": None if self.backup is None else {
                "backup_id": self.backup.backup_id,
                "migration_id": self.backup.migration_id,
                "store_id": self.backup.store_id,
                "source_schema_version": self.backup.source_schema_version,
                "data_scope": list(self.backup.data_scope),
                "sha256": self.backup.sha256,
                "byte_count": self.backup.byte_count,
                "file_count": self.backup.file_count,
                "integrity_verified": self.backup.integrity_verified,
                "restore_tested": self.backup.restore_tested,
                "evidence_ref": self.backup.evidence_ref,
                "created_at": self.backup.created_at,
            },
            "approval": None if self.approval is None else {
                "approval_id": self.approval.approval_id,
                "plan_sha256": self.approval.plan_sha256,
                "approver_id": self.approval.approver_id,
                "approved": self.approval.approved,
                "issued_at": self.approval.issued_at,
                "expires_at": self.approval.expires_at,
            },
            "before_sha256": self.before_sha256,
            "after_sha256": self.after_sha256,
            "verification_ref": self.verification_ref,
            "rollback": None if self.rollback is None else {
                "rollback_id": self.rollback.rollback_id,
                "migration_id": self.rollback.migration_id,
                "plan_sha256": self.rollback.plan_sha256,
                "backup_id": self.rollback.backup_id,
                "result": self.rollback.result.value,
                "restored_sha256": self.rollback.restored_sha256,
                "evidence_ref": self.rollback.evidence_ref,
                "out_of_scope_unchanged": self.rollback.out_of_scope_unchanged,
                "created_at": self.rollback.created_at,
            },
            "failure_code": self.failure_code,
        }


def _expect_object(value: Any, label: str, required: set[str], optional: set[str] = frozenset()) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise ValueError(f"{label} must be an object.")
    keys = set(value)
    if not required.issubset(keys) or keys - required - set(optional):
        raise ValueError(f"{label} has an invalid shape.")
    return value


def _enum_value(enum_type: type[Enum], value: Any, label: str):
    if not isinstance(value, str):
        raise ValueError(f"{label} must be a string enum value.")
    try:
        return enum_type(value)
    except ValueError as exc:
        raise ValueError(f"{label} is unsupported.") from exc


def _migration_plan_from_dict(value: Any) -> MigrationPlan:
    required = {
        "migration_id", "store_id", "source_schema_version", "target_schema_version",
        "source_revision", "data_scope", "risk", "transaction_mode",
        "rollback_strategy", "owner_approval_required",
    }
    item = _expect_object(value, "migration plan", required, {"character_id"})
    scope = item["data_scope"]
    if not isinstance(scope, list) or any(not isinstance(entry, str) for entry in scope):
        raise ValueError("migration plan data_scope must be a string array.")
    if not isinstance(item["owner_approval_required"], bool):
        raise ValueError("migration plan owner_approval_required must be boolean.")
    plan = MigrationPlan(
        migration_id=item["migration_id"],
        store_id=item["store_id"],
        source_schema_version=item["source_schema_version"],
        target_schema_version=item["target_schema_version"],
        source_revision=item["source_revision"],
        data_scope=tuple(scope),
        risk=_enum_value(MigrationRisk, item["risk"], "migration risk"),
        transaction_mode=_enum_value(TransactionMode, item["transaction_mode"], "transaction mode"),
        rollback_strategy=_enum_value(RollbackStrategy, item["rollback_strategy"], "rollback strategy"),
        character_id=item.get("character_id"),
    )
    if item["owner_approval_required"] is not plan.owner_approval_required:
        raise ValueError("migration plan approval policy does not match its data scope and risk.")
    return plan


def _backup_from_dict(value: Any) -> MigrationBackupEvidence | None:
    if value is None:
        return None
    item = _expect_object(value, "migration backup", {
        "backup_id", "migration_id", "store_id", "source_schema_version", "data_scope",
        "sha256", "byte_count", "file_count", "integrity_verified", "restore_tested",
        "evidence_ref", "created_at",
    })
    scope = item["data_scope"]
    if not isinstance(scope, list) or any(not isinstance(entry, str) for entry in scope):
        raise ValueError("migration backup data_scope must be a string array.")
    return MigrationBackupEvidence(
        backup_id=item["backup_id"],
        migration_id=item["migration_id"],
        store_id=item["store_id"],
        source_schema_version=item["source_schema_version"],
        data_scope=tuple(scope),
        sha256=item["sha256"],
        byte_count=item["byte_count"],
        file_count=item["file_count"],
        integrity_verified=item["integrity_verified"],
        restore_tested=item["restore_tested"],
        evidence_ref=item["evidence_ref"],
        created_at=item["created_at"],
    )


def _approval_from_dict(value: Any) -> MigrationApproval | None:
    if value is None:
        return None
    item = _expect_object(value, "migration approval", {
        "approval_id", "plan_sha256", "approver_id", "approved", "issued_at", "expires_at",
    })
    return MigrationApproval(**item)


def _rollback_from_dict(value: Any) -> MigrationRollbackEvidence | None:
    if value is None:
        return None
    item = _expect_object(value, "migration rollback evidence", {
        "rollback_id", "migration_id", "plan_sha256", "backup_id", "result",
        "restored_sha256", "evidence_ref", "out_of_scope_unchanged", "created_at",
    })
    data = dict(item)
    data["result"] = _enum_value(RollbackResult, data["result"], "rollback result")
    return MigrationRollbackEvidence(**data)


def _validate_record_invariants(record: MigrationRecord) -> None:
    plan, backup, approval = record.plan, record.backup, record.approval
    if _timestamp(record.updated_at, "updated_at") < _timestamp(record.created_at, "created_at"):
        raise ValueError("migration updated_at cannot precede created_at.")

    if backup is not None and (
        backup.migration_id != plan.migration_id
        or backup.store_id != plan.store_id
        or backup.source_schema_version != plan.source_schema_version
        or backup.data_scope != plan.data_scope
    ):
        raise ValueError("migration backup is not bound to the exact plan.")

    if approval is not None and (
        not approval.approved or approval.plan_sha256 != plan.plan_sha256
    ):
        raise ValueError("migration approval is denied or does not bind to the exact plan.")

    backup_required_states = {
        MigrationState.AWAITING_APPROVAL, MigrationState.READY, MigrationState.APPLYING,
        MigrationState.APPLIED, MigrationState.VERIFIED, MigrationState.ROLLBACK_PENDING,
        MigrationState.ROLLED_BACK,
    }
    if record.state in backup_required_states and (
        backup is None or not backup.integrity_verified or not backup.restore_tested
    ):
        raise ValueError("migration state requires an integrity-verified, restore-tested backup.")
    if record.state is MigrationState.BACKUP_REQUIRED and (backup is not None or approval is not None):
        raise ValueError("BACKUP_REQUIRED cannot contain backup or approval evidence.")
    if record.state is MigrationState.AWAITING_APPROVAL:
        if not plan.owner_approval_required or approval is not None:
            raise ValueError("AWAITING_APPROVAL requires an owner-gated plan and no approval yet.")
    if record.state in {
        MigrationState.READY, MigrationState.APPLYING, MigrationState.APPLIED,
        MigrationState.VERIFIED, MigrationState.ROLLBACK_PENDING, MigrationState.ROLLED_BACK,
    } and plan.owner_approval_required and approval is None:
        raise ValueError("migration state requires approval bound to the exact plan.")

    if record.state in {MigrationState.APPLIED, MigrationState.VERIFIED}:
        if backup is None or record.before_sha256 != backup.sha256 or record.after_sha256 is None:
            raise ValueError("APPLIED/VERIFIED migration requires matching before/after hashes.")
    if record.state is MigrationState.VERIFIED and not record.verification_ref:
        raise ValueError("VERIFIED migration requires validation evidence.")

    rollback = record.rollback
    if record.state is MigrationState.ROLLED_BACK and (
        rollback is None
        or backup is None
        or rollback.migration_id != plan.migration_id
        or rollback.plan_sha256 != plan.plan_sha256
        or rollback.backup_id != backup.backup_id
        or rollback.result is not RollbackResult.RESTORED
        or rollback.restored_sha256 != backup.sha256
        or not rollback.out_of_scope_unchanged
    ):
        raise ValueError("ROLLED_BACK requires exact complete restore evidence.")
    if rollback is not None and record.state not in {
        MigrationState.FAILED, MigrationState.ROLLED_BACK,
    }:
        raise ValueError("rollback evidence is valid only after rollback has been requested.")


def migration_record_from_dict(value: Mapping[str, Any]) -> MigrationRecord:
    """Strictly hydrate and validate a migration checkpoint from a verified audit event."""
    item = _expect_object(value, "migration record", {
        "schema_version", "plan", "plan_sha256", "state", "correlation_id",
        "created_at", "updated_at", "backup", "approval", "before_sha256",
        "after_sha256", "verification_ref", "rollback", "failure_code",
    })
    if item["schema_version"] != "1.0":
        raise ValueError("migration record schema version is unsupported.")
    plan = _migration_plan_from_dict(item["plan"])
    if item["plan_sha256"] != plan.plan_sha256:
        raise ValueError("migration record plan digest does not match its plan.")
    record = MigrationRecord(
        plan=plan,
        state=_enum_value(MigrationState, item["state"], "migration state"),
        correlation_id=item["correlation_id"],
        created_at=item["created_at"],
        updated_at=item["updated_at"],
        backup=_backup_from_dict(item["backup"]),
        approval=_approval_from_dict(item["approval"]),
        before_sha256=item["before_sha256"],
        after_sha256=item["after_sha256"],
        verification_ref=item["verification_ref"],
        rollback=_rollback_from_dict(item["rollback"]),
        failure_code=item["failure_code"],
    )
    _validate_record_invariants(record)
    return record


_MIGRATION_TRANSITIONS = {
    MigrationState.BACKUP_REQUIRED: {
        MigrationState.AWAITING_APPROVAL, MigrationState.READY,
        MigrationState.BLOCKED, MigrationState.FAILED,
    },
    MigrationState.AWAITING_APPROVAL: {
        MigrationState.READY, MigrationState.BLOCKED, MigrationState.FAILED,
    },
    MigrationState.READY: {
        MigrationState.APPLYING, MigrationState.BLOCKED, MigrationState.FAILED,
    },
    MigrationState.APPLYING: {
        MigrationState.APPLIED, MigrationState.ROLLBACK_PENDING, MigrationState.BLOCKED,
    },
    MigrationState.APPLIED: {MigrationState.VERIFIED, MigrationState.ROLLBACK_PENDING},
    MigrationState.ROLLBACK_PENDING: {
        MigrationState.ROLLED_BACK, MigrationState.FAILED, MigrationState.BLOCKED,
    },
    MigrationState.VERIFIED: set(),
    MigrationState.ROLLED_BACK: set(),
    MigrationState.FAILED: set(),
    MigrationState.BLOCKED: set(),
}


def _validate_checkpoint_successor(
    previous: MigrationRecord | None,
    current: MigrationRecord,
) -> None:
    """Validate one checkpoint against the previously durable migration state."""
    if previous is None:
        if current.state is not MigrationState.BACKUP_REQUIRED:
            raise ValueError("migration checkpoint history must begin with BACKUP_REQUIRED.")
        return

    if (
        previous.plan.plan_sha256 != current.plan.plan_sha256
        or previous.correlation_id != current.correlation_id
        or _timestamp(current.created_at, "created_at") != _timestamp(previous.created_at, "created_at")
        or _timestamp(current.updated_at, "updated_at") < _timestamp(previous.updated_at, "updated_at")
    ):
        raise ValueError("migration checkpoint identity or timestamps changed during persistence.")

    same_checkpoint = current.state is previous.state and current.to_dict() == previous.to_dict()
    if not same_checkpoint and current.state not in _MIGRATION_TRANSITIONS[previous.state]:
        raise ValueError("migration checkpoint contains an invalid state transition.")


def recover_migration_record(audit_journal, migration_id: str) -> MigrationRecord | None:
    """Replay the latest migration checkpoint from the existing verified KSE-05.3 journal.

    AuditJournal.events() verifies the durable per-workflow hash chain before
    returning events. Recovery then checks plan integrity, event identity and
    monotonic state transitions. No migration write is resumed automatically.
    """
    target_id = _identifier(migration_id, "migration_id")
    events_method = getattr(audit_journal, "events", None)
    if not callable(events_method):
        raise TypeError("audit_journal must expose verified events().")

    latest: MigrationRecord | None = None
    for event in events_method():
        event_type = getattr(event, "event_type", None)
        if not isinstance(event_type, str) or not event_type.startswith("MIGRATION."):
            continue
        details = getattr(event, "details", None)
        if not isinstance(details, Mapping) or "migration_record" not in details:
            raise ValueError("migration audit event is missing its checkpoint payload.")
        record = migration_record_from_dict(details["migration_record"])
        if record.plan.migration_id != target_id:
            continue
        if event_type != f"MIGRATION.{record.state.value}":
            raise ValueError("migration audit event type does not match its checkpoint state.")
        if getattr(event, "source_revision", None) != record.plan.source_revision:
            raise ValueError("migration audit event is not bound to the checkpoint source revision.")

        _validate_checkpoint_successor(latest, record)
        latest = record
    return latest


class MigrationCoordinator:
    """Pure fail-closed migration state transitions; never runs a migration."""

    @staticmethod
    def _updated(record: MigrationRecord, state: MigrationState, **changes: object) -> MigrationRecord:
        return replace(record, state=state, updated_at=_now(), **changes)

    def create(self, plan: MigrationPlan, correlation_id: str | None = None) -> MigrationRecord:
        if not isinstance(plan, MigrationPlan):
            raise TypeError("plan must be a MigrationPlan.")
        now = _now()
        return MigrationRecord(
            plan=plan,
            state=MigrationState.BACKUP_REQUIRED,
            correlation_id=_identifier(correlation_id or f"migration:{uuid.uuid4().hex}", "correlation_id"),
            created_at=now,
            updated_at=now,
        )

    def attach_backup(
        self, record: MigrationRecord, backup: MigrationBackupEvidence
    ) -> MigrationRecord:
        if record.state is not MigrationState.BACKUP_REQUIRED:
            raise ValueError("A backup can only be attached while BACKUP_REQUIRED.")
        plan = record.plan
        checks = (
            (backup.migration_id == plan.migration_id, "BACKUP_MIGRATION_MISMATCH"),
            (backup.store_id == plan.store_id, "BACKUP_STORE_MISMATCH"),
            (backup.source_schema_version == plan.source_schema_version, "BACKUP_SCHEMA_MISMATCH"),
            (backup.data_scope == plan.data_scope, "BACKUP_SCOPE_MISMATCH"),
            (backup.integrity_verified, "BACKUP_INTEGRITY_UNVERIFIED"),
            (backup.restore_tested, "BACKUP_RESTORE_UNTESTED"),
        )
        failure = next((code for passed, code in checks if not passed), None)
        if failure is not None:
            return self._updated(record, MigrationState.BLOCKED, failure_code=failure)
        state = (
            MigrationState.AWAITING_APPROVAL
            if plan.owner_approval_required else MigrationState.READY
        )
        return self._updated(record, state, backup=backup)

    def approve(
        self,
        record: MigrationRecord,
        approval: MigrationApproval,
        *,
        now: datetime | None = None,
    ) -> MigrationRecord:
        if record.state is not MigrationState.AWAITING_APPROVAL:
            raise ValueError("Migration is not awaiting owner approval.")
        if not isinstance(approval, MigrationApproval):
            raise TypeError("approval must be a MigrationApproval.")
        current = now or datetime.now(timezone.utc)
        if current.tzinfo is None or current.utcoffset() is None:
            raise ValueError("now must include an explicit timezone.")
        if not approval.approved:
            return self._updated(record, MigrationState.BLOCKED, failure_code="OWNER_DENIED")
        if approval.plan_sha256 != record.plan.plan_sha256:
            return self._updated(record, MigrationState.BLOCKED, failure_code="STALE_APPROVAL")
        if not (_timestamp(approval.issued_at, "issued_at") <= current.astimezone(timezone.utc)
                < _timestamp(approval.expires_at, "expires_at")):
            return self._updated(record, MigrationState.BLOCKED, failure_code="APPROVAL_EXPIRED")
        return self._updated(record, MigrationState.READY, approval=approval)

    def begin(
        self, record: MigrationRecord, *, now: datetime | None = None
    ) -> MigrationRecord:
        if record.state is not MigrationState.READY:
            raise ValueError("Migration is not ready to begin.")
        backup = record.backup
        if backup is None or not backup.integrity_verified or not backup.restore_tested:
            return self._updated(record, MigrationState.BLOCKED, failure_code="BACKUP_NOT_RESTORABLE")
        if record.plan.owner_approval_required:
            approval = record.approval
            if approval is None or not approval.approved:
                return self._updated(record, MigrationState.BLOCKED, failure_code="OWNER_APPROVAL_MISSING")
            if approval.plan_sha256 != record.plan.plan_sha256:
                return self._updated(record, MigrationState.BLOCKED, failure_code="STALE_APPROVAL")
            current = now or datetime.now(timezone.utc)
            if current.tzinfo is None or current.utcoffset() is None:
                raise ValueError("now must include an explicit timezone.")
            if not (_timestamp(approval.issued_at, "issued_at") <= current.astimezone(timezone.utc)
                    < _timestamp(approval.expires_at, "expires_at")):
                return self._updated(record, MigrationState.BLOCKED, failure_code="APPROVAL_EXPIRED")
        return self._updated(record, MigrationState.APPLYING)

    def mark_applied(
        self,
        record: MigrationRecord,
        *,
        before_sha256: str,
        after_sha256: str,
    ) -> MigrationRecord:
        if record.state is not MigrationState.APPLYING:
            raise ValueError("Migration must be APPLYING before recording an applied result.")
        before = _digest(before_sha256, "before_sha256")
        after = _digest(after_sha256, "after_sha256")
        if record.backup is None or before != record.backup.sha256:
            return self._updated(
                record, MigrationState.ROLLBACK_PENDING,
                before_sha256=before, after_sha256=after,
                failure_code="PRE_MIGRATION_STATE_MISMATCH",
            )
        return self._updated(
            record, MigrationState.APPLIED,
            before_sha256=before, after_sha256=after,
        )

    def verify(
        self,
        record: MigrationRecord,
        *,
        observed_schema_version: str,
        observed_sha256: str,
        evidence_ref: str,
    ) -> MigrationRecord:
        if record.state is not MigrationState.APPLIED:
            raise ValueError("Only an APPLIED migration can be verified.")
        observed_schema = _version(observed_schema_version, "observed_schema_version")
        observed_digest = _digest(observed_sha256, "observed_sha256")
        reference = _safe_reference(evidence_ref)
        if observed_schema != record.plan.target_schema_version:
            return self._updated(
                record, MigrationState.ROLLBACK_PENDING,
                verification_ref=reference, failure_code="TARGET_SCHEMA_MISMATCH",
            )
        if record.after_sha256 is None or observed_digest != record.after_sha256:
            return self._updated(
                record, MigrationState.ROLLBACK_PENDING,
                verification_ref=reference, failure_code="POST_MIGRATION_DIGEST_MISMATCH",
            )
        return self._updated(
            record, MigrationState.VERIFIED, verification_ref=reference,
        )

    def fail(self, record: MigrationRecord, failure_code: str) -> MigrationRecord:
        """Record a migration failure without retrying an uncertain side effect."""
        code = str(failure_code or "").strip()
        if not _CODE_RE.fullmatch(code):
            raise ValueError("failure_code must be a bounded uppercase code.")
        if record.state in {MigrationState.APPLYING, MigrationState.APPLIED}:
            backup = record.backup
            if backup is None or not backup.integrity_verified or not backup.restore_tested:
                return self._updated(
                    record, MigrationState.BLOCKED,
                    failure_code="FAILURE_WITHOUT_RESTORABLE_BACKUP",
                )
            return self._updated(
                record, MigrationState.ROLLBACK_PENDING, failure_code=code,
            )
        if record.state in {
            MigrationState.BACKUP_REQUIRED,
            MigrationState.AWAITING_APPROVAL,
            MigrationState.READY,
        }:
            return self._updated(record, MigrationState.FAILED, failure_code=code)
        raise ValueError("This migration state cannot accept a new failure transition.")

    def recover_interrupted(self, record: MigrationRecord) -> MigrationRecord:
        """Restart recovery never resumes an uncertain write; it requires restore."""
        if record.state not in {MigrationState.APPLYING, MigrationState.APPLIED}:
            return record
        backup = record.backup
        if backup is None or not backup.integrity_verified or not backup.restore_tested:
            return self._updated(
                record, MigrationState.BLOCKED, failure_code="INTERRUPTED_WITHOUT_RESTORABLE_BACKUP",
            )
        return self._updated(
            record, MigrationState.ROLLBACK_PENDING, failure_code="INTERRUPTED_MIGRATION",
        )

    def record_rollback(
        self,
        record: MigrationRecord,
        evidence: MigrationRollbackEvidence,
    ) -> MigrationRecord:
        if record.state is not MigrationState.ROLLBACK_PENDING:
            raise ValueError("Rollback evidence is accepted only while ROLLBACK_PENDING.")
        if not isinstance(evidence, MigrationRollbackEvidence):
            raise TypeError("evidence must be MigrationRollbackEvidence.")
        backup = record.backup
        matches = (
            backup is not None
            and evidence.migration_id == record.plan.migration_id
            and evidence.plan_sha256 == record.plan.plan_sha256
            and evidence.backup_id == backup.backup_id
        )
        restored = (
            matches
            and evidence.result is RollbackResult.RESTORED
            and evidence.restored_sha256 == backup.sha256
            and evidence.out_of_scope_unchanged
        )
        if not restored:
            return self._updated(
                record, MigrationState.FAILED, rollback=evidence,
                failure_code="ROLLBACK_EVIDENCE_INCOMPLETE",
            )
        return self._updated(record, MigrationState.ROLLED_BACK, rollback=evidence)


def persist_migration_record(record: MigrationRecord, audit_journal):
    """Append a redacted migration checkpoint to the existing KSE-05.3 journal.

    The caller must persist each checkpoint before continuing to a protected
    side effect. Audit errors intentionally propagate; there is no fallback
    journal and no migration should proceed without the durable receipt.
    """
    if not isinstance(record, MigrationRecord):
        raise TypeError("record must be a MigrationRecord.")
    _validate_record_invariants(record)
    append = getattr(audit_journal, "append", None)
    events = getattr(audit_journal, "events", None)
    if not callable(append) or not callable(events):
        raise TypeError("audit_journal must expose append() and verified events().")

    # KSE-05.3 journals are scoped to one workflow correlation ID. Reuse that
    # workflow identity when appending a migration checkpoint; the migration's
    # own correlation ID remains inside the hash-chained checkpoint payload.
    # Reject invalid state movement before it can become a durable but
    # unrecoverable audit entry. Recovery validates the complete hash chain
    # and the migration's existing checkpoint history.
    latest = recover_migration_record(audit_journal, record.plan.migration_id)
    _validate_checkpoint_successor(latest, record)

    existing_events = events()
    if existing_events:
        workflow_correlation = getattr(existing_events[-1], "correlation_id", None)
        workflow_revision = getattr(existing_events[-1], "source_revision", None)
        if workflow_revision != record.plan.source_revision:
            raise ValueError("migration source revision differs from its workflow audit journal.")
        if not isinstance(workflow_correlation, str) or not workflow_correlation:
            raise ValueError("workflow audit journal has no valid correlation identity.")
    else:
        workflow_correlation = record.correlation_id

    return append(
        event_type=f"MIGRATION.{record.state.value}",
        correlation_id=workflow_correlation,
        source_revision=record.plan.source_revision,
        details={"migration_record": record.to_dict()},
    )


__all__ = [
    "MigrationApproval",
    "MigrationBackupEvidence",
    "MigrationCoordinator",
    "MigrationPlan",
    "MigrationRecord",
    "MigrationRisk",
    "MigrationRollbackEvidence",
    "MigrationState",
    "RollbackResult",
    "RollbackStrategy",
    "TransactionMode",
    "migration_record_from_dict",
    "persist_migration_record",
    "recover_migration_record",
]
