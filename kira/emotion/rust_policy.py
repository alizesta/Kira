"""Canonical Python-to-Rust emotion policy and state projection helpers."""
from __future__ import annotations

import json
import math
from collections.abc import Mapping
from typing import Any

_RUNTIME_RULE_KEYS = (
    "emotion_half_life_s",
    "behavior_half_life_s",
    "energy_recovery_per_second",
    "user_message_energy_cost",
    "reply_energy_cost",
    "relationship_tension_recovery_per_day",
    "wait_after_s",
    "away_after_s",
    "very_long_away_s",
    "event_limit",
)

def _library_runtime_rules(library: object | None) -> Mapping[str, Any]:
    rules = getattr(library, "rules", {}) if library is not None else {}
    if not isinstance(rules, Mapping):
        raise ValueError("emotion library rules must be a mapping")
    runtime = rules.get("emotional_runtime", {})
    if not isinstance(runtime, Mapping):
        raise ValueError("emotional_runtime rules must be a mapping")
    return runtime


def build_runtime_kwargs(
    library: object | None, now: float, character_id: str | None = None,
) -> dict[str, Any]:
    """Project shared rules and reactions.json character profiles into Rust config."""
    timestamp = float(now)
    if not math.isfinite(timestamp) or timestamp < 0:
        raise ValueError("now must be a finite non-negative timestamp")

    rules = _library_runtime_rules(library)
    kwargs: dict[str, Any] = {"now": timestamp}
    profiles = getattr(library, "character_decay_profiles", None) if library is not None else None
    if profiles is None:
        # Compatibility for callers still using the transitional rules.json location.
        profiles = getattr(library, "character_decay_profiles", {}) if library is not None else {}
    if not isinstance(profiles, Mapping):
        raise ValueError("character_decay_profiles must be a mapping")
    profile = profiles.get(str(character_id)) if character_id is not None else None
    if profile is not None:
        if not isinstance(profile, Mapping):
            raise ValueError(f"decay profile for {character_id!r} must be a mapping")
        if "decay_rate" in profile:
            rate = profile["decay_rate"]
            if isinstance(rate, bool):
                raise ValueError("decay_rate must be numeric, not boolean")
            try:
                rate = float(rate)
            except (TypeError, ValueError, OverflowError) as exc:
                raise ValueError("decay_rate must be numeric") from exc
            if not math.isfinite(rate):
                raise ValueError("decay_rate must be finite")
            kwargs["decay_rate"] = rate
    for key in _RUNTIME_RULE_KEYS:
        if key not in rules:
            continue
        value = rules[key]
        if isinstance(value, bool):
            raise ValueError(f"{key} must be numeric, not boolean")
        try:
            number = float(value)
        except (TypeError, ValueError, OverflowError) as exc:
            raise ValueError(f"{key} must be numeric") from exc
        if not math.isfinite(number):
            raise ValueError(f"{key} must be finite")
        kwargs[key] = int(number) if key == "event_limit" else number

    deltas = rules.get("relationship_deltas", {})
    if not isinstance(deltas, Mapping):
        raise ValueError("relationship_deltas must be a mapping")
    normalized_deltas: dict[str, float] = {}
    for key, value in deltas.items():
        if isinstance(value, bool):
            raise ValueError(f"relationship_deltas.{key} must be numeric, not boolean")
        try:
            number = float(value)
        except (TypeError, ValueError, OverflowError) as exc:
            raise ValueError(f"relationship_deltas.{key} must be numeric") from exc
        if not math.isfinite(number):
            raise ValueError(f"relationship_deltas.{key} must be finite")
        normalized_deltas[str(key)] = number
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
    from .schema import BEHAVIORS, EMOTIONS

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


