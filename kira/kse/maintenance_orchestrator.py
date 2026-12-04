"""Owner-controlled maintenance lifecycle state machine for KSE-10.1.

The orchestrator records and gates lifecycle transitions only. It does not
schedule work, grant capabilities, execute tools, mutate files or deploy code.
"""
from __future__ import annotations

import re
import threading
from dataclasses import dataclass
from enum import Enum
from typing import Any, Mapping, Protocol

from .workflow_lifecycle import AuditJournal, WorkflowLifecycleError


_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA256_RE = re.compile(r"^[a-f0-9]{64}$")
_REVISION_RE = re.compile(r"^[a-fA-F0-9]{7,64}$")


class MaintenanceError(RuntimeError):
    """A maintenance lifecycle transition was rejected or could not be audited."""


class MaintenanceState(str, Enum):
    CREATED = "CREATED"
    INSPECTING = "INSPECTING"
    DIAGNOSING = "DIAGNOSING"
    PROPOSING = "PROPOSING"
    AWAITING_APPROVAL = "AWAITING_APPROVAL"
    STAGING = "STAGING"
    VALIDATING = "VALIDATING"
    READY = "READY"
    DEPLOYING = "DEPLOYING"
    VERIFYING = "VERIFYING"
    REPORTING = "REPORTING"
    PAUSED = "PAUSED"
    CANCEL_REQUESTED = "CANCEL_REQUESTED"
    CANCELLED = "CANCELLED"
    DENIED = "DENIED"
    EMERGENCY_STOP_REQUESTED = "EMERGENCY_STOP_REQUESTED"
    EMERGENCY_STOPPED = "EMERGENCY_STOPPED"
    COMPLETED = "COMPLETED"
    FAILED = "FAILED"


_TERMINAL = {
    MaintenanceState.CANCELLED, MaintenanceState.DENIED,
    MaintenanceState.EMERGENCY_STOPPED, MaintenanceState.COMPLETED,
    MaintenanceState.FAILED,
}
_ACTIVE = {
    MaintenanceState.CREATED, MaintenanceState.INSPECTING,
    MaintenanceState.DIAGNOSING, MaintenanceState.PROPOSING,
    MaintenanceState.AWAITING_APPROVAL, MaintenanceState.STAGING,
    MaintenanceState.VALIDATING, MaintenanceState.READY,
    MaintenanceState.DEPLOYING, MaintenanceState.VERIFYING,
    MaintenanceState.REPORTING,
}


class MaintenanceApprovalVerifier(Protocol):
    def verify_and_consume(
        self, approval: Mapping[str, Any], *, task_id: str,
        source_revision: str, correlation_id: str,
    ) -> bool:
        """Authenticate the owner and durably consume the exact one-time approval."""


@dataclass(frozen=True)
class MaintenanceSnapshot:
    task_id: str
    state: MaintenanceState
    source_revision: str
    correlation_id: str
    approved: bool
    validation_sha256: str | None
    validation_passed: bool
    resume_state: MaintenanceState | None
    last_event_id: str | None


class SelfMaintenanceOrchestrator:
    """Persisted, explicit state machine with owner pause/cancel/deny/stop controls."""

    def __init__(
        self,
        *,
        task_id: str,
        journal: AuditJournal,
        source_revision: str,
        correlation_id: str,
        approval_verifier: MaintenanceApprovalVerifier | None = None,
    ) -> None:
        if not _ID_RE.fullmatch(task_id or ""):
            raise MaintenanceError("Maintenance task identifier is invalid.")
        if not _REVISION_RE.fullmatch(source_revision or "") or not _ID_RE.fullmatch(correlation_id or ""):
            raise MaintenanceError("Maintenance source revision or correlation ID is invalid.")
        self.task_id = task_id
        self.journal = journal
        self.source_revision = source_revision
        self.correlation_id = correlation_id
        self.approval_verifier = approval_verifier
        self._lock = threading.RLock()
        self.state = MaintenanceState.CREATED
        self._approved = False
        self._validation_sha256: str | None = None
        self._validation_passed = False
        self._resume_state: MaintenanceState | None = None
        self._last_event_id: str | None = None

        events = journal.events()
        matching = [
            event for event in events
            if event.event_type.startswith("MAINTENANCE_")
            and event.details.get("task_id") == task_id
        ]
        if matching:
            if any(
                event.source_revision != source_revision
                or event.correlation_id != correlation_id
                for event in matching
            ):
                raise MaintenanceError("Existing maintenance audit history belongs to a different revision/correlation.")
            self._replay(matching)
            self._recover_interrupted()
        else:
            self._record("MAINTENANCE_CREATED", {
                "task_id": task_id, "state": self.state.value,
            })

    @property
    def snapshot(self) -> MaintenanceSnapshot:
        with self._lock:
            return MaintenanceSnapshot(
                task_id=self.task_id,
                state=self.state,
                source_revision=self.source_revision,
                correlation_id=self.correlation_id,
                approved=self._approved,
                validation_sha256=self._validation_sha256,
                validation_passed=self._validation_passed,
                resume_state=self._resume_state,
                last_event_id=self._last_event_id,
            )

    def start_inspection(self) -> MaintenanceState:
        return self._transition(
            {MaintenanceState.CREATED}, MaintenanceState.INSPECTING,
            "MAINTENANCE_INSPECTION_STARTED",
        )

    def finish_inspection(self, evidence_sha256: str) -> MaintenanceState:
        self._require_digest(evidence_sha256, "inspection evidence")
        return self._transition(
            {MaintenanceState.INSPECTING}, MaintenanceState.DIAGNOSING,
            "MAINTENANCE_INSPECTION_COMPLETED", {"evidence_sha256": evidence_sha256},
        )

    def finish_diagnosis(self, evidence_sha256: str) -> MaintenanceState:
        self._require_digest(evidence_sha256, "diagnosis evidence")
        return self._transition(
            {MaintenanceState.DIAGNOSING}, MaintenanceState.PROPOSING,
            "MAINTENANCE_DIAGNOSIS_COMPLETED", {"evidence_sha256": evidence_sha256},
        )

    def submit_proposal(self, proposal_sha256: str) -> MaintenanceState:
        self._require_digest(proposal_sha256, "proposal")
        return self._transition(
            {MaintenanceState.PROPOSING}, MaintenanceState.AWAITING_APPROVAL,
            "MAINTENANCE_APPROVAL_REQUESTED", {"proposal_sha256": proposal_sha256},
        )

    def approve(self, approval: Mapping[str, Any]) -> MaintenanceState:
        with self._lock:
            self._require_state({MaintenanceState.AWAITING_APPROVAL})
            if self.approval_verifier is None:
                raise MaintenanceError("Trusted owner approval verifier is unavailable.")
            if not isinstance(approval, Mapping):
                raise MaintenanceError("Typed owner approval evidence is required.")
            self._record("MAINTENANCE_APPROVAL_ATTEMPTED", {
                "task_id": self.task_id,
                "approval_id": str(approval.get("approval_id", ""))[:128],
            })
            if not self.approval_verifier.verify_and_consume(
                approval, task_id=self.task_id,
                source_revision=self.source_revision,
                correlation_id=self.correlation_id,
            ):
                self._record("MAINTENANCE_APPROVAL_REJECTED", {"task_id": self.task_id})
                raise MaintenanceError("Owner approval was rejected or already consumed.")
            self._record("MAINTENANCE_APPROVED", {
                "task_id": self.task_id, "approval_id": str(approval.get("approval_id", ""))[:128],
            })
            self._approved = True
            return self.state

    def deny(self, reason_code: str) -> MaintenanceState:
        if not _ID_RE.fullmatch(reason_code or ""):
            raise MaintenanceError("Denial reason code is invalid.")
        return self._transition(
            {MaintenanceState.AWAITING_APPROVAL}, MaintenanceState.DENIED,
            "MAINTENANCE_DENIED", {"reason_code": reason_code},
        )

    def begin_staging(self) -> MaintenanceState:
        with self._lock:
            self._require_state({MaintenanceState.AWAITING_APPROVAL})
            if not self._approved:
                raise MaintenanceError("Staging is blocked until the one-time owner approval is consumed.")
            return self._transition_locked(
                MaintenanceState.STAGING, "MAINTENANCE_STAGING_STARTED",
            )

    def begin_validation(self) -> MaintenanceState:
        return self._transition(
            {MaintenanceState.STAGING}, MaintenanceState.VALIDATING,
            "MAINTENANCE_VALIDATION_STARTED",
        )

    def record_validation(self, *, report_sha256: str, passed: bool) -> MaintenanceState:
        self._require_digest(report_sha256, "validation report")
        if not isinstance(passed, bool):
            raise MaintenanceError("Validation outcome must be an explicit boolean.")
        with self._lock:
            self._require_state({MaintenanceState.VALIDATING})
            target = MaintenanceState.READY if passed else MaintenanceState.FAILED
            self._record("MAINTENANCE_VALIDATION_RECORDED", {
                "task_id": self.task_id, "from": self.state.value,
                "to": target.value, "report_sha256": report_sha256,
                "passed": passed,
            })
            self._validation_sha256 = report_sha256
            self._validation_passed = passed
            self.state = target
            return self.state

    def begin_deployment(self) -> MaintenanceState:
        with self._lock:
            self._require_state({MaintenanceState.READY})
            if not self._approved or not self._validation_passed or not self._validation_sha256:
                raise MaintenanceError("Deployment requires consumed owner approval and a passing validation report.")
            return self._transition_locked(
                MaintenanceState.DEPLOYING, "MAINTENANCE_DEPLOYMENT_STARTED",
            )

    def deployment_activated(self, activation_sha256: str) -> MaintenanceState:
        self._require_digest(activation_sha256, "activation evidence")
        return self._transition(
            {MaintenanceState.DEPLOYING}, MaintenanceState.VERIFYING,
            "MAINTENANCE_DEPLOYMENT_ACTIVATED",
            {"activation_sha256": activation_sha256},
        )

    def verification_completed(self, evidence_sha256: str, *, healthy: bool) -> MaintenanceState:
        self._require_digest(evidence_sha256, "health evidence")
        if not isinstance(healthy, bool):
            raise MaintenanceError("Health outcome must be an explicit boolean.")
        target = MaintenanceState.REPORTING if healthy else MaintenanceState.FAILED
        return self._transition(
            {MaintenanceState.VERIFYING}, target,
            "MAINTENANCE_HEALTH_VERIFIED" if healthy else "MAINTENANCE_HEALTH_FAILED",
            {"health_evidence_sha256": evidence_sha256, "healthy": healthy},
        )

    def complete(self, report_sha256: str) -> MaintenanceState:
        self._require_digest(report_sha256, "maintenance report")
        return self._transition(
            {MaintenanceState.REPORTING}, MaintenanceState.COMPLETED,
            "MAINTENANCE_COMPLETED", {"report_sha256": report_sha256},
        )

    def pause(self, reason_code: str = "OWNER_PAUSE") -> MaintenanceState:
        if not _ID_RE.fullmatch(reason_code or ""):
            raise MaintenanceError("Pause reason code is invalid.")
        with self._lock:
            self._require_state(_ACTIVE)
            if self.state in {MaintenanceState.DEPLOYING, MaintenanceState.VERIFYING}:
                raise MaintenanceError("Deployment/verification is in flight; use emergency_stop and await safe-stop acknowledgement.")
            self._resume_state = self.state
            self._record("MAINTENANCE_PAUSED", {
                "task_id": self.task_id, "from": self.state.value,
                "resume_state": self.state.value, "reason_code": reason_code,
            })
            self.state = MaintenanceState.PAUSED
            return self.state

    def resume(self) -> MaintenanceState:
        with self._lock:
            self._require_state({MaintenanceState.PAUSED})
            if self._resume_state is None or self._resume_state not in _ACTIVE:
                raise MaintenanceError("Paused workflow has no safe resumable checkpoint.")
            target = self._resume_state
            self._record("MAINTENANCE_RESUMED", {
                "task_id": self.task_id, "from": self.state.value, "to": target.value,
            })
            self.state = target
            self._resume_state = None
            return self.state

    def cancel(self, reason_code: str = "OWNER_CANCEL") -> MaintenanceState:
        if not _ID_RE.fullmatch(reason_code or ""):
            raise MaintenanceError("Cancellation reason code is invalid.")
        with self._lock:
            self._require_state(_ACTIVE | {MaintenanceState.PAUSED})
            if self.state in {MaintenanceState.DEPLOYING, MaintenanceState.VERIFYING}:
                self._record("MAINTENANCE_CANCEL_REQUESTED", {
                    "task_id": self.task_id, "reason_code": reason_code,
                    "requires_safe_stop_ack": True,
                })
                self.state = MaintenanceState.CANCEL_REQUESTED
                return self.state
            self._record("MAINTENANCE_CANCELLED", {
                "task_id": self.task_id, "reason_code": reason_code,
            })
            self.state = MaintenanceState.CANCELLED
            return self.state

    def emergency_stop(self, reason_code: str = "OWNER_EMERGENCY_STOP") -> MaintenanceState:
        if not _ID_RE.fullmatch(reason_code or ""):
            raise MaintenanceError("Emergency-stop reason code is invalid.")
        with self._lock:
            self._require_state(_ACTIVE | {MaintenanceState.PAUSED, MaintenanceState.CANCEL_REQUESTED})
            self._record("MAINTENANCE_EMERGENCY_STOP_REQUESTED", {
                "task_id": self.task_id, "reason_code": reason_code,
                "requires_safe_stop_ack": True,
            })
            self.state = MaintenanceState.EMERGENCY_STOP_REQUESTED
            return self.state

    def acknowledge_safe_stop(self, evidence_sha256: str) -> MaintenanceState:
        self._require_digest(evidence_sha256, "safe-stop evidence")
        with self._lock:
            self._require_state({
                MaintenanceState.CANCEL_REQUESTED,
                MaintenanceState.EMERGENCY_STOP_REQUESTED,
            })
            target = (
                MaintenanceState.CANCELLED
                if self.state is MaintenanceState.CANCEL_REQUESTED
                else MaintenanceState.EMERGENCY_STOPPED
            )
            self._record("MAINTENANCE_SAFE_STOP_ACKNOWLEDGED", {
                "task_id": self.task_id, "from": self.state.value,
                "to": target.value, "evidence_sha256": evidence_sha256,
            })
            self.state = target
            return self.state

    def fail(self, reason_code: str) -> MaintenanceState:
        if not _ID_RE.fullmatch(reason_code or ""):
            raise MaintenanceError("Failure reason code is invalid.")
        with self._lock:
            self._require_state(_ACTIVE | {MaintenanceState.PAUSED})
            if self.state in {MaintenanceState.DEPLOYING, MaintenanceState.VERIFYING}:
                raise MaintenanceError("Deployment outcome may be uncertain; request emergency stop and reconcile with KSE-06.")
            self._record("MAINTENANCE_FAILED", {
                "task_id": self.task_id, "from": self.state.value,
                "reason_code": reason_code,
            })
            self.state = MaintenanceState.FAILED
            return self.state

    def _transition(
        self, allowed: set[MaintenanceState], target: MaintenanceState,
        event_type: str, details: Mapping[str, Any] | None = None,
    ) -> MaintenanceState:
        with self._lock:
            self._require_state(allowed)
            return self._transition_locked(target, event_type, details)

    def _transition_locked(
        self, target: MaintenanceState, event_type: str,
        details: Mapping[str, Any] | None = None,
    ) -> MaintenanceState:
        self._record(event_type, {
            "task_id": self.task_id, "from": self.state.value,
            "to": target.value, **dict(details or {}),
        })
        self.state = target
        return self.state

    def _record(self, event_type: str, details: Mapping[str, Any]) -> None:
        try:
            event = self.journal.append(
                event_type=event_type,
                correlation_id=self.correlation_id,
                source_revision=self.source_revision,
                details=details,
            )
        except (OSError, WorkflowLifecycleError, ValueError) as exc:
            raise MaintenanceError("Maintenance audit append failed; state transition was not committed.") from exc
        self._last_event_id = event.event_id

    def _replay(self, events) -> None:
        for event in events:
            details = dict(event.details)
            if details.get("task_id") != self.task_id:
                continue
            try:
                self.state = MaintenanceState(details.get("to", details.get("state", self.state.value)))
            except (TypeError, ValueError) as exc:
                raise MaintenanceError("Maintenance audit contains an unknown state.") from exc
            if event.event_type == "MAINTENANCE_PAUSED":
                self.state = MaintenanceState.PAUSED
                self._resume_state = MaintenanceState(details.get("resume_state"))
            elif event.event_type == "MAINTENANCE_RECOVERED_PAUSED":
                self.state = MaintenanceState.PAUSED
                self._resume_state = MaintenanceState(details.get("resume_state"))
            elif event.event_type == "MAINTENANCE_APPROVED":
                self._approved = True
            elif event.event_type == "MAINTENANCE_VALIDATION_RECORDED":
                self._validation_sha256 = details.get("report_sha256")
                self._validation_passed = details.get("passed") is True
            elif event.event_type == "MAINTENANCE_RESUMED":
                self._resume_state = None
            elif event.event_type in {"MAINTENANCE_CANCELLED", "MAINTENANCE_DENIED"}:
                self.state = MaintenanceState.CANCELLED if event.event_type == "MAINTENANCE_CANCELLED" else MaintenanceState.DENIED
            elif event.event_type in {
                "MAINTENANCE_EMERGENCY_STOP_REQUESTED",
                "MAINTENANCE_RECOVERY_REQUIRES_OWNER_RECONCILIATION",
            }:
                self.state = MaintenanceState.EMERGENCY_STOP_REQUESTED
            elif event.event_type == "MAINTENANCE_CANCEL_REQUESTED":
                self.state = MaintenanceState.CANCEL_REQUESTED
            elif event.event_type == "MAINTENANCE_SAFE_STOP_ACKNOWLEDGED":
                self.state = MaintenanceState(details["to"])
            elif event.event_type == "MAINTENANCE_FAILED":
                self.state = MaintenanceState.FAILED
            self._last_event_id = event.event_id

    def _recover_interrupted(self) -> None:
        if self.state in {
            MaintenanceState.INSPECTING, MaintenanceState.DIAGNOSING,
            MaintenanceState.PROPOSING, MaintenanceState.STAGING,
            MaintenanceState.VALIDATING, MaintenanceState.READY,
        }:
            self._resume_state = self.state
            self._record("MAINTENANCE_RECOVERED_PAUSED", {
                "task_id": self.task_id, "from": self.state.value,
                "resume_state": self.state.value,
                "reason_code": "PROCESS_INTERRUPTED",
            })
            self.state = MaintenanceState.PAUSED
        elif self.state in {MaintenanceState.DEPLOYING, MaintenanceState.VERIFYING}:
            self._record("MAINTENANCE_RECOVERY_REQUIRES_OWNER_RECONCILIATION", {
                "task_id": self.task_id, "from": self.state.value,
                "to": MaintenanceState.EMERGENCY_STOP_REQUESTED.value,
                "reason_code": "DEPLOYMENT_OUTCOME_UNCERTAIN",
            })
            self.state = MaintenanceState.EMERGENCY_STOP_REQUESTED

    @staticmethod
    def _require_digest(value: str, label: str) -> None:
        if not isinstance(value, str) or not _SHA256_RE.fullmatch(value):
            raise MaintenanceError(f"{label} SHA-256 is invalid.")

    def _require_state(self, allowed: set[MaintenanceState]) -> None:
        if self.state not in allowed:
            raise MaintenanceError(f"Operation is not allowed in maintenance state {self.state.value}.")
