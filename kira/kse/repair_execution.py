"""Bounded, audited repair execution controller for KSE-07.3.

The controller owns authorization checks, durable intent ordering, budgets,
cooldowns, circuit breaking and exact-probe verification. It never resolves a
logical target to a path itself. A separately trusted executor is mandatory;
without policy/owner verifiers or an executor, no repair action is run.
"""
from __future__ import annotations

import hashlib
import re
import threading
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from enum import Enum
from typing import Any, Callable, Mapping, Protocol, Sequence

from .health import ProbeObservation, SelfHealthService
from .repair_registry import RepairPlan, RepairPlanState, repair_plan_from_dict

_IDENTIFIER_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA256_RE = re.compile(r"^[a-fA-F0-9]{64}$")
_REVISION_RE = re.compile(r"^(?:[a-fA-F0-9]{40}|[a-fA-F0-9]{64})$")
_CODE_RE = re.compile(r"^[A-Z][A-Z0-9_]{0,63}$")
_AGENT_ACTORS = frozenset({"assistant", "agent", "model", "kira"})


class RepairExecutionStatus(str, Enum):
    SUCCEEDED = "SUCCEEDED"
    ALREADY_HEALTHY = "ALREADY_HEALTHY"
    DENIED = "DENIED"
    BLOCKED = "BLOCKED"
    COOLDOWN = "COOLDOWN"
    BUDGET_EXHAUSTED = "BUDGET_EXHAUSTED"
    CIRCUIT_OPEN = "CIRCUIT_OPEN"
    DUPLICATE_PLAN = "DUPLICATE_PLAN"
    FAILED = "FAILED"
    ROLLED_BACK = "ROLLED_BACK"
    ROLLBACK_FAILED = "ROLLBACK_FAILED"
    UNKNOWN_OUTCOME = "UNKNOWN_OUTCOME"
    AUDIT_UNAVAILABLE = "AUDIT_UNAVAILABLE"


class RepairActionStatus(str, Enum):
    APPLIED = "APPLIED"
    NO_CHANGE = "NO_CHANGE"
    FAILED = "FAILED"
    UNKNOWN_OUTCOME = "UNKNOWN_OUTCOME"


class RepairRollbackStatus(str, Enum):
    RESTORED = "RESTORED"
    PARTIAL = "PARTIAL"
    FAILED = "FAILED"


@dataclass(frozen=True)
class RepairExecutionPolicy:
    """Conservative per-fault/target attempt budgets persisted in the audit log."""

    window_seconds: int = 3600
    max_attempts: int = 3
    cooldown_seconds: int = 300
    circuit_breaker_failures: int = 3

    def __post_init__(self) -> None:
        for name, value, minimum, maximum in (
            ("window_seconds", self.window_seconds, 60, 86_400),
            ("max_attempts", self.max_attempts, 1, 10),
            ("cooldown_seconds", self.cooldown_seconds, 0, 86_400),
            ("circuit_breaker_failures", self.circuit_breaker_failures, 1, 10),
        ):
            if isinstance(value, bool) or not isinstance(value, int) or not minimum <= value <= maximum:
                raise ValueError(f"{name} must be between {minimum} and {maximum}.")


@dataclass(frozen=True)
class RepairActionResult:
    status: RepairActionStatus
    evidence_sha256: str | None = None
    before_evidence_sha256: str | None = None
    after_evidence_sha256: str | None = None
    failure_code: str | None = None

    def __post_init__(self) -> None:
        if not isinstance(self.status, RepairActionStatus):
            raise TypeError("status must be a RepairActionStatus.")
        for name in ("evidence_sha256", "before_evidence_sha256", "after_evidence_sha256"):
            value = getattr(self, name)
            if value is not None:
                digest = str(value).strip().lower()
                if not _SHA256_RE.fullmatch(digest):
                    raise ValueError(f"{name} must be a SHA-256 digest.")
                object.__setattr__(self, name, digest)
        if self.status is RepairActionStatus.APPLIED and not all((
            self.evidence_sha256, self.before_evidence_sha256, self.after_evidence_sha256,
        )):
            raise ValueError("APPLIED requires action, before-state and after-state evidence digests.")
        if self.status is RepairActionStatus.NO_CHANGE and not self.evidence_sha256:
            raise ValueError("NO_CHANGE requires evidence of the unchanged target.")
        if self.status in {RepairActionStatus.FAILED, RepairActionStatus.UNKNOWN_OUTCOME}:
            if not _CODE_RE.fullmatch(str(self.failure_code or "")):
                raise ValueError("FAILED/UNKNOWN_OUTCOME requires a stable failure code.")
        elif self.failure_code is not None:
            raise ValueError("failure_code is valid only for a failed or unknown action.")


@dataclass(frozen=True)
class RepairRollbackResult:
    status: RepairRollbackStatus
    evidence_sha256: str
    restored_state_sha256: str | None = None
    failure_code: str | None = None

    def __post_init__(self) -> None:
        if not isinstance(self.status, RepairRollbackStatus):
            raise TypeError("status must be a RepairRollbackStatus.")
        evidence = str(self.evidence_sha256 or "").strip().lower()
        if not _SHA256_RE.fullmatch(evidence):
            raise ValueError("rollback evidence_sha256 must be a SHA-256 digest.")
        object.__setattr__(self, "evidence_sha256", evidence)
        if self.restored_state_sha256 is not None:
            restored = str(self.restored_state_sha256).strip().lower()
            if not _SHA256_RE.fullmatch(restored):
                raise ValueError("restored_state_sha256 must be a SHA-256 digest.")
            object.__setattr__(self, "restored_state_sha256", restored)
        if self.status is RepairRollbackStatus.RESTORED:
            if self.restored_state_sha256 is None:
                raise ValueError("RESTORED requires the restored-state digest.")
        elif not _CODE_RE.fullmatch(str(self.failure_code or "")):
            raise ValueError("PARTIAL/FAILED rollback requires a stable failure code.")


@dataclass(frozen=True)
class RepairExecutionReport:
    plan_sha256: str
    status: RepairExecutionStatus
    reason_code: str
    attempt_id: str | None
    attempts_in_window: int
    pre_probe_status: str | None
    pre_probe_reason: str | None
    post_probe_status: str | None
    post_probe_reason: str | None
    action_evidence_sha256: str | None
    before_state_sha256: str | None
    after_state_sha256: str | None
    rollback_evidence_sha256: str | None
    operator_action_required: bool

    def to_dict(self) -> dict[str, Any]:
        result: dict[str, Any] = {
            "schema_version": "1.0",
            "plan_sha256": self.plan_sha256,
            "status": self.status.value,
            "reason_code": self.reason_code,
            "attempts_in_window": self.attempts_in_window,
            "operator_action_required": self.operator_action_required,
        }
        for name in (
            "attempt_id", "pre_probe_status", "pre_probe_reason",
            "post_probe_status", "post_probe_reason", "action_evidence_sha256",
            "before_state_sha256", "after_state_sha256", "rollback_evidence_sha256",
        ):
            value = getattr(self, name)
            if value is not None:
                result[name] = value
        return result


class RepairExecutor(Protocol):
    def execute(self, plan: RepairPlan, *, idempotency_key: str) -> RepairActionResult:
        """Run exactly the selected allowlisted action once."""

    def rollback(
        self, plan: RepairPlan, action_result: RepairActionResult, *, idempotency_key: str,
    ) -> RepairRollbackResult:
        """Restore the exact pre-action state using the plan's fixed strategy."""


class RepairAuthorizationVerifier(Protocol):
    def authorize(self, plan: RepairPlan, observation: ProbeObservation) -> bool:
        """Verify current deterministic policy, resource scope and execution grant."""


class RepairApprovalVerifier(Protocol):
    def verify_and_consume(self, approval: Mapping[str, Any], plan: RepairPlan) -> bool:
        """Authenticate the owner and durably consume this exact one-time approval."""


@dataclass(frozen=True)
class _BudgetSnapshot:
    attempts_in_window: int
    failure_streak: int
    last_attempt_at: datetime | None
    unresolved_attempt_id: str | None
    duplicate_attempt_id: str | None
    circuit_open: bool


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
        raise ValueError(f"{label} is invalid.") from exc
    if parsed.tzinfo is None or parsed.utcoffset() is None:
        raise ValueError(f"{label} must include an explicit timezone.")
    return parsed.astimezone(timezone.utc)


def _sha256(value: str) -> str:
    return hashlib.sha256(value.encode("utf-8")).hexdigest()


def _scope_for_plan(plan: RepairPlan) -> dict[str, str]:
    return {
        "resource_type": plan.target_scope.resource_type.value,
        "resource_id": plan.target_scope.resource_id,
    }


def _validate_approval_shape(approval: Mapping[str, Any], plan: RepairPlan, now: datetime) -> bool:
    required = {
        "schema_version", "approval_id", "actor_id", "decision_id", "plan_sha256",
        "scope", "approved_actions", "approved_at", "expires_at",
    }
    optional = {"reason", "consumed_at"}
    if not isinstance(approval, Mapping) or not required.issubset(set(approval)) or set(approval) - required - optional:
        return False
    if approval.get("schema_version") != "1.0":
        return False
    for key in ("approval_id", "actor_id", "decision_id"):
        value = str(approval.get(key) or "").strip()
        if not _IDENTIFIER_RE.fullmatch(value):
            return False
        if key == "actor_id" and value.casefold() in _AGENT_ACTORS:
            return False
    if approval.get("plan_sha256") != plan.plan_sha256:
        return False
    scope = approval.get("scope")
    if not isinstance(scope, Mapping) or set(scope) != {"resource_type", "resource_id"}:
        return False
    if dict(scope) != _scope_for_plan(plan):
        return False
    actions = approval.get("approved_actions")
    if not isinstance(actions, list) or actions != [plan.action.value]:
        return False
    if "consumed_at" in approval:
        return False
    reason = approval.get("reason")
    if reason is not None and (not isinstance(reason, str) or len(reason) > 1024):
        return False
    try:
        approved_at = _parse_timestamp(approval.get("approved_at"), "approved_at")
        expires_at = _parse_timestamp(approval.get("expires_at"), "expires_at")
    except (TypeError, ValueError):
        return False
    return expires_at > approved_at and approved_at <= now < expires_at


class RepairExecutionController:
    """Execute only authenticated, evidence-backed plans with durable loop limits.

    executor, authorization_verifier, approval_verifier and current_revision
    are trusted composition-root dependencies. Missing enforcement dependencies
    fail closed. No default executor is supplied.
    """

    def __init__(
        self,
        *,
        health_service: SelfHealthService,
        audit_journal,
        executor: RepairExecutor | None,
        authorization_verifier: RepairAuthorizationVerifier | None,
        current_revision: Callable[[], str] | None,
        approval_verifier: RepairApprovalVerifier | None = None,
        policy: RepairExecutionPolicy | None = None,
        clock: Callable[[], datetime] | None = None,
    ) -> None:
        if not callable(getattr(health_service, "check_probe", None)):
            raise TypeError("health_service must expose exact check_probe().")
        if not callable(getattr(audit_journal, "append", None)) or not callable(
            getattr(audit_journal, "events", None)
        ):
            raise TypeError("audit_journal must expose append() and verified events().")
        if current_revision is not None and not callable(current_revision):
            raise TypeError("current_revision must be callable.")
        self.health_service = health_service
        self.audit_journal = audit_journal
        self.executor = executor
        self.authorization_verifier = authorization_verifier
        self.approval_verifier = approval_verifier
        self.current_revision = current_revision
        self.policy = policy or RepairExecutionPolicy()
        self._clock = clock or (lambda: datetime.now(timezone.utc))
        # AuditJournal owns an RLock shared with its append/events readers.
        # Reuse it so independent controllers on the same journal serialize
        # budget-check -> durable intent -> outcome as one workflow operation.
        journal_lock = getattr(audit_journal, "_lock", None)
        if not callable(getattr(journal_lock, "acquire", None)) or not callable(
            getattr(journal_lock, "release", None)
        ):
            journal_lock = threading.RLock()
        self._lock = journal_lock

    def execute(
        self,
        plan: RepairPlan,
        *,
        approval: Mapping[str, Any] | None = None,
    ) -> RepairExecutionReport:
        if not isinstance(plan, RepairPlan):
            raise TypeError("plan must be a RepairPlan.")
        with self._lock:
            now = self._now()
            try:
                plan = repair_plan_from_dict(plan.to_dict())
            except (TypeError, ValueError, KeyError):
                return self._report(plan, RepairExecutionStatus.DENIED, "INVALID_REPAIR_PLAN")

            try:
                if _parse_timestamp(plan.expires_at, "plan expiry") <= now:
                    return self._report(plan, RepairExecutionStatus.BLOCKED, "PLAN_EXPIRED")
                expected_state = (
                    RepairPlanState.AWAITING_OWNER_APPROVAL
                    if plan.owner_approval_required else RepairPlanState.PLANNED
                )
                if plan.state is not expected_state:
                    return self._report(plan, RepairExecutionStatus.DENIED, "INVALID_PLAN_STATE")
                if self.current_revision is None:
                    return self._report(plan, RepairExecutionStatus.DENIED, "REVISION_VERIFIER_UNAVAILABLE")
                current = str(self.current_revision() or "").strip().lower()
                if not _REVISION_RE.fullmatch(current) or current != plan.source_revision:
                    return self._report(plan, RepairExecutionStatus.DENIED, "SOURCE_REVISION_MISMATCH")
            except Exception:
                return self._report(plan, RepairExecutionStatus.DENIED, "PRE_EXECUTION_VERIFICATION_FAILED")

            try:
                events = self._verified_events_for_plan(plan)
            except Exception:
                return self._report(plan, RepairExecutionStatus.AUDIT_UNAVAILABLE, "AUDIT_VERIFICATION_FAILED")

            try:
                pre = self.health_service.check_probe(
                    plan.fault.component_id, correlation_id=plan.correlation_id,
                )
            except Exception:
                return self._report(plan, RepairExecutionStatus.BLOCKED, "EXACT_PROBE_UNAVAILABLE")

            if pre.status == "HEALTHY":
                if not self._append(plan, "SKIPPED_RECOVERED", {
                    "plan_sha256": plan.plan_sha256,
                    "fault_id": plan.fault.fault_id,
                    "component_id": plan.fault.component_id,
                    "probe_status": pre.status,
                    "probe_reason": pre.reason_code,
                }):
                    return self._report(
                        plan, RepairExecutionStatus.AUDIT_UNAVAILABLE, "AUDIT_APPEND_FAILED", pre=pre,
                    )
                return self._report(
                    plan, RepairExecutionStatus.ALREADY_HEALTHY, "FAULT_ALREADY_RECOVERED", pre=pre,
                )

            if pre.status not in {"UNHEALTHY", "DEGRADED"} or pre.reason_code != plan.fault.reason_code:
                if not self._append(plan, "PLAN_BLOCKED", {
                    "plan_sha256": plan.plan_sha256,
                    "fault_id": plan.fault.fault_id,
                    "component_id": plan.fault.component_id,
                    "expected_reason": plan.fault.reason_code,
                    "observed_reason": pre.reason_code,
                    "observed_status": pre.status,
                    "reason_code": "FAULT_EVIDENCE_STALE_OR_UNKNOWN",
                }):
                    return self._report(
                        plan, RepairExecutionStatus.AUDIT_UNAVAILABLE, "AUDIT_APPEND_FAILED", pre=pre,
                    )
                return self._report(
                    plan, RepairExecutionStatus.BLOCKED, "FAULT_EVIDENCE_STALE_OR_UNKNOWN", pre=pre,
                )

            if self.authorization_verifier is None:
                return self._report(
                    plan, RepairExecutionStatus.DENIED, "POLICY_AUTHORIZATION_UNAVAILABLE", pre=pre,
                )
            try:
                if self.authorization_verifier.authorize(plan, pre) is not True:
                    return self._report(
                        plan, RepairExecutionStatus.DENIED, "POLICY_AUTHORIZATION_DENIED", pre=pre,
                    )
            except Exception:
                return self._report(
                    plan, RepairExecutionStatus.DENIED, "POLICY_AUTHORIZATION_FAILED", pre=pre,
                )

            if plan.owner_approval_required:
                if approval is None or not _validate_approval_shape(approval, plan, now):
                    return self._report(
                        plan, RepairExecutionStatus.DENIED, "OWNER_APPROVAL_REQUIRED", pre=pre,
                    )
                if self.approval_verifier is None:
                    return self._report(
                        plan, RepairExecutionStatus.DENIED, "OWNER_APPROVAL_VERIFIER_UNAVAILABLE", pre=pre,
                    )
            elif approval is not None:
                return self._report(
                    plan, RepairExecutionStatus.DENIED, "UNEXPECTED_OWNER_APPROVAL", pre=pre,
                )

            if self.executor is None or not callable(getattr(self.executor, "execute", None)):
                return self._report(
                    plan, RepairExecutionStatus.DENIED, "REPAIR_EXECUTOR_UNAVAILABLE", pre=pre,
                )

            budget_key = self._budget_key(plan)
            try:
                budget = self._budget_snapshot(events, plan, budget_key, now)
            except Exception:
                return self._report(
                    plan, RepairExecutionStatus.AUDIT_UNAVAILABLE,
                    "REPAIR_BUDGET_HISTORY_INVALID", pre=pre, operator=True,
                )
            if budget.unresolved_attempt_id is not None:
                self._open_circuit(plan, budget_key, budget.unresolved_attempt_id, "UNKNOWN_OUTCOME")
                return self._report(
                    plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "PRIOR_ATTEMPT_OUTCOME_UNRESOLVED",
                    pre=pre, attempts=budget.attempts_in_window, attempt_id=budget.unresolved_attempt_id,
                    operator=True,
                )
            if budget.circuit_open:
                return self._report(
                    plan, RepairExecutionStatus.CIRCUIT_OPEN, "REPAIR_CIRCUIT_OPEN",
                    pre=pre, attempts=budget.attempts_in_window, operator=True,
                )
            if budget.duplicate_attempt_id is not None:
                return self._report(
                    plan, RepairExecutionStatus.DUPLICATE_PLAN, "PLAN_ALREADY_ATTEMPTED",
                    pre=pre, attempts=budget.attempts_in_window, attempt_id=budget.duplicate_attempt_id,
                )
            if budget.attempts_in_window >= self.policy.max_attempts:
                return self._report(
                    plan, RepairExecutionStatus.BUDGET_EXHAUSTED, "REPAIR_ATTEMPT_BUDGET_EXHAUSTED",
                    pre=pre, attempts=budget.attempts_in_window, operator=True,
                )
            if budget.last_attempt_at is not None:
                elapsed = (now - budget.last_attempt_at).total_seconds()
                if elapsed < self.policy.cooldown_seconds:
                    return self._report(
                        plan, RepairExecutionStatus.COOLDOWN, "REPAIR_COOLDOWN_ACTIVE",
                        pre=pre, attempts=budget.attempts_in_window,
                    )

            if plan.owner_approval_required:
                approval_intent = {
                    "plan_sha256": plan.plan_sha256,
                    "approval_id": approval["approval_id"],
                    "actor_id": approval["actor_id"],
                    "decision_id": approval["decision_id"],
                    "approved_actions": [plan.action.value],
                    "scope": _scope_for_plan(plan),
                    "expires_at": approval["expires_at"],
                }
                if not self._append(plan, "APPROVAL_CONSUMPTION_INTENT", approval_intent):
                    return self._report(
                        plan, RepairExecutionStatus.AUDIT_UNAVAILABLE,
                        "APPROVAL_INTENT_NOT_DURABLE", pre=pre, attempts=budget.attempts_in_window,
                    )
                try:
                    approval_accepted = self.approval_verifier.verify_and_consume(approval, plan)
                except Exception:
                    approval_accepted = None
                if approval_accepted is not True:
                    approval_status = "APPROVAL_VERIFICATION_UNKNOWN" if approval_accepted is None else "APPROVAL_REJECTED"
                    self._append(plan, approval_status, {
                        "plan_sha256": plan.plan_sha256,
                        "approval_id": approval["approval_id"],
                        "decision_id": approval["decision_id"],
                    })
                    return self._report(
                        plan, RepairExecutionStatus.DENIED,
                        approval_status, pre=pre, attempts=budget.attempts_in_window,
                        operator=approval_accepted is None,
                    )
                if not self._append(plan, "APPROVAL_ACCEPTED", approval_intent):
                    return self._report(
                        plan, RepairExecutionStatus.AUDIT_UNAVAILABLE,
                        "APPROVAL_CONSUMPTION_RECEIPT_NOT_DURABLE", pre=pre,
                        attempts=budget.attempts_in_window, operator=True,
                    )

            attempt_id = uuid.uuid4().hex
            idempotency_key = _sha256(f"repair-action\0{plan.plan_sha256}\0{attempt_id}")
            intent = {
                "attempt_id": attempt_id,
                "budget_key": budget_key,
                "plan_sha256": plan.plan_sha256,
                "handler_id": plan.handler_id,
                "action": plan.action.value,
                "fault_id": plan.fault.fault_id,
                "component_id": plan.fault.component_id,
                "reason_code": plan.fault.reason_code,
                "target_scope": plan.target_scope.to_dict(),
                "pre_probe_status": pre.status,
                "pre_probe_reason": pre.reason_code,
                "idempotency_key_sha256": idempotency_key,
                "attempt_number": budget.attempts_in_window + 1,
            }
            if not self._append(plan, "ACTION_INTENT", intent):
                return self._report(
                    plan, RepairExecutionStatus.AUDIT_UNAVAILABLE, "DURABLE_INTENT_NOT_RECORDED",
                    pre=pre, attempts=budget.attempts_in_window,
                )

            try:
                action_result = self.executor.execute(plan, idempotency_key=idempotency_key)
                if not isinstance(action_result, RepairActionResult):
                    raise TypeError("Repair executor returned an unsupported result.")
            except Exception:
                action_result = RepairActionResult(
                    RepairActionStatus.UNKNOWN_OUTCOME, failure_code="EXECUTOR_EXCEPTION",
                )

            if action_result.status is RepairActionStatus.UNKNOWN_OUTCOME:
                if not self._append(plan, "ACTION_OUTCOME", {
                    "attempt_id": attempt_id,
                    "budget_key": budget_key,
                    "plan_sha256": plan.plan_sha256,
                    "status": "UNKNOWN_OUTCOME",
                    "failure_code": action_result.failure_code,
                    "evidence_sha256": action_result.evidence_sha256,
                }):
                    return self._report(
                        plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ACTION_OUTCOME_NOT_DURABLE",
                        pre=pre, attempts=budget.attempts_in_window + 1, attempt_id=attempt_id,
                        operator=True,
                    )
                self._open_circuit(plan, budget_key, attempt_id, "UNKNOWN_OUTCOME")
                return self._report(
                    plan, RepairExecutionStatus.UNKNOWN_OUTCOME,
                    action_result.failure_code or "UNKNOWN_ACTION_OUTCOME",
                    pre=pre, attempts=budget.attempts_in_window + 1, attempt_id=attempt_id,
                    action=action_result, operator=True,
                )

            if action_result.status is RepairActionStatus.FAILED:
                if not self._append(plan, "ACTION_OUTCOME", {
                    "attempt_id": attempt_id,
                    "budget_key": budget_key,
                    "plan_sha256": plan.plan_sha256,
                    "status": "FAILED",
                    "failure_code": action_result.failure_code,
                    "evidence_sha256": action_result.evidence_sha256,
                }):
                    return self._report(
                        plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ACTION_OUTCOME_NOT_DURABLE",
                        pre=pre, attempts=budget.attempts_in_window + 1, attempt_id=attempt_id,
                        operator=True,
                    )
                self._maybe_open_circuit(plan, budget_key, attempt_id)
                return self._report(
                    plan, RepairExecutionStatus.FAILED, action_result.failure_code or "ACTION_FAILED",
                    pre=pre, attempts=budget.attempts_in_window + 1, attempt_id=attempt_id,
                    action=action_result,
                    operator=self._failure_streak(plan, budget_key) >= self.policy.circuit_breaker_failures,
                )

            if action_result.status is RepairActionStatus.NO_CHANGE:
                try:
                    post = self.health_service.check_probe(
                        plan.fault.component_id, correlation_id=plan.correlation_id,
                    )
                except Exception:
                    post = None
                recovered = post is not None and post.status == "HEALTHY"
                status = "ALREADY_HEALTHY" if recovered else "FAILED"
                durable = self._append(plan, "ACTION_OUTCOME", {
                    "attempt_id": attempt_id,
                    "budget_key": budget_key,
                    "plan_sha256": plan.plan_sha256,
                    "status": status,
                    "post_probe_status": post.status if post else "UNKNOWN",
                    "post_probe_reason": post.reason_code if post else "PROBE_UNAVAILABLE",
                    "evidence_sha256": action_result.evidence_sha256,
                })
                if not durable:
                    return self._report(
                        plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ACTION_OUTCOME_NOT_DURABLE",
                        pre=pre, post=post, attempts=budget.attempts_in_window + 1,
                        attempt_id=attempt_id, action=action_result, operator=True,
                    )
                if recovered:
                    return self._report(
                        plan, RepairExecutionStatus.ALREADY_HEALTHY, "FAULT_RECOVERED_WITHOUT_MUTATION",
                        pre=pre, post=post, attempts=budget.attempts_in_window + 1,
                        attempt_id=attempt_id, action=action_result,
                    )
                self._maybe_open_circuit(plan, budget_key, attempt_id)
                return self._report(
                    plan, RepairExecutionStatus.FAILED, "ACTION_DID_NOT_CHANGE_TARGET",
                    pre=pre, post=post, attempts=budget.attempts_in_window + 1,
                    attempt_id=attempt_id, action=action_result,
                )

            if not self._append(plan, "ACTION_APPLIED", {
                "attempt_id": attempt_id,
                "budget_key": budget_key,
                "plan_sha256": plan.plan_sha256,
                "before_state_sha256": action_result.before_evidence_sha256,
                "after_state_sha256": action_result.after_evidence_sha256,
                "evidence_sha256": action_result.evidence_sha256,
            }):
                return self._report(
                    plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ACTION_APPLIED_RECEIPT_NOT_DURABLE",
                    pre=pre, attempts=budget.attempts_in_window + 1, attempt_id=attempt_id,
                    action=action_result, operator=True,
                )

            try:
                post = self.health_service.check_probe(
                    plan.fault.component_id, correlation_id=plan.correlation_id,
                )
            except Exception:
                post = None
            if not self._append(plan, "PROBE_RECHECK", {
                "attempt_id": attempt_id,
                "budget_key": budget_key,
                "plan_sha256": plan.plan_sha256,
                "phase": "POST_ACTION",
                "component_id": plan.fault.component_id,
                "status": post.status if post else "UNKNOWN",
                "reason_code": post.reason_code if post else "PROBE_UNAVAILABLE",
            }):
                return self._report(
                    plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "POST_PROBE_RECEIPT_NOT_DURABLE",
                    pre=pre, post=post, attempts=budget.attempts_in_window + 1,
                    attempt_id=attempt_id, action=action_result, operator=True,
                )
            if post is not None and post.status == "HEALTHY":
                if not self._append(plan, "ACTION_OUTCOME", {
                    "attempt_id": attempt_id,
                    "budget_key": budget_key,
                    "plan_sha256": plan.plan_sha256,
                    "status": "SUCCEEDED",
                    "post_probe_status": post.status,
                    "post_probe_reason": post.reason_code,
                    "before_state_sha256": action_result.before_evidence_sha256,
                    "after_state_sha256": action_result.after_evidence_sha256,
                    "evidence_sha256": action_result.evidence_sha256,
                }):
                    return self._report(
                        plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ACTION_OUTCOME_NOT_DURABLE",
                        pre=pre, post=post, attempts=budget.attempts_in_window + 1,
                        attempt_id=attempt_id, action=action_result, operator=True,
                    )
                return self._report(
                    plan, RepairExecutionStatus.SUCCEEDED, "EXACT_PROBE_HEALTHY",
                    pre=pre, post=post, attempts=budget.attempts_in_window + 1,
                    attempt_id=attempt_id, action=action_result,
                )

            return self._rollback(
                plan, attempt_id, budget_key, idempotency_key,
                action_result, pre, post, budget.attempts_in_window + 1,
            )

    def _rollback(
        self,
        plan: RepairPlan,
        attempt_id: str,
        budget_key: str,
        idempotency_key: str,
        action_result: RepairActionResult,
        pre: ProbeObservation,
        post: ProbeObservation | None,
        attempts: int,
    ) -> RepairExecutionReport:
        if self.executor is None or not callable(getattr(self.executor, "rollback", None)):
            if not self._append(plan, "ACTION_OUTCOME", {
                "attempt_id": attempt_id, "budget_key": budget_key,
                "plan_sha256": plan.plan_sha256, "status": "ROLLBACK_FAILED",
                "failure_code": "ROLLBACK_ADAPTER_UNAVAILABLE",
            }):
                return self._report(
                    plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ROLLBACK_OUTCOME_NOT_DURABLE",
                    pre=pre, post=post, attempts=attempts, attempt_id=attempt_id,
                    action=action_result, operator=True,
                )
            self._maybe_open_circuit(plan, budget_key, attempt_id)
            return self._report(
                plan, RepairExecutionStatus.ROLLBACK_FAILED, "ROLLBACK_ADAPTER_UNAVAILABLE",
                pre=pre, post=post, attempts=attempts, attempt_id=attempt_id,
                action=action_result, operator=True,
            )

        rollback_key = _sha256(f"repair-rollback\0{plan.plan_sha256}\0{attempt_id}")
        if not self._append(plan, "ROLLBACK_INTENT", {
            "attempt_id": attempt_id,
            "budget_key": budget_key,
            "plan_sha256": plan.plan_sha256,
            "rollback_strategy": plan.rollback_strategy.value,
            "idempotency_key_sha256": rollback_key,
        }):
            return self._report(
                plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ROLLBACK_INTENT_NOT_DURABLE",
                pre=pre, post=post, attempts=attempts, attempt_id=attempt_id,
                action=action_result, operator=True,
            )
        try:
            rollback = self.executor.rollback(plan, action_result, idempotency_key=rollback_key)
            if not isinstance(rollback, RepairRollbackResult):
                raise TypeError("Repair rollback adapter returned an unsupported result.")
        except Exception:
            rollback = None

        if rollback is None:
            self._append(plan, "ROLLBACK_OUTCOME", {
                "attempt_id": attempt_id, "budget_key": budget_key,
                "plan_sha256": plan.plan_sha256, "status": "UNKNOWN_OUTCOME",
                "failure_code": "ROLLBACK_EXECUTOR_EXCEPTION",
            })
            self._open_circuit(plan, budget_key, attempt_id, "ROLLBACK_UNKNOWN_OUTCOME")
            return self._report(
                plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ROLLBACK_OUTCOME_UNKNOWN",
                pre=pre, post=post, attempts=attempts, attempt_id=attempt_id,
                action=action_result, operator=True,
            )

        restored_exactly = (
            rollback.status is RepairRollbackStatus.RESTORED
            and rollback.restored_state_sha256 == action_result.before_evidence_sha256
        )
        if not self._append(plan, "ROLLBACK_OUTCOME", {
            "attempt_id": attempt_id,
            "budget_key": budget_key,
            "plan_sha256": plan.plan_sha256,
            "status": rollback.status.value,
            "evidence_sha256": rollback.evidence_sha256,
            "restored_state_sha256": rollback.restored_state_sha256,
            "exact_pre_state_restored": restored_exactly,
            "failure_code": rollback.failure_code,
        }):
            return self._report(
                plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ROLLBACK_OUTCOME_NOT_DURABLE",
                pre=pre, post=post, attempts=attempts, attempt_id=attempt_id,
                action=action_result, rollback=rollback, operator=True,
            )

        try:
            after_rollback = self.health_service.check_probe(
                plan.fault.component_id, correlation_id=plan.correlation_id,
            )
        except Exception:
            after_rollback = None
        if not self._append(plan, "PROBE_RECHECK", {
            "attempt_id": attempt_id,
            "budget_key": budget_key,
            "plan_sha256": plan.plan_sha256,
            "phase": "POST_ROLLBACK",
            "component_id": plan.fault.component_id,
            "status": after_rollback.status if after_rollback else "UNKNOWN",
            "reason_code": after_rollback.reason_code if after_rollback else "PROBE_UNAVAILABLE",
        }):
            return self._report(
                plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "ROLLBACK_PROBE_RECEIPT_NOT_DURABLE",
                pre=pre, post=after_rollback, attempts=attempts, attempt_id=attempt_id,
                action=action_result, rollback=rollback, operator=True,
            )

        final_status = "ROLLED_BACK" if restored_exactly else "ROLLBACK_FAILED"
        if not self._append(plan, "ACTION_OUTCOME", {
            "attempt_id": attempt_id,
            "budget_key": budget_key,
            "plan_sha256": plan.plan_sha256,
            "status": final_status,
            "post_rollback_probe_status": after_rollback.status if after_rollback else "UNKNOWN",
            "post_rollback_probe_reason": after_rollback.reason_code if after_rollback else "PROBE_UNAVAILABLE",
            "rollback_evidence_sha256": rollback.evidence_sha256,
            "restored_state_sha256": rollback.restored_state_sha256,
        }):
            return self._report(
                plan, RepairExecutionStatus.UNKNOWN_OUTCOME, "FINAL_OUTCOME_NOT_DURABLE",
                pre=pre, post=after_rollback, attempts=attempts, attempt_id=attempt_id,
                action=action_result, rollback=rollback, operator=True,
            )
        self._maybe_open_circuit(plan, budget_key, attempt_id)
        return self._report(
            plan,
            RepairExecutionStatus.ROLLED_BACK if restored_exactly else RepairExecutionStatus.ROLLBACK_FAILED,
            "ROLLBACK_RESTORED_EXACT_PRE_STATE" if restored_exactly else "ROLLBACK_EVIDENCE_MISMATCH",
            pre=pre, post=after_rollback, attempts=attempts, attempt_id=attempt_id,
            action=action_result, rollback=rollback, operator=not restored_exactly,
        )

    def _verified_events_for_plan(self, plan: RepairPlan) -> tuple[Any, ...]:
        events = tuple(self.audit_journal.events())
        if events:
            latest = events[-1]
            if (
                getattr(latest, "correlation_id", None) != plan.correlation_id
                or str(getattr(latest, "source_revision", "")).lower() != plan.source_revision
            ):
                raise ValueError("Audit journal belongs to a different workflow revision/correlation.")
        return events

    def _append(self, plan: RepairPlan, suffix: str, details: Mapping[str, Any]) -> bool:
        try:
            self._verified_events_for_plan(plan)
            self.audit_journal.append(
                event_type=f"REPAIR.{suffix}",
                correlation_id=plan.correlation_id,
                source_revision=plan.source_revision,
                details=dict(details),
            )
            return True
        except Exception:
            return False

    def _budget_snapshot(
        self,
        events: Sequence[Any],
        plan: RepairPlan,
        budget_key: str,
        now: datetime,
    ) -> _BudgetSnapshot:
        repair_events = [
            event for event in events
            if getattr(event, "event_type", "").startswith("REPAIR.")
            and isinstance(getattr(event, "details", None), Mapping)
            and event.details.get("budget_key") == budget_key
        ]
        intents = [event for event in repair_events if event.event_type == "REPAIR.ACTION_INTENT"]
        outcomes = {
            event.details.get("attempt_id"): event
            for event in repair_events
            if event.event_type == "REPAIR.ACTION_OUTCOME"
            and isinstance(event.details.get("attempt_id"), str)
        }
        unresolved = next((
            event.details.get("attempt_id") for event in intents
            if event.details.get("attempt_id") not in outcomes
        ), None)
        duplicate = next((
            event.details.get("attempt_id") for event in intents
            if event.details.get("plan_sha256") == plan.plan_sha256
        ), None)

        recent: list[tuple[datetime, Any]] = []
        for event in intents:
            occurred = _parse_timestamp(event.occurred_at, "repair intent timestamp")
            age = (now - occurred).total_seconds()
            if age < -30:
                raise ValueError("repair journal contains a future-dated intent.")
            if 0 <= age <= self.policy.window_seconds:
                recent.append((occurred, event))
        latest = max((item[0] for item in recent), default=None)

        failure_streak = 0
        final_events = sorted(
            (event for event in repair_events if event.event_type == "REPAIR.ACTION_OUTCOME"),
            key=lambda event: _parse_timestamp(event.occurred_at, "repair outcome timestamp"),
        )
        for event in final_events:
            status = event.details.get("status")
            if status == "SUCCEEDED":
                failure_streak = 0
            elif status in {"FAILED", "UNKNOWN_OUTCOME", "ROLLED_BACK", "ROLLBACK_FAILED"}:
                failure_streak += 1

        circuit_open = any(event.event_type == "REPAIR.CIRCUIT_OPEN" for event in repair_events)
        circuit_open = circuit_open or failure_streak >= self.policy.circuit_breaker_failures
        return _BudgetSnapshot(
            len(recent), failure_streak, latest, unresolved, duplicate, circuit_open,
        )

    def _failure_streak(self, plan: RepairPlan, budget_key: str) -> int:
        events = self._verified_events_for_plan(plan)
        return self._budget_snapshot(events, plan, budget_key, self._now()).failure_streak

    def _maybe_open_circuit(self, plan: RepairPlan, budget_key: str, attempt_id: str) -> None:
        try:
            if self._failure_streak(plan, budget_key) >= self.policy.circuit_breaker_failures:
                self._open_circuit(plan, budget_key, attempt_id, "FAILURE_THRESHOLD_REACHED")
        except Exception:
            # The verified outcome remains durable; a later caller recomputes
            # the breaker from the journal and fails closed if it cannot.
            return

    def _open_circuit(self, plan: RepairPlan, budget_key: str, attempt_id: str, reason: str) -> None:
        try:
            events = self._verified_events_for_plan(plan)
            if any(
                getattr(event, "event_type", None) == "REPAIR.CIRCUIT_OPEN"
                and isinstance(getattr(event, "details", None), Mapping)
                and event.details.get("budget_key") == budget_key
                for event in events
            ):
                return
            self._append(plan, "CIRCUIT_OPEN", {
                "attempt_id": attempt_id,
                "budget_key": budget_key,
                "plan_sha256": plan.plan_sha256,
                "reason_code": reason,
                "operator_action_required": True,
            })
        except Exception:
            return

    @staticmethod
    def _budget_key(plan: RepairPlan) -> str:
        scope = plan.target_scope.to_dict()
        material = "\0".join((
            plan.fault.fault_id,
            plan.fault.component_id,
            plan.fault.reason_code,
            plan.handler_id,
            scope["resource_type"],
            scope["resource_id"],
        ))
        return _sha256(material)

    def _now(self) -> datetime:
        value = self._clock()
        if not isinstance(value, datetime) or value.tzinfo is None or value.utcoffset() is None:
            raise ValueError("repair execution clock must return a timezone-aware datetime.")
        return value.astimezone(timezone.utc)

    def _report(
        self,
        plan: RepairPlan,
        status: RepairExecutionStatus,
        reason_code: str,
        *,
        pre: ProbeObservation | None = None,
        post: ProbeObservation | None = None,
        attempts: int = 0,
        attempt_id: str | None = None,
        action: RepairActionResult | None = None,
        rollback: RepairRollbackResult | None = None,
        operator: bool = False,
    ) -> RepairExecutionReport:
        return RepairExecutionReport(
            plan_sha256=plan.plan_sha256,
            status=status,
            reason_code=reason_code if _CODE_RE.fullmatch(reason_code) else "INTERNAL_FAILURE",
            attempt_id=attempt_id,
            attempts_in_window=attempts,
            pre_probe_status=pre.status if pre else None,
            pre_probe_reason=pre.reason_code if pre else None,
            post_probe_status=post.status if post else None,
            post_probe_reason=post.reason_code if post else None,
            action_evidence_sha256=action.evidence_sha256 if action else None,
            before_state_sha256=action.before_evidence_sha256 if action else None,
            after_state_sha256=action.after_evidence_sha256 if action else None,
            rollback_evidence_sha256=rollback.evidence_sha256 if rollback else None,
            operator_action_required=operator,
        )


__all__ = [
    "RepairActionResult",
    "RepairActionStatus",
    "RepairApprovalVerifier",
    "RepairAuthorizationVerifier",
    "RepairExecutionController",
    "RepairExecutionPolicy",
    "RepairExecutionReport",
    "RepairExecutionStatus",
    "RepairExecutor",
    "RepairRollbackResult",
    "RepairRollbackStatus",
]
