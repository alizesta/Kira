"""Adapter protocol contract (HNS-018)."""
from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True)
class AdapterContext:
    """Context passed to adapters for domain-specific operations."""
    run_id: str
    character_id: str
    session_id: str
    workspace_id: str | None = None


class Adapter(ABC):
    """Base protocol for Harness domain adapters (HNS-018)."""

    @property
    @abstractmethod
    def domain(self) -> str:
        """Domain name this adapter serves (e.g., 'memory', 'emotion', 'voice')."""
        ...

    @abstractmethod
    def prepare_context(self, ctx: AdapterContext) -> dict[str, Any]:
        """Prepare domain context for a run. Called at CONTEXT_READY."""
        ...

    @abstractmethod
    def on_run_start(self, ctx: AdapterContext) -> None:
        """Called when a run starts (ADMITTED)."""
        ...

    @abstractmethod
    def on_run_end(self, ctx: AdapterContext, status: str) -> None:
        """Called when a run ends (any terminal status)."""
        ...

    def on_pause(self, ctx: AdapterContext) -> None:
        """Called when a run pauses for approval (optional)."""
        pass

    def on_resume(self, ctx: AdapterContext) -> None:
        """Called when a run resumes from pause (optional)."""
        pass


@dataclass(frozen=True)
class ContextSegment:
    """A typed, provenance-labelled context segment (HNS-049)."""
    source: str                    # e.g., "policy", "persona", "history", "memory", "skills", "observation"
    content: str
    priority: int                  # higher = more important, dropped last
    provenance: str                # exact source identifier (e.g., "chat_persistence", "memory_engine", "web_search")
    freshness: int = 0             # seconds since generation; 0 = static/eternal
    privacy_level: str = "public"  # public | internal | private | secret


class ContextAdapter(ABC):
    """Protocol for context sources (HNS-040/044/045/047)."""

    @property
    @abstractmethod
    def source_name(self) -> str:
        """Unique source identifier."""
        ...

    @property
    @abstractmethod
    def default_priority(self) -> int:
        """Default priority for this source's segments."""
        ...

    @abstractmethod
    def fetch(self, ctx: AdapterContext, budget_chars: int) -> list[ContextSegment]:
        """Fetch context segments within character budget."""
        ...

    def provenance(self) -> str:
        """Return provenance string for this adapter's segments."""
        return self.source_name
