"""Worker CPU/RAM/disk/output budgets with typed exhaustion (HNS-110). No fallback to unbounded host execution."""
from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class WorkerBudget:
    cpu_seconds: float = 60.0
    ram_mb: int = 512
    disk_mb: int = 256
    output_bytes: int = 1_000_000

    def __post_init__(self):
        if min(self.cpu_seconds, self.ram_mb, self.disk_mb, self.output_bytes) <= 0:
            raise ValueError("worker budgets must be positive")


class BudgetExhausted(RuntimeError):
    def __init__(self, resource: str, used, limit):
        super().__init__(f"worker {resource} budget exhausted ({used} > {limit})")
        self.resource, self.used, self.limit = resource, used, limit


def check(budget: WorkerBudget | None, *, cpu_seconds=0.0, ram_mb=0, disk_mb=0, output_bytes=0) -> None:
    """Raises BudgetExhausted for the first exceeded resource; a missing budget refuses to run instead of running unbounded."""
    if budget is None:
        raise BudgetExhausted("budget", "missing", "required")
    for name, used in (("cpu_seconds", cpu_seconds), ("ram_mb", ram_mb), ("disk_mb", disk_mb), ("output_bytes", output_bytes)):
        if used > getattr(budget, name):
            raise BudgetExhausted(name, used, getattr(budget, name))
