"""Invocation contract (HNS-013)."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True)
class Invocation:
    """A single tool invocation from the model."""
    tool: str
    args: dict[str, Any]


@dataclass(frozen=True)
class InvocationResult:
    """Result of a tool invocation."""
    tool: str
    status: str
    text: str
    args: dict[str, Any]
    level: int
    ms: int
    summary: str = ""
    cached: bool = False


OK = "ok"
ERROR = "error"
DENIED = "denied"
NEEDS_CONFIRM = "needs_confirmation"
BAD_ARGS = "bad_args"
UNKNOWN = "unknown_tool"
