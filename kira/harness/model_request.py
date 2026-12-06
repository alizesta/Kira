"""Provider-neutral model request (HNS-053)."""
from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True)
class ModelRequest:
    run_id: str
    character_id: str
    profile: str
    messages: tuple
    tools: tuple = ()
    max_output_tokens: int = 4096
    deadline_seconds: float = 60.0
    route: str = ""                      # explicit route only; empty = Route Manager decides
    cancelled: object = field(default=None, compare=False)   # callable -> bool

    def __post_init__(self):
        if not self.run_id or not self.character_id:
            raise ValueError("run_id و character_id لازم است.")
        if not 1 <= self.max_output_tokens <= 200_000:
            raise ValueError("سقف توکن خروجی نامعتبر است.")
        if not 0 < self.deadline_seconds <= 3600:
            raise ValueError("مهلت نامعتبر است.")

    def is_cancelled(self) -> bool:
        return bool(self.cancelled()) if callable(self.cancelled) else False
