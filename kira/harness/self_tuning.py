"""Brain self-tuning proposals (HNS-181): accepted only if the eval score improves and the owner approves."""
from __future__ import annotations

from dataclasses import dataclass

KINDS = ("prompt", "tool_description", "model_route")


@dataclass(frozen=True)
class Proposal:
    kind: str
    target: str
    change: str

    def __post_init__(self):
        if self.kind not in KINDS:
            raise ValueError(f"unknown proposal kind: {self.kind}")


def accept(proposal: Proposal, baseline: float, candidate: float, owner_approved: bool) -> bool:
    return bool(owner_approved) and candidate > baseline
