"""Resolve one character's persona, boundaries and voice preferences once per Run (HNS-041). Pure: reads settings, writes nothing."""
from __future__ import annotations

from dataclasses import dataclass, field

MAX_PROMPT = 8000


@dataclass(frozen=True)
class CharacterContext:
    character_id: str
    name: str
    prompt: str
    voice: dict = field(default_factory=dict)
    tts_profile: dict = field(default_factory=dict)
    notes: str = ""


def resolve_character(settings: dict, profile: dict, character_id: str | None = None) -> CharacterContext:
    """`profile` is the owning session's character profile; its overrides come only from its own id, never another's."""
    cid = str(character_id or profile.get("id") or "kira").strip().lower() or "kira"
    own = lambda key: dict((settings.get(key) or {}).get(cid) or {})
    return CharacterContext(cid, str(profile.get("name_fa") or profile.get("name") or cid),
                            str(profile.get("prompt") or "")[:MAX_PROMPT], own("character_voice"), own("character_tts_profiles"),
                            str((settings.get("character_notes") or {}).get(cid) or ""))
