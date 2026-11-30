"""Explicit, reversible Rust authority gate.

Verified activation requires an exact acceptance record for every native/runtime
gate. A separate owner_approved_unverified override exists only for the explicitly
authorized deployment path and never fabricates or satisfies verification evidence.
"""
from __future__ import annotations

import re
import threading
from collections.abc import Mapping

_CHARACTER_ID = re.compile(r"[A-Za-z0-9_-]{1,80}")
_REQUIRED_GATES = frozenset({
    "windows_native_build",
    "pyo3_import",
    "full_parity",
    "persistence_restart",
    "concurrency_isolation",
    "character_rollback",
})


class RustAuthorityError(RuntimeError):
    """Raised when production authority is not accepted or fails closed."""


class RustAuthorityGate:
    def __init__(self) -> None:
        self._enabled: set[str] = set()
        self._lock = threading.RLock()

    @staticmethod
    def _validate_id(character_id: str) -> str:
        if not isinstance(character_id, str) or not _CHARACTER_ID.fullmatch(character_id):
            raise ValueError("character_id must be canonical ASCII")
        return character_id

    def is_enabled(self, character_id: str) -> bool:
        cid = self._validate_id(character_id)
        with self._lock:
            return cid in self._enabled

    def set_enabled(
        self,
        character_id: str,
        enabled: bool,
        acceptance: Mapping[str, bool] | None = None,
        *,
        owner_approved_unverified: bool = False,
    ) -> None:
        cid = self._validate_id(character_id)
        if not isinstance(enabled, bool):
            raise TypeError("enabled must be a boolean")
        if not isinstance(owner_approved_unverified, bool):
            raise TypeError("owner_approved_unverified must be a boolean")
        with self._lock:
            if not enabled:
                self._enabled.discard(cid)
                return
            if owner_approved_unverified:
                if acceptance is not None:
                    raise RustAuthorityError(
                        "owner-approved unverified cutover cannot be combined with a fabricated gate record"
                    )
                self._enabled.add(cid)
                return
            if not isinstance(acceptance, Mapping):
                raise RustAuthorityError("production authority requires an explicit acceptance record")
            if set(acceptance) != _REQUIRED_GATES or any(
                not isinstance(value, bool) or value is not True for value in acceptance.values()
            ):
                missing = sorted(_REQUIRED_GATES - set(acceptance))
                extra = sorted(set(acceptance) - _REQUIRED_GATES)
                raise RustAuthorityError(
                    f"production authority gates are incomplete (missing={missing}, extra={extra})"
                )
            self._enabled.add(cid)

    @staticmethod
    def required_gates() -> tuple[str, ...]:
        return tuple(sorted(_REQUIRED_GATES))
