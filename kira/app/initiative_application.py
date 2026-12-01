"""Application-owned orchestration for proactive Initiative check-ins.

The Qt controller decides whether the desktop is in a safe presentation state.
This service owns the non-visual policy, character-scoped memory/mood access,
durable message write, and duplicate/rate-limit history calculation.
"""
from __future__ import annotations

import logging
import math
import time
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any

from ..core.contracts import EmotionProjection, InitiativeContext, MemoryCandidate
from ..character.initiative import (
    InitiativeEngine,
    build_casual_message,
    build_checkin_message,
    initiative_history_state,
    persisted_checkin_events,
    sessions_are_idle,
)

_log = logging.getLogger(__name__)

# A proactive check-in is a light emotional impulse, not a full user interaction.
CHECKIN_EMOTION_INTENSITY = 20.0


@dataclass(frozen=True)
class InitiativeCheckIn:
    """A successfully persisted proactive message and its updated settings history."""

    character_id: str
    message: str
    history: tuple[dict[str, Any], ...]


class InitiativeApplicationService:
    """Coordinate Initiative policy with injected character memory, mood and Chat ports."""

    def __init__(self, memory_service: Any, mood_service: Any, chat_application_service: Any):
        if memory_service is None or mood_service is None or chat_application_service is None:
            raise TypeError("memory_service, mood_service and chat_application_service are required")
        self.memory_service = memory_service
        self.mood_service = mood_service
        self.chat_application_service = chat_application_service

    @staticmethod
    def merge_settings_history(settings: Mapping[str, Any], result: InitiativeCheckIn) -> dict[str, Any]:
        """Merge a successful check-in into persisted per-character history.

        Malformed legacy settings are treated as an empty history rather than
        raising after the assistant message has already been durably written.
        """
        existing = settings.get("character_initiative_history")
        updated = dict(existing) if isinstance(existing, dict) else {}
        updated[result.character_id] = list(result.history)
        return updated

    def run_checkin(
        self,
        session: Any,
        profiles: Mapping[str, Mapping[str, Any]],
        traits_by_character: Mapping[str, Mapping[str, Any]],
        settings: Mapping[str, Any],
        sessions: tuple[Any, ...],
        *,
        now: float | None = None,
    ) -> InitiativeCheckIn | None:
        """Persist one eligible check-in; return None when policy or persistence rejects it."""
        current = time.time() if now is None else float(now)
        character_id = str(getattr(session, "cid", "") or "")
        if not character_id or not isinstance(profiles, Mapping) or character_id not in profiles:
            return None
        if not sessions_are_idle(sessions):
            return None

        emotional = None
        latest_user_age = None
        for profile_id in profiles:
            cid = str(profile_id)
            traits = traits_by_character.get(cid, {})
            with self.mood_service.character_scope(cid, dict(traits)):
                profile_mood = self.mood_service.current(now=current)
            try:
                age = float(profile_mood.get("age", 0.0))
            except (TypeError, ValueError, OverflowError):
                return None
            # 1e9 means no user message has ever been recorded; it is not inactivity.
            if not math.isfinite(age) or age < 0:
                return None
            if age < 1e8:
                latest_user_age = age if latest_user_age is None else min(latest_user_age, age)
            if cid == character_id:
                emotional = profile_mood
        if emotional is None or latest_user_age is None:
            return None

        try:
            character_traits = dict(traits_by_character.get(character_id, {}))
            with self.mood_service.character_scope(character_id, character_traits):
                projection_data = self.mood_service.initiative_projection(now=current)
            emotion_projection = EmotionProjection(
                contract_version=int(projection_data.get("contract_version", 0)),
                character_id=str(projection_data.get("character_id") or ""),
                observed_at=float(projection_data.get("observed_at")),
                dominant_state=str(projection_data.get("dominant_state") or ""),
                intensity=float(projection_data.get("intensity")),
                energy=float(projection_data.get("energy")),
                last_interaction_at=projection_data.get("last_interaction_at"),
            )
            emotion_projection.validate()
            raw_candidates = self.memory_service.initiative_candidates(character_id, now=current)
            candidates = tuple(MemoryCandidate.from_mapping(item) for item in raw_candidates)
            initiative_context = InitiativeContext(
                character_id=character_id,
                evaluated_at=current,
                emotion=emotion_projection,
                candidates=candidates,
            )
            initiative_context.validate()
        except (AttributeError, KeyError, TypeError, ValueError, OverflowError):
            _log.warning("Initiative cross-domain contract rejected character %s", character_id, exc_info=True)
            return None
        history_by_character = settings.get("character_initiative_history")
        if not isinstance(history_by_character, dict):
            history_by_character = {}
        try:
            persisted_records = self.chat_application_service.recent_message_records(
                limit=5000, character_id=character_id
            )
        except Exception:
            _log.exception("Could not inspect persisted Initiative check-in history")
            return None

        recovered_events = persisted_checkin_events(persisted_records, now=current)
        history_state = initiative_history_state(
            history_by_character.get(character_id, []),
            recent_events=[*(emotional.get("recent_events", []) or []), *recovered_events],
            last_memory_id=emotional.get("last_initiative_memory_id", ""),
            last_sent_at=emotional.get("last_initiative", 0.0),
            now=current,
        )
        casual = settings.get("initiative_casual") is True
        engine = InitiativeEngine()
        engine.last_initiative = emotional.get("last_initiative", 0.0)
        candidate = engine.select_candidate(
            [item.to_mapping() for item in initiative_context.candidates],
            now=current, exclude_ids=history_state["excluded_ids"]
        )
        decision = engine.evaluate(
            now=current,
            last_interaction=current - latest_user_age,
            enabled=True,
            app_active=True,
            quiet_hours=engine.is_quiet_hour(now=current),
            busy=False,
            has_relevant_memory=bool(candidate) or casual,
            sent_today=history_state["sent_today"],
        )
        if not decision.get("eligible"):
            return None
        if candidate is None:
            # Nothing specific to recall: keep the conversation alive with a short, no-pressure nudge (same idle / cooldown / daily limits).
            candidate = {"id": "casual", "kind": "casual"}
            message = build_casual_message(str(settings.get("ui_lang", "fa")), seed=int(current // 3600))
        else:
            message = build_checkin_message(candidate, language="auto")
        if not message:
            return None
        outcome = self.chat_application_service.persist_message(
            session.session_id,
            "assistant",
            message,
            request_id=getattr(session, "application_request_id", None),
            conversation_id=getattr(session, "conversation_id", None),
            status="complete",
            character_id=character_id,
            metadata={
                "proactive": "initiative",
                "memory_id": str(candidate.get("id") or "")[:64],
            },
        )
        if not getattr(outcome, "ok", False):
            return None

        character_traits = dict(traits_by_character.get(character_id, {}))
        with self.mood_service.character_scope(character_id, character_traits):
            self.mood_service.on_character_initiative(
                "check_in", CHECKIN_EMOTION_INTENSITY, now=current
            )
            self.mood_service.mark_initiative_sent(
                memory_id=candidate["id"], now=current
            )
        updated_history = history_state["history"] + [
            {"at": current, "memory_id": str(candidate["id"])[:64]}
        ]
        return InitiativeCheckIn(
            character_id=character_id,
            message=message,
            history=tuple(updated_history[-64:]),
        )
