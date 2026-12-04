from dataclasses import replace
import json
from pathlib import Path
from datetime import datetime, timedelta, timezone
from unittest.mock import patch

import pytest

from kira.kse.health import ProbeResult, SelfHealthService
from kira.kse.migration import (
    MigrationBackupEvidence,
    MigrationCoordinator,
    MigrationPlan,
    MigrationRisk,
    RollbackStrategy as MigrationRollbackStrategy,
    TransactionMode as MigrationTransactionMode,
)
from kira.kse.repair_execution import (
    RepairActionResult,
    RepairActionStatus,
    RepairApprovalVerifier,
    RepairAuthorizationVerifier,
    RepairExecutionController,
    RepairExecutionPolicy,
    RepairExecutionStatus,
    RepairRollbackResult,
    RepairRollbackStatus,
)
from kira.kse.repair_policy import FaultSignature, RepairEvidence
from kira.kse.repair_registry import (
    RepairPlan,
    RepairRegistry,
    RepairTargetScope,
    RepairTargetType,
)
from kira.kse.workflow_lifecycle import AuditJournal

REVISION = "a" * 40
BEFORE = "b" * 64
AFTER = "c" * 64
EVIDENCE = "d" * 64
ROLLBACK_EVIDENCE = "e" * 64


class _Authorization:
    def __init__(self, allowed=True):
        self.allowed = allowed
        self.calls = 0

    def authorize(self, plan, observation):
        self.calls += 1
        return self.allowed


class _ApprovalVerifier:
    def __init__(self, allowed=True):
        self.allowed = allowed
        self.calls = 0

    def verify_and_consume(self, approval, plan):
        self.calls += 1
        return self.allowed


class _Executor:
    def __init__(self, result=None, rollback_result=None):
        self.result = result or RepairActionResult(
            RepairActionStatus.APPLIED,
            evidence_sha256=EVIDENCE,
            before_evidence_sha256=BEFORE,
            after_evidence_sha256=AFTER,
        )
        self.rollback_result = rollback_result or RepairRollbackResult(
            RepairRollbackStatus.RESTORED,
            evidence_sha256=ROLLBACK_EVIDENCE,
            restored_state_sha256=BEFORE,
        )
        self.calls = []
        self.rollback_calls = []

    def execute(self, plan, *, idempotency_key):
        self.calls.append((plan.plan_sha256, idempotency_key))
        return self.result

    def rollback(self, plan, action_result, *, idempotency_key):
        self.rollback_calls.append((plan.plan_sha256, idempotency_key))
        return self.rollback_result


def _cache_plan(correlation="repair-workflow", plan_id="repair-plan-01"):
    fault = FaultSignature(
        fault_id="fault-cache-01",
        component_id="cache.generated",
        reason_code="CACHE_CORRUPT",
        confidence=0.99,
        occurrence_count=3,
        active=True,
    )
    evidence = (
        RepairEvidence(fault.fault_id, "integrity_check", EVIDENCE, True),
        RepairEvidence(fault.fault_id, "source_available", BEFORE, True),
    )
    plan = RepairRegistry().build_plan(
        fault=fault,
        evidence=evidence,
        satisfied_preconditions=("path_is_generated_cache", "no_user_data", "regenerable"),
        target_scope=RepairTargetScope(RepairTargetType.GENERATED_CACHE, "embedding-cache"),
        source_revision=REVISION,
        correlation_id=correlation,
    )
    return replace(plan, plan_id=plan_id)


def _config_plan(correlation="repair-config-workflow"):
    migration_plan = MigrationPlan(
        migration_id="config-repair-migration",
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
        backup_id="config-migration-backup",
        migration_id=migration_plan.migration_id,
        store_id=migration_plan.store_id,
        source_schema_version=migration_plan.source_schema_version,
        data_scope=migration_plan.data_scope,
        sha256=BEFORE,
        byte_count=4096,
        file_count=1,
        integrity_verified=True,
        restore_tested=True,
        evidence_ref="backup.config.repair.01",
        created_at="2026-12-04T10:00:00Z",
    )
    coordinator = MigrationCoordinator()
    record = coordinator.attach_backup(
        coordinator.create(migration_plan, "migration-config-repair"),
        backup,
    )
    fault = FaultSignature(
        fault_id="fault-config-01",
        component_id="config.validator",
        reason_code="CONFIG_SCHEMA_MISMATCH",
        confidence=1.0,
        occurrence_count=1,
        active=True,
    )
    evidence = (
        RepairEvidence(fault.fault_id, "schema_validation", EVIDENCE, True),
        RepairEvidence(fault.fault_id, "migration_registered", BEFORE, True),
    )
    return RepairRegistry().build_plan(
        fault=fault,
        evidence=evidence,
        satisfied_preconditions=(),
        target_scope=RepairTargetScope(
            RepairTargetType.NONSECRET_APPLICATION_CONFIGURATION,
            "application-config",
        ),
        source_revision=REVISION,
        correlation_id=correlation,
        migration_record=record,
    )


def _health(component, outcomes):
    service = SelfHealthService(rate_limit_seconds=0)
    values = iter(outcomes)
    service.register_probe(component, lambda: next(values), timeout_seconds=0.5)
    return service


def _journal(tmp_path, correlation):
    return AuditJournal(tmp_path / f"{correlation}.jsonl", workflow_id=correlation)


def _controller(
    health,
    journal,
    executor,
    *,
    authorization=None,
    approval_verifier=None,
    policy=None,
    now=None,
    revision=REVISION,
):
    instant = now or datetime.now(timezone.utc) + timedelta(seconds=1)
    return RepairExecutionController(
        health_service=health,
        audit_journal=journal,
        executor=executor,
        authorization_verifier=authorization or _Authorization(),
        approval_verifier=approval_verifier,
        current_revision=lambda: revision,
        policy=policy or RepairExecutionPolicy(cooldown_seconds=0),
        clock=lambda: instant,
    )


@pytest.fixture(autouse=True)
def disable_runtime_log_writer():
    with patch("kira.runtime_logging.peek_runtime_log_writer", return_value=None):
        yield


def test_success_requires_durable_intent_and_exact_probe_health(tmp_path):
    plan = _cache_plan()
    health = _health(
        plan.fault.component_id,
        (
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
            ProbeResult("HEALTHY", "CACHE_REBUILT"),
        ),
    )
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor()
    report = _controller(health, journal, executor).execute(plan)

    assert report.status is RepairExecutionStatus.SUCCEEDED
    assert report.pre_probe_status == "UNHEALTHY"
    assert report.post_probe_status == "HEALTHY"
    assert report.before_state_sha256 == BEFORE
    assert report.after_state_sha256 == AFTER
    assert len(executor.calls) == 1
    assert len(executor.calls[0][1]) == 64
    events = journal.events()
    assert [event.event_type for event in events] == [
        "REPAIR.ACTION_INTENT",
        "REPAIR.ACTION_APPLIED",
        "REPAIR.PROBE_RECHECK",
        "REPAIR.ACTION_OUTCOME",
    ]
    assert events[0].details["plan_sha256"] == plan.plan_sha256
    assert events[-1].details["status"] == "SUCCEEDED"


def test_fault_reason_mismatch_blocks_without_calling_executor(tmp_path):
    plan = _cache_plan()
    health = _health(
        plan.fault.component_id,
        (ProbeResult("UNHEALTHY", "DIFFERENT_FAULT"),),
    )
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor()

    report = _controller(health, journal, executor).execute(plan)

    assert report.status is RepairExecutionStatus.BLOCKED
    assert report.reason_code == "FAULT_EVIDENCE_STALE_OR_UNKNOWN"
    assert not executor.calls
    assert not any(event.event_type == "REPAIR.ACTION_INTENT" for event in journal.events())


def test_missing_policy_verifier_fails_closed(tmp_path):
    plan = _cache_plan()
    health = _health(plan.fault.component_id, (ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),))
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor()
    controller = RepairExecutionController(
        health_service=health,
        audit_journal=journal,
        executor=executor,
        authorization_verifier=None,
        current_revision=lambda: REVISION,
    )

    report = controller.execute(plan)

    assert report.status is RepairExecutionStatus.DENIED
    assert report.reason_code == "POLICY_AUTHORIZATION_UNAVAILABLE"
    assert not executor.calls


def test_source_revision_mismatch_denies_before_side_effect(tmp_path):
    plan = _cache_plan()
    health = _health(plan.fault.component_id, (ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),))
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor()

    report = _controller(health, journal, executor, revision="f" * 40).execute(plan)

    assert report.status is RepairExecutionStatus.DENIED
    assert report.reason_code == "SOURCE_REVISION_MISMATCH"
    assert not executor.calls


def test_durable_unresolved_intent_blocks_replay_after_restart(tmp_path):
    plan = _cache_plan()
    health = _health(plan.fault.component_id, (ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),))
    journal = _journal(tmp_path, plan.correlation_id)
    controller = _controller(health, journal, _Executor())
    journal.append(
        event_type="REPAIR.ACTION_INTENT",
        correlation_id=plan.correlation_id,
        source_revision=plan.source_revision,
        details={
            "attempt_id": "orphaned-attempt-01",
            "budget_key": controller._budget_key(plan),
            "plan_sha256": "f" * 64,
            "handler_id": plan.handler_id,
            "action": plan.action.value,
        },
    )
    executor = _Executor()
    restarted = _controller(health, journal, executor)

    report = restarted.execute(replace(plan, plan_id="repair-plan-after-restart"))

    assert report.status is RepairExecutionStatus.UNKNOWN_OUTCOME
    assert report.reason_code == "PRIOR_ATTEMPT_OUTCOME_UNRESOLVED"
    assert report.operator_action_required
    assert not executor.calls
    assert any(event.event_type == "REPAIR.CIRCUIT_OPEN" for event in journal.events())


def test_cooldown_and_window_budget_are_reconstructed_from_audit(tmp_path):
    plan = _cache_plan()
    health = _health(
        plan.fault.component_id,
        (
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
        ),
    )
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor(RepairActionResult(
        RepairActionStatus.FAILED, evidence_sha256=EVIDENCE, failure_code="REBUILD_FAILED",
    ))
    policy = RepairExecutionPolicy(max_attempts=1, cooldown_seconds=0)
    first = _controller(health, journal, executor, policy=policy).execute(plan)
    second = _controller(health, journal, executor, policy=policy).execute(
        replace(plan, plan_id="repair-plan-second"),
    )

    assert first.status is RepairExecutionStatus.FAILED
    assert second.status is RepairExecutionStatus.BUDGET_EXHAUSTED
    assert len(executor.calls) == 1


def test_cooldown_blocks_a_new_plan_for_the_same_fault_and_target(tmp_path):
    plan = _cache_plan()
    instant = datetime.now(timezone.utc) + timedelta(seconds=2)
    health = _health(
        plan.fault.component_id,
        (
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
        ),
    )
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor(RepairActionResult(
        RepairActionStatus.FAILED, evidence_sha256=EVIDENCE, failure_code="REBUILD_FAILED",
    ))
    policy = RepairExecutionPolicy(max_attempts=3, cooldown_seconds=300)
    first = _controller(health, journal, executor, policy=policy, now=instant).execute(plan)
    second = _controller(health, journal, executor, policy=policy, now=instant).execute(
        replace(plan, plan_id="repair-plan-cooldown"),
    )

    assert first.status is RepairExecutionStatus.FAILED
    assert second.status is RepairExecutionStatus.COOLDOWN
    assert len(executor.calls) == 1


def test_repeated_failures_trip_a_durable_circuit_breaker(tmp_path):
    plan = _cache_plan()
    outcomes = tuple(
        ProbeResult("UNHEALTHY", "CACHE_CORRUPT") for _ in range(3)
    )
    health = _health(plan.fault.component_id, outcomes)
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor(RepairActionResult(
        RepairActionStatus.FAILED, evidence_sha256=EVIDENCE, failure_code="REBUILD_FAILED",
    ))
    policy = RepairExecutionPolicy(
        max_attempts=5, cooldown_seconds=0, circuit_breaker_failures=2,
    )
    first = _controller(health, journal, executor, policy=policy).execute(plan)
    second = _controller(health, journal, executor, policy=policy).execute(
        replace(plan, plan_id="repair-plan-failure-two"),
    )
    third = _controller(health, journal, executor, policy=policy).execute(
        replace(plan, plan_id="repair-plan-failure-three"),
    )

    assert first.status is RepairExecutionStatus.FAILED
    assert second.status is RepairExecutionStatus.FAILED
    assert third.status is RepairExecutionStatus.CIRCUIT_OPEN
    assert len(executor.calls) == 2
    assert any(event.event_type == "REPAIR.CIRCUIT_OPEN" for event in journal.events())


def test_applied_action_rolls_back_when_exact_probe_stays_unhealthy(tmp_path):
    plan = _cache_plan()
    health = _health(
        plan.fault.component_id,
        (
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
            ProbeResult("DEGRADED", "CACHE_STILL_CORRUPT"),
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
        ),
    )
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor()
    report = _controller(health, journal, executor).execute(plan)

    assert report.status is RepairExecutionStatus.ROLLED_BACK
    assert report.rollback_evidence_sha256 == ROLLBACK_EVIDENCE
    assert report.post_probe_status == "UNHEALTHY"
    assert len(executor.calls) == 1
    assert len(executor.rollback_calls) == 1
    events = [event.event_type for event in journal.events()]
    assert "REPAIR.ROLLBACK_INTENT" in events
    assert "REPAIR.ROLLBACK_OUTCOME" in events
    assert events[-1] == "REPAIR.ACTION_OUTCOME"


def test_rollback_digest_mismatch_is_not_reported_as_restored(tmp_path):
    plan = _cache_plan()
    health = _health(
        plan.fault.component_id,
        (
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
            ProbeResult("DEGRADED", "CACHE_STILL_CORRUPT"),
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
        ),
    )
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor(rollback_result=RepairRollbackResult(
        RepairRollbackStatus.RESTORED,
        evidence_sha256=ROLLBACK_EVIDENCE,
        restored_state_sha256="f" * 64,
    ))

    report = _controller(health, journal, executor).execute(plan)

    assert report.status is RepairExecutionStatus.ROLLBACK_FAILED
    assert report.reason_code == "ROLLBACK_EVIDENCE_MISMATCH"
    assert report.operator_action_required


def test_unknown_executor_outcome_opens_breaker_and_is_never_retried(tmp_path):
    plan = _cache_plan()
    health = _health(
        plan.fault.component_id,
        (ProbeResult("UNHEALTHY", "CACHE_CORRUPT"), ProbeResult("UNHEALTHY", "CACHE_CORRUPT")),
    )
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor(RepairActionResult(
        RepairActionStatus.UNKNOWN_OUTCOME, failure_code="WORKER_TERMINATED",
    ))
    controller = _controller(health, journal, executor)

    first = controller.execute(plan)
    second = controller.execute(replace(plan, plan_id="repair-after-unknown"))

    assert first.status is RepairExecutionStatus.UNKNOWN_OUTCOME
    assert first.operator_action_required
    assert second.status is RepairExecutionStatus.UNKNOWN_OUTCOME
    assert len(executor.calls) == 1


def test_owner_gated_config_migration_requires_authenticated_exact_scope_approval(tmp_path):
    plan = _config_plan()
    assert plan.owner_approval_required
    instant = datetime.now(timezone.utc) + timedelta(seconds=2)
    approval = {
        "schema_version": "1.0",
        "approval_id": "approval-config-01",
        "actor_id": "owner-human",
        "decision_id": "decision-config-01",
        "plan_sha256": plan.plan_sha256,
        "scope": {
            "resource_type": plan.target_scope.resource_type.value,
            "resource_id": plan.target_scope.resource_id,
        },
        "approved_actions": [plan.action.value],
        "approved_at": (instant - timedelta(seconds=1)).isoformat(),
        "expires_at": (instant + timedelta(minutes=5)).isoformat(),
    }
    health = _health(
        plan.fault.component_id,
        (ProbeResult("UNHEALTHY", "CONFIG_SCHEMA_MISMATCH"),
         ProbeResult("HEALTHY", "CONFIG_SCHEMA_VALID")),
    )
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor()
    verifier = _ApprovalVerifier()
    report = _controller(
        health, journal, executor, approval_verifier=verifier, now=instant,
    ).execute(plan, approval=approval)

    assert report.status is RepairExecutionStatus.SUCCEEDED
    assert verifier.calls == 1
    assert [event.event_type for event in journal.events()][:3] == [
        "REPAIR.APPROVAL_CONSUMPTION_INTENT",
        "REPAIR.APPROVAL_ACCEPTED",
        "REPAIR.ACTION_INTENT",
    ]


def test_budget_rejection_does_not_consume_one_time_owner_approval(tmp_path):
    plan = _config_plan()
    instant = datetime.now(timezone.utc) + timedelta(seconds=2)
    approval = {
        "schema_version": "1.0",
        "approval_id": "approval-config-budget",
        "actor_id": "owner-human",
        "decision_id": "decision-config-budget",
        "plan_sha256": plan.plan_sha256,
        "scope": {
            "resource_type": plan.target_scope.resource_type.value,
            "resource_id": plan.target_scope.resource_id,
        },
        "approved_actions": [plan.action.value],
        "approved_at": (instant - timedelta(seconds=1)).isoformat(),
        "expires_at": (instant + timedelta(minutes=5)).isoformat(),
    }
    health = _health(plan.fault.component_id, (ProbeResult("UNHEALTHY", "CONFIG_SCHEMA_MISMATCH"),))
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor()
    verifier = _ApprovalVerifier()
    policy = RepairExecutionPolicy(max_attempts=1, cooldown_seconds=0)
    controller = _controller(
        health, journal, executor, approval_verifier=verifier, policy=policy, now=instant,
    )
    budget_key = controller._budget_key(plan)
    journal.append(
        event_type="REPAIR.ACTION_INTENT",
        correlation_id=plan.correlation_id,
        source_revision=plan.source_revision,
        details={
            "attempt_id": "prior-attempt",
            "budget_key": budget_key,
            "plan_sha256": "f" * 64,
        },
    )
    journal.append(
        event_type="REPAIR.ACTION_OUTCOME",
        correlation_id=plan.correlation_id,
        source_revision=plan.source_revision,
        details={
            "attempt_id": "prior-attempt",
            "budget_key": budget_key,
            "status": "FAILED",
        },
    )

    report = controller.execute(plan, approval=approval)

    assert report.status is RepairExecutionStatus.BUDGET_EXHAUSTED
    assert verifier.calls == 0
    assert not executor.calls
    assert not any(
        event.event_type == "REPAIR.APPROVAL_CONSUMPTION_INTENT"
        for event in journal.events()
    )


def test_owner_approval_is_rejected_without_trusted_verifier(tmp_path):
    plan = _config_plan()
    instant = datetime.now(timezone.utc) + timedelta(seconds=2)
    approval = {
        "schema_version": "1.0",
        "approval_id": "approval-config-02",
        "actor_id": "owner-human",
        "decision_id": "decision-config-02",
        "plan_sha256": plan.plan_sha256,
        "scope": {
            "resource_type": plan.target_scope.resource_type.value,
            "resource_id": plan.target_scope.resource_id,
        },
        "approved_actions": [plan.action.value],
        "approved_at": (instant - timedelta(seconds=1)).isoformat(),
        "expires_at": (instant + timedelta(minutes=5)).isoformat(),
    }
    health = _health(plan.fault.component_id, (ProbeResult("UNHEALTHY", "CONFIG_SCHEMA_MISMATCH"),))
    journal = _journal(tmp_path, plan.correlation_id)
    executor = _Executor()
    controller = _controller(health, journal, executor, approval_verifier=None, now=instant)

    report = controller.execute(plan, approval=approval)

    assert report.status is RepairExecutionStatus.DENIED
    assert report.reason_code == "OWNER_APPROVAL_VERIFIER_UNAVAILABLE"
    assert not executor.calls


def test_audit_failure_prevents_executor_invocation(tmp_path):
    plan = _cache_plan()
    health = _health(plan.fault.component_id, (ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),))

    class BrokenJournal:
        def events(self):
            return ()

        def append(self, **kwargs):
            raise OSError("audit store unavailable")

    executor = _Executor()
    report = _controller(health, BrokenJournal(), executor).execute(plan)

    assert report.status is RepairExecutionStatus.AUDIT_UNAVAILABLE
    assert report.reason_code == "DURABLE_INTENT_NOT_RECORDED"
    assert not executor.calls


def test_journal_workflow_identity_must_match_plan(tmp_path):
    plan = _cache_plan()
    health = _health(plan.fault.component_id, (ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),))
    journal = _journal(tmp_path, "different-workflow")
    journal.append(
        event_type="WORKFLOW_CREATED",
        correlation_id="another-correlation",
        source_revision=REVISION,
        details={"state": "CREATED"},
    )
    executor = _Executor()

    report = _controller(health, journal, executor).execute(plan)

    assert report.status is RepairExecutionStatus.AUDIT_UNAVAILABLE
    assert report.reason_code == "AUDIT_VERIFICATION_FAILED"
    assert not executor.calls


def test_repair_execution_wire_schema_and_approval_scope_allowlist():
    root = Path(__file__).parents[2] / "kira" / "kse" / "schemas" / "v1"
    evidence = json.loads((root / "evidence.schema.json").read_text(encoding="utf-8"))
    security = json.loads((root / "security.schema.json").read_text(encoding="utf-8"))
    common = json.loads((root / "common.schema.json").read_text(encoding="utf-8"))

    assert evidence["$defs"]["RepairExecutionReport"]["additionalProperties"] is False
    assert evidence["$defs"]["RepairActionResultRecord"]["additionalProperties"] is False
    assert evidence["$defs"]["RepairRollbackResultRecord"]["additionalProperties"] is False
    assert security["$defs"]["ApprovalRecord"]["properties"]["scope"]["$ref"] == (
        "common.schema.json#/$defs/ResourceScope"
    )
    approved_types = set(common["$defs"]["ResourceScope"]["properties"]["resource_type"]["enum"])
    assert {
        "GENERATED_CACHE", "DERIVED_INDEX", "NONSECRET_CACHE_METADATA",
        "STATELESS_WORKER", "NONSECRET_APPLICATION_CONFIGURATION",
    }.issubset(approved_types)


def test_executor_exception_is_unknown_and_never_replayed(tmp_path):
    plan = _cache_plan()
    health = _health(
        plan.fault.component_id,
        (ProbeResult("UNHEALTHY", "CACHE_CORRUPT"), ProbeResult("UNHEALTHY", "CACHE_CORRUPT")),
    )
    journal = _journal(tmp_path, plan.correlation_id)

    class CrashingExecutor:
        def __init__(self):
            self.calls = 0

        def execute(self, plan, *, idempotency_key):
            self.calls += 1
            raise RuntimeError("side effect may have happened")

    executor = CrashingExecutor()
    controller = _controller(health, journal, executor)

    first = controller.execute(plan)
    second = controller.execute(replace(plan, plan_id="repair-plan-after-crash"))

    assert first.status is RepairExecutionStatus.UNKNOWN_OUTCOME
    assert second.status is RepairExecutionStatus.CIRCUIT_OPEN
    assert executor.calls == 1


