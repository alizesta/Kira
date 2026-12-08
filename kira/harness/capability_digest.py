"""Stable capability-contract digest shared by legacy and Rust Harness adapters."""
from __future__ import annotations

import hashlib
import json


def capability_digest(registry, tool: str) -> str:
    """Match the persisted approval-ticket contract digest; unknown tools fail closed."""
    try:
        capability = registry.get(tool)
        return hashlib.sha256(
            json.dumps(
                [capability.description, capability.level, list(capability.params)],
                default=str,
            ).encode("utf-8")
        ).hexdigest()[:16]
    except Exception:  # noqa: BLE001 - unknown or incomplete registries bind to nothing
        return ""


# Kept for legacy import compatibility while both call paths are migrated.
_capability = capability_digest
