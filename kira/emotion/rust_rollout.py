"""KR-09 per-character rollout switch with fail-closed Python fallback.

This controller is opt-in and does not mutate either runtime's state.
"""
from __future__ import annotations

import re
import threading
from collections.abc import Callable, Mapping
from typing import Any

_CHARACTER_ID = re.compile(r"[A-Za-z0-9_-]{1,80}")


class RustRolloutValidationError(RuntimeError):
    """Raised when a Rust result fails the caller-supplied acceptance gate."""


class RustRollout:
    """Opt-in routing policy; Rust failures fall back to Python per character."""

    def __init__(
        self,
        enabled_characters: Mapping[str, bool] | None = None,
        diagnostic: Callable[[str, Exception], None] | None = None,
    ) -> None:
        self._enabled: dict[str, bool] = {}
        self._diagnostic = diagnostic
        self._locks_guard = threading.Lock()
        self._character_locks: dict[str, threading.RLock] = {}
        for character_id, enabled in (enabled_characters or {}).items():
            self.set_enabled(character_id, enabled)

    @staticmethod
    def _validate_id(character_id: str) -> str:
        if not isinstance(character_id, str) or not _CHARACTER_ID.fullmatch(character_id):
            raise ValueError("character_id must match canonical ASCII profile ID")
        return character_id

    def _lock_for(self, character_id: str) -> threading.RLock:
        with self._locks_guard:
            lock = self._character_locks.get(character_id)
            if lock is None:
                lock = threading.RLock()
                self._character_locks[character_id] = lock
            return lock

    def is_enabled(self, character_id: str) -> bool:
        cid = self._validate_id(character_id)
        with self._lock_for(cid):
            return self._enabled.get(cid, False)

    def set_enabled(self, character_id: str, enabled: bool) -> None:
        cid = self._validate_id(character_id)
        if not isinstance(enabled, bool):
            raise TypeError("enabled must be a boolean")
        with self._lock_for(cid):
            self._enabled[cid] = enabled

    def disable(self, character_id: str) -> None:
        self.set_enabled(character_id, False)

    def dispatch(
        self,
        character_id: str,
        python_call: Callable[[], Any],
        rust_call: Callable[[], Any],
        rust_validator: Callable[[Any], bool] | None = None,
    ) -> tuple[Any, str]:
        """Return (result, route); validation failures disable only this character.

        Rust is never called without an explicit validator. Missing, false, non-boolean,
        or raising validators disable this character and route to Python. This makes
        the acceptance gate mandatory rather than relying on every caller to remember it.
        """
        cid = self._validate_id(character_id)
        with self._lock_for(cid):
            if not self._enabled.get(cid, False):
                return python_call(), "python"
            try:
                if rust_validator is None:
                    raise RustRolloutValidationError(
                        "Rust result validator is required for rollout"
                    )
                result = rust_call()
                accepted = rust_validator(result)
                if not isinstance(accepted, bool):
                    raise RustRolloutValidationError(
                        "Rust result validator must return a boolean"
                    )
                if not accepted:
                    raise RustRolloutValidationError(
                        "Rust result failed the rollout acceptance gate"
                    )
                return result, "rust"
            except Exception as error:
                # Disable before fallback so a failed Rust route cannot be re-entered.
                self._enabled[cid] = False
                if self._diagnostic is not None:
                    try:
                        self._diagnostic(cid, error)
                    except Exception:
                        # Diagnostics must never prevent the safe Python fallback.
                        pass
                return python_call(), "python_fallback"
