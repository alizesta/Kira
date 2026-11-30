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

from ..autosave_gate import autosave_write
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


def _is_finite_json_number(value: object, *, minimum: float | None = None,
                            maximum: float | None = None) -> bool:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return False
    try:
        number = float(value)
    except (TypeError, ValueError, OverflowError):
        return False
    return (
        math.isfinite(number)
        and (minimum is None or number >= minimum)
        and (maximum is None or number <= maximum)
    )


def _is_json_integer(value: object, *, minimum: int = 0) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value >= minimum


def _valid_character_profile_payload(profile: object, character_id: str) -> bool:
    fields = {"id", "display_name", "identity_version", "baseline_traits"}
    if not isinstance(profile, dict) or set(profile) != fields:
        return False
    traits = profile.get("baseline_traits")
    return (
        profile.get("id") == character_id
        and isinstance(profile.get("display_name"), str)
        and bool(profile["display_name"].strip())
        and len(profile["display_name"]) <= 80
        and _is_json_integer(profile.get("identity_version"), minimum=1)
        and isinstance(traits, dict)
        and all(
            isinstance(key, str)
            and bool(key.strip())
            and _is_finite_json_number(value, minimum=0.0, maximum=1.0)
            for key, value in traits.items()
        )
    )


def _valid_engine_state_payload(value: object, captured_at: float) -> bool:
    if not _valid_json_object_payload(value):
        return False
    try:
        state = json.loads(value)
    except (TypeError, ValueError, RecursionError):
        return False
    required = {"schema", "updated_at", "emotions", "behaviors", "energy", "relationship"}
    relationship_fields = {"trust", "closeness", "familiarity", "comfort", "tension"}
    from .runtime import BEHAVIORS, EMOTIONS
    if not required.issubset(state):
        return False
    relationship = state.get("relationship")
    if (
        not _is_json_integer(state.get("schema"), minimum=1)
        or state.get("schema") != 1
        or not all(isinstance(key, str) and key in EMOTIONS for key in state["emotions"])
        or not all(isinstance(key, str) and key in BEHAVIORS for key in state["behaviors"])
        or not _is_finite_json_number(state.get("updated_at"), minimum=0.0, maximum=captured_at)
        or not _is_finite_json_number(state.get("energy"), minimum=0.0, maximum=100.0)
        or not isinstance(state.get("emotions"), dict)
        or not isinstance(state.get("behaviors"), dict)
        or not isinstance(relationship, dict)
        or set(relationship) != relationship_fields
    ):
        return False
    if not all(
        _is_finite_json_number(score, minimum=0.0, maximum=100.0)
        for score in state["emotions"].values()
    ):
        return False
    if not all(
        _is_finite_json_number(score, minimum=0.0, maximum=100.0)
        for score in state["behaviors"].values()
    ):
        return False
    if not all(
        _is_finite_json_number(score, minimum=0.0, maximum=100.0)
        for score in relationship.values()
    ):
        return False
    if "last_signal" in state and not isinstance(state["last_signal"], str):
        return False
    if "last_interaction" in state and not _is_finite_json_number(
        state["last_interaction"], minimum=0.0, maximum=captured_at
    ):
        return False
    if "last_user_signals" in state and (
        not isinstance(state["last_user_signals"], list)
        or not all(isinstance(item, str) for item in state["last_user_signals"])
    ):
        return False
    if "recent_events" in state:
        events = state["recent_events"]
        if not isinstance(events, list) or len(events) > 80:
            return False
        for event in events:
            if (
                not isinstance(event, dict)
                or set(event) != {"name", "at", "detail"}
                or not isinstance(event["name"], str)
                or not event["name"].strip()
                or len(event["name"]) > 80
                or not isinstance(event["detail"], str)
                or len(event["detail"]) > 180
                or not _is_finite_json_number(event["at"], minimum=0.0, maximum=captured_at)
            ):
                return False
    return True


def _valid_runtime_config_payload(value: object) -> bool:
    if not _valid_json_object_payload(value):
        return False
    try:
        config = json.loads(value)
    except (TypeError, ValueError, RecursionError):
        return False
    numeric_fields = {
        "emotion_half_life_s", "behavior_half_life_s",
        "energy_recovery_per_second", "user_message_energy_cost",
        "reply_energy_cost", "relationship_tension_recovery_per_day",
        "wait_after_s", "away_after_s", "very_long_away_s",
    }
    required = numeric_fields | {"event_limit", "relationship_deltas"}
    if set(config) != required:
        return False
    for name in numeric_fields:
        minimum = 0.0 if name not in {"emotion_half_life_s", "behavior_half_life_s"} else 0.000000000001
        if not _is_finite_json_number(config[name], minimum=minimum):
            return False
    if not (
        config["wait_after_s"] <= config["away_after_s"] <= config["very_long_away_s"]
        and _is_json_integer(config["event_limit"], minimum=1)
        and config["event_limit"] <= 80
        and isinstance(config["relationship_deltas"], dict)
        and all(
            isinstance(key, str) and _is_finite_json_number(amount)
            for key, amount in config["relationship_deltas"].items()
        )
    ):
        return False
    return True


def _valid_self_model_payload(model: object, character_id: str, captured_at: float) -> bool:
    fields = {
        "character_id", "evidence", "capabilities", "limits", "active_hint",
        "uncertainty_count", "verified_corrections", "error_count",
        "last_reflection_at", "reflection_window_started_at", "reflection_window_count",
        "last_reflection_evidence_ids", "reflection_evidence_history",
    }
    if not isinstance(model, dict) or set(model) != fields:
        return False
    if (
        model.get("character_id") != character_id
        or not all(isinstance(model.get(name), list) for name in (
            "evidence", "capabilities", "limits",
            "last_reflection_evidence_ids", "reflection_evidence_history",
        ))
        or len(model["evidence"]) > 128
        or len(model["capabilities"]) > 64
        or len(model["limits"]) > 64
        or not all(_is_json_integer(model.get(name)) for name in (
            "uncertainty_count", "verified_corrections", "error_count",
            "last_reflection_at", "reflection_window_started_at", "reflection_window_count",
        ))
        or model["last_reflection_at"] > captured_at
        or model["reflection_window_started_at"] > captured_at
    ):
        return False
    evidence_ids = set()
    evidence_by_id = {}
    for evidence in model["evidence"]:
        if (
            not isinstance(evidence, dict)
            or set(evidence) != {"id", "source", "observed_at"}
            or not isinstance(evidence["id"], str)
            or not evidence["id"].strip()
            or len(evidence["id"]) > 96
            or not isinstance(evidence["source"], str)
            or evidence["source"] not in {"direct_observation", "tool_result", "user_confirmation"}
            or not _is_json_integer(evidence["observed_at"])
            or evidence["observed_at"] > captured_at
            or evidence["id"] in evidence_ids
        ):
            return False
        evidence_ids.add(evidence["id"])
        evidence_by_id[evidence["id"]] = evidence
    if model["active_hint"] is not None:
        hint = model["active_hint"]
        if (
            not isinstance(hint, dict)
            or set(hint) != {"text", "evidence_ids", "created_at", "expires_at"}
            or not isinstance(hint["text"], str)
            or not hint["text"].strip()
            or len(hint["text"]) > 220
            or not isinstance(hint["evidence_ids"], list)
            or not hint["evidence_ids"]
            or not all(isinstance(item, str) and item in evidence_ids for item in hint["evidence_ids"])
            or len(set(hint["evidence_ids"])) != len(hint["evidence_ids"])
            or hint["evidence_ids"] != model["last_reflection_evidence_ids"]
            or any(evidence_by_id[item]["observed_at"] > hint["created_at"] for item in hint["evidence_ids"])
            or not _is_json_integer(hint["created_at"])
            or not _is_json_integer(hint["expires_at"], minimum=1)
            or hint["created_at"] > captured_at
            or not hint["created_at"] < hint["expires_at"] <= hint["created_at"] + 3600
            or captured_at >= hint["expires_at"]
        ):
            return False
    evidence_statuses = {"verified", "inferred", "unknown"}
    for estimate in model["capabilities"]:
        if (
            not isinstance(estimate, dict)
            or set(estimate) != {
                "capability", "confidence", "evidence_count", "evidence_status",
                "evidence_ids", "last_verified_at",
            }
            or not isinstance(estimate["capability"], str)
            or not estimate["capability"].strip()
            or len(estimate["capability"]) > 64
            or not _is_finite_json_number(estimate["confidence"], minimum=0.0, maximum=1.0)
            or not _is_json_integer(estimate["evidence_count"])
            or not isinstance(estimate["evidence_status"], str)
            or estimate["evidence_status"] not in evidence_statuses
            or not isinstance(estimate["evidence_ids"], list)
            or estimate["evidence_count"] != len(estimate["evidence_ids"])
            or len(estimate["evidence_ids"]) > 16
            or not all(isinstance(item, str) and item in evidence_ids for item in estimate["evidence_ids"])
            or len(set(estimate["evidence_ids"])) != len(estimate["evidence_ids"])
            or not _is_json_integer(estimate["last_verified_at"])
            or estimate["last_verified_at"] > captured_at
        ):
            return False
        status = estimate["evidence_status"]
        if status == "verified":
            if not estimate["evidence_ids"] or estimate["confidence"] <= 0.0 or any(
                evidence_by_id[item]["observed_at"] > estimate["last_verified_at"]
                for item in estimate["evidence_ids"]
            ):
                return False
        elif status == "inferred":
            if not estimate["evidence_ids"] or estimate["confidence"] <= 0.0 or estimate["last_verified_at"] != 0:
                return False
        elif estimate["confidence"] != 0.0 or estimate["last_verified_at"] != 0:
            return False
    for limit in model["limits"]:
        if (
            not isinstance(limit, dict)
            or set(limit) != {
                "capability", "description", "confidence", "evidence_status",
                "evidence_ids", "last_verified_at",
            }
            or not isinstance(limit["capability"], str)
            or not limit["capability"].strip()
            or len(limit["capability"]) > 64
            or not isinstance(limit["description"], str)
            or not limit["description"].strip()
            or len(limit["description"]) > 180
            or not _is_finite_json_number(limit["confidence"], minimum=0.0, maximum=1.0)
            or not isinstance(limit["evidence_status"], str)
            or limit["evidence_status"] not in evidence_statuses
            or not isinstance(limit["evidence_ids"], list)
            or len(limit["evidence_ids"]) > 16
            or not all(isinstance(item, str) and item in evidence_ids for item in limit["evidence_ids"])
            or len(set(limit["evidence_ids"])) != len(limit["evidence_ids"])
            or not _is_json_integer(limit["last_verified_at"])
            or limit["last_verified_at"] > captured_at
        ):
            return False
        status = limit["evidence_status"]
        if status == "verified":
            if not limit["evidence_ids"] or limit["confidence"] <= 0.0 or any(
                evidence_by_id[item]["observed_at"] > limit["last_verified_at"]
                for item in limit["evidence_ids"]
            ):
                return False
        elif status == "inferred":
            if not limit["evidence_ids"] or limit["confidence"] <= 0.0 or limit["last_verified_at"] != 0:
                return False
        elif limit["confidence"] != 0.0 or limit["last_verified_at"] != 0:
            return False
    if not all(
        isinstance(item, str) and item in evidence_ids
        for item in model["last_reflection_evidence_ids"]
    ):
        return False
    if not all(
        isinstance(history, list) and all(
            isinstance(item, str) and item in evidence_ids for item in history
        )
        for history in model["reflection_evidence_history"]
    ):
        return False
    if (
        len(model["reflection_evidence_history"]) != model["reflection_window_count"]
        or model["reflection_window_count"] > 12
        or len(model["last_reflection_evidence_ids"]) > 12
        or len(set(model["last_reflection_evidence_ids"])) != len(model["last_reflection_evidence_ids"])
    ):
        return False
    for history in model["reflection_evidence_history"]:
        if (
            not history
            or len(history) > 12
            or len(set(history)) != len(history)
        ):
            return False
    if model["reflection_window_count"] == 0:
        if model["last_reflection_at"] != 0 or model["reflection_window_started_at"] != 0 or model["last_reflection_evidence_ids"]:
            return False
    elif (
        model["last_reflection_at"] < model["reflection_window_started_at"]
        or not model["last_reflection_evidence_ids"]
        or model["reflection_evidence_history"][-1] != model["last_reflection_evidence_ids"]
    ):
        return False
    return True


def _valid_emotional_memory_payload(memory: object, character_id: str, captured_at: float) -> bool:
    fields = {
        "character_id", "id", "kind", "provenance", "text", "created_at",
        "reinforced_at", "last_recalled_at", "recall_count", "reinforcements",
        "speaker", "impact",
    }
    if not isinstance(memory, dict) or set(memory) != fields:
        return False
    kind = memory.get("kind")
    if (
        memory.get("character_id") != character_id
        or not isinstance(memory.get("id"), str)
        or not memory["id"].strip()
        or len(memory["id"]) > 96
        or kind not in {"interaction", "kira_emotion"}
        or not isinstance(memory.get("text"), str)
        or not memory["text"].strip()
        or len(memory["text"]) > 280
        or not all(_is_json_integer(memory.get(name)) for name in (
            "created_at", "reinforced_at", "last_recalled_at",
            "recall_count", "reinforcements",
        ))
        or memory["created_at"] > memory["reinforced_at"]
        or memory["reinforced_at"] > captured_at
        or memory["last_recalled_at"] > captured_at
        or not _is_finite_json_number(memory.get("impact"), minimum=0.0, maximum=100.0)
    ):
        return False
    if kind == "interaction":
        provenance = memory["provenance"]
        if (
            memory["speaker"] != "user"
            or not isinstance(provenance, dict)
            or set(provenance) != {"user_interaction"}
            or not isinstance(provenance["user_interaction"], dict)
            or set(provenance["user_interaction"]) != {"signal"}
        ):
            return False
        signal = provenance["user_interaction"]["signal"]
        if signal is not None and signal not in {
            "down", "stressed", "hostile", "frustrated", "praise", "flirt", "thanks",
            "excited", "joke", "apology", "goodbye", "jealous", "bored", "achievement",
            "hurt", "gaming",
        }:
            return False
    elif memory["speaker"] != "assistant" or memory["provenance"] != "character_reply":
        return False
    return True


def _valid_rust_snapshot_payload_impl(snapshot: object, character_id: str) -> bool:
    if (
        not isinstance(snapshot, dict)
        or set(snapshot) != _RUST_SNAPSHOT_FIELDS
        or snapshot.get("schema_version") != RUST_CHARACTER_SNAPSHOT_SCHEMA
        or isinstance(snapshot.get("schema_version"), bool)
        or snapshot.get("character_id") != character_id
        or not _valid_persisted_timestamp(snapshot.get("captured_at"))
        or not _valid_character_profile_payload(snapshot.get("profile"), character_id)
        or not _valid_engine_state_payload(snapshot.get("emotional_engine_json"), float(snapshot["captured_at"]))
        or not _valid_runtime_config_payload(snapshot.get("runtime_config_json"))
        or not _valid_self_model_payload(snapshot.get("self_model"), character_id, float(snapshot["captured_at"]))
        or not isinstance(snapshot.get("emotional_memories"), list)
        or len(snapshot["emotional_memories"]) > 120
    ):
        return False
    ids = set()
    for memory in snapshot["emotional_memories"]:
        if (
            not _valid_emotional_memory_payload(memory, character_id, float(snapshot["captured_at"]))
            or memory["id"] in ids
        ):
            return False
        ids.add(memory["id"])
    return True


def _valid_rust_snapshot_payload(snapshot: object, character_id: str) -> bool:
    try:
        return _valid_rust_snapshot_payload_impl(snapshot, character_id)
    except (TypeError, ValueError, OverflowError, RecursionError):
        return False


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
        # The auto-save gate is outermost: a backup restore pauses this writer before it touches the sidecar.
        with autosave_write():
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
                or not _valid_rust_snapshot_payload(previous_snapshot, self.character_id)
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
        if not _valid_rust_snapshot_payload(snapshot, self.character_id):
            raise RustSnapshotPersistenceError("Rust snapshot contains invalid nested domain data")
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
