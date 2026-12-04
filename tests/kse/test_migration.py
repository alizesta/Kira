from dataclasses import replace
from datetime import datetime, timezone
import json
from pathlib import Path

import pytest

from kira.kse.workflow_lifecycle import AuditJournal
from kira.kse.migration import (
    MigrationApproval,
    MigrationBackupEvidence,
    MigrationCoordinator,
    MigrationPlan,
    MigrationRecord,
    MigrationRisk,
    MigrationRollbackEvidence,
    MigrationState,
    RollbackResult,
    RollbackStrategy,
    TransactionMode,
    migration_record_from_dict,
    persist_migration_record,
    recover_migration_record,
)

NOW = datetime(2026, 12, 4, 12, 0, tzinfo=timezone.utc)
BEFORE = "b" * 64
AFTER = "c" * 64
REVISION = "a" * 40


def plan(**overrides):
    values = {
        "migration_id": "migration-01",
        "store_id": "kira-memory-store",
        "source_schema_version": "1",
        "target_schema_version": "2",
        "source_revision": REVISION,
        "data_scope": ("conversation_history",),
        "risk": MigrationRisk.REVERSIBLE,
        "transaction_mode": TransactionMode.TRANSACTIONAL,
        "rollback_strategy": RollbackStrategy.VERIFIED_BACKUP,
    }
    values.update(overrides)
    return MigrationPlan(**values)


def backup(migration_plan, **overrides):
    values = {
        "backup_id": "backup-01",
        "migration_id": migration_plan.migration_id,
        "store_id": migration_plan.store_id,
        "source_schema_version": migration_plan.source_schema_version,
        "data_scope": migration_plan.data_scope,
        "sha256": BEFORE,
        "byte_count": 4096,
        "file_count": 1,
        "integrity_verified": True,
        "restore_tested": True,
        "evidence_ref": "backup-evidence:01",
        "created_at": "2026-12-04T11:00:00Z",
    }
    values.update(overrides)
    return MigrationBackupEvidence(**values)


def approval(migration_plan, **overrides):
    values = {
        "approval_id": "approval-01",
        "plan_sha256": migration_plan.plan_sha256,
        "approver_id": "owner",
        "approved": True,
        "issued_at": "2026-12-04T11:00:00Z",
        "expires_at": "2026-12-05T11:00:00Z",
    }
    values.update(overrides)
    return MigrationApproval(**values)


def ready_record(migration_plan=None):
    migration_plan = migration_plan or plan()
    coordinator = MigrationCoordinator()
    record = coordinator.create(migration_plan, "migration-correlation-01")
    record = coordinator.attach_backup(record, backup(migration_plan))
    if record.state is MigrationState.AWAITING_APPROVAL:
        record = coordinator.approve(record, approval(migration_plan), now=NOW)
    return coordinator, record


def test_plan_digest_is_deterministic_and_data_changes_bind_approval():
    first = plan(data_scope=("conversation_history", "character_metadata"), character_id="kira")
    second = plan(data_scope=("character_metadata", "conversation_history"), character_id="kira")
    assert first.plan_sha256 == second.plan_sha256
    assert first.plan_sha256 != plan(target_schema_version="3").plan_sha256


def test_secret_scopes_and_unbound_character_data_are_rejected():
    with pytest.raises(ValueError, match="Credentials"):
        plan(data_scope=("provider_credentials",))
    with pytest.raises(ValueError, match="character_id"):
        plan(data_scope=("character_memory",))
    scoped = plan(data_scope=("character_memory",), character_id="mika")
    assert scoped.character_id == "mika"


def test_user_data_always_requires_owner_approval():
    assert plan(data_scope=("conversation_history",)).owner_approval_required
    assert plan(risk=MigrationRisk.DESTRUCTIVE, data_scope=("application_metadata",)).owner_approval_required
    assert not plan(data_scope=("application_metadata",)).owner_approval_required


def test_backup_must_match_scope_and_be_restore_tested():
    coordinator = MigrationCoordinator()
    migration_plan = plan()
    record = coordinator.create(migration_plan)
    untested = coordinator.attach_backup(
        record, backup(migration_plan, restore_tested=False)
    )
    assert untested.state is MigrationState.BLOCKED
    assert untested.failure_code == "BACKUP_RESTORE_UNTESTED"

    record = coordinator.create(migration_plan)
    wrong_scope = coordinator.attach_backup(
        record, backup(migration_plan, data_scope=("settings_nonsecret",))
    )
    assert wrong_scope.state is MigrationState.BLOCKED
    assert wrong_scope.failure_code == "BACKUP_SCOPE_MISMATCH"


def test_exact_owner_approval_unlocks_user_data_migration():
    coordinator = MigrationCoordinator()
    migration_plan = plan()
    record = coordinator.create(migration_plan)
    record = coordinator.attach_backup(record, backup(migration_plan))
    assert record.state is MigrationState.AWAITING_APPROVAL

    record = coordinator.approve(record, approval(migration_plan), now=NOW)
    assert record.state is MigrationState.READY
    assert coordinator.begin(record, now=NOW).state is MigrationState.APPLYING


def test_stale_or_denied_approval_fails_closed():
    coordinator = MigrationCoordinator()
    migration_plan = plan()
    record = coordinator.create(migration_plan)
    record = coordinator.attach_backup(record, backup(migration_plan))

    stale = coordinator.approve(
        record,
        approval(migration_plan, plan_sha256="d" * 64),
        now=NOW,
    )
    assert stale.state is MigrationState.BLOCKED
    assert stale.failure_code == "STALE_APPROVAL"

    denied_record = coordinator.create(migration_plan)
    denied_record = coordinator.attach_backup(denied_record, backup(migration_plan))
    denied = coordinator.approve(
        denied_record,
        approval(migration_plan, approved=False),
        now=NOW,
    )
    assert denied.state is MigrationState.BLOCKED
    assert denied.failure_code == "OWNER_DENIED"


def test_expired_approval_cannot_start_migration():
    coordinator = MigrationCoordinator()
    migration_plan = plan()
    record = coordinator.create(migration_plan)
    record = coordinator.attach_backup(record, backup(migration_plan))
    record = coordinator.approve(
        record,
        approval(migration_plan, expires_at="2026-12-04T11:59:00Z"),
        now=NOW,
    )
    assert record.state is MigrationState.BLOCKED
    assert record.failure_code == "APPROVAL_EXPIRED"


def test_verified_migration_requires_matching_before_and_after_evidence():
    coordinator, record = ready_record()
    record = coordinator.begin(record, now=NOW)
    record = coordinator.mark_applied(record, before_sha256=BEFORE, after_sha256=AFTER)
    assert record.state is MigrationState.APPLIED

    verified = coordinator.verify(
        record,
        observed_schema_version="2",
        observed_sha256=AFTER,
        evidence_ref="validation:01",
    )
    assert verified.state is MigrationState.VERIFIED


def test_pre_state_or_post_state_mismatch_requests_rollback():
    coordinator, record = ready_record()
    record = coordinator.begin(record, now=NOW)
    record = coordinator.mark_applied(
        record, before_sha256="e" * 64, after_sha256=AFTER
    )
    assert record.state is MigrationState.ROLLBACK_PENDING
    assert record.failure_code == "PRE_MIGRATION_STATE_MISMATCH"

    coordinator, record = ready_record()
    record = coordinator.begin(record, now=NOW)
    record = coordinator.mark_applied(record, before_sha256=BEFORE, after_sha256=AFTER)
    record = coordinator.verify(
        record,
        observed_schema_version="9",
        observed_sha256=AFTER,
        evidence_ref="validation:wrong-schema",
    )
    assert record.state is MigrationState.ROLLBACK_PENDING
    assert record.failure_code == "TARGET_SCHEMA_MISMATCH"


def test_restart_does_not_resume_an_uncertain_migration():
    coordinator, record = ready_record()
    record = coordinator.begin(record, now=NOW)
    recovered = coordinator.recover_interrupted(record)
    assert recovered.state is MigrationState.ROLLBACK_PENDING
    assert recovered.failure_code == "INTERRUPTED_MIGRATION"

    blocked = coordinator.recover_interrupted(replace(record, backup=None))
    assert blocked.state is MigrationState.BLOCKED
    assert blocked.failure_code == "INTERRUPTED_WITHOUT_RESTORABLE_BACKUP"


def test_rollback_requires_exact_backup_and_out_of_scope_integrity():
    coordinator, record = ready_record()
    record = coordinator.begin(record, now=NOW)
    record = coordinator.recover_interrupted(record)

    evidence = MigrationRollbackEvidence(
        rollback_id="rollback-01",
        migration_id=record.plan.migration_id,
        plan_sha256=record.plan.plan_sha256,
        backup_id=record.backup.backup_id,
        result=RollbackResult.RESTORED,
        restored_sha256=record.backup.sha256,
        evidence_ref="rollback-evidence:01",
        out_of_scope_unchanged=True,
        created_at="2026-12-04T12:15:00Z",
    )
    rolled_back = coordinator.record_rollback(record, evidence)
    assert rolled_back.state is MigrationState.ROLLED_BACK
    assert rolled_back.to_dict()["rollback"]["backup_id"] == record.backup.backup_id

    partial = MigrationRollbackEvidence(
        rollback_id="rollback-02",
        migration_id=record.plan.migration_id,
        plan_sha256=record.plan.plan_sha256,
        backup_id=record.backup.backup_id,
        result=RollbackResult.PARTIAL,
        restored_sha256=None,
        evidence_ref="rollback-evidence:partial",
        out_of_scope_unchanged=False,
        created_at="2026-12-04T12:16:00Z",
    )
    failed = coordinator.record_rollback(record, partial)
    assert failed.state is MigrationState.FAILED
    assert failed.failure_code == "ROLLBACK_EVIDENCE_INCOMPLETE"


def test_adapter_failure_moves_uncertain_write_to_rollback():
    coordinator, record = ready_record()
    record = coordinator.begin(record, now=NOW)
    failed = coordinator.fail(record, "SQLITE_CONSTRAINT")
    assert failed.state is MigrationState.ROLLBACK_PENDING
    assert failed.failure_code == "SQLITE_CONSTRAINT"


def test_migration_checkpoint_uses_existing_audit_journal_contract(tmp_path):
    coordinator = MigrationCoordinator()
    record = coordinator.create(plan(), "migration-correlation-02")
    journal = AuditJournal(tmp_path / "migration.jsonl", workflow_id=record.plan.migration_id)
    workflow_correlation = "workflow-correlation-02"
    journal.append(
        event_type="WORKFLOW_CREATED",
        correlation_id=workflow_correlation,
        source_revision=REVISION,
        details={"state": "CREATED"},
    )

    persist_migration_record(record, journal)
    events = journal.events()
    assert len(events) == 2
    assert events[-1].event_type == "MIGRATION.BACKUP_REQUIRED"
    assert events[-1].correlation_id == workflow_correlation
    assert events[-1].source_revision == REVISION
    assert events[-1].details["migration_record"]["correlation_id"] == record.correlation_id
    assert events[-1].details["migration_record"]["plan_sha256"] == record.plan.plan_sha256
    assert recover_migration_record(journal, record.plan.migration_id).correlation_id == record.correlation_id


def test_audit_failure_propagates_and_cannot_be_silently_ignored():
    coordinator = MigrationCoordinator()
    record = coordinator.create(plan(), "migration-correlation-03")

    class BrokenJournal:
        def events(self):
            return ()

        def append(self, **kwargs):
            raise OSError("audit unavailable")

    with pytest.raises(OSError, match="audit unavailable"):
        persist_migration_record(record, BrokenJournal())


def test_begin_revalidates_approval_binding_before_starting():
    coordinator, record = ready_record()
    stale_approval = replace(record.approval, plan_sha256="d" * 64)
    tampered_record = replace(record, approval=stale_approval)
    blocked = coordinator.begin(tampered_record, now=NOW)
    assert blocked.state is MigrationState.BLOCKED
    assert blocked.failure_code == "STALE_APPROVAL"


def test_mismatched_rollback_evidence_is_retained_as_failed_audit_record(tmp_path):
    coordinator = MigrationCoordinator()
    migration_plan = plan()
    history = [coordinator.create(migration_plan, "migration-correlation-01")]
    history.append(coordinator.attach_backup(history[-1], backup(migration_plan)))
    if history[-1].state is MigrationState.AWAITING_APPROVAL:
        history.append(coordinator.approve(history[-1], approval(migration_plan), now=NOW))
    history.append(coordinator.begin(history[-1], now=NOW))
    history.append(coordinator.recover_interrupted(history[-1]))
    record = history[-1]
    invalid = MigrationRollbackEvidence(
        rollback_id="rollback-wrong-migration",
        migration_id="other-migration",
        plan_sha256=record.plan.plan_sha256,
        backup_id=record.backup.backup_id,
        result=RollbackResult.RESTORED,
        restored_sha256=record.backup.sha256,
        evidence_ref="rollback-evidence:wrong-scope",
        out_of_scope_unchanged=True,
        created_at="2026-12-04T12:40:00Z",
    )
    failed = coordinator.record_rollback(record, invalid)
    assert failed.state is MigrationState.FAILED
    journal = AuditJournal(tmp_path / "migration-failed-rollback.jsonl", workflow_id=record.plan.migration_id)
    for item in history:
        persist_migration_record(item, journal)
    persist_migration_record(failed, journal)

    reopened = AuditJournal(journal.path, workflow_id=record.plan.migration_id)
    recovered = recover_migration_record(reopened, record.plan.migration_id)
    assert recovered.state is MigrationState.FAILED
    assert recovered.rollback.migration_id == "other-migration"


def test_migration_checkpoint_round_trip_validates_plan_and_state():
    coordinator, record = ready_record()
    restored = migration_record_from_dict(record.to_dict())
    assert restored.to_dict() == record.to_dict()
    assert MigrationRecord.from_dict(record.to_dict()).to_dict() == record.to_dict()

    tampered = record.to_dict()
    tampered["plan_sha256"] = "d" * 64
    with pytest.raises(ValueError, match="plan digest"):
        migration_record_from_dict(tampered)


def test_migration_checkpoint_replays_after_audit_journal_restart(tmp_path):
    migration_plan = plan()
    coordinator = MigrationCoordinator()
    record = coordinator.create(migration_plan, "migration-replay-correlation")
    journal_path = tmp_path / "migration-replay.jsonl"
    journal = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)

    persist_migration_record(record, journal)
    record = coordinator.attach_backup(record, backup(migration_plan))
    persist_migration_record(record, journal)
    record = coordinator.approve(record, approval(migration_plan), now=NOW)
    persist_migration_record(record, journal)
    record = coordinator.begin(record, now=NOW)
    persist_migration_record(record, journal)
    record = coordinator.mark_applied(record, before_sha256=BEFORE, after_sha256=AFTER)
    persist_migration_record(record, journal)
    record = coordinator.verify(
        record, observed_schema_version="2", observed_sha256=AFTER,
        evidence_ref="validation:migration-replay",
    )
    persist_migration_record(record, journal)

    reopened = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)
    recovered = recover_migration_record(reopened, migration_plan.migration_id)
    assert recovered is not None
    assert recovered.state is MigrationState.VERIFIED
    assert recovered.plan.plan_sha256 == migration_plan.plan_sha256
    assert recovered.after_sha256 == AFTER


def test_interrupted_migration_is_restored_from_persisted_checkpoint(tmp_path):
    migration_plan = plan()
    coordinator = MigrationCoordinator()
    record = coordinator.create(migration_plan, "migration-interrupted-recovery")
    journal_path = tmp_path / "migration-interrupted.jsonl"
    journal = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)

    persist_migration_record(record, journal)
    record = coordinator.attach_backup(record, backup(migration_plan))
    persist_migration_record(record, journal)
    record = coordinator.approve(record, approval(migration_plan), now=NOW)
    persist_migration_record(record, journal)
    record = coordinator.begin(record, now=NOW)
    persist_migration_record(record, journal)

    reopened = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)
    interrupted = recover_migration_record(reopened, migration_plan.migration_id)
    assert interrupted is not None
    assert interrupted.state is MigrationState.APPLYING

    rollback_pending = coordinator.recover_interrupted(interrupted)
    assert rollback_pending.state is MigrationState.ROLLBACK_PENDING
    persist_migration_record(rollback_pending, reopened)

    restored_evidence = MigrationRollbackEvidence(
        rollback_id="rollback-after-restart",
        migration_id=migration_plan.migration_id,
        plan_sha256=migration_plan.plan_sha256,
        backup_id=rollback_pending.backup.backup_id,
        result=RollbackResult.RESTORED,
        restored_sha256=rollback_pending.backup.sha256,
        evidence_ref="rollback-evidence:restart",
        out_of_scope_unchanged=True,
        created_at="2026-12-04T12:30:00Z",
    )
    rolled_back = coordinator.record_rollback(rollback_pending, restored_evidence)
    persist_migration_record(rolled_back, reopened)

    final_journal = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)
    recovered = recover_migration_record(final_journal, migration_plan.migration_id)
    assert recovered is not None
    assert recovered.state is MigrationState.ROLLED_BACK
    assert recovered.rollback.restored_sha256 == BEFORE


def test_persist_rejects_invalid_transition_before_audit_append(tmp_path):
    migration_plan = plan(data_scope=("application_metadata",))
    coordinator = MigrationCoordinator()
    record = coordinator.create(migration_plan, "migration-append-guard")
    journal = AuditJournal(
        tmp_path / "migration-append-guard.jsonl",
        workflow_id=migration_plan.migration_id,
    )

    persist_migration_record(record, journal)
    ready = coordinator.attach_backup(record, backup(migration_plan))
    assert ready.state is MigrationState.READY
    persist_migration_record(ready, journal)
    previous_count = len(journal.events())

    # This record is individually valid, but moving READY back to
    # BACKUP_REQUIRED would make the durable history unreplayable.
    rewind = replace(ready, state=MigrationState.BACKUP_REQUIRED, backup=None)
    with pytest.raises(ValueError, match="invalid state transition"):
        persist_migration_record(rewind, journal)

    assert len(journal.events()) == previous_count


def test_migration_replay_rejects_validly_chained_but_illegal_state_transition(tmp_path):
    migration_plan = plan(data_scope=("application_metadata",))
    coordinator = MigrationCoordinator()
    record = coordinator.create(migration_plan, "migration-invalid-transition")
    journal_path = tmp_path / "migration-invalid-transition.jsonl"
    journal = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)
    persist_migration_record(record, journal)

    ready = coordinator.attach_backup(record, backup(migration_plan))
    assert ready.state is MigrationState.READY
    persist_migration_record(ready, journal)

    # Simulate a validly hash-chained but externally forged checkpoint. The
    # public persistence API now rejects this transition before append.
    rewind = replace(ready, state=MigrationState.BACKUP_REQUIRED, backup=None)
    journal.append(
        event_type="MIGRATION.BACKUP_REQUIRED",
        correlation_id=journal.events()[-1].correlation_id,
        source_revision=migration_plan.source_revision,
        details={"migration_record": rewind.to_dict()},
    )
    reopened = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)
    with pytest.raises(ValueError, match="invalid state transition"):
        recover_migration_record(reopened, migration_plan.migration_id)


def test_migration_replay_rejects_missing_checkpoint_payload(tmp_path):
    migration_plan = plan()
    journal_path = tmp_path / "migration-missing-payload.jsonl"
    journal = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)
    journal.append(
        event_type="MIGRATION.BACKUP_REQUIRED",
        correlation_id="migration-missing-payload",
        source_revision=REVISION,
        details={"unexpected": "checkpoint omitted"},
    )
    reopened = AuditJournal(journal_path, workflow_id=migration_plan.migration_id)
    with pytest.raises(ValueError, match="missing its checkpoint payload"):
        recover_migration_record(reopened, migration_plan.migration_id)


def test_migration_schema_defines_all_persisted_contracts():
    schema_path = Path(__file__).parents[2] / "kira" / "kse" / "schemas" / "v1" / "workflow.schema.json"
    schema = json.loads(schema_path.read_text(encoding="utf-8"))
    definitions = schema["$defs"]
    for name in (
        "DataMigrationPlan", "MigrationBackupEvidence", "MigrationApproval",
        "MigrationRollbackEvidence", "DataMigrationRecord",
    ):
        assert name in definitions
    assert definitions["DataMigrationRecord"]["additionalProperties"] is False
    assert definitions["MigrationBackupEvidence"]["additionalProperties"] is False
    assert "migration_id" in definitions["MigrationBackupEvidence"]["required"]
