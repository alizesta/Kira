"""Run contract (HNS-010)."""
from __future__ import annotations

from dataclasses import dataclass, replace
from enum import Enum

from .identity import CharacterId, ConversationId, ProfileId, RunId, SessionId

SCHEMA_VERSION = 1


class RunStatus(str, Enum):
    CREATED = "created"
    ADMITTED = "admitted"
    CONTEXT_READY = "context_ready"
    MODEL_TURN = "model_turn"
    ACTION_PENDING = "action_pending"
    POLICY_CHECK = "policy_check"
    APPROVAL_REQUIRED = "approval_required"
    PAUSED = "paused"
    ACTION_RUNNING = "action_running"
    ACTION_RESULT = "action_result"
    FINALIZING = "finalizing"
    COMPLETED = "completed"
    FAILED = "failed"
    CANCELLED = "cancelled"
    EXPIRED = "expired"
    SAFE_STOP = "safe_stop"
    RECOVERY_REQUIRED = "recovery_required"


@dataclass(frozen=True)
class RunInput:
    character_id: CharacterId
    session_id: SessionId
    conversation_id: ConversationId
    profile_id: ProfileId
    text: str
    policy_version: str = ""            # empty = current; a different value is refused at admission


@dataclass(frozen=True)
class Run:
    run_id: RunId
    input: RunInput
    status: RunStatus = RunStatus.CREATED
    sequence: int = 0
    schema_version: int = SCHEMA_VERSION

    def with_profile(self, profile_id: ProfileId) -> "Run":
        """Return a new Run with updated profile (for HNS-030 handoff)."""
        new_input = replace(self.input, profile_id=profile_id)
        return replace(self, input=new_input)
