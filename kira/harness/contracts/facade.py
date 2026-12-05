"""Facade protocol contract (HNS-018)."""
from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True)
class FacadeContext:
    """Context for facade operations."""
    run_id: str
    character_id: str
    session_id: str
    profile: str


class Facade(ABC):
    """Base protocol for Harness facades (HNS-018). Facades provide simplified
    interfaces for domain owners to interact with the Harness without knowing
    internal run mechanics."""

    @property
    @abstractmethod
    def domain(self) -> str:
        """Domain name this facade serves."""
        ...

    @abstractmethod
    def submit(self, ctx: FacadeContext, input_text: str) -> "FacadeResult":
        """Submit a user request and get a result."""
        ...

    @abstractmethod
    def resume(self, ctx: FacadeContext, approved: bool) -> "FacadeResult":
        """Resume a paused run after approval decision."""
        ...

    @abstractmethod
    def cancel(self, ctx: FacadeContext) -> "FacadeResult":
        """Cancel a running or paused run."""
        ...

    def status(self, ctx: FacadeContext) -> "FacadeStatus":
        """Get current status of a run (optional)."""
        return FacadeStatus(running=False, output="", pending=None)


@dataclass(frozen=True)
class FacadeResult:
    """Result from a facade operation."""
    success: bool
    output: str
    status: str
    pending_approval: dict[str, Any] | None = None
    error: str | None = None


@dataclass(frozen=True)
class FacadeStatus:
    """Status information for a facade."""
    running: bool
    output: str
    pending: dict[str, Any] | None = None


class ChatFacade(Facade):
    """Chat facade protocol (HNS-125/126)."""
    domain = "chat"

    @abstractmethod
    def submit_message(self, ctx: FacadeContext, text: str, attachments: list[Any] | None = None) -> FacadeResult:
        """Submit a chat message."""
        ...

    @abstractmethod
    def stream_events(self, ctx: FacadeContext) -> list[Any]:
        """Stream presentation events for UI."""
        ...


class VoiceFacade(Facade):
    """Voice facade protocol (HNS-134)."""
    domain = "voice"

    @abstractmethod
    def start_turn(self, ctx: FacadeContext, audio_data: bytes) -> FacadeResult:
        """Start a voice turn with audio input."""
        ...

    @abstractmethod
    def cancel_turn(self, ctx: FacadeContext) -> FacadeResult:
        """Cancel a voice turn."""
        ...


class CodingFacade(Facade):
    """Coding facade protocol (HNS-114)."""
    domain = "coding"

    @abstractmethod
    def run_mission(self, ctx: FacadeContext, agent, store=None) -> FacadeResult:
        """Run a coding mission as a Harness run."""
        ...


class KSEFacade(Facade):
    """KSE facade protocol (HNS-118/119/120)."""
    domain = "kse"

    @abstractmethod
    def inspect(self, ctx: FacadeContext) -> FacadeResult:
        """Run KSE inspection."""
        ...

    @abstractmethod
    def diagnose(self, ctx: FacadeContext) -> FacadeResult:
        """Run KSE diagnosis."""
        ...

    @abstractmethod
    def review_and_repair(self, ctx: FacadeContext) -> FacadeResult:
        """Run KSE review and repair."""
        ...

    @abstractmethod
    def deploy(self, ctx: FacadeContext) -> FacadeResult:
        """Deploy KSE changes."""
        ...
