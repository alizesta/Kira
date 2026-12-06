"""Vision freshness and privacy boundary (HNS-132). A frame is evidence only while opted in, fresh and foreground-checked."""
from __future__ import annotations

FRESH, STALE, UNKNOWN, BLOCKED = "fresh", "stale", "unknown", "blocked"
DEFAULT_MAX_AGE = 15.0


def label(*, opted_in: bool, age_seconds: float | None, foreground_ok: bool | None, private: bool = False,
          max_age: float = DEFAULT_MAX_AGE) -> str:
    if not opted_in or private:
        return BLOCKED
    if age_seconds is None or foreground_ok is None:
        return UNKNOWN
    if not foreground_ok:
        return BLOCKED
    return FRESH if age_seconds <= max_age else STALE


def usable(state: str) -> bool:
    return state == FRESH


def may_persist_raw_frame() -> bool:
    return False                                         # raw frames stay in RAM only
