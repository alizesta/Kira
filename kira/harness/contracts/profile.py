"""Profile contract (HNS-018)."""
from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from typing import Any


class Profile(str, Enum):
    """Harness execution profiles (HNS-018)."""
    CHAT = "chat"
    CODING = "coding"
    RESEARCH = "research"
    PERCEPTION = "perception"
    VOICE = "voice"
    KSE = "kse"
    GAME = "game"
    PC_ACTION = "pc_action"


@dataclass(frozen=True)
class ProfileConfig:
    """Configuration for a Harness profile."""
    name: Profile
    max_turns: int
    max_active_seconds: int
    allowed_categories: tuple[str, ...]
    always_visible_categories: tuple[str, ...] = ()
    requires_verifiers: bool = False


# Default profile configurations
PROFILE_CONFIGS: dict[Profile, ProfileConfig] = {
    Profile.CHAT: ProfileConfig(
        name=Profile.CHAT,
        max_turns=6,
        max_active_seconds=600,
        allowed_categories=("chat", "system", "apps", "files", "web", "audio", "window"),
        always_visible_categories=("meta",),
    ),
    Profile.CODING: ProfileConfig(
        name=Profile.CODING,
        max_turns=12,
        max_active_seconds=1800,
        allowed_categories=("coding", "files", "system", "git", "apps"),
        always_visible_categories=("meta",),
        requires_verifiers=True,
    ),
    Profile.RESEARCH: ProfileConfig(
        name=Profile.RESEARCH,
        max_turns=10,
        max_active_seconds=1200,
        allowed_categories=("web", "files", "system"),
        always_visible_categories=("meta",),
    ),
    Profile.PERCEPTION: ProfileConfig(
        name=Profile.PERCEPTION,
        max_turns=4,
        max_active_seconds=300,
        allowed_categories=("vision", "system", "files"),
        always_visible_categories=("meta",),
    ),
    Profile.VOICE: ProfileConfig(
        name=Profile.VOICE,
        max_turns=8,
        max_active_seconds=600,
        allowed_categories=("voice", "audio", "system"),
        always_visible_categories=("meta",),
    ),
    Profile.KSE: ProfileConfig(
        name=Profile.KSE,
        max_turns=15,
        max_active_seconds=3600,
        allowed_categories=("kse", "files", "system", "git", "apps", "web"),
        always_visible_categories=("meta",),
        requires_verifiers=True,
    ),
    Profile.GAME: ProfileConfig(
        name=Profile.GAME,
        max_turns=4,
        max_active_seconds=300,
        allowed_categories=("game", "audio", "system"),
        always_visible_categories=("meta",),
    ),
    Profile.PC_ACTION: ProfileConfig(
        name=Profile.PC_ACTION,
        max_turns=8,
        max_active_seconds=600,
        allowed_categories=("apps", "files", "system", "window", "audio"),
        always_visible_categories=("meta",),
    ),
}


def get_profile_config(profile: Profile | str) -> ProfileConfig:
    """Get profile configuration, defaulting to CHAT if unknown."""
    if isinstance(profile, str):
        try:
            profile = Profile(profile)
        except ValueError:
            profile = Profile.CHAT
    return PROFILE_CONFIGS.get(profile, PROFILE_CONFIGS[Profile.CHAT])


def get_profile_budget(profile: Profile | str) -> tuple[int, int]:
    """Get (max_turns, max_active_seconds) for a profile."""
    config = get_profile_config(profile)
    return config.max_turns, config.max_active_seconds
