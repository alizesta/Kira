"""Opt-in persistence adapter for isolated Rust character-state snapshots."""
from __future__ import annotations

import importlib
import json
import math
import os
import re
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from .rust_shadow import RustEmotionUnavailable, build_runtime_kwargs

class RustSnapshotPersistenceError(RuntimeError):
    """Raised when a character-scoped Rust snapshot cannot be saved or restored."""


RUST_CHARACTER_SNAPSHOT_SCHEMA = 2


def _snapshot_timestamp(now: float) -> int:
    if isinstance(now, bool):
        raise ValueError("snapshot time must be numeric, not boolean")
    try:
        timestamp = float(now)
    except (TypeError, ValueError, OverflowError) as exc:
        raise ValueError("snapshot time must be numeric") from exc
    if not math.isfinite(timestamp) or timestamp < 0:
        raise ValueError("snapshot time must be finite and non-negative")
    return int(timestamp)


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
        if not isinstance(character_id, str) or not re.fullmatch(r"[a-z0-9-]{1,32}", character_id):
            raise ValueError("character_id must be a canonical lowercase ID")
        self.character_id = character_id
        self.path = Path(directory) / f"{character_id}.snapshot.json"

    def save(self, character_state: object, now: float) -> Path:
        timestamp = _snapshot_timestamp(now)
        if getattr(character_state, "character_id", None) != self.character_id:
            raise RustSnapshotPersistenceError("character state does not match persistence scope")
        try:
            snapshot = json.loads(str(character_state.snapshot_json(timestamp)))
        except (TypeError, ValueError, OSError) as exc:
            raise RustSnapshotPersistenceError("Rust character snapshot could not be serialized") from exc
        if not isinstance(snapshot, dict):
            raise RustSnapshotPersistenceError("Rust snapshot must be a JSON object")
        if snapshot.get("schema_version") != RUST_CHARACTER_SNAPSHOT_SCHEMA:
            raise RustSnapshotPersistenceError("unsupported Rust character snapshot schema")
        if snapshot.get("character_id") != self.character_id:
            raise RustSnapshotPersistenceError("Rust snapshot character scope mismatch")
        captured_at = snapshot.get("captured_at")
        if isinstance(captured_at, bool) or not isinstance(captured_at, int) or captured_at != timestamp:
            raise RustSnapshotPersistenceError("Rust snapshot capture timestamp mismatch")

        if self.path.exists():
            try:
                previous = json.loads(self.path.read_text(encoding="utf-8"))
            except (OSError, ValueError, TypeError) as exc:
                raise RustSnapshotPersistenceError("existing snapshot is unreadable; refusing overwrite") from exc
            previous_at = previous.get("captured_at") if isinstance(previous, dict) else None
            previous_snapshot = previous.get("snapshot") if isinstance(previous, dict) else None
            if (
                not isinstance(previous, dict)
                or isinstance(previous.get("schema_version"), bool)
                or previous.get("schema_version") != self.ENVELOPE_SCHEMA
                or previous.get("character_id") != self.character_id
                or isinstance(previous_at, bool)
                or not isinstance(previous_at, int)
                or not isinstance(previous_snapshot, dict)
                or previous_snapshot.get("character_id") != self.character_id
                or previous_snapshot.get("schema_version") != RUST_CHARACTER_SNAPSHOT_SCHEMA
                or isinstance(previous_snapshot.get("captured_at"), bool)
                or not isinstance(previous_snapshot.get("captured_at"), int)
                or previous_snapshot.get("captured_at") != previous_at
            ):
                raise RustSnapshotPersistenceError("existing snapshot envelope is invalid; refusing overwrite")
            if previous_at > timestamp:
                raise RustSnapshotPersistenceError("refusing to overwrite a newer character snapshot")

        envelope = {
            "schema_version": self.ENVELOPE_SCHEMA,
            "character_id": self.character_id,
            "captured_at": timestamp,
            "snapshot": snapshot,
        }
        try:
            encoded = json.dumps(envelope, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
            self.path.parent.mkdir(parents=True, exist_ok=True)
            temporary = self.path.with_name(self.path.name + ".tmp")
            try:
                with temporary.open("w", encoding="utf-8") as stream:
                    stream.write(encoded)
                    stream.flush()
                    os.fsync(stream.fileno())
                os.replace(temporary, self.path)
            except OSError:
                try:
                    temporary.unlink(missing_ok=True)
                except OSError:
                    pass
                raise
        except (OSError, TypeError, ValueError) as exc:
            raise RustSnapshotPersistenceError("atomic Rust snapshot write failed") from exc
        return self.path

    def restore(self, character_state: object, now: float) -> int:
        timestamp = _snapshot_timestamp(now)
        if getattr(character_state, "character_id", None) != self.character_id:
            raise RustSnapshotPersistenceError("character state does not match persistence scope")
        try:
            envelope = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError) as exc:
            raise RustSnapshotPersistenceError("character snapshot is missing or unreadable") from exc
        if (
            not isinstance(envelope, dict)
            or isinstance(envelope.get("schema_version"), bool)
            or envelope.get("schema_version") != self.ENVELOPE_SCHEMA
        ):
            raise RustSnapshotPersistenceError("unsupported persistence envelope")
        if envelope.get("character_id") != self.character_id:
            raise RustSnapshotPersistenceError("persisted character scope mismatch")
        captured_at = envelope.get("captured_at")
        if isinstance(captured_at, bool) or not isinstance(captured_at, int) or not 0 <= captured_at <= timestamp:
            raise RustSnapshotPersistenceError("persisted snapshot timestamp is invalid or in the future")
        snapshot = envelope.get("snapshot")
        if not isinstance(snapshot, dict) or snapshot.get("character_id") != self.character_id:
            raise RustSnapshotPersistenceError("persisted snapshot payload has the wrong character scope")
        if (
            isinstance(snapshot.get("schema_version"), bool)
            or snapshot.get("schema_version") != RUST_CHARACTER_SNAPSHOT_SCHEMA
        ):
            raise RustSnapshotPersistenceError("unsupported Rust character snapshot schema")
        snapshot_at = snapshot.get("captured_at")
        if isinstance(snapshot_at, bool) or not isinstance(snapshot_at, int) or snapshot_at != captured_at:
            raise RustSnapshotPersistenceError("envelope and snapshot timestamps differ")
        try:
            character_state.restore_snapshot_json(
                json.dumps(snapshot, ensure_ascii=False, allow_nan=False, separators=(",", ":")),
                timestamp,
            )
        except (TypeError, ValueError, RuntimeError) as exc:
            raise RustSnapshotPersistenceError("Rust rejected the persisted character snapshot") from exc
        return captured_at


def _library_runtime_rules(library: object | None) -> Mapping[str, Any]:
    rules = getattr(library, "rules", {}) if library is not None else {}
    if not isinstance(rules, Mapping):
        raise ValueError("emotion library rules must be a mapping")
    runtime = rules.get("emotional_runtime", {})
    if not isinstance(runtime, Mapping):
        raise ValueError("emotional_runtime rules must be a mapping")
    return runtime


def build_runtime_kwargs(library: object | None, now: float) -> dict[str, Any]:
    """Build the complete PyO3 constructor mapping from the Python policy."""
    timestamp = float(now)
    if not math.isfinite(timestamp) or timestamp < 0:
        raise ValueError("now must be a finite non-negative timestamp")

    rules = _library_runtime_rules(library)
    kwargs: dict[str, Any] = {"now": timestamp}
    for key, default in _DEFAULTS.items():
        value = rules.get(key, default)
        if key == "event_limit":
            try:
                number = float(value)
            except (TypeError, ValueError, OverflowError) as exc:
                raise ValueError("event_limit must be numeric") from exc
            if not math.isfinite(number):
                raise ValueError("event_limit must be finite")
            kwargs[key] = max(1, min(80, int(number)))
            continue
        try:
            number = float(value)
        except (TypeError, ValueError, OverflowError) as exc:
            raise ValueError(f"{key} must be numeric") from exc
        if not math.isfinite(number):
            raise ValueError(f"{key} must be finite")
        kwargs[key] = number

    deltas = rules.get("relationship_deltas", {})
    if not isinstance(deltas, Mapping):
        raise ValueError("relationship_deltas must be a mapping")
    normalized_deltas: dict[str, float] = {}
    for key in _RELATIONSHIP_DELTA_KEYS:
        if key not in deltas:
            continue
        try:
            number = float(deltas[key])
        except (TypeError, ValueError, OverflowError) as exc:
            raise ValueError(f"relationship_deltas.{key} must be numeric") from exc
        if not math.isfinite(number):
            raise ValueError(f"relationship_deltas.{key} must be finite")
        normalized_deltas[key] = number
    kwargs["relationship_deltas_json"] = json.dumps(
        normalized_deltas,
        ensure_ascii=False,
        allow_nan=False,
        separators=(",", ":"),
    )
    return kwargs



def build_rust_state_json(python_state: Mapping[str, Any], now: float, library: object | None = None) -> str:
    """Project an already-loaded Python runtime state into the Rust schema.

    Memories, learned traits and feedback evidence remain Python-owned and are
    intentionally excluded. This function never reads/writes persistence.
    """
    timestamp = float(now)
    if not math.isfinite(timestamp) or timestamp < 0:
        raise ValueError("now must be a finite non-negative timestamp")
    if not isinstance(python_state, Mapping):
        raise ValueError("python_state must be a mapping")

    # Reuse the canonical Python allowlists/default relationship instead of
    # maintaining a second emotion vocabulary in the shadow adapter.
    from .runtime import BEHAVIORS, DEFAULTS, EMOTIONS, USER_EFFECTS

    def finite_number(value: object, default: float = 0.0) -> float:
        try:
            number = float(value)
        except (TypeError, ValueError, OverflowError):
            return default
        return number if math.isfinite(number) else default

    def score_map(name: str, allowed: set[str]) -> dict[str, float]:
        raw = python_state.get(name, {})
        if not isinstance(raw, Mapping):
            return {}
        return {
            str(key): max(0.0, min(100.0, finite_number(value)))
            for key, value in raw.items()
            if str(key) in allowed
        }

    updated_at = max(0.0, min(timestamp, finite_number(python_state.get("updated", timestamp))))
    last_interaction = max(
        0.0, min(timestamp, finite_number(python_state.get("last_interaction", 0.0)))
    )
    relationship_source = python_state.get("relationship", {})
    if not isinstance(relationship_source, Mapping):
        relationship_source = {}
    relationship_defaults = DEFAULTS["relationship"]
    relationship = {
        key: max(
            0.0,
            min(
                100.0,
                finite_number(
                    relationship_source[key] if key in relationship_source else default
                ),
            ),
        )
        for key, default in relationship_defaults.items()
    }

    raw_signals = python_state.get("last_user_signals", [])
    if not isinstance(raw_signals, (list, tuple)):
        raw_signals = []
    valid_signals = list(USER_EFFECTS)
    valid_set = set(valid_signals)
    last_user_signals = [
        str(signal) for signal in raw_signals if str(signal) in valid_set
    ][-len(valid_signals):]

    event_limit = int(build_runtime_kwargs(library, timestamp)["event_limit"])
    raw_events = python_state.get("recent_events", [])
    if not isinstance(raw_events, (list, tuple)):
        raw_events = []
    recent_events = []
    for item in raw_events[-event_limit:]:
        if not isinstance(item, Mapping):
            continue
        name = str(item.get("name") or "").strip()
        if not name:
            continue
        recent_events.append({
            "name": name[:80],
            "at": max(0.0, min(timestamp, finite_number(item.get("at", timestamp), timestamp))),
            "detail": str(item.get("detail") or "")[:180],
        })

    state = {
        "schema": 1,
        "updated_at": updated_at,
        "emotions": score_map("emotions", EMOTIONS),
        "behaviors": score_map("behaviors", BEHAVIORS),
        "energy": max(0.0, min(100.0, finite_number(python_state.get("energy", 76.0)))),
        "relationship": relationship,
        "last_signal": "",
        "last_interaction": last_interaction,
        "last_user_signals": last_user_signals,
        "recent_events": recent_events,
    }
    return json.dumps(state, ensure_ascii=False, allow_nan=False, separators=(",", ":"))


def build_trigger_effects_json(library: object | None, event: str) -> str:
    """Serialize only the data-driven numeric impulses from one library event."""
    events = getattr(library, "events", {}) if library is not None else {}
    if not isinstance(events, Mapping):
        raise ValueError("emotion library events must be a mapping")
    rule = events.get(str(event)) or {}
    if not isinstance(rule, Mapping):
        raise ValueError(f"event rule for {event!r} must be a mapping")
    raw_effects = {
        "runtime_emotions": rule.get("runtime_emotions") or {},
        "runtime_behaviors": rule.get("runtime_behaviors") or {},
    }
    effects: dict[str, dict[str, float]] = {}
    for key, value in raw_effects.items():
        if not isinstance(value, Mapping):
            raise ValueError(f"{key} must be a mapping")
        normalized: dict[str, float] = {}
        for name, amount in value.items():
            # Python's allowlisted bump helpers ignore non-string/unknown names.
            if not isinstance(name, str):
                continue
            try:
                number = float(amount)
            except (TypeError, ValueError, OverflowError) as exc:
                raise ValueError(f"{key}.{name} must be numeric") from exc
            if not math.isfinite(number):
                raise ValueError(f"{key}.{name} must be finite")
            normalized[name] = number
        effects[key] = normalized
    return json.dumps(effects, ensure_ascii=False, allow_nan=False, separators=(",", ":"))


