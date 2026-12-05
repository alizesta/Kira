"""Bounded outcome vocabulary for capability calls (HNS-072)."""
from enum import Enum

from ...tools import registry as r


class Outcome(str, Enum):
    SUCCESS = "success"
    DENIED = "denied"
    NEEDS_APPROVAL = "needs_approval"
    TIMEOUT = "timeout"
    CANCELLED = "cancelled"
    UNAVAILABLE = "unavailable"
    FAILED = "failed"                  # nothing changed
    UNCERTAIN = "uncertain"            # a mutating call failed: the world may have changed


_DIRECT = {r.OK: Outcome.SUCCESS, r.DENIED: Outcome.DENIED, r.NEEDS_CONFIRM: Outcome.NEEDS_APPROVAL,
           r.BAD_ARGS: Outcome.FAILED, r.UNKNOWN: Outcome.UNAVAILABLE, "timeout": Outcome.TIMEOUT,
           "cancelled": Outcome.CANCELLED, "unavailable": Outcome.UNAVAILABLE}


def outcome_of(result) -> Outcome:
    """Unrecognised statuses are failures, never successes."""
    known = _DIRECT.get(result.status)
    if known is not None:
        if known in (Outcome.TIMEOUT, Outcome.CANCELLED) and result.level > r.READ:
            return Outcome.UNCERTAIN
        return known
    return Outcome.UNCERTAIN if result.level > r.READ else Outcome.FAILED
