"""KR-09 per-character rollout switch with fail-closed Python fallback.

This controller is opt-in and does not mutate either runtime's state.
"""
from __future__ import annotations
import re
from collections.abc import Callable, Mapping
from typing import Any

_CHARACTER_ID = re.compile(r"[A-Za-z0-9_-]{1,80}")

class RustRollout:
    """Opt-in routing policy; Rust failures fall back to Python per invocation."""
    def __init__(self, enabled_characters: Mapping[str, bool] | None = None,
                 diagnostic: Callable[[str, Exception], None] | None = None) -> None:
        self._enabled: dict[str, bool] = {}
        self._diagnostic = diagnostic
        for cid, enabled in (enabled_characters or {}).items():
            self.set_enabled(cid, enabled)

    @staticmethod
    def _validate_id(character_id: str) -> str:
        if not isinstance(character_id, str) or not _CHARACTER_ID.fullmatch(character_id):
            raise ValueError("character_id must match canonical ASCII profile ID")
        return character_id

    def is_enabled(self, character_id: str) -> bool:
        return self._enabled.get(self._validate_id(character_id), False)

    def set_enabled(self, character_id: str, enabled: bool) -> None:
        cid = self._validate_id(character_id)
        if not isinstance(enabled, bool):
            raise TypeError("enabled must be a boolean")
        self._enabled[cid] = enabled

    def disable(self, character_id: str) -> None:
        self.set_enabled(character_id, False)

    def dispatch(self, character_id: str, python_call: Callable[[], Any],
                 rust_call: Callable[[], Any]) -> tuple[Any, str]:
        """Return (result, route); fallback disables only this character."""
        cid = self._validate_id(character_id)
        if not self._enabled.get(cid, False):
            return python_call(), "python"
        try:
            return rust_call(), "rust"
        except Exception as error:
            self._enabled[cid] = False
            if self._diagnostic is not None:
                try:
                    self._diagnostic(cid, error)
                except Exception:
                    pass
            return python_call(), "python_fallback"
