"""Event contract (HNS-013)."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True)
class RunEvent:
    """Ordered lifecycle event emitted by the Harness (HNS-033)."""
    sequence: int
    status: str
    run_id: str
    timestamp: int
    payload: dict[str, Any] | None = None


@dataclass(frozen=True)
class EventBatch:
    """Bounded ordered batch of run events."""
    events: tuple[RunEvent, ...]
    truncated: bool = False


MAX_EVENTS_PER_RUN = 256
