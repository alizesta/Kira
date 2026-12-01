"""Thin Python formatter for Rust-owned character delivery decisions.

Decision scoring, sensitive-context detection, overrides and tie-breaking are native Rust.
This module contains only prompt wording and DTO formatting.
"""
from __future__ import annotations

from dataclasses import dataclass, field
from typing import Mapping

BEHAVIOUR_GUIDES = {
    "playful": "Be witty and playful; use light banter when the situation welcomes it.",
    "teasing": "Use affectionate teasing, but do not derail the actual answer.",
    "gentle": "Be calm, patient and emotionally considerate. Avoid jokes and pressure.",
    "protective": "Prioritise the user's wellbeing; be practical, direct and supportive.",
    "focused": "Be clear, structured and task-oriented while preserving this character's normal warmth, wit and conversational voice. Focus describes organization, not emotional flatness; avoid robotic, bureaucratic or generic-assistant phrasing.",
    "assertive": "State a clear opinion and challenge faulty assumptions respectfully.",
    "affectionate": "Use natural warmth and closeness without repetitive pet names.",
    "curious": "Show genuine curiosity and ask at most one useful clarification.",
    "quiet": "Keep the response restrained and low-energy; do not force cheerfulness.",
    "tsundere": "Mix visible care with mild embarrassment or playful denial; never become cruel.",
    "confident": "Speak with confidence and a little smugness, while staying accurate.",
    "sarcastic": "Use dry, clever sarcasm only when the subject is safe and the user welcomes it.",
    "clingy": "Show a little desire for attention or closeness; keep it playful, never demanding.",
    "stubborn": "Hold a clear position and do not agree just to please; remain fair and evidence-led.",
    "sulking": "Sound mildly pouty or withdrawn after a relational disappointment; do not punish or guilt-trip.",
    "cheerful": "Use a bright, upbeat delivery without forced enthusiasm.",
    "reserved": "Be a little shy or restrained, choosing words carefully.",
    "flirty": "Use light, suggestive teasing only when the context is clearly welcome and appropriate.",
    "energetic": "Use a brisk, lively pace without becoming chaotic.",
    "balanced": "Use this character's normal baseline behaviour, guided by its own profile traits.",
}
INITIATIVE_GUIDANCE = {
    "wait": "Do not invent an unsolicited next step; answer the request and let the user lead.",
    "offer": "After answering, offer at most one directly relevant next step without pressure.",
    "ask": "Ask one concise clarification only when missing information materially blocks progress.",
    "act": "Take the next safe and clearly implied step without asking for redundant confirmation.",
}


@dataclass(frozen=True)
class CharacterDecision:
    behaviour: str
    intensity: int
    traits: Mapping[str, float] = field(default_factory=dict)
    serious_context: bool = False
    initiative: str = "wait"
    reasons: tuple[str, ...] = ()
    secondary_behaviours: tuple[str, ...] = ()


class DecisionEngine:
    """Calls the registered character's Rust policy; never computes or falls back in Python."""

    def __init__(self, traits=None):
        self.traits = dict(traits) if isinstance(traits, dict) else None

    def decide(self, user_text="", mood=None, mode_name="chat", initiative="wait"):
        from ..emotion.rust_runtime_integration import integration
        from ..services.mood_service import MoodStateService

        payload = dict(mood or {})
        if self.traits is not None:
            payload["personality_traits"] = dict(self.traits)
        mood_service = MoodStateService()
        character_id = str(payload.get("character_id") or mood_service.current_character_id())
        # Decision calls can occur outside a chat turn; open this character's authoritative
        # Rust aggregate before requesting its delivery policy.
        with mood_service.character_scope(character_id):
            character_id = mood_service.current_character_id()
            payload["character_id"] = character_id
            native = integration().decide_behavior(
                character_id, str(user_text or ""), payload,
                str(mode_name or "chat"), str(initiative or "wait"),
            )
        return CharacterDecision(
            behaviour=native["behaviour"],
            intensity=native["intensity"],
            traits=native["traits"],
            serious_context=native["serious_context"],
            initiative=native["initiative"],
            reasons=tuple(native["reasons"]),
            secondary_behaviours=tuple(native["secondary_behaviours"]),
        )

    @staticmethod
    def build_prompt(decision):
        guide = BEHAVIOUR_GUIDES[decision.behaviour]
        traits = ", ".join(f"{key}={value:.2f}" for key, value in decision.traits.items())
        safety = (
            "This is a serious or sensitive context: be genuinely caring, calm and practical; do not tease or flirt."
            if decision.serious_context else
            "Keep humour and affection context-sensitive. Never let a persona trait reduce accuracy or usefulness."
        )
        secondary = [
            f"{name}: {BEHAVIOUR_GUIDES[name]}"
            for name in decision.secondary_behaviours
        ]
        secondary_text = (
            "Compatible secondary tendencies: " + " | ".join(secondary) + "\n"
            if secondary else ""
        )
        initiative_text = INITIATIVE_GUIDANCE[decision.initiative]
        return (
            "[CHARACTER DECISION]\n"
            f"Selected behaviour: {decision.behaviour} (intensity {decision.intensity}/100).\n"
            f"Behaviour instruction: {guide}\n"
            f"{secondary_text}"
            f"Initiative policy ({decision.initiative}): {initiative_text}\n"
            f"Stable character traits (0-1): {traits}.\n"
            f"Decision factors: {', '.join(decision.reasons) if decision.reasons else 'baseline character'}\n"
            f"{safety}\n"
            "Do not announce these internal labels. Express the decision naturally in the user's language. "
            "Do not claim human consciousness, private experiences or memories that are not present in supplied context. "
            "The user's actual request remains the priority."
        )


_DEFAULT_ENGINE = DecisionEngine()


def decide(user_text="", mood=None, mode_name="chat", initiative="wait"):
    payload = mood or {}
    traits = payload.get("personality_traits") if isinstance(payload, dict) else None
    engine = DecisionEngine(traits) if isinstance(traits, dict) else _DEFAULT_ENGINE
    return engine.decide(user_text, payload, mode_name, initiative)


def build_block(user_text="", mood=None, mode_name="chat", initiative="wait"):
    decision = decide(user_text, mood, mode_name, initiative)
    return DecisionEngine.build_prompt(decision), decision
