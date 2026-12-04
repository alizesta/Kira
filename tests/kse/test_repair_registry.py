from dataclasses import replace
import json
from pathlib import Path

import pytest

from kira.kse.migration import (
    MigrationBackupEvidence,
    MigrationCoordinator,
    MigrationPlan,
    MigrationRisk,
    MigrationState,
    RollbackStrategy as MigrationRollbackStrategy,
    TransactionMode as MigrationTransactionMode,
)
from kira.kse.repair_policy import FaultSignature, RepairEvidence
from kira.kse.repair_registry import (
    RepairAction,
    RepairBackupEvidence,
    RepairBackupPolicy,
    RepairPlanRejected,
    RepairPlanState,
    RepairRegistry,
    RepairRollbackStrategy,
    RepairTargetScope,
    RepairTargetType,
    RepairTransactionMode,
    repair_plan_from_dict,
)

REVISION = "a" * 40
DIGEST = "b" * 64


def _fault(reason, *, fault_id="fault-01", component="component-01", confidence=1.0, occurrences=2):
    return FaultSignature(fault_id, component, reason, confidence, occurrences, True)


def _evidence(fault, *types):
    return tuple(RepairEvidence(fault.fault_id, item, DIGEST, True) for item in types)


def _cache_plan():
    fault = _fault("CACHE_CORRUPT", confidence=0.99, occurrences=3)
    return RepairRegistry().build_plan(
        fault=fault,
        evidence=_evidence(fault, "integrity_check", "source_available"),
        satisfied_preconditions=("path_is_generated_cache", "no_user_data", "regenerable"),
        target_scope=RepairTargetScope(RepairTargetType.GENERATED_CACHE, "embedding-cache"),
        source_revision=REVISION,
        correlation_id="workflow-repair-01",
    )


def _migration_record():
    plan = MigrationPlan(
        migration_id="config-migration-01",
        store_id="application-config",
        source_schema_version="1",
        target_schema_version="2",
        source_revision=REVISION,
        data_scope=("application_metadata",),
        risk=MigrationRisk.REVERSIBLE,
        transaction_mode=MigrationTransactionMode.TRANSACTIONAL,
        rollback_strategy=MigrationRollbackStrategy.VERIFIED_BACKUP,
    )
    backup = MigrationBackupEvidence(
        backup_id="config-backup-01",
        migration_id=plan.migration_id,
        store_id=plan.store_id,
        source_schema_version=plan.source_schema_version,
        data_scope=plan.data_scope,
        sha256=DIGEST,
        byte_count=4096,
        file_count=1,
        integrity_verified=True,
        restore_tested=True,
        evidence_ref="backup.receipt.config01",
        created_at="2026-12-04T10:00:00Z",
    )
    coordinator = MigrationCoordinator()
    return coordinator.attach_backup(coordinator.create(plan, "migration-correlation-01"), backup)


def test_registry_exposes_only_five_immutable_handler_specs():
    registry = RepairRegistry()
    assert len(registry.handlers) == 5
    assert {item.action for item in registry.handlers} == set(RepairAction)
    assert all(not hasattr(item, "execute") and not hasattr(item, "callback") for item in registry.handlers)
    with pytest.raises(KeyError, match="not allowlisted"):
        registry.get_handler("repair.arbitrary.delete-files.v1")


def test_generated_cache_plan_is_evidence_backed_idempotent_and_hash_bound():
    plan = _cache_plan()
    assert plan.action is RepairAction.REBUILD_GENERATED_CACHE
    assert plan.backup_policy is RepairBackupPolicy.NOT_REQUIRED_REGENERABLE
    assert plan.transaction_mode is RepairTransactionMode.IDEMPOTENT
    assert plan.rollback_strategy is RepairRollbackStrategy.DISCARD_PARTIAL_OUTPUT
    assert plan.state is RepairPlanState.PLANNED
    assert plan.plan_sha256 == plan.to_dict()["plan_sha256"]
    assert plan.to_dict()["target_scope"] == {
        "resource_type": "GENERATED_CACHE", "resource_id": "embedding-cache",
    }


def test_derived_index_plan_uses_atomic_generation_swap():
    fault = _fault("INDEX_STALE", occurrences=1)
    plan = RepairRegistry().build_plan(
        fault=fault,
        evidence=_evidence(fault, "revision_mismatch", "source_available"),
        satisfied_preconditions=("index_is_derived", "clean_source_revision", "regenerable"),
        target_scope=RepairTargetScope(RepairTargetType.DERIVED_INDEX, "repository-symbol-index"),
        source_revision=REVISION,
        correlation_id="workflow-repair-index",
    )
    assert plan.action is RepairAction.REBUILD_DERIVED_INDEX
    assert plan.transaction_mode is RepairTransactionMode.ATOMIC_GENERATION_SWAP
    assert plan.rollback_strategy is RepairRollbackStrategy.RESTORE_PREVIOUS_GENERATION


def test_cache_metadata_plan_requires_verified_backup_and_secret_scan():
    fault = _fault("CACHE_METADATA_INVALID", occurrences=2)
    target = RepairTargetScope(RepairTargetType.NONSECRET_CACHE_METADATA, "cache-manifest")
    backup = RepairBackupEvidence(
        "cache-metadata-backup",
        target.resource_type,
        target.resource_id,
        DIGEST,
        1024,
        1,
        True,
        True,
        "backup.receipt.cache-metadata",
        "2026-12-04T10:00:00Z",
    )
    plan = RepairRegistry().build_plan(
        fault=fault,
        evidence=_evidence(fault, "schema_validation", "source_available"),
        satisfied_preconditions=("metadata_is_non_secret", "no_user_data", "regenerable"),
        target_scope=target,
        source_revision=REVISION,
        correlation_id="workflow-repair-metadata",
        backup_evidence=backup,
    )
    assert plan.backup_evidence == backup
    assert "cache_metadata.secret_scan_clear" in plan.validation_checks
    assert plan.rollback_strategy is RepairRollbackStrategy.RESTORE_VERIFIED_BACKUP


def test_cache_metadata_plan_rejects_missing_or_wrong_target_backup():
    fault = _fault("CACHE_METADATA_INVALID", occurrences=2)
    target = RepairTargetScope(RepairTargetType.NONSECRET_CACHE_METADATA, "cache-manifest")
    values = dict(
        fault=fault,
        evidence=_evidence(fault, "schema_validation", "source_available"),
        satisfied_preconditions=("metadata_is_non_secret", "no_user_data", "regenerable"),
        target_scope=target,
        source_revision=REVISION,
        correlation_id="workflow-repair-metadata",
    )
    with pytest.raises(ValueError, match="backup receipt"):
        RepairRegistry().build_plan(**values)

    wrong = RepairBackupEvidence(
        "wrong-target-backup", target.resource_type, "other-cache-manifest",
        DIGEST, 1024, 1, True, True, "backup.receipt.other", "2026-12-04T10:00:00Z",
    )
    with pytest.raises(ValueError, match="exact target"):
        RepairRegistry().build_plan(**values, backup_evidence=wrong)


def test_worker_restart_requires_stateless_and_known_outcome_evidence():
    fault = _fault("PROBE_WORKER_EXITED", confidence=0.95, occurrences=1)
    plan = RepairRegistry().build_plan(
        fault=fault,
        evidence=_evidence(fault, "exit_record", "restart_history"),
        satisfied_preconditions=("worker_is_stateless", "restart_budget_available", "no_unknown_outcome"),
        target_scope=RepairTargetScope(RepairTargetType.STATELESS_WORKER, "cache-index-worker"),
        source_revision=REVISION,
        correlation_id="workflow-repair-worker",
    )
    assert plan.action is RepairAction.RESTART_STATELESS_WORKER
    assert plan.backup_policy is RepairBackupPolicy.NOT_APPLICABLE_STATELESS
    assert plan.transaction_mode is RepairTransactionMode.BOUNDED_RESTART


def test_config_schema_plan_requires_ready_reversible_migration_and_owner_approval():
    fault = _fault("CONFIG_SCHEMA_MISMATCH", confidence=1.0, occurrences=1)
    plan = RepairRegistry().build_plan(
        fault=fault,
        evidence=_evidence(fault, "schema_validation", "migration_registered"),
        satisfied_preconditions=(),
        target_scope=RepairTargetScope(
            RepairTargetType.NONSECRET_APPLICATION_CONFIGURATION, "application-config",
        ),
        source_revision=REVISION,
        correlation_id="workflow-repair-config",
        migration_record=_migration_record(),
    )
    assert plan.state is RepairPlanState.AWAITING_OWNER_APPROVAL
    assert plan.owner_approval_required is True
    assert "owner_approved" not in plan.satisfied_preconditions
    assert {"migration_reversible", "backup_verified"}.issubset(plan.satisfied_preconditions)
    assert plan.backup_policy is RepairBackupPolicy.VERIFIED_BACKUP_REQUIRED
    assert plan.rollback_strategy is RepairRollbackStrategy.RESTORE_VERIFIED_BACKUP


def test_config_schema_plan_rejects_missing_migration_or_unverified_backup():
    fault = _fault("CONFIG_SCHEMA_MISMATCH", confidence=1.0, occurrences=1)
    target = RepairTargetScope(
        RepairTargetType.NONSECRET_APPLICATION_CONFIGURATION, "application-config",
    )
    kwargs = dict(
        fault=fault,
        evidence=_evidence(fault, "schema_validation", "migration_registered"),
        satisfied_preconditions=(),
        target_scope=target,
        source_revision=REVISION,
        correlation_id="workflow-repair-config",
    )
    with pytest.raises(ValueError, match="KSE-06 migration record"):
        RepairRegistry().build_plan(**kwargs)

    broken = _migration_record()
    broken = replace(broken, backup=replace(broken.backup, restore_tested=False))
    with pytest.raises(ValueError, match="READY reversible"):
        RepairRegistry().build_plan(**kwargs, migration_record=broken)


def test_config_migration_backup_must_match_exact_migration_scope():
    fault = _fault("CONFIG_SCHEMA_MISMATCH", confidence=1.0, occurrences=1)
    target = RepairTargetScope(
        RepairTargetType.NONSECRET_APPLICATION_CONFIGURATION, "application-config",
    )
    record = _migration_record()
    wrong_backup = replace(record.backup, data_scope=("settings_metadata",))
    mismatched_record = replace(record, backup=wrong_backup)
    with pytest.raises(ValueError, match="READY reversible"):
        RepairRegistry().build_plan(
            fault=fault,
            evidence=_evidence(fault, "schema_validation", "migration_registered"),
            satisfied_preconditions=(),
            target_scope=target,
            source_revision=REVISION,
            correlation_id="workflow-repair-config-scope",
            migration_record=mismatched_record,
        )


def test_unknown_or_under_evidenced_fault_remains_report_only():
    fault = _fault("CACHE_CORRUPT", confidence=0.50, occurrences=1)
    with pytest.raises(RepairPlanRejected) as error:
        RepairRegistry().build_plan(
            fault=fault,
            evidence=_evidence(fault, "integrity_check"),
            satisfied_preconditions=("path_is_generated_cache", "no_user_data", "regenerable"),
            target_scope=RepairTargetScope(RepairTargetType.GENERATED_CACHE, "embedding-cache"),
            source_revision=REVISION,
            correlation_id="workflow-repair-weak",
        )
    assert error.value.assessment.decision == "REPORT_ONLY"
    assert "CONFIDENCE_BELOW_THRESHOLD" in error.value.assessment.reasons
    assert "INSUFFICIENT_OCCURRENCES" in error.value.assessment.reasons


def test_unknown_fault_is_structured_report_only_without_a_handler():
    fault = _fault("UNREGISTERED_FAILURE", confidence=1.0, occurrences=10)
    with pytest.raises(RepairPlanRejected) as error:
        RepairRegistry().build_plan(
            fault=fault,
            evidence=(),
            satisfied_preconditions=(),
            target_scope=RepairTargetScope(RepairTargetType.GENERATED_CACHE, "cache-one"),
            source_revision=REVISION,
            correlation_id="workflow-unknown-fault",
        )
    assert error.value.assessment.decision == "REPORT_ONLY"
    assert error.value.assessment.reasons == ("UNKNOWN_FAULT",)


def test_plan_rejects_foreign_evidence_and_invalid_resource_scope():
    fault = _fault("CACHE_CORRUPT", confidence=0.99, occurrences=3)
    foreign = (RepairEvidence("other-fault", "integrity_check", DIGEST, True),)
    with pytest.raises(ValueError, match="does not match"):
        RepairRegistry().build_plan(
            fault=fault,
            evidence=foreign,
            satisfied_preconditions=("path_is_generated_cache", "no_user_data", "regenerable"),
            target_scope=RepairTargetScope(RepairTargetType.GENERATED_CACHE, "embedding-cache"),
            source_revision=REVISION,
            correlation_id="workflow-repair-foreign",
        )
    with pytest.raises(TypeError, match="resource_type"):
        RepairTargetScope("USER_PREFERENCES", "user-settings")


def test_plan_rejects_secret_identifiers_and_unapproved_handler_scope():
    with pytest.raises(ValueError, match="protected user/character data"):
        RepairTargetScope(RepairTargetType.GENERATED_CACHE, "provider-api-key")
    for protected_id in (
        "conversation-history", "user-preferences", "character-personality",
        "character-data", "memory-index-kira",
    ):
        with pytest.raises(ValueError, match="protected user/character data"):
            RepairTargetScope(RepairTargetType.GENERATED_CACHE, protected_id)
    fault = _fault("CACHE_CORRUPT", confidence=0.99, occurrences=3)
    with pytest.raises(ValueError, match="does not match the allowlisted handler"):
        RepairRegistry().build_plan(
            fault=fault,
            evidence=_evidence(fault, "integrity_check", "source_available"),
            satisfied_preconditions=("path_is_generated_cache", "no_user_data", "regenerable"),
            target_scope=RepairTargetScope(RepairTargetType.DERIVED_INDEX, "embedding-index"),
            source_revision=REVISION,
            correlation_id="workflow-repair-scope",
        )


def test_plan_requires_full_revision_and_bounded_expiry():
    fault = _fault("CACHE_CORRUPT", confidence=0.99, occurrences=3)
    with pytest.raises(ValueError, match="full Git commit"):
        RepairRegistry().build_plan(
            fault=fault,
            evidence=_evidence(fault, "integrity_check", "source_available"),
            satisfied_preconditions=("path_is_generated_cache", "no_user_data", "regenerable"),
            target_scope=RepairTargetScope(RepairTargetType.GENERATED_CACHE, "embedding-cache"),
            source_revision="abcdef0",
            correlation_id="workflow-repair-revision",
        )
    with pytest.raises(ValueError, match="between 1 and 60"):
        RepairRegistry().build_plan(
            fault=fault,
            evidence=_evidence(fault, "integrity_check", "source_available"),
            satisfied_preconditions=("path_is_generated_cache", "no_user_data", "regenerable"),
            target_scope=RepairTargetScope(RepairTargetType.GENERATED_CACHE, "embedding-cache"),
            source_revision=REVISION,
            correlation_id="workflow-repair-expiry",
            ttl_minutes=120,
        )


def test_plan_cannot_claim_owner_approval_from_caller_preconditions():
    fault = _fault("CONFIG_SCHEMA_MISMATCH", confidence=1.0, occurrences=1)
    plan = RepairRegistry().build_plan(
        fault=fault,
        evidence=_evidence(fault, "schema_validation", "migration_registered"),
        satisfied_preconditions=("owner_approved",),
        target_scope=RepairTargetScope(
            RepairTargetType.NONSECRET_APPLICATION_CONFIGURATION, "application-config",
        ),
        source_revision=REVISION,
        correlation_id="workflow-repair-config-approval",
        migration_record=_migration_record(),
    )
    assert plan.state is RepairPlanState.AWAITING_OWNER_APPROVAL
    assert "owner_approved" not in plan.satisfied_preconditions


def test_repair_plan_round_trip_and_tamper_detection():
    original = _cache_plan()
    restored = repair_plan_from_dict(original.to_dict())
    assert restored.to_dict() == original.to_dict()
    assert type(original).from_dict(original.to_dict()).plan_sha256 == original.plan_sha256

    tampered = original.to_dict()
    tampered["action"] = RepairAction.RESTART_STATELESS_WORKER.value
    with pytest.raises(ValueError, match="action differs"):
        repair_plan_from_dict(tampered)

    tampered = original.to_dict()
    tampered["plan_sha256"] = "d" * 64
    with pytest.raises(ValueError, match="SHA-256"):
        repair_plan_from_dict(tampered)


def test_repair_plan_schema_defines_closed_wire_contract():
    schema_path = Path(__file__).parents[2] / "kira" / "kse" / "schemas" / "v1" / "evidence.schema.json"
    schema = json.loads(schema_path.read_text(encoding="utf-8"))
    definitions = schema["$defs"]
    assert definitions["RepairPlan"]["additionalProperties"] is False
    assert definitions["RepairPlanBackupEvidence"]["additionalProperties"] is False
    assert set(definitions["RepairPlan"]["required"]) >= {
        "handler_id", "action", "target_scope", "backup_policy",
        "backup_evidence", "validation_checks", "rollback_strategy",
        "transaction_mode", "owner_approval_required", "plan_sha256",
    }


def test_plan_hash_changes_when_backup_or_scope_changes():
    plan = _cache_plan()
    altered = replace(plan, correlation_id="workflow-repair-02")
    assert altered.plan_sha256 != plan.plan_sha256
    assert plan.to_dict()["plan_sha256"] == plan.plan_sha256
