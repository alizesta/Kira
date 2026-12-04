"""Run transitions are decided only by the Rust core (rust/kira_harness_core)."""
from __future__ import annotations

from dataclasses import replace

from ..contracts.run import Run, RunStatus as S

TERMINAL = frozenset({S.COMPLETED, S.FAILED, S.CANCELLED, S.EXPIRED, S.SAFE_STOP, S.RECOVERY_REQUIRED})


class IllegalTransition(ValueError):
    pass


def transition(run: Run, target: S, expected_sequence: int) -> Run:
    import kira_harness_core                               # imported here: only Harness turns need the native core
    try:
        sequence = kira_harness_core.transition(run.status.value, target.value, run.sequence, expected_sequence)
    except ValueError as exc:
        raise IllegalTransition(str(exc)) from None
    return replace(run, status=target, sequence=sequence)
