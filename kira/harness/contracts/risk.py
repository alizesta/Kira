"""Side-effect classes (HNS-083) and the policy version bound into approvals (HNS-076/084). Descriptive only:
AccessManager stays the single authority that decides."""
from enum import Enum

from ...tools import registry as r
from ...tools.sysaccess import ELEVATED, PROTECTED, AccessManager

POLICY_VERSION = "1"                      # bump when approval rules change: older approvals stop being valid
APPROVAL_TTL = 3600                       # seconds


class SideEffect(str, Enum):
    READ_ONLY = "read_only"
    REVERSIBLE = "reversible_write"
    EXTERNAL = "external"
    DESTRUCTIVE = "destructive_or_system"
    SECURITY = "security_policy"


def classify(tool) -> SideEffect:
    permission = AccessManager.policy_for(tool).permission
    if permission >= PROTECTED:
        return SideEffect.SECURITY if "security" in tuple(tool.categories) else SideEffect.DESTRUCTIVE
    if permission >= ELEVATED or tool.level >= r.SENSITIVE:
        return SideEffect.DESTRUCTIVE
    if tool.level <= r.READ:
        return SideEffect.READ_ONLY
    return SideEffect.EXTERNAL if tool.external else SideEffect.REVERSIBLE
