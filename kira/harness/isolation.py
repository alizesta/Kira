"""Capability-specific worker isolation tiers; high-risk work is blocked when its tier is missing (HNS-113)."""
from __future__ import annotations

from enum import IntEnum


class Tier(IntEnum):
    NONE = 0          # in-process, read-only helpers
    PROCESS = 1       # separate process, scrubbed env, bounded
    RESTRICTED = 2    # Job Object / restricted token / no network


REQUIRED = {"read": Tier.NONE, "patch": Tier.PROCESS, "validate": Tier.PROCESS, "shell": Tier.RESTRICTED,
            "install": Tier.RESTRICTED, "network": Tier.RESTRICTED, "deploy": Tier.RESTRICTED}


def required_tier(capability: str) -> Tier:
    return REQUIRED.get(capability, Tier.RESTRICTED)       # unknown = strictest


def allowed(capability: str, available: Tier) -> bool:
    return Tier(available) >= required_tier(capability)
