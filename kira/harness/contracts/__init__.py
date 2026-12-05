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
from .profile import Profile, ProfileConfig, PROFILE_CONFIGS, get_profile_config, get_profile_budget
from .adapter import Adapter, AdapterContext, ContextAdapter, ContextSegment
from .facade import (
    Facade, FacadeContext, FacadeResult, FacadeStatus,
    ChatFacade, VoiceFacade, CodingFacade, KSEFacade,
)
from .schema import (
    SchemaVersion, CompatibilityLevel, SchemaRegistry, SCHEMA_REGISTRY,
    CONTRACT_SCHEMA_VERSION, V1_FROZEN, freeze_v1, is_v1_frozen,
    BoundaryError, validate_contract_boundaries,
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
    # profile
    "Profile", "ProfileConfig", "PROFILE_CONFIGS", "get_profile_config", "get_profile_budget",
    # adapter
    "Adapter", "AdapterContext", "ContextAdapter", "ContextSegment",
    # facade
    "Facade", "FacadeContext", "FacadeResult", "FacadeStatus",
    "ChatFacade", "VoiceFacade", "CodingFacade", "KSEFacade",
    # schema
    "SchemaVersion", "CompatibilityLevel", "SchemaRegistry", "SCHEMA_REGISTRY",
    "CONTRACT_SCHEMA_VERSION", "V1_FROZEN", "freeze_v1", "is_v1_frozen",
    "BoundaryError", "validate_contract_boundaries",
]
