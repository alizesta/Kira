"""Versioned, dependency-free Harness contracts."""
from .identity import (
    Identifier, RunId, TurnId, InvocationId, CharacterId,
    SessionId, ConversationId, ProfileId, WorkspaceId, CorrelationId,
)
from .run import Run, RunInput, RunStatus, SCHEMA_VERSION
from .invocation import Invocation, InvocationResult, OK, ERROR, DENIED, NEEDS_CONFIRM, BAD_ARGS, UNKNOWN
from .policy import PolicyDecision, PolicyRule, PolicyContext, ALLOW, DENY, REQUIRE_APPROVAL
from .budget import Budget, BudgetState
from .event import RunEvent, EventBatch, MAX_EVENTS_PER_RUN
from .error import (
    ErrorCode, HarnessError, RecoveryInfo,
    invalid_input, invalid_transition, stale_sequence, budget_exhausted,
    policy_denied, approval_required, approval_expired, approval_tampered,
    tool_unknown, tool_bad_args, tool_error, tool_timeout,
    model_error, model_cancelled, recovery_required, cancelled, internal_error,
)

__all__ = [
    # identity
    "Identifier", "RunId", "TurnId", "InvocationId", "CharacterId",
    "SessionId", "ConversationId", "ProfileId", "WorkspaceId", "CorrelationId",
    # run
    "Run", "RunInput", "RunStatus", "SCHEMA_VERSION",
    # invocation
    "Invocation", "InvocationResult", "OK", "ERROR", "DENIED", "NEEDS_CONFIRM", "BAD_ARGS", "UNKNOWN",
    # policy
    "PolicyDecision", "PolicyRule", "PolicyContext", "ALLOW", "DENY", "REQUIRE_APPROVAL",
    # budget
    "Budget", "BudgetState",
    # event
    "RunEvent", "EventBatch", "MAX_EVENTS_PER_RUN",
    # error
    "ErrorCode", "HarnessError", "RecoveryInfo",
    "invalid_input", "invalid_transition", "stale_sequence", "budget_exhausted",
    "policy_denied", "approval_required", "approval_expired", "approval_tampered",
    "tool_unknown", "tool_bad_args", "tool_error", "tool_timeout",
    "model_error", "model_cancelled", "recovery_required", "cancelled", "internal_error",
]
