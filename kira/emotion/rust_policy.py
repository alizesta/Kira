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


