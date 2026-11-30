"""Per-character Rust self-awareness facade and durable aggregate adapter.

The facade is used for production authority after cutover. Python state is retained
only as a migration and explicit rollback projection.
"""
from __future__ import annotations

import copy
import importlib
import json
import math
import os
import re
import tempfile
import uuid
from pathlib import Path
from typing import Any, Callable, Mapping, Sequence

from ..autosave_gate import autosave_write
from .rust_policy import (
    build_runtime_kwargs,
    build_rust_learning_json,
    build_rust_state_json,
)
from .rust_memory_migration import memory_id, migrate_legacy_memories


class RustSelfAwarenessUnavailable(RuntimeError):
    """Raised when the opt-in facade extension cannot be loaded or called."""


class RustSelfAwarenessShadow:
    ENVELOPE_SCHEMA = 2

    def __init__(self, runtime: object, directory: str | Path) -> None:
        self._runtime = runtime
        self.directory = Path(directory)

    @classmethod
    def create(cls, directory: str | Path) -> "RustSelfAwarenessShadow":
        try:
            extension = importlib.import_module("kira_emotional_engine")
        except ImportError as exc:
            raise RustSelfAwarenessUnavailable("Rust extension unavailable; Python remains authoritative") from exc
        runtime_type = getattr(extension, "SelfAwarenessRuntime", None)
        if runtime_type is None:
            raise RustSelfAwarenessUnavailable("extension lacks SelfAwarenessRuntime")
        return cls(runtime_type(), directory)

    @staticmethod
    def _id(character_id: str) -> str:
        if not isinstance(character_id, str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,80}", character_id):
            raise ValueError("character_id must be canonical ASCII")
        return character_id

    def register(
        self, character_id: str, display_name: str, baseline_traits: Mapping[str, float],
        now: float, library: object | None = None, python_state: Mapping[str, Any] | None = None,
        identity_version: int = 1,
    ) -> None:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        if isinstance(identity_version, bool) or not isinstance(identity_version, int) or not 1 <= identity_version <= 0xFFFFFFFF:
            raise ValueError("identity_version must be a positive 32-bit integer")
        payload = {"id": cid, "display_name": str(display_name), "identity_version": identity_version,
                   "baseline_traits": dict(baseline_traits)}
        config_json = None
        if library is not None:
            extension = importlib.import_module("kira_emotional_engine")
            engine_type = getattr(extension, "EmotionalEngine", None)
            if engine_type is None or not hasattr(engine_type, "with_config"):
                raise RustSelfAwarenessUnavailable("extension lacks configured EmotionalEngine")
            config_json = engine_type.with_config(**build_runtime_kwargs(library, timestamp)).runtime_config_json()
        profile_json = json.dumps(payload, allow_nan=False, ensure_ascii=False)
        if python_state is not None:
            if not isinstance(python_state, Mapping):
                raise TypeError("legacy runtime state must be a mapping")
            imported = self._runtime.import_legacy_runtime_json(
                profile_json,
                json.dumps(dict(python_state), allow_nan=False, ensure_ascii=False),
                timestamp,
                config_json,
            )
            if not isinstance(imported, str) or not imported:
                raise RustSelfAwarenessUnavailable("native legacy importer returned no aggregate")
        else:
            self._runtime.register_json(
                profile_json,
                timestamp, config_json, None,
            )

    def classify_user_message(self, text: str) -> list[str]:
        try:
            result = json.loads(self._runtime.classify_user_message_json(str(text or "")))
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust user-state classification failed") from error
        if not isinstance(result, list) or any(not isinstance(item, str) for item in result):
            raise RustSelfAwarenessUnavailable("Rust user-state classifier returned an invalid payload")
        return result

    def classify_feedback(self, text: str) -> str | None:
        try:
            result = self._runtime.classify_feedback(str(text or ""))
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust feedback classification failed") from error
        if result is not None and not isinstance(result, str):
            raise RustSelfAwarenessUnavailable("Rust feedback classifier returned an invalid payload")
        return result

    def observe_user_turn(self, character_id: str, signals: Sequence[str], model_signals: Sequence[str], weight: float, now: float) -> None:
        self._runtime.observe_user_turn_json(self._id(character_id), json.dumps(list(signals)), json.dumps(list(model_signals)), float(weight), float(now))

    def apply_event(self, event: Mapping[str, Any]) -> bool:
        if not isinstance(event, Mapping):
            raise TypeError("event must be a mapping")
        payload = dict(event)
        self._id(payload.get("character_id"))
        encoded = json.dumps(payload, allow_nan=False, ensure_ascii=False, separators=(",", ":"))
        return bool(self._runtime.apply_event_json(encoded))

    def observe_reply(self, character_id: str, emotions: Sequence[str], intensity: float, now: float) -> None:
        self._runtime.observe_reply_json(self._id(character_id), json.dumps(list(emotions)), float(intensity), float(now))

    def observe_feedback(
        self, character_id: str, category: str, now: float, confidence: float = 1.0
    ) -> bool:
        cid = self._id(character_id)
        timestamp = float(now)
        evidence_confidence = float(confidence)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("feedback timestamp must be finite and non-negative")
        if not math.isfinite(evidence_confidence) or not 0.0 <= evidence_confidence <= 1.0:
            raise ValueError("feedback confidence must be finite and within [0, 1]")
        return self.apply_event({
            "event_id": f"feedback:{uuid.uuid4().hex}",
            "character_id": cid,
            "occurred_at": timestamp,
            "confidence": 1.0,
            "provenance": "classifier",
            "payload": {
                "kind": "feedback",
                "category": str(category),
                "evidence_confidence": evidence_confidence,
            },
        })

    def observe_memory(self, character_id: str, kind: str, text: str, impact: float,
                       now: float, signal: str | None = None,
                       mirror: Callable[[Mapping[str, Any]], bool] | None = None) -> bool:
        cid = self._id(character_id)
        timestamp = float(now)
        text_value = str(text or "").strip()[:280]
        impact_value = float(impact)
        if not math.isfinite(timestamp) or timestamp < 0 or timestamp >= (2**63 - 1):
            raise ValueError("memory timestamp must be finite, non-negative and within the supported clock range")
        if not math.isfinite(impact_value):
            raise ValueError("memory impact must be finite")
        if not text_value:
            return False
        kind_value = str(kind)
        if kind_value not in ("interaction", "kira_emotion"):
            raise ValueError("unsupported emotional memory kind")
        signal_value = None if kind_value == "kira_emotion" else signal
        created = int(timestamp)
        record = {
            "character_id": cid,
            "id": memory_id(cid, kind_value, signal_value, text_value),
            "kind": kind_value,
            "provenance": ({"user_interaction": {"signal": signal_value}}
                           if kind_value == "interaction" else "character_reply"),
            "text": text_value,
            "created_at": created, "reinforced_at": created, "last_recalled_at": 0,
            "recall_count": 0, "reinforcements": 0,
            "speaker": "user" if kind_value == "interaction" else "assistant",
            "impact": min(100.0, max(0.0, impact_value)),
        }
        existing = next((
            item for item in reversed(self.memories(cid, timestamp))
            if item.get("kind") == kind_value
            and item.get("provenance") == record["provenance"]
            and item.get("text") == text_value
        ), None)
        payload = (
            {"kind": "memory_reinforced", "memory_id": existing["id"], "impact_delta": 4.0}
            if existing is not None else
            {"kind": "memory_created", "memory": record}
        )
        event = {
            "event_id": f"memory:{uuid.uuid4().hex}",
            "character_id": cid, "occurred_at": timestamp, "confidence": 1.0,
            "provenance": "system",
            "payload": payload,
        }
        applied = self.apply_event(event)
        if mirror is not None:
            mirrored = bool(mirror(event))
            if mirrored != applied:
                raise RustSelfAwarenessUnavailable("memory event deduplication differs across Rust mirrors")
        if applied:
            self.save(cid, timestamp)
        return applied

    def snapshot(self, character_id: str, now: float) -> dict[str, Any]:
        view = self.view(character_id, now)
        state = json.loads(view.get("emotional_state_json", "{}"))
        if not isinstance(state, dict):
            raise RustSelfAwarenessUnavailable("facade emotional-state projection is invalid")
        last_interaction = float(state.get("last_interaction", 0.0) or 0.0)
        return {
            "emotions": state.get("emotions", {}),
            "behaviors": state.get("behaviors", {}),
            "energy": state.get("energy", 0.0),
            "relationship": state.get("relationship", {}),
            "last_interaction": last_interaction,
            "user_states": state.get("last_user_signals", []),
            "recent_events": state.get("recent_events", []),
            "age": max(0.0, float(now) - last_interaction) if last_interaction > 0 else 0.0,
        }

    def production_snapshot(
        self, character_id: str, now: float, query: str | None = None,
    ) -> dict[str, Any]:
        """Build the production read projection exclusively from the Rust aggregate."""
        timestamp = float(now)
        view = self.view(character_id, timestamp)
        state = json.loads(view.get("emotional_state_json", "{}"))
        if not isinstance(state, dict):
            raise RustSelfAwarenessUnavailable("aggregate emotional-state projection is invalid")
        emotions = state.get("emotions", {})
        behaviors = state.get("behaviors", {})
        if not isinstance(emotions, dict) or not isinstance(behaviors, dict):
            raise RustSelfAwarenessUnavailable("aggregate emotion/behavior maps are invalid")
        ranked_emotions = sorted(
            ((str(name), float(value)) for name, value in emotions.items()),
            key=lambda item: (-item[1], item[0]),
        )
        active = state.get("active_emotion")
        top = next((item for item in ranked_emotions if item[0] == active), None)
        if top is None:
            top = ranked_emotions[0] if ranked_emotions else ("playful", 16.0)
        secondary = [(name, int(round(value))) for name, value in ranked_emotions
                     if name != top[0] and value >= 20.0][:2]
        ranked_behaviors = sorted(
            ((str(name), float(value)) for name, value in behaviors.items()),
            key=lambda item: (-item[1], item[0]),
        )
        active_behaviors = [(name, int(round(value))) for name, value in ranked_behaviors if value >= 16.0][:3]
        dominant_behavior = active_behaviors[0][0] if active_behaviors else "balanced"
        energy = int(round(float(state.get("energy", 76.0))))
        energy_label = (
            "exhausted" if energy <= 15 else "tired" if energy <= 35 else
            "low" if energy <= 55 else "normal" if energy <= 74 else
            "active" if energy <= 90 else "hyper"
        )
        last_interaction = float(state.get("last_interaction", 0.0) or 0.0)
        age = max(0.0, timestamp - last_interaction) if last_interaction > 0 else 1e9
        learning = view.get("learning", {})
        profile = learning.get("profile", {}) if isinstance(learning, dict) else {}
        traits = profile.get("traits", {}) if isinstance(profile, dict) else {}
        memories = self.memories(character_id, timestamp)
        recalled = self.recall_memories(character_id, query, timestamp, 4)
        relationship = state.get("relationship", {})
        user_states = list(state.get("last_user_signals") or [])
        initiative_event = next((
            item for item in reversed(state.get("recent_events", []))
            if item.get("name") in ("initiative", "proactive_check_in")
        ), {})
        return {
            "emotion": top[0], "intensity": int(round(top[1])),
            "secondary": secondary[0][0] if secondary else "",
            "secondary_emotions": secondary,
            "user_states": user_states,
            "away_hours": round(age / 3600.0, 1) if age >= 6 * 3600 else 0.0,
            "age": age, "energy": energy, "energy_label": energy_label,
            "behavior": dominant_behavior, "dominant_behavior": dominant_behavior,
            "behaviors": active_behaviors,
            "behavior_scores": {name: int(round(value)) for name, value in behaviors.items()},
            "relationship": relationship,
            "emotional_memories": recalled, "recalled_memories": recalled,
            "memories": memories, "emotional_memory_count": int(view.get("memory_count", len(memories))),
            "personality_traits": traits,
            "emotional_components": state.get("emotion_momentum", {}),
            "last_initiative": float(initiative_event.get("at", 0.0) or 0.0),
            "last_initiative_memory_id": (
                str(initiative_event.get("detail") or "")[:64]
                if initiative_event.get("name") == "proactive_check_in" else ""
            ),
            "updated": float(state.get("updated_at", timestamp)),
            "recent_events": state.get("recent_events", []),
            "runtime_emotion": top[0], "runtime_intensity": int(round(top[1])),
            "runtime_behaviors": active_behaviors,
        }

    def restore_memories(self, character_id: str, memories: Sequence[Mapping[str, Any]], now: float):
        cid = self._id(character_id)
        timestamp = float(now)
        payload, report = migrate_legacy_memories(cid, memories, timestamp)
        self._runtime.restore_memories_json(cid, payload, int(timestamp))
        return report

    def sync_memories(self, character_id: str, memories: Sequence[Mapping[str, Any]], now: float):
        """Loss-aware sync of Python's legacy records into this character's aggregate store."""
        report = self.restore_memories(character_id, memories, now)
        self.save(character_id, now)
        return report

    def memories(self, character_id: str, now: float) -> list[dict[str, Any]]:
        result = json.loads(self._runtime.memories_json(self._id(character_id), int(now)))
        if not isinstance(result, list):
            raise RustSelfAwarenessUnavailable("facade memory projection is not a list")
        return result

    def recall_memories(self, character_id: str, query: str | None, now: float, limit: int = 4) -> list[dict[str, Any]]:
        result = json.loads(self._runtime.recall_memories_json(
            self._id(character_id), query, int(now), int(limit),
        ))
        if not isinstance(result, list):
            raise RustSelfAwarenessUnavailable("facade recall projection is not a list")
        return result

    def prune_expired_memories(
        self, character_id: str, now: float,
        mirror: Callable[[Mapping[str, Any]], bool] | None = None,
    ) -> int:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0 or timestamp >= (2**63 - 1):
            raise ValueError("memory timestamp must be finite, non-negative and within the supported clock range")
        before = len(self.memories(cid, timestamp))
        event = {
            "event_id": f"memory-prune:{uuid.uuid4().hex}",
            "character_id": cid, "occurred_at": timestamp, "confidence": 1.0,
            "provenance": "system", "payload": {"kind": "memories_pruned"},
        }
        applied = self.apply_event(event)
        if mirror is not None:
            mirrored = bool(mirror(event))
            if mirrored != applied:
                raise RustSelfAwarenessUnavailable("memory prune deduplication differs across Rust mirrors")
        if applied:
            self.save(cid, timestamp)
        return max(0, before - len(self.memories(cid, timestamp)))

    def compare_memories(self, character_id: str, memories: Sequence[Mapping[str, Any]], now: float) -> dict[str, Any]:
        expected_payload, report = migrate_legacy_memories(self._id(character_id), memories, now)
        expected = json.loads(expected_payload)
        actual = self.memories(character_id, now)
        differences: list[tuple[str, Any]] = []
        if report.dropped or report.adjusted:
            differences.append(("legacy_migration_loss", {"dropped": report.dropped, "adjusted": report.adjusted}))
        if len(expected) != len(actual):
            differences.append(("count", (len(expected), len(actual))))
        for index, (want, got) in enumerate(zip(expected, actual)):
            for key in ("character_id", "id", "kind", "provenance", "text", "created_at",
                        "reinforced_at", "last_recalled_at", "recall_count", "reinforcements", "speaker"):
                if want.get(key) != got.get(key):
                    differences.append((f"{index}.{key}", (want.get(key), got.get(key))))
            if abs(float(want["impact"]) - float(got["impact"])) > 1e-6:
                differences.append((f"{index}.impact", (want["impact"], got["impact"])))
        return {"equal": not differences, "differences": differences}

    def capture_rollback_point(self, character_id: str, runtime: Any, now: float) -> Path:
        """Persist the exact Python fallback state and matching full Rust aggregate before cutover."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("rollback timestamp must be finite and non-negative")
        runtime_lock = getattr(runtime, "_lock", None)
        if runtime_lock is None:
            raise RustSelfAwarenessUnavailable("Python runtime has no state lock")
        with runtime_lock:
            python_state = copy.deepcopy(getattr(runtime, "_state", None))
            base_traits = copy.deepcopy(getattr(runtime, "base_traits", None))
        if not isinstance(python_state, dict) or not isinstance(base_traits, Mapping):
            raise RustSelfAwarenessUnavailable("Python fallback state is unavailable")
        python_updated = python_state.get("updated", 0.0)
        if isinstance(python_updated, bool) or not isinstance(python_updated, (int, float)) or not math.isfinite(float(python_updated)) or float(python_updated) > timestamp:
            raise RustSelfAwarenessUnavailable("Python rollback checkpoint timestamp would move backwards")
        aggregate = json.loads(self._runtime.snapshot_json(cid, timestamp))
        if (
            not isinstance(aggregate, dict)
            or aggregate.get("schema_version") != 4
            or aggregate.get("character_id") != cid
            or aggregate.get("captured_at") != timestamp
        ):
            raise RustSelfAwarenessUnavailable("cannot capture a complete scoped Rust rollback aggregate")
        aggregate_snapshot = aggregate.get("snapshot")
        aggregate_profile = (
            aggregate_snapshot.get("profile", {})
            if isinstance(aggregate_snapshot, dict) else {}
        )
        if (
            not isinstance(aggregate_profile, dict)
            or aggregate_profile.get("id") != cid
            or aggregate_profile.get("baseline_traits") != dict(base_traits)
        ):
            raise RustSelfAwarenessUnavailable(
                "Rust aggregate identity/baseline does not match the live Python character profile"
            )
        journal = {
            "schema_version": 1,
            "character_id": cid,
            "captured_at": timestamp,
            "aggregate": aggregate,
            "python_state": python_state,
            "base_traits": dict(base_traits),
        }
        encoded = json.dumps(journal, allow_nan=False, ensure_ascii=False, separators=(",", ":"))
        path = self.directory / f"{cid}.authority.rollback.json"
        self._atomic_write(path, encoded)
        try:
            saved = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError) as exc:
            raise RustSelfAwarenessUnavailable("rollback journal read-back failed") from exc
        if saved != journal:
            raise RustSelfAwarenessUnavailable("rollback journal read-back did not match captured state")
        return path

    def rollback_character(self, character_id: str, runtime: Any, now: float) -> dict[str, Any]:
        """Restore the pre-cutover Python state and Rust aggregate as one loss-aware operation."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("rollback timestamp must be finite and non-negative")
        journal_path = self.directory / f"{cid}.authority.rollback.json"
        try:
            journal = json.loads(journal_path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError) as exc:
            raise RustSelfAwarenessUnavailable("pre-cutover rollback journal is missing or unreadable") from exc
        if (
            not isinstance(journal, dict)
            or set(journal) != {"schema_version", "character_id", "captured_at", "aggregate", "python_state", "base_traits"}
            or journal.get("schema_version") != 1
            or journal.get("character_id") != cid
            or isinstance(journal.get("captured_at"), bool)
            or not isinstance(journal.get("captured_at"), (int, float))
            or not math.isfinite(float(journal["captured_at"]))
            or float(journal["captured_at"]) > timestamp
            or not isinstance(journal.get("aggregate"), dict)
            or journal["aggregate"].get("schema_version") != 4
            or journal["aggregate"].get("character_id") != cid
            or not isinstance(journal.get("python_state"), dict)
            or not isinstance(journal.get("base_traits"), dict)
        ):
            raise RustSelfAwarenessUnavailable("pre-cutover rollback journal failed scope/schema validation")

        runtime_lock = getattr(runtime, "_lock", None)
        runtime_path = getattr(runtime, "path", None)
        if runtime_lock is None or runtime_path is None or not callable(getattr(runtime, "_save_durable", None)):
            raise RustSelfAwarenessUnavailable("Python runtime lacks a durable reconciliation interface")
        with runtime_lock:
            current_python_state = copy.deepcopy(runtime._state)
            current_base_traits = copy.deepcopy(runtime.base_traits)
        python_updated = current_python_state.get("updated", 0.0)
        if isinstance(python_updated, bool) or not isinstance(python_updated, (int, float)) or not math.isfinite(float(python_updated)) or float(python_updated) > timestamp:
            raise RustSelfAwarenessUnavailable("rollback timestamp would move the Python projection backwards")
        current_aggregate = json.loads(self._runtime.snapshot_json(cid, timestamp))

        def event_ids(payload: Mapping[str, Any]) -> set[str]:
            snapshot = payload.get("snapshot", {})
            engine_json = snapshot.get("emotional_engine_json", "{}") if isinstance(snapshot, dict) else "{}"
            try:
                engine = json.loads(engine_json)
            except (TypeError, ValueError):
                return set()
            return set(str(item) for item in engine.get("processed_event_ids", []))

        current_snapshot = current_aggregate.get("snapshot", {})
        baseline_snapshot = journal["aggregate"].get("snapshot", {})
        current_memories = current_snapshot.get("emotional_memories", []) if isinstance(current_snapshot, dict) else []
        baseline_memories = baseline_snapshot.get("emotional_memories", []) if isinstance(baseline_snapshot, dict) else []
        current_memory_records = {
            str(item.get("id")): item for item in current_memories if isinstance(item, dict)
        }
        baseline_memory_records = {
            str(item.get("id")): item for item in baseline_memories if isinstance(item, dict)
        }
        memory_keys = set(current_memory_records) | set(baseline_memory_records)
        changed_memory_records = sum(
            current_memory_records.get(key) != baseline_memory_records.get(key)
            for key in memory_keys
        )
        current_learning = json.loads(current_aggregate.get("learning_json", "{}"))
        baseline_learning = json.loads(journal["aggregate"].get("learning_json", "{}"))
        current_snapshot_copy = copy.deepcopy(current_aggregate)
        baseline_snapshot_copy = copy.deepcopy(journal["aggregate"])
        current_snapshot_copy.pop("captured_at", None)
        baseline_snapshot_copy.pop("captured_at", None)
        if isinstance(current_snapshot_copy.get("snapshot"), dict):
            current_snapshot_copy["snapshot"].pop("captured_at", None)
        if isinstance(baseline_snapshot_copy.get("snapshot"), dict):
            baseline_snapshot_copy["snapshot"].pop("captured_at", None)
        report = {
            "character_id": cid,
            "rollback_to": float(journal["captured_at"]),
            "discarded_retained_event_count": len(event_ids(current_aggregate) - event_ids(journal["aggregate"])),
            "discarded_memory_change_count": changed_memory_records,
            "learning_version_before": int(current_learning.get("revision", {}).get("version", 0)),
            "learning_version_restored": int(baseline_learning.get("revision", {}).get("version", 0)),
            "aggregate_differs_from_checkpoint": current_snapshot_copy != baseline_snapshot_copy,
        }
        try:
            self._runtime.restore_snapshot_json(
                cid, json.dumps(journal["aggregate"], allow_nan=False), timestamp
            )
            self.save(cid, timestamp)
            with runtime_lock:
                runtime.base_traits = runtime._normalise_traits(journal["base_traits"])
                runtime._state = copy.deepcopy(journal["python_state"])
                runtime._advance(timestamp)
                runtime._save_durable()
                persisted = json.loads(Path(runtime_path).read_text(encoding="utf-8"))
                if persisted != runtime._state:
                    raise RustSelfAwarenessUnavailable("Python rollback projection was not durably reconciled")
            # After a successful rollback, both recovery slots must point to the
            # checkpoint; never leave a post-mutation aggregate as the fallback copy.
            self.seal_recovery_generation(cid)
        except Exception as error:
            try:
                self._runtime.restore_snapshot_json(
                    cid, json.dumps(current_aggregate, allow_nan=False), timestamp
                )
                self.save(cid, timestamp)
                with runtime_lock:
                    runtime.base_traits = current_base_traits
                    runtime._state = current_python_state
                    runtime._save_durable()
            except Exception as recovery_error:
                raise RustSelfAwarenessUnavailable(
                    "rollback failed and the pre-rollback state could not be fully recovered"
                ) from recovery_error
            raise RustSelfAwarenessUnavailable("full-character rollback was rejected; original state restored") from error
        return report

    def rollback_learning(self, character_id: str, version: int, now: float) -> int:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("rollback timestamp must be finite and non-negative")
        # Validate/advance the complete aggregate before mutating learning, so a
        # backward emotion timestamp cannot leave an unpersistable partial rollback.
        self._runtime.snapshot_json(cid, timestamp)
        restored_version = int(self._runtime.rollback_learning(cid, int(version), timestamp))
        # Persist the new monotonic revision immediately; a rollback must survive restart.
        self.save(cid, timestamp)
        return restored_version

    def replace_self_model(self, character_id: str, model: Mapping[str, Any], now: float) -> None:
        cid = self._id(character_id)
        payload = json.dumps(dict(model), allow_nan=False, ensure_ascii=False)
        self._runtime.replace_self_model_json(cid, payload, float(now))

    def snapshot_json(self, character_id: str, now: float) -> str:
        """Return the validated complete aggregate snapshot through the scoped facade."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        return str(self._runtime.snapshot_json(cid, timestamp))

    def replace_self_model_json(self, character_id: str, payload: str, now: float) -> None:
        cid = self._id(character_id)
        encoded = str(payload)
        json.loads(encoded)  # Reject malformed JSON before crossing the extension boundary.
        self._runtime.replace_self_model_json(cid, encoded, float(now))

    def restore_snapshot_json(self, character_id: str, payload: str, now: float) -> None:
        cid = self._id(character_id)
        aggregate = json.loads(str(payload))
        timestamp = float(now)
        if (
            not isinstance(aggregate, dict)
            or aggregate.get("schema_version") != 4
            or aggregate.get("character_id") != cid
            or not math.isfinite(timestamp) or timestamp < 0
            or float(aggregate.get("captured_at", -1)) > timestamp
        ):
            raise ValueError("invalid or out-of-scope aggregate rollback payload")
        self._runtime.restore_snapshot_json(
            cid, json.dumps(aggregate, allow_nan=False, ensure_ascii=False), timestamp
        )


    def record_error_json(self, character_id: str, evidence_ids_json: str, now: int) -> int:
        cid = self._id(character_id)
        evidence_ids = json.loads(str(evidence_ids_json))
        if not isinstance(evidence_ids, list) or any(not isinstance(item, str) for item in evidence_ids):
            raise ValueError("evidence_ids_json must encode a list of strings")
        return int(self._runtime.record_error_json(cid, json.dumps(evidence_ids), int(now)))

    def publish_reflection_json(self, character_id: str, payload: str, now: int) -> None:
        cid = self._id(character_id)
        hint = json.loads(str(payload))
        if not isinstance(hint, dict):
            raise ValueError("reflection payload must be an object")
        self._runtime.publish_reflection_json(
            cid, json.dumps(hint, allow_nan=False, ensure_ascii=False), int(now)
        )

    def record_user_confirmed_capability(
        self,
        character_id: str,
        capability: str,
        evidence_id: str,
        now: float,
        confidence: float = 1.0,
        limit: str | None = None,
        correction: bool = False,
    ) -> dict[str, Any]:
        """Record evidence only after an explicit user confirmation from a trusted application path."""
        cid = self._id(character_id)
        if (
            isinstance(now, bool) or not isinstance(now, (int, float))
            or not isinstance(capability, str) or not isinstance(evidence_id, str)
            or isinstance(confidence, bool) or not isinstance(confidence, (int, float))
            or (limit is not None and not isinstance(limit, str))
        ):
            raise ValueError("invalid user-confirmed capability evidence")
        timestamp = float(now)
        name = " ".join(capability.split())
        key = evidence_id.strip()
        certainty = float(confidence)
        description = " ".join((limit or "").split())
        if (
            not math.isfinite(timestamp) or timestamp < 0 or timestamp >= (2**63 - 1)
            or not name or len(name) > 64
            or not key or len(key) > 96
            or not math.isfinite(certainty) or not 0.0 < certainty <= 1.0
            or not isinstance(correction, bool)
            or len(description) > 180
        ):
            raise ValueError("invalid user-confirmed capability evidence")
        previous_snapshot = self.snapshot_json(cid, timestamp)
        try:
            aggregate = json.loads(previous_snapshot)
            model = aggregate["snapshot"]["self_model"]
            evidence = model.setdefault("evidence", [])
            if any(str(item.get("id")) == key for item in evidence):
                raise ValueError("evidence_id already exists in this character self-model")
            if len(evidence) >= 128:
                raise RustSelfAwarenessUnavailable("self-model evidence capacity is exhausted")
            evidence.append({
                "id": key,
                "source": "user_confirmation",
                "observed_at": int(timestamp),
            })

            capabilities = model.setdefault("capabilities", [])
            existing = next(
                (item for item in capabilities
                 if str(item.get("capability", "")).casefold() == name.casefold()),
                {},
            )
            evidence_ids = list(dict.fromkeys(
                [str(item) for item in existing.get("evidence_ids", [])] + [key]
            ))[-16:]
            estimate = {
                "capability": name,
                "confidence": certainty,
                "evidence_count": len(evidence_ids),
                "evidence_status": "verified",
                "evidence_ids": evidence_ids,
                "last_verified_at": int(timestamp),
            }
            existing_index = next(
                (index for index, item in enumerate(capabilities)
                 if str(item.get("capability", "")).casefold() == name.casefold()),
                None,
            )
            if existing_index is None:
                capabilities.append(estimate)
            else:
                capabilities[existing_index] = estimate

            if description:
                limits = model.setdefault("limits", [])
                previous_limit = next(
                    (item for item in limits
                     if str(item.get("capability", "")).casefold() == name.casefold()
                     and str(item.get("description", "")).casefold() == description.casefold()),
                    {},
                )
                limit_ids = list(dict.fromkeys(
                    [str(item) for item in previous_limit.get("evidence_ids", [])] + [key]
                ))[-16:]
                limit_record = {
                    "capability": name,
                    "description": description,
                    "confidence": certainty,
                    "evidence_status": "verified",
                    "evidence_ids": limit_ids,
                    "last_verified_at": int(timestamp),
                }
                limit_index = next(
                    (index for index, item in enumerate(limits)
                     if str(item.get("capability", "")).casefold() == name.casefold()
                     and str(item.get("description", "")).casefold() == description.casefold()),
                    None,
                )
                if limit_index is None:
                    limits.append(limit_record)
                else:
                    limits[limit_index] = limit_record

            self.replace_self_model_json(
                cid, json.dumps(model, allow_nan=False, ensure_ascii=False), timestamp
            )
            if correction:
                self.record_verified_correction(cid, [key], int(timestamp))
            self.save(cid, timestamp)
            return {
                "character_id": cid,
                "capability": name,
                "evidence_id": key,
                "verified": True,
                "limit_recorded": bool(description),
                "correction_recorded": correction,
            }
        except Exception as error:
            try:
                self._runtime.restore_snapshot_json(cid, previous_snapshot, timestamp)
                self.save(cid, timestamp)
                self.seal_recovery_generation(cid)
            except Exception as recovery_error:
                raise RustSelfAwarenessUnavailable(
                    "user-confirmed evidence failed and the previous aggregate could not be restored"
                ) from recovery_error
            raise

    def record_uncertainty(self, character_id: str) -> int:
        return int(self._runtime.record_uncertainty(self._id(character_id)))

    def record_error(self, character_id: str, evidence_ids: Sequence[str], now: int) -> int:
        cid = self._id(character_id)
        payload = json.dumps(list(evidence_ids), allow_nan=False)
        return int(self._runtime.record_error_json(cid, payload, int(now)))

    def record_verified_correction(self, character_id: str, evidence_ids: Sequence[str], now: int) -> int:
        cid = self._id(character_id)
        payload = json.dumps(list(evidence_ids), allow_nan=False)
        return int(self._runtime.record_verified_correction_json(cid, payload, int(now)))

    def publish_reflection(self, character_id: str, hint: Mapping[str, Any], now: int) -> None:
        cid = self._id(character_id)
        payload = json.dumps(dict(hint), allow_nan=False, ensure_ascii=False)
        self._runtime.publish_reflection_json(cid, payload, int(now))

    def view(self, character_id: str, now: float) -> dict[str, Any]:
        result = json.loads(self._runtime.view_json(self._id(character_id), float(now)))
        if not isinstance(result, dict):
            raise TypeError("facade view is not a JSON object")
        return result

    @staticmethod
    def _atomic_write(path: Path, encoded: str) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        temp_path: Path | None = None
        try:
            with autosave_write():                      # a backup restore pauses every sidecar writer
                with tempfile.NamedTemporaryFile(
                    mode="w", encoding="utf-8", dir=path.parent,
                    prefix=f".{path.name}.", suffix=".tmp", delete=False,
                ) as stream:
                    temp_path = Path(stream.name)
                    stream.write(encoded)
                    stream.flush()
                    os.fsync(stream.fileno())
                os.replace(temp_path, path)
                temp_path = None
                if os.name != "nt":
                    directory_fd = os.open(path.parent, os.O_RDONLY)
                    try:
                        os.fsync(directory_fd)
                    finally:
                        os.close(directory_fd)
        except (OSError, TypeError, ValueError) as exc:
            raise RustSelfAwarenessUnavailable("atomic facade sidecar write failed") from exc
        finally:
            if temp_path is not None:
                try:
                    temp_path.unlink(missing_ok=True)
                except OSError:
                    pass

    @classmethod
    def _read_valid_envelope(cls, path: Path, character_id: str) -> dict[str, Any] | None:
        try:
            envelope = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError, RecursionError):
            return None
        if not isinstance(envelope, dict):
            return None
        version = envelope.get("schema_version")
        captured_at = envelope.get("captured_at")
        if (
            version not in (1, cls.ENVELOPE_SCHEMA)
            or envelope.get("character_id") != character_id
            or isinstance(captured_at, bool)
            or not isinstance(captured_at, (int, float))
        ):
            return None
        try:
            captured_number = float(captured_at)
        except (TypeError, ValueError, OverflowError):
            return None
        if not math.isfinite(captured_number) or captured_number < 0:
            return None
        return envelope

    @classmethod
    def python_runtime_projection(
        cls, aggregate: Mapping[str, Any], character_id: str, now: float,
    ) -> dict[str, Any]:
        """Convert a validated schema-v4 aggregate into the legacy Python runtime shape."""
        cid = cls._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise RustSelfAwarenessUnavailable("recovery timestamp is invalid")

        def require_number(value: Any, label: str, low: float = 0.0, high: float | None = None) -> float:
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise RustSelfAwarenessUnavailable(f"aggregate {label} is not numeric")
            try:
                number = float(value)
            except (TypeError, ValueError, OverflowError) as error:
                raise RustSelfAwarenessUnavailable(f"aggregate {label} is outside its numeric range") from error
            if not math.isfinite(number) or number < low or (high is not None and number > high):
                raise RustSelfAwarenessUnavailable(f"aggregate {label} is outside its valid range")
            return number

        if (
            not isinstance(aggregate, Mapping)
            or aggregate.get("schema_version") != 4
            or aggregate.get("character_id") != cid
        ):
            raise RustSelfAwarenessUnavailable("aggregate recovery payload has invalid schema or character scope")
        captured_at = require_number(aggregate.get("captured_at"), "captured_at")
        if captured_at > timestamp:
            raise RustSelfAwarenessUnavailable("aggregate recovery payload is from the future")

        snapshot = aggregate.get("snapshot")
        if (
            not isinstance(snapshot, Mapping)
            or snapshot.get("schema_version") != 3
            or snapshot.get("character_id") != cid
            or snapshot.get("captured_at") != captured_at
        ):
            raise RustSelfAwarenessUnavailable("aggregate character snapshot is invalid or out of scope")
        profile = snapshot.get("profile")
        if not isinstance(profile, Mapping) or profile.get("id") != cid:
            raise RustSelfAwarenessUnavailable("aggregate character profile is invalid or out of scope")

        from .runtime import BEHAVIORS, EMOTIONS, RELATIONSHIP_KEYS, USER_EFFECTS
        from ..character.traits import BASE_TRAITS

        raw_baseline = profile.get("baseline_traits")
        if not isinstance(raw_baseline, Mapping) or set(raw_baseline) != set(BASE_TRAITS):
            raise RustSelfAwarenessUnavailable("aggregate baseline trait set is incomplete")
        baseline = {
            str(name): require_number(value, f"baseline_traits.{name}", 0.0, 1.0)
            for name, value in raw_baseline.items()
        }

        try:
            engine = json.loads(str(snapshot.get("emotional_engine_json", "")))
            learning = json.loads(str(aggregate.get("learning_json", "")))
        except (TypeError, ValueError, RecursionError) as error:
            raise RustSelfAwarenessUnavailable("aggregate engine or learning payload is unreadable") from error
        if not isinstance(engine, Mapping) or engine.get("schema") != 1:
            raise RustSelfAwarenessUnavailable("aggregate emotional engine schema is invalid")
        if (
            not isinstance(learning, Mapping)
            or learning.get("schema_version") != 1
            or learning.get("character_id") != cid
        ):
            raise RustSelfAwarenessUnavailable("aggregate learning payload is invalid or out of scope")

        updated = require_number(engine.get("updated_at"), "updated_at")
        last_interaction = require_number(engine.get("last_interaction", 0.0), "last_interaction")
        if updated > captured_at or last_interaction > captured_at:
            raise RustSelfAwarenessUnavailable("aggregate engine timestamps exceed the captured generation")

        def score_map(source: Any, allowed: set[str], label: str) -> dict[str, float]:
            if not isinstance(source, Mapping):
                raise RustSelfAwarenessUnavailable(f"aggregate {label} is not a mapping")
            result: dict[str, float] = {}
            for name, value in source.items():
                if not isinstance(name, str) or name not in allowed:
                    raise RustSelfAwarenessUnavailable(f"aggregate {label} contains an unsupported key")
                result[name] = require_number(value, f"{label}.{name}", 0.0, 100.0)
            return result

        emotions = score_map(engine.get("emotions"), EMOTIONS, "emotions")
        behaviors = score_map(engine.get("behaviors"), BEHAVIORS, "behaviors")
        raw_relationship = engine.get("relationship")
        if not isinstance(raw_relationship, Mapping) or set(raw_relationship) != set(RELATIONSHIP_KEYS):
            raise RustSelfAwarenessUnavailable("aggregate relationship projection is incomplete")
        relationship = {
            key: require_number(raw_relationship[key], f"relationship.{key}", 0.0, 100.0)
            for key in RELATIONSHIP_KEYS
        }
        energy = require_number(engine.get("energy"), "energy", 0.0, 100.0)

        raw_signals = engine.get("last_user_signals", [])
        valid_signals = set(USER_EFFECTS)
        if (
            not isinstance(raw_signals, list)
            or any(not isinstance(signal, str) or signal not in valid_signals for signal in raw_signals)
        ):
            raise RustSelfAwarenessUnavailable("aggregate user-signal history is invalid")

        raw_events = engine.get("recent_events", [])
        if not isinstance(raw_events, list) or len(raw_events) > 80:
            raise RustSelfAwarenessUnavailable("aggregate recent-event history is invalid")
        recent_events: list[dict[str, Any]] = []
        for item in raw_events:
            if not isinstance(item, Mapping) or not isinstance(item.get("name"), str) or not item["name"].strip():
                raise RustSelfAwarenessUnavailable("aggregate recent-event record is invalid")
            event_at = require_number(item.get("at"), "recent_event.at")
            if event_at > captured_at:
                raise RustSelfAwarenessUnavailable("aggregate recent event is from the future")
            detail = item.get("detail", "")
            if not isinstance(detail, str):
                raise RustSelfAwarenessUnavailable("aggregate recent-event detail is invalid")
            recent_events.append({"name": item["name"][:80], "at": event_at, "detail": detail[:180]})

        learning_profile = learning.get("profile")
        if not isinstance(learning_profile, Mapping):
            raise RustSelfAwarenessUnavailable("aggregate learning profile is missing")
        raw_traits = learning_profile.get("traits")
        if not isinstance(raw_traits, Mapping) or set(raw_traits) != set(baseline):
            raise RustSelfAwarenessUnavailable("aggregate learned trait set is incomplete")
        traits = {
            str(name): require_number(value, f"learning.traits.{name}", 0.0, 1.0)
            for name, value in raw_traits.items()
        }
        raw_evidence = learning_profile.get("evidence")
        if not isinstance(raw_evidence, Mapping):
            raise RustSelfAwarenessUnavailable("aggregate feedback evidence is invalid")
        feedback_evidence: dict[str, dict[str, Any]] = {}
        for name, record in raw_evidence.items():
            if not isinstance(name, str) or not isinstance(record, Mapping):
                raise RustSelfAwarenessUnavailable("aggregate feedback evidence record is invalid")
            count = record.get("count")
            applied = record.get("applied")
            if (
                isinstance(count, bool) or not isinstance(count, int) or count < 0
                or isinstance(applied, bool) or not isinstance(applied, int)
                or applied < 0 or applied > count
            ):
                raise RustSelfAwarenessUnavailable("aggregate feedback evidence counters are invalid")
            last_at = record.get("last_at")
            last_at_value = 0.0 if last_at is None else require_number(last_at, f"feedback_evidence.{name}.last_at")
            if last_at_value > captured_at:
                raise RustSelfAwarenessUnavailable("aggregate feedback evidence is from the future")
            feedback_evidence[name[:80]] = {
                "count": count, "applied": applied, "last_at": last_at_value,
            }

        raw_memories = snapshot.get("emotional_memories")
        if not isinstance(raw_memories, list) or len(raw_memories) > 120:
            raise RustSelfAwarenessUnavailable("aggregate emotional-memory list is invalid")
        memories: list[dict[str, Any]] = []
        seen_memory_ids: set[str] = set()
        for item in raw_memories:
            if not isinstance(item, Mapping) or item.get("character_id") != cid:
                raise RustSelfAwarenessUnavailable("aggregate memory belongs to another character")
            memory_id_value = item.get("id")
            kind = item.get("kind")
            text = item.get("text")
            if (
                not isinstance(memory_id_value, str) or not memory_id_value
                or memory_id_value in seen_memory_ids
                or kind not in ("interaction", "kira_emotion")
                or not isinstance(text, str) or not text.strip()
            ):
                raise RustSelfAwarenessUnavailable("aggregate memory record is malformed or duplicated")
            seen_memory_ids.add(memory_id_value)
            created = item.get("created_at")
            reinforced = item.get("reinforced_at")
            recalled = item.get("last_recalled_at")
            recall_count = item.get("recall_count")
            reinforcements = item.get("reinforcements")
            integer_fields = (created, reinforced, recalled, recall_count, reinforcements)
            if any(isinstance(value, bool) or not isinstance(value, int) or value < 0 for value in integer_fields):
                raise RustSelfAwarenessUnavailable("aggregate memory counters or timestamps are invalid")
            if created > reinforced or reinforced > captured_at or recalled > captured_at:
                raise RustSelfAwarenessUnavailable("aggregate memory timestamps are inconsistent")
            impact = require_number(item.get("impact"), "memory.impact", 0.0, 100.0)
            provenance = item.get("provenance")
            signal = None
            if provenance == "character_reply":
                if kind != "kira_emotion":
                    raise RustSelfAwarenessUnavailable("aggregate character-reply memory kind is invalid")
            elif isinstance(provenance, Mapping) and set(provenance) == {"user_interaction"}:
                user_interaction = provenance.get("user_interaction")
                if not isinstance(user_interaction, Mapping) or set(user_interaction) != {"signal"}:
                    raise RustSelfAwarenessUnavailable("aggregate user-interaction memory provenance is invalid")
                signal = user_interaction.get("signal")
                if signal is not None and (not isinstance(signal, str) or signal not in valid_signals):
                    raise RustSelfAwarenessUnavailable("aggregate memory signal is invalid")
                if kind != "interaction":
                    raise RustSelfAwarenessUnavailable("aggregate interaction memory kind is invalid")
            else:
                raise RustSelfAwarenessUnavailable("aggregate memory provenance is unsupported")
            speaker = item.get("speaker")
            expected_speaker = "assistant" if kind == "kira_emotion" else "user"
            if speaker != expected_speaker:
                raise RustSelfAwarenessUnavailable("aggregate memory speaker does not match its kind")
            memories.append({
                "id": memory_id_value, "kind": kind, "signal": signal,
                "speaker": expected_speaker, "text": text[:280], "impact": impact,
                "created": float(created), "reinforced_at": float(reinforced),
                "last_recalled": float(recalled), "recall_count": recall_count,
                "reinforcements": reinforcements,
            })

        initiative = next((
            item for item in reversed(recent_events)
            if item["name"] in ("initiative", "proactive_check_in")
        ), {})
        state = {
            "schema": 3,
            "updated": updated,
            "last_interaction": last_interaction,
            "emotions": emotions,
            "behaviors": behaviors,
            "energy": energy,
            "relationship": relationship,
            "memories": memories,
            "recent_events": recent_events,
            "last_user_signals": list(raw_signals),
            "personality_traits": traits,
            "feedback_evidence": feedback_evidence,
            "last_initiative": float(initiative.get("at", 0.0) or 0.0),
            "last_initiative_memory_id": (
                str(initiative.get("detail") or "")[:64]
                if initiative.get("name") == "proactive_check_in" else ""
            ),
        }
        return {"base_traits": baseline, "state": state}

    def save(self, character_id: str, now: float) -> Path:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        aggregate = json.loads(self._runtime.snapshot_json(cid, timestamp))
        if (
            not isinstance(aggregate, dict)
            or aggregate.get("schema_version") != 4
            or aggregate.get("character_id") != cid
            or aggregate.get("captured_at") != timestamp
        ):
            raise RustSelfAwarenessUnavailable("facade did not return a valid schema-v4 aggregate")
        envelope = {
            "schema_version": self.ENVELOPE_SCHEMA,
            "character_id": cid,
            "captured_at": timestamp,
            "aggregate": aggregate,
        }
        encoded = json.dumps(envelope, allow_nan=False, ensure_ascii=False, separators=(",", ":"))
        path = self.directory / f"{cid}.self_awareness.shadow.json"
        backup_path = path.with_suffix(path.suffix + ".bak")
        previous = self._read_valid_envelope(path, cid)
        backup = self._read_valid_envelope(backup_path, cid)
        if path.exists() and previous is None and backup is None:
            raise RustSelfAwarenessUnavailable(
                "existing shadow sidecar and recovery copy are unreadable; refusing overwrite"
            )
        newest_candidates = [item for item in (previous, backup) if item is not None]
        newest = max(newest_candidates, key=lambda item: float(item["captured_at"])) if newest_candidates else None
        if newest is not None and float(newest["captured_at"]) > timestamp:
            raise RustSelfAwarenessUnavailable("refusing to overwrite newer shadow sidecar")
        if previous is not None:
            previous_encoded = json.dumps(
                previous, allow_nan=False, ensure_ascii=False, separators=(",", ":")
            )
            self._atomic_write(backup_path, previous_encoded)
        self._atomic_write(path, encoded)
        return path

    def seal_recovery_generation(self, character_id: str) -> Path:
        """Make both sidecar slots reference the same already-restored generation."""
        cid = self._id(character_id)
        path = self.directory / f"{cid}.self_awareness.shadow.json"
        backup_path = path.with_suffix(path.suffix + ".bak")
        envelope = self._read_valid_envelope(path, cid)
        if envelope is None:
            raise RustSelfAwarenessUnavailable("cannot seal an unreadable primary aggregate sidecar")
        encoded = json.dumps(envelope, allow_nan=False, ensure_ascii=False, separators=(",", ":"))
        self._atomic_write(backup_path, encoded)
        return backup_path

    def restore(self, character_id: str, now: float) -> float:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        path = self.directory / f"{cid}.self_awareness.shadow.json"
        backup_path = path.with_suffix(path.suffix + ".bak")
        failures: list[str] = []
        for candidate in (path, backup_path):
            envelope = self._read_valid_envelope(candidate, cid)
            if envelope is None:
                failures.append(f"{candidate.name}: invalid envelope")
                continue
            captured_at = float(envelope["captured_at"])
            if captured_at > timestamp:
                failures.append(f"{candidate.name}: snapshot is from the future")
                continue
            version = envelope.get("schema_version")
            try:
                if version == 1 and set(envelope) == {
                    "schema_version", "character_id", "captured_at", "snapshot", "learning"
                }:
                    snapshot = envelope.get("snapshot")
                    learning = envelope.get("learning")
                    if (
                        not isinstance(snapshot, dict)
                        or snapshot.get("character_id") != cid
                        or snapshot.get("captured_at") != captured_at
                        or not isinstance(learning, dict)
                        or learning.get("character_id") != cid
                    ):
                        raise RustSelfAwarenessUnavailable("legacy facade shadow sidecar is invalid")
                    self._runtime.restore_shadow_json(
                        cid, json.dumps(snapshot, allow_nan=False),
                        json.dumps(learning, allow_nan=False), timestamp,
                    )
                elif version == self.ENVELOPE_SCHEMA and set(envelope) == {
                    "schema_version", "character_id", "captured_at", "aggregate"
                }:
                    aggregate = envelope.get("aggregate")
                    if (
                        not isinstance(aggregate, dict)
                        or aggregate.get("schema_version") != 4
                        or aggregate.get("character_id") != cid
                        or aggregate.get("captured_at") != captured_at
                    ):
                        raise RustSelfAwarenessUnavailable("aggregate shadow sidecar is invalid")
                    self._runtime.restore_snapshot_json(
                        cid, json.dumps(aggregate, allow_nan=False), timestamp
                    )
                else:
                    raise RustSelfAwarenessUnavailable("unsupported facade shadow sidecar schema")
                return captured_at
            except Exception as exc:
                failures.append(f"{candidate.name}: {type(exc).__name__}")
        raise RustSelfAwarenessUnavailable(
            "no valid primary or recovery sidecar could be restored (" + "; ".join(failures) + ")"
        )
