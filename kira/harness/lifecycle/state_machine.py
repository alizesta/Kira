"""The only Run transition authority (HNS-025/026)."""
from __future__ import annotations

from dataclasses import replace

from ..contracts.run import Run, RunStatus as S

TERMINAL = frozenset({S.COMPLETED, S.FAILED, S.CANCELLED, S.EXPIRED, S.SAFE_STOP, S.RECOVERY_REQUIRED})
_NEXT = {
    S.CREATED: {S.ADMITTED},
    S.ADMITTED: {S.CONTEXT_READY},
    S.CONTEXT_READY: {S.MODEL_TURN},
    S.MODEL_TURN: {S.ACTION_PENDING, S.FINALIZING},
    S.ACTION_PENDING: {S.POLICY_CHECK},
    S.POLICY_CHECK: {S.ACTION_RUNNING, S.APPROVAL_REQUIRED, S.ACTION_RESULT},  # ACTION_RESULT = denied
    S.APPROVAL_REQUIRED: {S.PAUSED},
    S.PAUSED: {S.POLICY_CHECK, S.ACTION_RESULT},  # approval is re-checked; rejection returns a result
    S.ACTION_RUNNING: {S.ACTION_RESULT},
    S.ACTION_RESULT: {S.MODEL_TURN, S.FINALIZING},
    S.FINALIZING: {S.COMPLETED},
}


class IllegalTransition(ValueError):
    pass


def transition(run: Run, target: S, expected_sequence: int) -> Run:
    if expected_sequence != run.sequence:
        raise IllegalTransition(f"stale sequence {expected_sequence}, current {run.sequence}")
    if run.status in TERMINAL or (target not in TERMINAL - {S.COMPLETED} and target not in _NEXT.get(run.status, ())):
        raise IllegalTransition(f"{run.status.value} -> {target.value}")
    return replace(run, status=target, sequence=run.sequence + 1)
