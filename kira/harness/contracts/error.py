"""Error contract (HNS-013)."""
from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from typing import Any


class ErrorCode(str, Enum):
    """Standardized error codes for the Harness."""
    INVALID_INPUT = "invalid_input"
    INVALID_TRANSITION = "invalid_transition"
    STALE_SEQUENCE = "stale_sequence"
    BUDGET_EXHAUSTED = "budget_exhausted"
    POLICY_DENIED = "policy_denied"
    APPROVAL_REQUIRED = "approval_required"
    APPROVAL_EXPIRED = "approval_expired"
    APPROVAL_TAMPERED = "approval_tampered"
    TOOL_UNKNOWN = "tool_unknown"
    TOOL_BAD_ARGS = "tool_bad_args"
    TOOL_ERROR = "tool_error"
    TOOL_TIMEOUT = "tool_timeout"
    MODEL_ERROR = "model_error"
    MODEL_CANCELLED = "model_cancelled"
    RECOVERY_REQUIRED = "recovery_required"
    CANCELLED = "cancelled"
    INTERNAL_ERROR = "internal_error"


@dataclass(frozen=True)
class HarnessError:
    """Structured error for the Harness."""
    code: ErrorCode
    message: str
    details: dict[str, Any] | None = None
    recoverable: bool = False


@dataclass(frozen=True)
class RecoveryInfo:
    """Information needed for recovery after an uncertain outcome."""
    run_id: str
    tool: str
    args: dict[str, Any]
    error: str
    side_effect_possible: bool


# Convenience constructors
def invalid_input(message: str, **details) -> HarnessError:
    return HarnessError(ErrorCode.INVALID_INPUT, message, details or None, recoverable=False)


def invalid_transition(message: str, **details) -> HarnessError:
    return HarnessError(ErrorCode.INVALID_TRANSITION, message, details or None, recoverable=False)


def stale_sequence(expected: int, actual: int) -> HarnessError:
    return HarnessError(ErrorCode.STALE_SEQUENCE,
                       f"stale sequence {expected}, current {actual}",
                       {"expected": expected, "actual": actual},
                       recoverable=False)


def budget_exhausted(limit: str) -> HarnessError:
    return HarnessError(ErrorCode.BUDGET_EXHAUSTED,
                       f"{limit} budget exhausted",
                       {"limit": limit},
                       recoverable=False)


def policy_denied(capability: str, reason: str) -> HarnessError:
    return HarnessError(ErrorCode.POLICY_DENIED,
                       f"policy denied {capability}: {reason}",
                       {"capability": capability, "reason": reason},
                       recoverable=False)


def approval_required(capability: str, args: dict, summary: str) -> HarnessError:
    return HarnessError(ErrorCode.APPROVAL_REQUIRED,
                       f"approval required for {capability}: {summary}",
                       {"capability": capability, "args": args, "summary": summary},
                       recoverable=True)


def approval_expired(capability: str) -> HarnessError:
    return HarnessError(ErrorCode.APPROVAL_EXPIRED,
                       f"approval expired for {capability}",
                       {"capability": capability},
                       recoverable=False)


def approval_tampered(capability: str) -> HarnessError:
    return HarnessError(ErrorCode.APPROVAL_TAMPERED,
                       f"approval tampered for {capability}",
                       {"capability": capability},
                       recoverable=False)


def tool_unknown(name: str) -> HarnessError:
    return HarnessError(ErrorCode.TOOL_UNKNOWN,
                       f"unknown tool: {name}",
                       {"tool": name},
                       recoverable=False)


def tool_bad_args(tool: str, message: str) -> HarnessError:
    return HarnessError(ErrorCode.TOOL_BAD_ARGS,
                       f"bad args for {tool}: {message}",
                       {"tool": tool, "message": message},
                       recoverable=False)


def tool_error(tool: str, message: str, side_effect: bool = False) -> HarnessError:
    return HarnessError(ErrorCode.TOOL_ERROR,
                       f"tool {tool} error: {message}",
                       {"tool": tool, "message": message, "side_effect": side_effect},
                       recoverable=not side_effect)


def tool_timeout(tool: str) -> HarnessError:
    return HarnessError(ErrorCode.TOOL_TIMEOUT,
                       f"tool {tool} timed out",
                       {"tool": tool},
                       recoverable=False)


def model_error(message: str) -> HarnessError:
    return HarnessError(ErrorCode.MODEL_ERROR,
                       f"model error: {message}",
                       {"message": message},
                       recoverable=True)


def model_cancelled() -> HarnessError:
    return HarnessError(ErrorCode.MODEL_CANCELLED,
                       "model connection cancelled",
                       None,
                       recoverable=False)


def recovery_required(tool: str, args: dict, error: str, side_effect: bool) -> HarnessError:
    return HarnessError(ErrorCode.RECOVERY_REQUIRED,
                       f"recovery required for {tool}: {error}",
                       {"tool": tool, "args": args, "error": error, "side_effect": side_effect},
                       recoverable=False)


def cancelled() -> HarnessError:
    return HarnessError(ErrorCode.CANCELLED,
                       "run cancelled",
                       None,
                       recoverable=False)


def internal_error(message: str, **details) -> HarnessError:
    return HarnessError(ErrorCode.INTERNAL_ERROR,
                       f"internal error: {message}",
                       details or None,
                       recoverable=False)
