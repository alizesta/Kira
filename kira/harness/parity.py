"""User-facing capability parity matrix (HNS-144): each feature -> the module that must keep providing it."""
from __future__ import annotations

import importlib.util

FEATURES = {
    "chat": "kira.tools.agent", "voice": "kira.app.voice_application", "vision": "kira.perception.engine",
    "game": "kira.game_mode", "research": "kira.webintel", "kode": "kira.auto_agent",
    "kse": "kira.kse", "skills": "kira.skills.service", "mcp": "kira.mcp.hub", "settings": "kira.config",
}


def missing() -> list[str]:
    out = []
    for name, module in FEATURES.items():
        try:
            if importlib.util.find_spec(module) is None:
                out.append(name)
        except (ImportError, ValueError):
            out.append(name)
    return out
