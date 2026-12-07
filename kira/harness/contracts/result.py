"""Bounded outcome vocabulary for capability calls (HNS-072)."""
from enum import Enum

from ...tools import registry as r

RESULT_TEXT_LIMIT = 4000               # one result never floods the model context or the chat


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

_LABELS = {Outcome.DENIED: "اجازه داده نشد", Outcome.NEEDS_APPROVAL: "منتظر تأیید", Outcome.TIMEOUT: "زمان تمام شد",
           Outcome.CANCELLED: "لغو شد", Outcome.UNAVAILABLE: "در دسترس نیست", Outcome.FAILED: "انجام نشد",
           Outcome.UNCERTAIN: "نتیجه نامعلوم است؛ وضعیت را بررسی کن"}


def outcome_of(result) -> Outcome:
    """Unrecognised statuses are failures, never successes."""
    known = _DIRECT.get(result.status)
    if known is not None:
        if known in (Outcome.TIMEOUT, Outcome.CANCELLED) and result.level > r.READ:
            return Outcome.UNCERTAIN
        return known
    return Outcome.UNCERTAIN if result.level > r.READ else Outcome.FAILED


def stamp(result) -> Outcome:
    """Attach the standard outcome to a result so every consumer reads one vocabulary instead of legacy statuses."""
    outcome = outcome_of(result)
    result.outcome = outcome
    return outcome


def describe(result, limit: int = RESULT_TEXT_LIMIT) -> str:
    """One bounded user-facing line for a result, identical wherever a Run reports it."""
    outcome = outcome_of(result)
    text = str(result.text or "")
    if len(text) > limit:
        text = text[:limit].rstrip() + " …"
    if outcome == Outcome.SUCCESS:
        return f"✅ {text}"
    if outcome == Outcome.NEEDS_APPROVAL:
        return f"⏸ {text}"
    return f"❌ {_LABELS[outcome]}: {text}"
