"""Opt-in persistence adapter for isolated Rust character-state snapshots."""
from __future__ import annotations

import errno
import hashlib
import importlib
import json
import math
import os
import re
import tempfile
import threading
import time
from contextlib import contextmanager
from collections.abc import Mapping
from pathlib import Path

from .rust_shadow import RustEmotionUnavailable
from .rust_policy import build_runtime_kwargs

class RustSnapshotPersistenceError(RuntimeError):
    """Raised when a character-scoped Rust snapshot cannot be saved or restored."""


RUST_CHARACTER_SNAPSHOT_SCHEMA = 3
_RUST_SNAPSHOT_FIELDS = frozenset({
    "schema_version", "character_id", "profile", "captured_at",
    "emotional_engine_json", "runtime_config_json", "self_model",
    "emotional_memories",
})
_PERSISTENCE_LOCKS_GUARD = threading.Lock()
_PERSISTENCE_LOCKS: dict[str, threading.RLock] = {}


def _persistence_lock(path: Path) -> threading.RLock:
    key = str(path.resolve())
    with _PERSISTENCE_LOCKS_GUARD:
        lock = _PERSISTENCE_LOCKS.get(key)
        if lock is None:
            lock = threading.RLock()
            _PERSISTENCE_LOCKS[key] = lock
        return lock


@contextmanager
def _process_persistence_lock(path: Path):
    """Serialize sidecar access across independent processes on the same host."""
    key = hashlib.sha256(os.fsencode(str(path.resolve()))).hexdigest()
    lock_path = Path(tempfile.gettempdir()) / f"kira-rust-snapshot-{key}.lock"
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


@contextmanager
def _sidecar_lock(path: Path):
    """Use a consistent lock order for threads and separate Kira processes."""
    with _persistence_lock(path):
        with _process_persistence_lock(path):
            yield


def _snapshot_timestamp(now: float) -> float:
    if isinstance(now, bool):
        raise ValueError("snapshot time must be numeric, not boolean")
    try:
        timestamp = float(now)
    except (TypeError, ValueError, OverflowError) as exc:
        raise ValueError("snapshot time must be numeric") from exc
    if not math.isfinite(timestamp) or timestamp < 0 or timestamp >= float(2**63):
        raise ValueError("snapshot time must be finite, non-negative and within the supported range")
    return timestamp



def _valid_persisted_timestamp(value: object) -> bool:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return False
    try:
        timestamp = float(value)
    except (TypeError, ValueError, OverflowError):
        return False
    return math.isfinite(timestamp) and 0 <= timestamp < float(2**63)


def _valid_json_object_payload(value: object) -> bool:
    """Check that an embedded JSON payload is a valid object before replacing disk state."""
    if not isinstance(value, str):
        return False
    try:
        decoded = json.loads(value)
    except (TypeError, ValueError, RecursionError):
        return False
    return isinstance(decoded, dict)


def build_runtime_config_json(library: object | None, now: float) -> str:
    """Serialize the exact validated Python runtime policy for a Rust character aggregate."""
    policy = build_runtime_kwargs(library, now)
    policy.pop("now")
    deltas = policy.pop("relationship_deltas_json")
    policy["relationship_deltas"] = json.loads(deltas)
    return json.dumps(policy, ensure_ascii=False, allow_nan=False, separators=(",", ":"))


def create_rust_character_state(
    character_id: str,
    display_name: str,
    library: object | None,
    now: float,
    *,
    identity_version: int = 1,
    baseline_traits: Mapping[str, float] | None = None,
) -> object:
    """Explicitly create a Rust-owned per-character aggregate; never wired into production chat."""
    try:
        extension = importlib.import_module("kira_emotional_engine")
    except ImportError as exc:
        raise RustEmotionUnavailable(
            "Rust emotional extension is unavailable; Python remains authoritative"
        ) from exc
    state_type = getattr(extension, "CharacterState", None)
    if state_type is None:
        raise RustEmotionUnavailable("Rust extension has no CharacterState snapshot bridge")
    traits = dict(baseline_traits or {})
    try:
        return state_type(
            character_id,
            display_name,
            int(identity_version),
            json.dumps(traits, ensure_ascii=False, allow_nan=False, separators=(",", ":")),
            build_runtime_config_json(library, now),
        )
    except (TypeError, ValueError, OverflowError) as exc:
        raise RustEmotionUnavailable("Rust character state could not be constructed") from exc


class RustCharacterStatePersistence:
    """Explicit opt-in, per-character sidecar persistence for Rust shadow state.

    This never changes EmotionalRuntime's authoritative Python persistence file.
    """

    ENVELOPE_SCHEMA = 1

    def __init__(self, directory: str | Path, character_id: str) -> None:
        if not isinstance(character_id, str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,80}", character_id):
            raise ValueError("character_id must match the canonical ASCII profile ID format")
        self.character_id = character_id
        self.path = Path(directory) / f"{character_id}.snapshot.json"

    def save(self, character_state: object, now: float) -> Path:
        # Serialize preflight, Rust clock advancement and replacement across threads/processes.
        with _sidecar_lock(self.path):
            return self._save_locked(character_state, now)

    def _save_locked(self, character_state: object, now: float) -> Path:
        timestamp = _snapshot_timestamp(now)
        if getattr(character_state, "character_id", None) != self.character_id:
            raise RustSnapshotPersistenceError("character state does not match persistence scope")

        # Reject stale/corrupt disk state before asking Rust to advance its in-memory clock.
        if self.path.exists():
            try:
                previous = json.loads(self.path.read_text(encoding="utf-8"))
            except (OSError, ValueError, TypeError) as exc:
                raise RustSnapshotPersistenceError("existing snapshot is unreadable; refusing overwrite") from exc
            previous_at = previous.get("captured_at") if isinstance(previous, dict) else None
            previous_snapshot = previous.get("snapshot") if isinstance(previous, dict) else None
            if (
                not isinstance(previous, dict)
                or set(previous) != {"schema_version", "character_id", "captured_at", "snapshot"}
                or isinstance(previous.get("schema_version"), bool)
                or previous.get("schema_version") != self.ENVELOPE_SCHEMA
                or previous.get("character_id") != self.character_id
                or not _valid_persisted_timestamp(previous_at)
                or not isinstance(previous_snapshot, dict)
                or set(previous_snapshot) != {
                    "schema_version", "character_id", "profile", "captured_at",
                    "emotional_engine_json", "runtime_config_json", "self_model",
                    "emotional_memories",
                }
                or previous_snapshot.get("character_id") != self.character_id
                or not isinstance(previous_snapshot.get("profile"), dict)
                or (
                    previous_snapshot["profile"].get("id") is not None
                    and previous_snapshot["profile"].get("id") != self.character_id
                )
                or not isinstance(previous_snapshot.get("self_model"), dict)
                or (
                    previous_snapshot["self_model"].get("character_id") is not None
                    and previous_snapshot["self_model"].get("character_id") != self.character_id
                )
                or not _valid_json_object_payload(previous_snapshot.get("emotional_engine_json"))
                or not _valid_json_object_payload(previous_snapshot.get("runtime_config_json"))
                or not isinstance(previous_snapshot.get("emotional_memories"), list)
                or any(
                    not isinstance(memory, dict)
                    or (
                        memory.get("character_id") is not None
                        and memory.get("character_id") != self.character_id
                    )
                    for memory in previous_snapshot["emotional_memories"]
                )
                or isinstance(previous_snapshot.get("schema_version"), bool)
                or previous_snapshot.get("schema_version") != RUST_CHARACTER_SNAPSHOT_SCHEMA
                or not _valid_persisted_timestamp(previous_snapshot.get("captured_at"))
                or float(previous_snapshot.get("captured_at")) != float(previous_at)
            ):
                raise RustSnapshotPersistenceError("existing snapshot envelope is invalid; refusing overwrite")
            if previous_at > timestamp:
                raise RustSnapshotPersistenceError("refusing to overwrite a newer character snapshot")

        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
        except OSError as exc:
            raise RustSnapshotPersistenceError("snapshot directory could not be created") from exc

        try:
            snapshot = json.loads(str(character_state.snapshot_json(timestamp)))
        except (TypeError, ValueError, OSError, RuntimeError) as exc:
            raise RustSnapshotPersistenceError("Rust character snapshot could not be serialized") from exc
        if not isinstance(snapshot, dict) or set(snapshot) != _RUST_SNAPSHOT_FIELDS:
            raise RustSnapshotPersistenceError("Rust snapshot has an invalid schema shape")
        if (
            isinstance(snapshot.get("schema_version"), bool)
            or snapshot.get("schema_version") != RUST_CHARACTER_SNAPSHOT_SCHEMA
        ):
            raise RustSnapshotPersistenceError("unsupported Rust character snapshot schema")
        if snapshot.get("character_id") != self.character_id:
            raise RustSnapshotPersistenceError("Rust snapshot character scope mismatch")
        captured_at = snapshot.get("captured_at")
        if (
            isinstance(captured_at, bool)
            or not isinstance(captured_at, (int, float))
            or not math.isfinite(float(captured_at))
            or float(captured_at) != timestamp
        ):
            raise RustSnapshotPersistenceError("Rust snapshot capture timestamp mismatch")

        envelope = {
            "schema_version": self.ENVELOPE_SCHEMA,
            "character_id": self.character_id,
            "captured_at": timestamp,
            "snapshot": snapshot,
        }
        try:
            encoded = json.dumps(envelope, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
            temporary: Path | None = None
            try:
                with tempfile.NamedTemporaryFile(
                    mode="w",
                    encoding="utf-8",
                    dir=self.path.parent,
                    prefix=f".{self.path.name}.",
                    suffix=".tmp",
                    delete=False,
                ) as stream:
                    temporary = Path(stream.name)
                    stream.write(encoded)
                    stream.flush()
                    os.fsync(stream.fileno())
                os.replace(temporary, self.path)
                temporary = None
            except OSError:
                if temporary is not None:
                    try:
                        temporary.unlink(missing_ok=True)
                    except OSError:
                        pass
                raise
        except (OSError, TypeError, ValueError) as exc:
            raise RustSnapshotPersistenceError("atomic Rust snapshot write failed") from exc
        return self.path

    def restore(self, character_state: object, now: float) -> float:
        # Keep readers and writers on this sidecar in one cross-process critical section.
        with _sidecar_lock(self.path):
            return self._restore_locked(character_state, now)

    def _restore_locked(self, character_state: object, now: float) -> float:
        timestamp = _snapshot_timestamp(now)
        if getattr(character_state, "character_id", None) != self.character_id:
            raise RustSnapshotPersistenceError("character state does not match persistence scope")
        try:
            envelope = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError) as exc:
            raise RustSnapshotPersistenceError("character snapshot is missing or unreadable") from exc
        if (
            not isinstance(envelope, dict)
            or set(envelope) != {"schema_version", "character_id", "captured_at", "snapshot"}
            or isinstance(envelope.get("schema_version"), bool)
            or envelope.get("schema_version") != self.ENVELOPE_SCHEMA
        ):
            raise RustSnapshotPersistenceError("unsupported persistence envelope")
        if envelope.get("character_id") != self.character_id:
            raise RustSnapshotPersistenceError("persisted character scope mismatch")
        captured_at = envelope.get("captured_at")
        if not _valid_persisted_timestamp(captured_at) or float(captured_at) > timestamp:
            raise RustSnapshotPersistenceError("persisted snapshot timestamp is invalid or in the future")
        snapshot = envelope.get("snapshot")
        if (
            not isinstance(snapshot, dict)
            or set(snapshot) != {
                "schema_version", "character_id", "profile", "captured_at",
                "emotional_engine_json", "runtime_config_json", "self_model",
                "emotional_memories",
            }
            or snapshot.get("character_id") != self.character_id
        ):
            raise RustSnapshotPersistenceError("persisted snapshot payload has an invalid shape or character scope")
        if (
            isinstance(snapshot.get("schema_version"), bool)
            or snapshot.get("schema_version") != RUST_CHARACTER_SNAPSHOT_SCHEMA
        ):
            raise RustSnapshotPersistenceError("unsupported Rust character snapshot schema")
        snapshot_at = snapshot.get("captured_at")
        if (
            not _valid_persisted_timestamp(snapshot_at)
            or float(snapshot_at) != float(captured_at)
        ):
            raise RustSnapshotPersistenceError("envelope and snapshot timestamps differ")
        try:
            character_state.restore_snapshot_json(
                json.dumps(snapshot, ensure_ascii=False, allow_nan=False, separators=(",", ":")),
                timestamp,
            )
        except (TypeError, ValueError, RuntimeError, OSError) as exc:
            raise RustSnapshotPersistenceError("Rust rejected the persisted character snapshot") from exc
        return float(captured_at)
