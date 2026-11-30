"""Explicit, opt-in shadow adapter for the Rust emotional engine.

This module never changes the active Python runtime. Construct it explicitly from
a diagnostic/shadow harness; importing this file does not import the PyO3 module.
"""
from __future__ import annotations

import importlib
import json
import math
import threading
import uuid
from collections.abc import Mapping, Sequence
from typing import Any

from .rust_policy import build_runtime_kwargs, build_rust_state_json, build_trigger_effects_json

class RustEmotionUnavailable(RuntimeError):
    """Raised when an explicitly requested Rust shadow engine cannot be loaded."""


class RustEmotionShadow:
    """Per-instance Rust mirror; never owns persistence or user-visible output."""

    def __init__(
        self,
        engine: object,
        library: object | None = None,
        character_id: str | None = None,
        profile_traits: Mapping[str, float] | None = None,
    ) -> None:
        self._engine = engine
        self._library = library
        self._character_id = str(character_id) if character_id is not None else None
        self._profile_traits = dict(profile_traits or {})
        self._event_sequence = 0
        self._event_lock = threading.Lock()

    @classmethod
    def create(
        cls,
        library: object | None,
        now: float,
        python_state: Mapping[str, Any] | None = None,
        character_id: str | None = None,
        profile_traits: Mapping[str, float] | None = None,
    ) -> "RustEmotionShadow":
        """Explicitly create a fresh mirror or seed it from loaded Python state."""
        try:
            extension = importlib.import_module("kira_emotional_engine")
        except ImportError as exc:
            raise RustEmotionUnavailable(
                "Rust emotional extension is unavailable; production cutover cannot proceed"
            ) from exc
        engine_type = getattr(extension, "EmotionalEngine", None)
        if engine_type is None:
            raise RustEmotionUnavailable("Rust extension has no EmotionalEngine class")

        policy = build_runtime_kwargs(library, now)
        if python_state is None:
            if not hasattr(engine_type, "with_config"):
                raise RustEmotionUnavailable(
                    "Rust extension does not expose EmotionalEngine.with_config"
                )
            engine = engine_type.with_config(**policy)
        else:
            if not hasattr(engine_type, "from_json_with_config"):
                raise RustEmotionUnavailable(
                    "Rust extension does not expose EmotionalEngine.from_json_with_config"
                )
            payload = build_rust_state_json(python_state, now, library)
            policy.pop("now")
            engine = engine_type.from_json_with_config(payload, **policy)
        return cls(engine, library, character_id, profile_traits)

    def apply_event(self, event: Mapping[str, Any]) -> bool:
        """Apply a validated, character-scoped event through the Rust transition boundary."""
        if self._character_id is None:
            raise RuntimeError("canonical events require a character-scoped Rust mirror")
        if not isinstance(event, Mapping):
            raise TypeError("event must be a mapping")
        payload = dict(event)
        if payload.get("character_id") != self._character_id:
            raise ValueError("event character scope does not match this Rust mirror")
        encoded = json.dumps(payload, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        apply = getattr(self._engine, "apply_event_json", None)
        if not callable(apply):
            raise RustEmotionUnavailable("Rust extension lacks scoped apply_event_json")
        profile_json = json.dumps(self._profile_traits, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        return bool(apply(self._character_id, encoded, profile_json))

    def _submit_event(
        self,
        kind: str,
        payload: Mapping[str, Any],
        now: float,
        provenance: str,
        *,
        confidence: float = 1.0,
    ) -> bool:
        if self._character_id is None:
            raise RuntimeError("canonical events require a character-scoped Rust mirror")
        with self._event_lock:
            self._event_sequence += 1
            sequence = self._event_sequence
        event = {
            "event_id": f"evt:{kind}:{int(float(now) * 1_000_000)}:{sequence}:{uuid.uuid4().hex}",
            "character_id": self._character_id,
            "occurred_at": float(now),
            "confidence": float(confidence),
            "provenance": provenance,
            "payload": dict(payload),
        }
        return self.apply_event(event)

    def advance(self, now: float) -> None:
        self._engine.advance(float(now))

    def observe_user_message(self, signals: Sequence[str], now: float) -> None:
        self._submit_event(
            "user_message",
            {"kind": "user_message", "signals": [str(item) for item in signals]},
            now,
            "classifier",
        )

    def on_model_signals(
        self,
        signals: Sequence[str],
        now: float,
        weight: float = 0.6,
    ) -> None:
        self._submit_event(
            "model_signals",
            {"kind": "model_signals", "signals": [str(item) for item in signals], "weight": float(weight)},
            now,
            "model_inference",
        )

    def observe_reply(
        self,
        emotions: Sequence[str],
        now: float,
        intensity: float | None = None,
    ) -> None:
        names = [str(item) for item in emotions]
        level = 35.0 if intensity is None else float(intensity)
        self._submit_event(
            "reply",
            {"kind": "reply", "emotions": names, "intensity": level},
            now,
            "character_runtime",
        )

    def observe_feedback(self, category: str, now: float) -> None:
        # Feedback must progress decay before applying its immediate emotion/relationship impulse.
        self._engine.advance(float(now))
        self._engine.observe_relationship_feedback(str(category))

    def trigger(self, event: str, now: float, detail: object | None = None) -> None:
        effects = build_trigger_effects_json(self._library, event)
        event_detail = str(detail) if detail else None
        self._submit_event(
            "library_event",
            {"kind": "library_event", "name": str(event), "detail": event_detail,
             "effects": json.loads(effects)},
            now,
            "emotion_library",
        )


    def observe_absence(self, elapsed_seconds: float, now: float) -> None:
        self._submit_event(
            "absence", {"kind": "absence", "elapsed_seconds": float(elapsed_seconds)},
            now, "system",
        )

    def observe_return(self, now: float) -> None:
        self._submit_event("return", {"kind": "return"}, now, "system")

    def observe_initiative(
        self, kind: str, intensity: float, now: float, detail: str | None = None
    ) -> None:
        self._submit_event(
            "initiative", {
                "kind": "initiative", "initiative_kind": str(kind),
                "intensity": float(intensity), "detail": detail,
            },
            now, "system",
        )

    def reset(self, now: float) -> None:
        self._submit_event("reset", {"kind": "reset"}, now, "system")

    def snapshot(self, now: float) -> Mapping[str, Any]:
        result = self._engine.snapshot(float(now))
        if not isinstance(result, Mapping):
            raise TypeError("Rust snapshot did not return a mapping")
        return result

    @staticmethod
    def compare_snapshots(
        python_snapshot: Mapping[str, Any],
        rust_snapshot: Mapping[str, Any],
        *,
        now: float,
        compare_events: bool = True,
    ) -> dict[str, Any]:
        """Compare shared projection fields, rounding Rust score maps like Python.

        Set compare_events=False for operations whose broader event/learning
        lifecycle still belongs to Python (for example, KR-07 feedback learning).
        """
        differences: dict[str, dict[str, Any]] = {}

        def equivalent(expected: Any, actual: Any) -> bool:
            if isinstance(expected, Mapping) and isinstance(actual, Mapping):
                return (
                    expected.keys() == actual.keys()
                    and all(equivalent(expected[key], actual[key]) for key in expected)
                )
            if isinstance(expected, (list, tuple)) and isinstance(actual, (list, tuple)):
                return len(expected) == len(actual) and all(
                    equivalent(left, right) for left, right in zip(expected, actual)
                )
            if isinstance(expected, (int, float)) and not isinstance(expected, bool):
                if isinstance(actual, (int, float)) and not isinstance(actual, bool):
                    return math.isclose(float(expected), float(actual), rel_tol=0.0, abs_tol=1e-6)
            return expected == actual

        def mismatch(key: str, expected: Any, actual: Any) -> None:
            if not equivalent(expected, actual):
                differences[key] = {"python": expected, "rust": actual}

        for key in ("emotions",):
            expected = dict(python_snapshot.get(key) or {})
            actual = {
                name: int(round(float(value)))
                for name, value in (rust_snapshot.get(key) or {}).items()
            }
            mismatch(key, expected, actual)

        expected_behaviors = dict(python_snapshot.get("behavior_scores") or {})
        actual_behaviors = {
            name: int(round(float(value)))
            for name, value in (rust_snapshot.get("behaviors") or {}).items()
        }
        mismatch("behavior_scores", expected_behaviors, actual_behaviors)

        mismatch(
            "energy",
            python_snapshot.get("energy"),
            int(round(float(rust_snapshot.get("energy", 0.0)))),
        )
        mismatch(
            "relationship",
            dict(python_snapshot.get("relationship") or {}),
            dict(rust_snapshot.get("relationship") or {}),
        )
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("now must be a finite non-negative timestamp")
        rust_last_interaction = float(rust_snapshot.get("last_interaction", 0.0))
        rust_age = (
            max(0.0, timestamp - rust_last_interaction)
            if rust_last_interaction > 0.0
            else 0.0
        )
        mismatch("age", float(python_snapshot.get("age", 0.0)), rust_age)
        # Python's on_model_signals merges tags through a set, so ordering is
        # intentionally unspecified. This field is a membership set, not a sequence.
        mismatch(
            "user_states",
            sorted({str(item) for item in (python_snapshot.get("user_states") or [])}),
            sorted({str(item) for item in (rust_snapshot.get("user_states") or [])}),
        )
        if compare_events:
            mismatch(
                "recent_events",
                list(python_snapshot.get("recent_events") or [])[-12:],
                list(rust_snapshot.get("recent_events") or [])[-12:],
            )
        return {"equal": not differences, "differences": differences}

    def to_json(self) -> str:
        return str(self._engine.to_json())

    def export_state(self) -> dict[str, str]:
        """Return the exact validated engine state and policy for aggregate-facade seeding."""
        state = self.to_json()
        config = str(self._engine.runtime_config_json())
        if not state or not config:
            raise RustEmotionUnavailable("Rust engine state or runtime policy is empty")
        return {"emotional_state_json": state, "runtime_config_json": config}

