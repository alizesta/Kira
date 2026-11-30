"""Canonical Python-to-Rust emotion policy and state projection helpers."""
from __future__ import annotations

import json
import math
from collections.abc import Mapping
from typing import Any

_RELATIONSHIP_DELTA_KEYS = (
    "thanks_closeness",
    "thanks_comfort",
    "apology_tension",
    "apology_trust",
    "hostile_tension",
    "hostile_comfort",
    "familiarity_per_message",
    "reply_closeness",
    "liked_feedback_comfort",
    "liked_feedback_trust",
    "disliked_teasing_comfort",
    "disliked_teasing_trust",
    "disliked_teasing_tension",
    "accuracy_correction_trust",
)


_DEFAULTS: dict[str, float | int] = {
    "emotion_half_life_s": 1_320.0,
    "behavior_half_life_s": 3_300.0,
    "energy_recovery_per_second": 0.0032,
    "user_message_energy_cost": 0.7,
    "reply_energy_cost": 0.35,
    "relationship_tension_recovery_per_day": 2.0,
    "wait_after_s": 2_700.0,
    "away_after_s": 21_600.0,
    "very_long_away_s": 86_400.0,
    "event_limit": 80,
}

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
            if isinstance(value, bool):
                raise ValueError("event_limit must be numeric, not boolean")
            try:
                number = float(value)
            except (TypeError, ValueError, OverflowError) as exc:
                raise ValueError("event_limit must be numeric") from exc
            if not math.isfinite(number):
                raise ValueError("event_limit must be finite")
            kwargs[key] = max(1, min(80, int(number)))
            continue
        if isinstance(value, bool):
            raise ValueError(f"{key} must be numeric, not boolean")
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
        if isinstance(deltas[key], bool):
            raise ValueError(f"relationship_deltas.{key} must be numeric, not boolean")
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

    Memories are migrated by the scoped facade. Learned traits and feedback evidence
    are restored through the separate versioned Rust learning payload. This function
    never reads/writes persistence.
    """
    timestamp = float(now)
    if not math.isfinite(timestamp) or timestamp < 0:
        raise ValueError("now must be a finite non-negative timestamp")
    if not isinstance(python_state, Mapping):
        raise ValueError("python_state must be a mapping")

    # Reuse the canonical Python allowlists/default relationship instead of
    # maintaining a second emotion vocabulary in the shadow adapter.
    from .runtime import BEHAVIORS, DEFAULTS, EMOTIONS, USER_EFFECTS

    def finite_number(value: object) -> float:
        if isinstance(value, bool):
            raise ValueError("Python runtime state contains a boolean where a number is required")
        try:
            number = float(value)
        except (TypeError, ValueError, OverflowError) as exc:
            raise ValueError("Python runtime state contains a non-numeric value") from exc
        if not math.isfinite(number):
            raise ValueError("Python runtime state contains a non-finite number")
        return number

    def score_map(name: str, allowed: set[str]) -> dict[str, float]:
        raw = python_state.get(name, {})
        if not isinstance(raw, Mapping):
            raise ValueError(f"Python runtime state field {name!r} must be a mapping")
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
        raise ValueError("Python runtime relationship state must be a mapping")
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
        raise ValueError("Python runtime last_user_signals must be a sequence")
    valid_signals = list(USER_EFFECTS)
    valid_set = set(valid_signals)
    last_user_signals = [
        str(signal) for signal in raw_signals if str(signal) in valid_set
    ][-len(valid_signals):]

    event_limit = int(build_runtime_kwargs(library, timestamp)["event_limit"])
    raw_events = python_state.get("recent_events", [])
    if not isinstance(raw_events, (list, tuple)):
        raise ValueError("Python runtime recent_events must be a sequence")
    recent_events = []
    for item in raw_events[-event_limit:]:
        if not isinstance(item, Mapping):
            raise ValueError("Python runtime recent_events entries must be mappings")
        name = str(item.get("name") or "")
        if not name.strip():
            continue
        recent_events.append({
            "name": name[:80],
            "at": max(0.0, min(timestamp, finite_number(item.get("at", timestamp)))),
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
    from .runtime import BEHAVIORS, EMOTIONS

    allowed = {"runtime_emotions": EMOTIONS, "runtime_behaviors": BEHAVIORS}
    effects: dict[str, dict[str, float]] = {}
    for key, value in raw_effects.items():
        if not isinstance(value, Mapping):
            raise ValueError(f"{key} must be a mapping")
        normalized: dict[str, float] = {}
        for name, amount in value.items():
            # Python's _bump ignores unknown keys; omit them before Rust's stricter validation.
            if not isinstance(name, str) or name not in allowed[key]:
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


def build_rust_learning_json(
    python_state: Mapping[str, Any],
    character_id: str,
    baseline_traits: Mapping[str, float],
    now: float,
) -> str:
    """Build a loss-aware Rust learning payload from the legacy Python projection."""
    timestamp = float(now)
    if not math.isfinite(timestamp) or timestamp < 0:
        raise ValueError("now must be a finite non-negative timestamp")
    if (
        not isinstance(character_id, str)
        or not 1 <= len(character_id) <= 80
        or not character_id.isascii()
        or not all(char.isalnum() or char in "_-" for char in character_id)
    ):
        raise ValueError("character_id must be a canonical ASCII identifier")
    if not isinstance(python_state, Mapping) or not isinstance(baseline_traits, Mapping):
        raise ValueError("Python learning state and baseline traits must be mappings")

    allowed_categories = {
        "disliked_teasing", "liked_teasing", "liked_support",
        "disliked_formality", "liked_curiosity", "accuracy_correction",
    }

    def finite(value: object, field: str) -> float:
        if isinstance(value, bool):
            raise ValueError(f"{field} must be numeric, not boolean")
        try:
            result = float(value)
        except (TypeError, ValueError, OverflowError) as exc:
            raise ValueError(f"{field} must be numeric") from exc
        if not math.isfinite(result):
            raise ValueError(f"{field} must be finite")
        return result

    raw_traits = python_state.get("personality_traits", baseline_traits)
    if not isinstance(raw_traits, Mapping):
        raise ValueError("personality_traits must be a mapping")
    if set(raw_traits) - set(baseline_traits):
        raise ValueError("personality_traits contains unknown trait keys")
    traits: dict[str, float] = {}
    for name, baseline in baseline_traits.items():
        base = finite(baseline, f"baseline_traits.{name}")
        value = finite(raw_traits.get(name, base), f"personality_traits.{name}")
        if not 0.0 <= base <= 1.0 or not 0.0 <= value <= 1.0:
            raise ValueError(f"trait {name} is outside [0, 1]")
        if value < max(0.0, base - 0.12) - 1e-9 or value > min(1.0, base + 0.12) + 1e-9:
            raise ValueError(f"trait {name} exceeds the approved learning band")
        traits[str(name)] = value

    raw_evidence = python_state.get("feedback_evidence", {})
    if not isinstance(raw_evidence, Mapping):
        raise ValueError("feedback_evidence must be a mapping")
    evidence: dict[str, dict[str, Any]] = {}
    for category, raw_record in raw_evidence.items():
        if category not in allowed_categories or not isinstance(raw_record, Mapping):
            raise ValueError(f"unsupported feedback evidence category: {category}")
        count = raw_record.get("count", 0)
        applied = raw_record.get("applied", 0)
        if (
            isinstance(count, bool) or not isinstance(count, int) or not 0 <= count <= 0xFFFFFFFF
            or isinstance(applied, bool) or not isinstance(applied, int)
            or not 0 <= applied <= count
        ):
            raise ValueError(f"feedback evidence counters are invalid for {category}")
        last_raw = raw_record.get("last_at", 0.0)
        last_at = None
        if last_raw not in (None, 0, 0.0):
            last_at = finite(last_raw, f"feedback_evidence.{category}.last_at")
            if not 0.0 <= last_at <= timestamp:
                raise ValueError(f"feedback evidence timestamp is invalid for {category}")
        evidence[str(category)] = {
            "count": count,
            "applied": applied,
            "last_at": last_at,
        }

    updated = finite(python_state.get("updated", timestamp), "updated")
    if not 0.0 <= updated <= timestamp:
        raise ValueError("learning migration timestamp is outside the current runtime window")
    payload = {
        "schema_version": 1,
        "character_id": character_id,
        "revision": {
            "version": 0,
            "created_at": updated,
            "cause": {"kind": "baseline"},
        },
        "profile": {"traits": traits, "evidence": evidence},
        "history": [],
    }
    return json.dumps(
        payload, ensure_ascii=False, allow_nan=False, sort_keys=True, separators=(",", ":"),
    )
