"""Per-character Rust self-awareness facade and durable aggregate adapter.

The native extension owns import, state transitions, memories, learning and restart
recovery. Python only supplies raw file bytes, serializes application calls and writes
the validated aggregate envelope.
"""
from __future__ import annotations

import importlib
import json
import math
import os
import re
import tempfile
import uuid
from pathlib import Path
from typing import Any, Mapping, Sequence

from .rust_policy import build_runtime_kwargs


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
            raise RustSelfAwarenessUnavailable(
                "Rust extension unavailable; production emotion cutover cannot proceed"
            ) from exc
        runtime_type = getattr(extension, "SelfAwarenessRuntime", None)
        if runtime_type is None:
            raise RustSelfAwarenessUnavailable("extension lacks SelfAwarenessRuntime")
        return cls(runtime_type(), directory)

    @staticmethod
    def _id(character_id: str) -> str:
        if not isinstance(character_id, str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,80}", character_id):
            raise ValueError("character_id must be canonical ASCII")
        return character_id

    @staticmethod
    def _runtime_config_json(library: object | None, now: float, character_id: str) -> str | None:
        if library is None:
            return None
        extension = importlib.import_module("kira_emotional_engine")
        engine_type = getattr(extension, "EmotionalEngine", None)
        if engine_type is None or not hasattr(engine_type, "with_config"):
            raise RustSelfAwarenessUnavailable("extension lacks configured EmotionalEngine")
        return engine_type.with_config(
            **build_runtime_kwargs(library, now, character_id)
        ).runtime_config_json()

    def register(
        self, character_id: str, display_name: str, baseline_traits: Mapping[str, float],
        now: float, library: object | None = None,
        legacy_file_paths: tuple[str, str] | None = None,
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
        config_json = self._runtime_config_json(library, timestamp, cid)
        profile_json = json.dumps(payload, allow_nan=False, ensure_ascii=False)
        if legacy_file_paths is not None:
            if (
                not isinstance(legacy_file_paths, tuple)
                or len(legacy_file_paths) != 2
                or any(not isinstance(path, str) or not path for path in legacy_file_paths)
            ):
                raise ValueError("legacy_file_paths must contain runtime-state and legacy-mood paths")
            imported = self._runtime.import_legacy_runtime_files(
                profile_json,
                legacy_file_paths[0],
                legacy_file_paths[1],
                timestamp,
                config_json,
            )
            if not isinstance(imported, str) or not imported:
                raise RustSelfAwarenessUnavailable("native legacy file importer returned no aggregate")
        else:
            self._runtime.register_json(profile_json, timestamp, config_json, None)

    def unseen_model_signals(self, character_id: str, signals: Sequence[str]) -> list[str]:
        try:
            result = json.loads(self._runtime.unseen_model_signals_json(
                self._id(character_id),
                json.dumps(list(signals), ensure_ascii=False, separators=(",", ":")),
            ))
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust model-signal deduplication failed") from error
        if not isinstance(result, list) or any(not isinstance(item, str) for item in result):
            raise RustSelfAwarenessUnavailable("Rust model-signal filter returned an invalid payload")
        return result

    def default_model_signal_weight(self) -> float:
        try:
            value = float(self._runtime.default_model_signal_weight())
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust model-signal policy is unavailable") from error
        if not math.isfinite(value) or not 0.0 <= value <= 1.0:
            raise RustSelfAwarenessUnavailable("Rust model-signal policy returned an invalid weight")
        return value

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

    def interaction_memory_candidates(
        self, signals: Sequence[str],
    ) -> list[tuple[str, float]]:
        try:
            encoded = self._runtime.interaction_memory_candidates_json(
                json.dumps(list(signals), ensure_ascii=False, separators=(",", ":"))
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust interaction-memory policy failed") from error
        if (
            not isinstance(result, list)
            or any(not isinstance(item, list) or len(item) != 2
                   or not isinstance(item[0], str) or isinstance(item[1], bool)
                   or not isinstance(item[1], (int, float)) or not math.isfinite(float(item[1]))
                   for item in result)
        ):
            raise RustSelfAwarenessUnavailable("Rust interaction-memory policy returned an invalid payload")
        return [(item[0], float(item[1])) for item in result]

    def reply_memory_impact(
        self, emotions: Sequence[str], intensity: float, text: str,
    ) -> float | None:
        try:
            encoded = self._runtime.reply_memory_impact_json(
                json.dumps(list(emotions), ensure_ascii=False, separators=(",", ":")),
                float(intensity),
                str(text or ""),
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust reply-memory policy failed") from error
        if result is None:
            return None
        if isinstance(result, bool) or not isinstance(result, (int, float)) or not math.isfinite(float(result)):
            raise RustSelfAwarenessUnavailable("Rust reply-memory policy returned an invalid impact")
        return float(result)

    def normalize_reply_emotions(
        self, emotions: Sequence[str], intensity: float,
    ) -> tuple[list[str], float]:
        try:
            encoded = self._runtime.normalize_reply_emotions_json(
                json.dumps(list(emotions), ensure_ascii=False, separators=(",", ":")),
                float(intensity),
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust reply metadata normalization failed") from error
        if (
            not isinstance(result, list) or len(result) != 2
            or not isinstance(result[0], list)
            or any(not isinstance(item, str) for item in result[0])
            or isinstance(result[1], bool) or not isinstance(result[1], (int, float))
            or not math.isfinite(float(result[1]))
        ):
            raise RustSelfAwarenessUnavailable("Rust reply metadata normalizer returned an invalid payload")
        return result[0], float(result[1])

    def classify_reply_emotion(
        self, text: str, library: object, config: Mapping[str, Any],
    ) -> tuple[str, int] | None:
        emotions = [
            {
                "id": str(emotion.id),
                "priority": int(emotion.priority),
                "keywords": list(emotion.keywords),
            }
            for emotion in library.emotions.values()
        ]
        try:
            encoded = self._runtime.classify_reply_emotion_json(
                str(text or ""),
                json.dumps(emotions, ensure_ascii=False, allow_nan=False, separators=(",", ":")),
                json.dumps(dict(config), ensure_ascii=False, allow_nan=False, separators=(",", ":")),
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust reply emotion classification failed") from error
        if result is None:
            return None
        if (
            not isinstance(result, list) or len(result) != 2
            or not isinstance(result[0], str) or isinstance(result[1], bool)
            or not isinstance(result[1], int)
        ):
            raise RustSelfAwarenessUnavailable("Rust reply emotion classifier returned an invalid payload")
        return result[0], result[1]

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

    def prepare_memory_event(
        self, character_id: str, kind: str, text: str, impact: float,
        now: float, signal: str | None = None,
    ) -> dict[str, Any] | None:
        try:
            encoded = self._runtime.prepare_memory_event_json(
                self._id(character_id), str(kind), str(text or ""), float(impact),
                float(now), signal,
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust emotional memory event preparation failed") from error
        if result is not None and not isinstance(result, dict):
            raise RustSelfAwarenessUnavailable("Rust memory event preparation returned an invalid payload")
        return result

    def observe_memory(self, character_id: str, kind: str, text: str, impact: float,
                       now: float, signal: str | None = None) -> bool:
        cid = self._id(character_id)
        timestamp = float(now)
        payload = self.prepare_memory_event(cid, kind, text, impact, timestamp, signal)
        if payload is None:
            return False
        event = {
            "event_id": f"memory:{uuid.uuid4().hex}",
            "character_id": cid, "occurred_at": timestamp, "confidence": 1.0,
            "provenance": "system",
            "payload": payload,
        }
        applied = self.apply_event(event)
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

    def capture_rollback_point(self, character_id: str, now: float) -> Path:
        """Persist a Rust-only pre-cutover checkpoint; never serialize Python emotion state."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("checkpoint timestamp must be finite and non-negative")
        aggregate = json.loads(self._runtime.snapshot_json(cid, timestamp))
        if (
            not isinstance(aggregate, dict)
            or aggregate.get("schema_version") != 4
            or aggregate.get("character_id") != cid
            or aggregate.get("captured_at") != timestamp
        ):
            raise RustSelfAwarenessUnavailable("cannot capture a complete scoped Rust checkpoint")
        journal = {
            "schema_version": 2,
            "character_id": cid,
            "captured_at": timestamp,
            "aggregate": aggregate,
        }
        encoded = json.dumps(journal, allow_nan=False, ensure_ascii=False, separators=(",", ":"))
        path = self.directory / f"{cid}.authority.rollback.json"
        self._atomic_write(path, encoded)
        try:
            saved = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError) as error:
            raise RustSelfAwarenessUnavailable("Rust checkpoint read-back failed") from error
        if saved != journal:
            raise RustSelfAwarenessUnavailable("Rust checkpoint read-back did not match captured state")
        return path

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

    def baseline_traits(self, character_id: str) -> dict[str, float]:
        """Read immutable Rust profile traits without advancing emotional runtime time."""
        cid = self._id(character_id)
        try:
            payload = json.loads(self._runtime.baseline_traits_json(cid))
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust baseline trait read failed") from error
        if (
            not isinstance(payload, dict)
            or any(
                not isinstance(name, str)
                or isinstance(value, bool)
                or not isinstance(value, (int, float))
                or not math.isfinite(float(value))
                or not 0.0 <= float(value) <= 1.0
                for name, value in payload.items()
            )
        ):
            raise RustSelfAwarenessUnavailable("Rust baseline traits returned an invalid payload")
        return {name: float(value) for name, value in payload.items()}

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

    def restore_snapshot_json(
        self, character_id: str, payload: str, now: float, library: object | None = None,
    ) -> None:
        """Delegate all aggregate rollback validation and restoration to the Rust runtime."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("rollback timestamp must be finite and non-negative")
        aggregate = json.loads(str(payload))
        if library is not None:
            config_json = self._runtime_config_json(library, timestamp, cid)
            snapshot = aggregate.get("snapshot") if isinstance(aggregate, dict) else None
            if not isinstance(snapshot, dict):
                raise RustSelfAwarenessUnavailable("aggregate snapshot body is invalid")
            snapshot = dict(snapshot)
            snapshot["runtime_config_json"] = config_json
            aggregate = dict(aggregate)
            aggregate["snapshot"] = snapshot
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

    def decide_behavior(
        self, character_id: str, user_text: str, mood: Mapping[str, Any],
        mode_name: str = "chat", initiative: str = "wait",
    ) -> dict[str, Any]:
        cid = self._id(character_id)
        if not isinstance(mood, Mapping):
            raise TypeError("behavior mood must be a mapping")
        payload = json.dumps(dict(mood), allow_nan=False, ensure_ascii=False, separators=(",", ":"))
        result = json.loads(self._runtime.decide_behavior_json(
            cid, str(user_text or ""), payload, str(mode_name or "chat"), str(initiative or "wait")
        ))
        if (
            not isinstance(result, dict)
            or result.get("behaviour") not in {
                "playful", "teasing", "gentle", "protective", "focused", "assertive",
                "affectionate", "curious", "quiet", "tsundere", "confident", "sarcastic",
                "clingy", "stubborn", "sulking", "cheerful", "reserved", "flirty",
                "energetic", "balanced",
            }
            or isinstance(result.get("intensity"), bool)
            or not isinstance(result.get("intensity"), int)
            or not 20 <= result["intensity"] <= 100
            or not isinstance(result.get("traits"), dict)
            or not isinstance(result.get("serious_context"), bool)
            or result.get("initiative") not in {"wait", "offer", "ask", "act"}
            or not isinstance(result.get("reasons"), list)
            or any(not isinstance(reason, str) for reason in result["reasons"])
            or not isinstance(result.get("secondary_behaviours"), list)
            or any(name not in {
                "playful", "teasing", "gentle", "protective", "focused", "assertive",
                "affectionate", "curious", "quiet", "tsundere", "confident", "sarcastic",
                "clingy", "stubborn", "sulking", "cheerful", "reserved", "flirty",
                "energetic", "balanced",
            } for name in result["secondary_behaviours"])
        ):
            raise RustSelfAwarenessUnavailable("Rust behavior policy returned an invalid decision")
        return result

    def _memory_read_timestamp(self, now: float) -> int:
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0 or timestamp >= 2**63:
            raise ValueError("memory timestamp must be finite and within the supported range")
        return int(timestamp)

    @staticmethod
    def _decode_memory_records(payload: str, operation: str) -> list[dict[str, Any]]:
        try:
            records = json.loads(payload)
        except (TypeError, ValueError) as error:
            raise RustSelfAwarenessUnavailable(
                f"Rust {operation} returned invalid JSON"
            ) from error
        if not isinstance(records, list) or any(not isinstance(item, dict) for item in records):
            raise RustSelfAwarenessUnavailable(
                f"Rust {operation} returned an invalid memory collection"
            )
        return records

    def memories(self, character_id: str, now: float) -> list[dict[str, Any]]:
        """Return all unexpired memories from the character-scoped Rust aggregate."""
        cid = self._id(character_id)
        timestamp = self._memory_read_timestamp(now)
        try:
            payload = self._runtime.memories_json(cid, timestamp)
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust emotional-memory read failed") from error
        return self._decode_memory_records(payload, "emotional-memory read")

    def recall_memories(
        self, character_id: str, query: str | None, now: float, limit: int = 4,
    ) -> list[dict[str, Any]]:
        """Recall ranked memories without crossing character boundaries."""
        cid = self._id(character_id)
        timestamp = self._memory_read_timestamp(now)
        if isinstance(limit, bool) or not isinstance(limit, int) or not 1 <= limit <= 128:
            raise ValueError("memory recall limit must be an integer within [1, 128]")
        if query is not None and not isinstance(query, str):
            raise TypeError("memory recall query must be a string or None")
        try:
            payload = self._runtime.recall_memories_json(cid, query, timestamp, limit)
        except Exception as error:
            raise RustSelfAwarenessUnavailable("Rust emotional-memory recall failed") from error
        return self._decode_memory_records(payload, "emotional-memory recall")

    def view(self, character_id: str, now: float) -> dict[str, Any]:
        result = json.loads(self._runtime.view_json(self._id(character_id), float(now)))
        if not isinstance(result, dict):
            raise TypeError("facade view is not a JSON object")
        return result

    @staticmethod
    def _durable_unlink(path: Path) -> None:
        try:
            if not path.parent.exists():
                return
            path.unlink(missing_ok=True)
            if os.name != "nt":
                directory_fd = os.open(path.parent, os.O_RDONLY)
                try:
                    os.fsync(directory_fd)
                finally:
                    os.close(directory_fd)
        except OSError as exc:
            raise RustSelfAwarenessUnavailable("durable facade marker removal failed") from exc

    @staticmethod
    def _atomic_write(path: Path, encoded: str) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        temp_path: Path | None = None
        try:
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

    def restore(self, character_id: str, now: float, library: object | None = None) -> float:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        path = self.directory / f"{cid}.self_awareness.shadow.json"
        backup_path = path.with_suffix(path.suffix + ".bak")
        runtime_config_json = self._runtime_config_json(library, timestamp, cid)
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
                    if runtime_config_json is not None:
                        snapshot = dict(snapshot)
                        snapshot["runtime_config_json"] = runtime_config_json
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
                    if runtime_config_json is not None:
                        aggregate = dict(aggregate)
                        aggregate_snapshot = aggregate.get("snapshot")
                        if not isinstance(aggregate_snapshot, dict):
                            raise RustSelfAwarenessUnavailable("aggregate snapshot body is invalid")
                        aggregate_snapshot = dict(aggregate_snapshot)
                        aggregate_snapshot["runtime_config_json"] = runtime_config_json
                        aggregate["snapshot"] = aggregate_snapshot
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
