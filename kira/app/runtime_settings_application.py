"""Application-level reconfiguration of shared runtime settings."""
from __future__ import annotations

from typing import Any

from .. import usage


class RuntimeSettingsApplicationService:
    """Apply settings to the Rust-owned memory service and shared capabilities."""

    def __init__(self, memory_service) -> None:
        if memory_service is None:
            raise TypeError("memory_service is required")
        self._memory_service = memory_service

    def configure(self, settings: dict[str, Any]) -> None:
        """Initialize all character-scoped native memory adapters during composition."""
        usage.install(settings)
        for character_id in ("kira", "ren", "mika"):
            self._memory_service.configure(
                settings, character_id=character_id, usage_hook=usage.record
            )

    def apply(self, settings: dict[str, Any], tool_agent=None) -> None:
        """Update embedding/provider settings after the settings dialog saves."""
        if tool_agent is not None:
            tool_agent.set_settings(settings)
        self.configure(settings)
