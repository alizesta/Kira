"""Policy decision contract (HNS-013)."""
from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from typing import Any


class PolicyDecision(str, Enum):
    """Central policy decision outcomes (HNS-076)."""
    ALLOW = "allow"
    DENY = "deny"
    REQUIRE_APPROVAL = "require_approval"


@dataclass(frozen=True)
class PolicyRule:
    """Policy rule for a capability."""
    capability_id: str
    decision: PolicyDecision
    requires_approval: bool = False
    scope: str = ""
    conditions: dict[str, Any] | None = None


@dataclass(frozen=True)
class PolicyContext:
    """Context for policy evaluation."""
    run_id: str
    character_id: str
    session_id: str
    workspace_id: str | None = None
    repository_revision: str | None = None
    tainted_sources: tuple[str, ...] = ()


ALLOW = PolicyDecision.ALLOW
DENY = PolicyDecision.DENY
REQUIRE_APPROVAL = PolicyDecision.REQUIRE_APPROVAL
