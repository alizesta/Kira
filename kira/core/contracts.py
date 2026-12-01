"""Versioned DTOs for the emotion, long-term-memory and Initiative boundary."""
from __future__ import annotations

from dataclasses import dataclass
import math
from typing import Any

CONTRACT_VERSION = 1


def _character_id(value: Any) -> str:
    result = str(value or "")
    if not (1 <= len(result) <= 80) or not result.isascii() or not all(
        char.isalnum() or char in "_-" for char in result
    ):
        raise ValueError("character_id must be a safe ASCII ID of 1..=80 characters")
    return result


def _timestamp(value: Any, field: str) -> float:
    if isinstance(value, bool):
        raise ValueError(f"{field} must be a finite non-negative timestamp")
    try:
        result = float(value)
    except (TypeError, ValueError, OverflowError) as exc:
        raise ValueError(f"{field} must be a finite non-negative timestamp") from exc
    if not math.isfinite(result) or result < 0:
        raise ValueError(f"{field} must be a finite non-negative timestamp")
    return result


@dataclass(frozen=True)
class MessageAffect:
    character_id: str
    message_id: str
    occurred_at: float
    state_labels: tuple[str, ...]
    confidence: float
    contract_version: int = CONTRACT_VERSION

    @classmethod
    def from_mapping(cls, value: dict[str, Any]) -> "MessageAffect":
        raw_labels = value.get("state_labels", ())
        raw_confidence = value.get("confidence")
        if not isinstance(raw_labels, (list, tuple)) or isinstance(raw_confidence, bool):
            raise ValueError("message affect labels or confidence have invalid types")
        affect = cls(
            contract_version=int(value.get("contract_version", 0)),
            character_id=_character_id(value.get("character_id")),
            message_id=str(value.get("message_id") or ""),
            occurred_at=_timestamp(value.get("occurred_at"), "occurred_at"),
            state_labels=tuple(str(label) for label in raw_labels),
            confidence=float(raw_confidence),
        )
        affect.validate()
        return affect

    def validate(self) -> None:
        if self.contract_version != CONTRACT_VERSION or not self.message_id.strip() or len(self.message_id) > 128:
            raise ValueError("invalid message affect version or message ID")
        _character_id(self.character_id)
        _timestamp(self.occurred_at, "occurred_at")
        if len(self.state_labels) > 16 or any(not label.strip() or len(label) > 48 for label in self.state_labels):
            raise ValueError("message affect state labels are outside supported bounds")
        if isinstance(self.confidence, bool) or not math.isfinite(self.confidence) or not 0 <= self.confidence <= 1:
            raise ValueError("message affect confidence must be within [0, 1]")

    def to_mapping(self) -> dict[str, Any]:
        return {
            "contract_version": self.contract_version, "character_id": self.character_id,
            "message_id": self.message_id, "occurred_at": self.occurred_at,
            "state_labels": list(self.state_labels), "confidence": self.confidence,
        }


@dataclass(frozen=True)
class EmotionProjection:
    character_id: str
    observed_at: float
    dominant_state: str
    intensity: float
    energy: float
    last_interaction_at: float | None
    contract_version: int = CONTRACT_VERSION

    def validate(self) -> None:
        if self.contract_version != CONTRACT_VERSION:
            raise ValueError("invalid emotion projection version")
        _character_id(self.character_id)
        if not self.character_id.strip():
            raise ValueError("invalid emotion projection version or character scope")
        _timestamp(self.observed_at, "observed_at")
        if not self.dominant_state.strip() or len(self.dominant_state) > 48:
            raise ValueError("invalid dominant emotion state")
        for name, value in (("intensity", self.intensity), ("energy", self.energy)):
            if isinstance(value, bool) or not math.isfinite(float(value)) or not 0 <= float(value) <= 100:
                raise ValueError(f"{name} must be within [0, 100]")
        if self.last_interaction_at is not None:
            if _timestamp(self.last_interaction_at, "last_interaction_at") > self.observed_at:
                raise ValueError("last interaction cannot be after projection time")


@dataclass(frozen=True)
class MemoryCandidate:
    character_id: str
    candidate_id: str
    kind: str
    text: str
    created_at: float
    relevance: float | None = None
    contract_version: int = CONTRACT_VERSION

    @classmethod
    def from_mapping(cls, value: dict[str, Any]) -> "MemoryCandidate":
        candidate = cls(
            contract_version=int(value.get("contract_version", 0)),
            character_id=str(value.get("character_id") or ""),
            candidate_id=str(value.get("candidate_id") or ""),
            kind=str(value.get("kind") or ""),
            text=str(value.get("text") or ""),
            created_at=_timestamp(value.get("created_at"), "created_at"),
            relevance=value.get("relevance"),
        )
        candidate.validate()
        return candidate

    def validate(self) -> None:
        if self.contract_version != CONTRACT_VERSION:
            raise ValueError("invalid memory candidate version")
        _character_id(self.character_id)
        if not self.character_id.strip():
            raise ValueError("invalid memory candidate version or character scope")
        if not self.candidate_id.strip() or len(self.candidate_id) > 128:
            raise ValueError("invalid memory candidate ID")
        if self.kind not in {"event", "promise"} or not self.text.strip() or len(self.text) > 2000:
            raise ValueError("invalid memory candidate content")
        _timestamp(self.created_at, "created_at")
        if self.relevance is not None and (
            isinstance(self.relevance, bool) or not math.isfinite(float(self.relevance))
            or not 0 <= float(self.relevance) <= 1
        ):
            raise ValueError("relevance must be within [0, 1]")

    def to_mapping(self) -> dict[str, Any]:
        return {
            "id": self.candidate_id, "group": "moment", "kind": self.kind,
            "text": self.text, "ts": self.created_at, "archived": False,
        }


@dataclass(frozen=True)
class InitiativeContext:
    character_id: str
    evaluated_at: float
    emotion: EmotionProjection
    candidates: tuple[MemoryCandidate, ...]
    contract_version: int = CONTRACT_VERSION

    def validate(self) -> None:
        if self.contract_version != CONTRACT_VERSION:
            raise ValueError("invalid Initiative context version")
        _character_id(self.character_id)
        if not self.character_id.strip():
            raise ValueError("invalid Initiative context version or character scope")
        evaluated_at = _timestamp(self.evaluated_at, "evaluated_at")
        self.emotion.validate()
        if self.emotion.character_id != self.character_id or self.emotion.observed_at > evaluated_at:
            raise ValueError("Initiative emotion projection has mismatched scope or future time")
        if len(self.candidates) > 64:
            raise ValueError("Initiative context contains too many candidates")
        for candidate in self.candidates:
            candidate.validate()
            if candidate.character_id != self.character_id or candidate.created_at > evaluated_at:
                raise ValueError("Initiative candidate has mismatched scope or future time")
