"""Retired per-character diagnostic rollout switch; no Python emotion fallback exists.

This controller is opt-in and does not mutate either runtime's state. Persistent
flags are available only when a caller explicitly injects a settings path.
"""
from __future__ import annotations

import errno
import hashlib
import json
import os
import re
import tempfile
import threading
import time
from collections.abc import Callable, Mapping
from contextlib import contextmanager
from pathlib import Path
from typing import Any

_CHARACTER_ID = re.compile(r"[A-Za-z0-9_-]{1,80}")
_SETTINGS_SCHEMA = 1
_SETTINGS_LOCKS_GUARD = threading.Lock()
_SETTINGS_LOCKS: dict[str, threading.RLock] = {}


class RustRolloutValidationError(RuntimeError):
    """Raised when a Rust result fails the caller-supplied acceptance gate."""


class RustRolloutSettingsError(RuntimeError):
    """Raised when persistent rollout flags cannot be safely read or written."""


def _settings_lock(path: Path) -> threading.RLock:
    key = str(path.resolve())
    with _SETTINGS_LOCKS_GUARD:
        lock = _SETTINGS_LOCKS.get(key)
        if lock is None:
            lock = threading.RLock()
            _SETTINGS_LOCKS[key] = lock
        return lock


@contextmanager
def _process_settings_lock(path: Path):
    """Serialize read/modify/replace across independent Kira processes."""
    key = str(path.resolve())
    lock_path = Path(tempfile.gettempdir()) / (
        "kira-rust-rollout-" + hashlib.sha256(os.fsencode(key)).hexdigest() + ".lock"
    )
    with lock_path.open("a+b") as stream:
        if os.name == "nt":
            import msvcrt

            stream.seek(0, os.SEEK_END)
            if stream.tell() == 0:
                stream.write(b"\\0")
                stream.flush()
            while True:
                stream.seek(0)
                try:
                    msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
                    break
                except OSError as exc:
                    if exc.errno not in (errno.EACCES, errno.EAGAIN, errno.EDEADLK):
                        raise
                    time.sleep(0.05)
            try:
                yield
            finally:
                stream.seek(0)
                msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)
        else:
            import fcntl

            fcntl.flock(stream.fileno(), fcntl.LOCK_EX)
            try:
                yield
            finally:
                fcntl.flock(stream.fileno(), fcntl.LOCK_UN)


class RustRollout:
    """Opt-in routing policy; Rust failures fall back to Python per character."""

    def __init__(
        self,
        enabled_characters: Mapping[str, bool] | None = None,
        diagnostic: Callable[[str, Exception], None] | None = None,
        *,
        settings_path: str | Path | None = None,
    ) -> None:
        self._enabled: dict[str, bool] = {}
        # Persisted flags are rollout intent, never process-local activation.
        # This prevents a stale on-disk "true" from reactivating Rust after a
        # crash or a failed durable rollback.
        self._configured: dict[str, bool] = {}
        self._diagnostic = diagnostic
        self._settings_path = Path(settings_path) if settings_path is not None else None
        self._locks_guard = threading.Lock()
        self._character_locks: dict[str, threading.RLock] = {}
        if self._settings_path is not None:
            try:
                self._configured.update(self._read_settings())
            except (OSError, ValueError, TypeError, RecursionError) as exc:
                raise RustRolloutSettingsError(
                    "persistent rollout settings are unreadable or invalid; Rust remains disabled"
                ) from exc
        initial_flags = enabled_characters or {}
        # Validate the entire caller-supplied set before persisting any entry.
        for character_id, enabled in initial_flags.items():
            self._validate_id(character_id)
            if not isinstance(enabled, bool):
                raise TypeError("enabled must be a boolean")
        for character_id, enabled in initial_flags.items():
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

    def _read_settings_unlocked(self) -> dict[str, bool]:
        path = self._settings_path
        if path is None or not path.exists():
            return {}
        try:
            payload = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError, RecursionError) as exc:
            raise RustRolloutSettingsError("rollout settings file is unreadable") from exc
        if (
            not isinstance(payload, dict)
            or set(payload) != {"schema_version", "characters"}
            or isinstance(payload.get("schema_version"), bool)
            or payload.get("schema_version") != _SETTINGS_SCHEMA
            or not isinstance(payload.get("characters"), dict)
        ):
            raise RustRolloutSettingsError("rollout settings schema is invalid")
        flags = payload["characters"]
        if any(
            not isinstance(key, str)
            or not _CHARACTER_ID.fullmatch(key)
            or not isinstance(value, bool)
            for key, value in flags.items()
        ):
            raise RustRolloutSettingsError("rollout settings contain invalid character flags")
        return dict(flags)

    def _read_settings(self) -> dict[str, bool]:
        path = self._settings_path
        if path is None:
            return {}
        with _settings_lock(path):
            with _process_settings_lock(path):
                return self._read_settings_unlocked()

    def _persist_flag(self, character_id: str, enabled: bool) -> None:
        path = self._settings_path
        if path is None:
            return
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            with _settings_lock(path):
                with _process_settings_lock(path):
                    flags = self._read_settings_unlocked()
                    flags[character_id] = enabled
                    encoded = json.dumps(
                        {"schema_version": _SETTINGS_SCHEMA, "characters": flags},
                        ensure_ascii=False,
                        allow_nan=False,
                        sort_keys=True,
                        separators=(",", ":"),
                    )
                    temporary: Path | None = None
                    try:
                        with tempfile.NamedTemporaryFile(
                            mode="w",
                            encoding="utf-8",
                            dir=path.parent,
                            prefix=f".{path.name}.",
                            suffix=".tmp",
                            delete=False,
                        ) as stream:
                            temporary = Path(stream.name)
                            stream.write(encoded)
                            stream.flush()
                            os.fsync(stream.fileno())
                        os.replace(temporary, path)
                        temporary = None
                    finally:
                        if temporary is not None:
                            try:
                                temporary.unlink(missing_ok=True)
                            except OSError:
                                pass
        except (OSError, TypeError, ValueError, RustRolloutSettingsError) as exc:
            raise RustRolloutSettingsError("could not persist rollout flag safely") from exc

    def is_enabled(self, character_id: str) -> bool:
        cid = self._validate_id(character_id)
        with self._lock_for(cid):
            return self._enabled.get(cid, False)

    def is_configured(self, character_id: str) -> bool:
        """Return the persisted rollout intent without implying this process is active."""
        cid = self._validate_id(character_id)
        with self._lock_for(cid):
            return self._configured.get(cid, False)

    def activate_persisted(
        self, character_id: str, preflight: Callable[[], bool]
    ) -> bool:
        """Activate a persisted opt-in only after an explicit process-start preflight.

        A missing/false/non-boolean/raising preflight fails closed and attempts to
        persist the disable. Even if that write fails, this process stays disabled;
        a later process will again require preflight before using the stale flag.
        """
        cid = self._validate_id(character_id)
        if not callable(preflight):
            raise TypeError("preflight must be callable")
        with self._lock_for(cid):
            self._enabled[cid] = False
            if not self._configured.get(cid, False):
                return False
            try:
                accepted = preflight()
                if type(accepted) is not bool or not accepted:
                    raise RustRolloutValidationError(
                        "persisted Rust rollout failed startup preflight"
                    )
            except Exception as error:
                self._configured[cid] = False
                try:
                    self._persist_flag(cid, False)
                except RustRolloutSettingsError as persist_error:
                    error = RustRolloutSettingsError(
                        f"{error}; additionally failed to persist startup rollback: {persist_error}"
                    )
                if self._diagnostic is not None:
                    try:
                        self._diagnostic(cid, error)
                    except Exception:
                        pass
                return False
            self._enabled[cid] = True
            return True

    def set_enabled(self, character_id: str, enabled: bool) -> None:
        cid = self._validate_id(character_id)
        if not isinstance(enabled, bool):
            raise TypeError("enabled must be a boolean")
        with self._lock_for(cid):
            if not enabled:
                # Disable in memory first: a failed disk write must not keep this
                # process on Rust. The caller still receives the persistence error.
                self._enabled[cid] = False
                self._configured[cid] = False
                self._persist_flag(cid, False)
                return
            # A failed re-enable must not leave a previously active/configured flag.
            self._enabled[cid] = False
            self._configured[cid] = False
            self._persist_flag(cid, True)
            self._configured[cid] = True
            self._enabled[cid] = True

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
                self._enabled[cid] = False
                self._configured[cid] = False
                if self._settings_path is not None:
                    try:
                        self._persist_flag(cid, False)
                    except RustRolloutSettingsError as persist_error:
                        # Keep this process disabled even if durable rollback fails.
                        error = RustRolloutSettingsError(
                            f"{error}; additionally failed to persist rollback: {persist_error}"
                        )
                if self._diagnostic is not None:
                    try:
                        self._diagnostic(cid, error)
                    except Exception:
                        pass
                return python_call(), "python_fallback"
