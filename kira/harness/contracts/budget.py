"""Budget contract (HNS-013)."""
from __future__ import annotations

from dataclasses import dataclass
import time


@dataclass(frozen=True)
class Budget:
    """Per-run limits (HNS-032). Only active time counts: waiting for approval does not."""
    max_turns: int
    max_active_seconds: int


@dataclass
class BudgetState:
    """Mutable budget state during a run."""
    turns_left: int
    time_left_seconds: float
    started_at: float
    paused_at: float | None = None

    @classmethod
    def new(cls, budget: Budget) -> "BudgetState":
        now = time.monotonic()
        return cls(
            turns_left=budget.max_turns,
            time_left_seconds=budget.max_active_seconds,
            started_at=now,
        )

    def consume_turn(self) -> str | None:
        """Consume one turn. Returns error message if exhausted, None otherwise."""
        if self.turns_left <= 0:
            return "turn budget exhausted"
        if self.time_left_seconds <= 0:
            return "time budget exhausted"
        self.turns_left -= 1
        return None

    def pause(self) -> None:
        """Pause the budget (stop counting active time)."""
        if self.paused_at is None:
            self.paused_at = time.monotonic()

    def resume(self) -> None:
        """Resume the budget (resume counting active time)."""
        if self.paused_at is not None:
            elapsed = time.monotonic() - self.paused_at
            self.time_left_seconds = max(0, self.time_left_seconds - elapsed)
            self.paused_at = None

    def is_expired(self) -> bool:
        """Check if budget is expired."""
        if self.paused_at is not None:
            return self.time_left_seconds <= 0
        elapsed = time.monotonic() - self.started_at
        return elapsed >= self.time_left_seconds
