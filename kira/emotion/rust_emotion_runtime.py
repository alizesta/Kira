"""Per-character Rust emotion runtime adapter.

The native extension owns import, state transitions, memories, learning, durable
aggregate persistence, migration and lifecycle.
Python supplies application inputs and retains only the platform-facing facade.
"""
from __future__ import annotations

import importlib
import json
import logging
import math
import re
import uuid
from pathlib import Path
from typing import Any, Mapping, Sequence

from .rust_policy import build_runtime_kwargs

_log = logging.getLogger(__name__)


class RustEmotionRuntimeUnavailable(RuntimeError):
    """Raised when the opt-in facade extension cannot be loaded or called."""


class RustEmotionRuntime:
    ENVELOPE_SCHEMA = 2

    def __init__(self, runtime: object, directory: str | Path) -> None:
        self._runtime = runtime
        self.directory = Path(directory)
        self._dirty_since: dict[str, float] = {}
        self._last_saved_at: dict[str, float] = {}

    def _mark_dirty(self, character_id: str, now: float) -> None:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("dirty-state timestamp must be finite and non-negative")
        self._dirty_since.setdefault(cid, timestamp)

    @classmethod
    def create(cls, directory: str | Path) -> "RustEmotionRuntime":
        try:
            extension = importlib.import_module("kira_emotional_engine")
        except ImportError as exc:
            raise RustEmotionRuntimeUnavailable(
                "Rust extension unavailable; production emotion cutover cannot proceed"
            ) from exc
        runtime_type = getattr(extension, "SelfAwarenessRuntime", None)
        if runtime_type is None:
            raise RustEmotionRuntimeUnavailable("extension lacks SelfAwarenessRuntime")
        required_runtime_methods = (
            "production_snapshot_and_save",
            "apply_event_and_save",
            "process_user_message_and_save",
            "process_model_signals_and_save",
            "observe_memory_and_save",
            "process_reply_and_save",
        )
        missing_methods = [
            name for name in required_runtime_methods
            if not callable(getattr(runtime_type, name, None))
        ]
        if missing_methods:
            raise RustEmotionRuntimeUnavailable(
                "installed kira_emotional_engine is ABI-incompatible; "
                "SelfAwarenessRuntime is missing required native API(s): "
                + ", ".join(missing_methods)
                + ". Rebuild the Rust extension and restart Kira."
            )
        panic_log = getattr(runtime_type, "install_native_panic_log", None)
        if callable(panic_log):
            try:
                panic_log(str(Path(directory) / "logs" / "crash_native.log"))
            except Exception:  # noqa: BLE001 - native crash diagnostics are best effort
                _log.exception("Could not install the Rust/PyO3 panic log hook")
        runtime = runtime_type()
        try:
            from ..runtime_logging import forward_rust_event
            runtime.set_runtime_log_sink(forward_rust_event)
        except Exception:
            _log.warning(
                "Rust telemetry sink could not be installed; the native emotion runtime remains authoritative",
                exc_info=True,
            )
        return cls(runtime, directory)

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
            raise RustEmotionRuntimeUnavailable("extension lacks configured EmotionalEngine")
        return engine_type.with_config(
            **build_runtime_kwargs(library, now, character_id)
        ).runtime_config_json()

    def open(
        self,
        character_id: str,
        display_name: str,
        baseline_traits: Mapping[str, float],
        now: float,
        library: object | None,
        runtime_state_path: str,
        legacy_mood_path: str,
        legacy_directory: str | Path,
        identity_version: int = 1,
    ) -> float:
        """Restore the latest valid Rust generation or import legacy files once."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        if isinstance(identity_version, bool) or not isinstance(identity_version, int) or not 1 <= identity_version <= 0xFFFFFFFF:
            raise ValueError("identity_version must be a positive 32-bit integer")
        profile_json = json.dumps({
            "id": cid,
            "display_name": str(display_name),
            "identity_version": identity_version,
            "baseline_traits": dict(baseline_traits),
        }, allow_nan=False, ensure_ascii=False)
        config_json = self._runtime_config_json(library, timestamp, cid)
        try:
            restored_at = self._runtime.open_character_json(
                profile_json,
                str(self.directory),
                str(legacy_directory),
                str(runtime_state_path),
                str(legacy_mood_path),
                timestamp,
                config_json,
            )
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                f"Rust could not open character {cid}; no Python emotion fallback is permitted"
            ) from error
        if (
            isinstance(restored_at, bool)
            or not isinstance(restored_at, (int, float))
            or not math.isfinite(float(restored_at))
            or not 0 <= float(restored_at) <= timestamp
        ):
            raise RustEmotionRuntimeUnavailable("native character open returned an invalid generation timestamp")
        return float(restored_at)

    def close(self, character_id: str, now: float) -> Path:
        """Flush one character through the Rust-owned shutdown lifecycle."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        try:
            saved_path = self._runtime.close_character(
                cid, str(self.directory), timestamp
            )
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                f"Rust could not flush character {cid} during shutdown"
            ) from error
        finally:
            # Release the GIL inside the native flush so the telemetry worker can finish its callback.
            try:
                self._runtime.flush_runtime_log_sink(1500)
            except Exception:
                _log.warning("Rust telemetry queue did not flush during character close", exc_info=True)
        if not isinstance(saved_path, str) or not saved_path:
            raise RustEmotionRuntimeUnavailable("native character close returned no persistence path")
        self._dirty_since.pop(cid, None)
        self._last_saved_at.pop(cid, None)
        return Path(saved_path)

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
                raise RustEmotionRuntimeUnavailable("native legacy file importer returned no aggregate")
        else:
            self._runtime.register_json(profile_json, timestamp, config_json, None)

    def unseen_model_signals(self, character_id: str, signals: Sequence[str]) -> list[str]:
        try:
            result = self._runtime.unseen_model_signals(
                self._id(character_id), list(signals),
            )
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust model-signal deduplication failed") from error
        if not isinstance(result, list) or any(not isinstance(item, str) for item in result):
            raise RustEmotionRuntimeUnavailable("Rust model-signal filter returned an invalid payload")
        return result

    def default_model_signal_weight(self) -> float:
        try:
            value = float(self._runtime.default_model_signal_weight())
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust model-signal policy is unavailable") from error
        if not math.isfinite(value) or not 0.0 <= value <= 1.0:
            raise RustEmotionRuntimeUnavailable("Rust model-signal policy returned an invalid weight")
        return value

    def classify_user_message(self, text: str) -> list[str]:
        try:
            result = self._runtime.classify_user_message(str(text or ""))
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust user-state classification failed") from error
        if not isinstance(result, list) or any(not isinstance(item, str) for item in result):
            raise RustEmotionRuntimeUnavailable("Rust user-state classifier returned an invalid payload")
        return result

    def classify_feedback(self, text: str) -> str | None:
        try:
            result = self._runtime.classify_feedback(str(text or ""))
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust feedback classification failed") from error
        if result is not None and not isinstance(result, str):
            raise RustEmotionRuntimeUnavailable("Rust feedback classifier returned an invalid payload")
        return result

    def interaction_memory_candidates(
        self, signals: Sequence[str],
    ) -> list[tuple[str, float]]:
        try:
            result = self._runtime.interaction_memory_candidates(list(signals))
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust interaction-memory policy failed") from error
        if (
            not isinstance(result, list)
            or any(not isinstance(item, (list, tuple)) or len(item) != 2
                   or not isinstance(item[0], str) or isinstance(item[1], bool)
                   or not isinstance(item[1], (int, float)) or not math.isfinite(float(item[1]))
                   for item in result)
        ):
            raise RustEmotionRuntimeUnavailable("Rust interaction-memory policy returned an invalid payload")
        return [(item[0], float(item[1])) for item in result]

    def reply_memory_impact(
        self, emotions: Sequence[str], intensity: float, text: str,
    ) -> float | None:
        try:
            result = self._runtime.reply_memory_impact(
                list(emotions), float(intensity), str(text or ""),
            )
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust reply-memory policy failed") from error
        if result is None:
            return None
        if isinstance(result, bool) or not isinstance(result, (int, float)) or not math.isfinite(float(result)):
            raise RustEmotionRuntimeUnavailable("Rust reply-memory policy returned an invalid impact")
        return float(result)

    def normalize_reply_emotions(
        self, emotions: Sequence[str], intensity: float,
    ) -> tuple[list[str], float]:
        try:
            result = self._runtime.normalize_reply_emotions(
                list(emotions), float(intensity),
            )
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust reply metadata normalization failed") from error
        if (
            not isinstance(result, (list, tuple)) or len(result) != 2
            or not isinstance(result[0], (list, tuple))
            or any(not isinstance(item, str) for item in result[0])
            or isinstance(result[1], bool) or not isinstance(result[1], (int, float))
            or not math.isfinite(float(result[1]))
        ):
            raise RustEmotionRuntimeUnavailable("Rust reply metadata normalizer returned an invalid payload")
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
            result = self._runtime.classify_reply_emotion(
                str(text or ""), emotions, dict(config),
            )
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust reply emotion classification failed") from error
        if result is None:
            return None
        if (
            not isinstance(result, (list, tuple)) or len(result) != 2
            or not isinstance(result[0], str) or isinstance(result[1], bool)
            or not isinstance(result[1], int)
        ):
            raise RustEmotionRuntimeUnavailable("Rust reply emotion classifier returned an invalid payload")
        return result[0], result[1]

    def observe_user_turn(self, character_id: str, signals: Sequence[str], model_signals: Sequence[str], weight: float, now: float) -> None:
        cid = self._id(character_id)
        self._runtime.observe_user_turn(
            cid, list(signals), list(model_signals), float(weight), float(now),
        )
        self._mark_dirty(cid, now)

    def apply_event(self, event: Mapping[str, Any]) -> bool:
        if not isinstance(event, Mapping):
            raise TypeError("event must be a mapping")
        payload = dict(event)
        cid = self._id(payload.get("character_id"))
        occurred_at = payload.get("occurred_at")
        if (
            isinstance(occurred_at, bool)
            or not isinstance(occurred_at, (int, float))
            or not math.isfinite(float(occurred_at))
            or float(occurred_at) < 0
        ):
            raise ValueError("event timestamp must be finite and non-negative")
        applied = bool(self._runtime.apply_event(payload))
        if applied:
            self._mark_dirty(cid, float(occurred_at))
        return applied

    def apply_event_and_save(
        self, event: Mapping[str, Any], now: float,
    ) -> dict[str, Any] | None:
        if not isinstance(event, Mapping):
            raise TypeError("event must be a mapping")
        payload = dict(event)
        cid = self._id(payload.get("character_id"))
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("event checkpoint timestamp must be finite and non-negative")
        try:
            encoded = self._runtime.apply_event_and_save(
                json.dumps(payload, allow_nan=False, ensure_ascii=False),
                str(self.directory),
                timestamp,
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust event transition and checkpoint failed"
            ) from error
        if not isinstance(result, dict) or not isinstance(result.get("applied"), bool):
            raise RustEmotionRuntimeUnavailable("Rust atomic event call returned an invalid response")
        if not result["applied"]:
            return None
        snapshot = result.get("snapshot")
        if not isinstance(snapshot, dict):
            raise RustEmotionRuntimeUnavailable("Rust atomic event call returned no production snapshot")
        self._dirty_since.pop(cid, None)
        self._last_saved_at[cid] = timestamp
        return self._normalize_production_snapshot(snapshot)

    def process_user_message(
        self, character_id: str, text: str, now: float, event_id: str,
    ) -> list[str]:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("user-message timestamp must be finite and non-negative")
        if not isinstance(text, str) or not isinstance(event_id, str) or not event_id:
            raise TypeError("user text and event_id must be non-empty strings")
        try:
            encoded = self._runtime.process_user_message_and_save(
                cid, text, event_id, str(self.directory), timestamp,
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust user-message, memory, feedback and checkpoint transaction failed"
            ) from error
        if not isinstance(result, dict):
            raise RustEmotionRuntimeUnavailable("Rust user-message transaction returned an invalid response")
        signals = result.get("signals")
        snapshot = result.get("snapshot")
        if (
            not isinstance(signals, list)
            or any(not isinstance(item, str) for item in signals)
            or not isinstance(snapshot, dict)
        ):
            raise RustEmotionRuntimeUnavailable("Rust user-message transaction returned invalid fields")
        self._dirty_since.pop(cid, None)
        self._last_saved_at[cid] = timestamp
        return signals

    def process_model_signals(
        self, character_id: str, signals: Sequence[str], now: float, event_id: str,
    ) -> list[str]:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("model-signal timestamp must be finite and non-negative")
        if not isinstance(event_id, str) or not event_id:
            raise TypeError("model-signal event_id must be a non-empty string")
        try:
            encoded = self._runtime.process_model_signals_and_save(
                cid, list(signals), event_id, str(self.directory), timestamp,
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust model-signal filtering, transition and checkpoint failed"
            ) from error
        if not isinstance(result, dict):
            raise RustEmotionRuntimeUnavailable("Rust model-signal transaction returned an invalid response")
        accepted = result.get("signals")
        snapshot = result.get("snapshot")
        applied = result.get("applied")
        if (
            not isinstance(accepted, list)
            or any(not isinstance(item, str) for item in accepted)
            or not isinstance(applied, bool)
            or (applied and not isinstance(snapshot, dict))
            or (not applied and snapshot is not None)
        ):
            raise RustEmotionRuntimeUnavailable("Rust model-signal transaction returned invalid fields")
        if applied:
            self._dirty_since.pop(cid, None)
            self._last_saved_at[cid] = timestamp
        return accepted

    def process_reply(
        self,
        character_id: str,
        emotions: Sequence[str],
        intensity: float,
        text: str,
        now: float,
        event_id: str,
    ) -> dict[str, Any]:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("reply timestamp must be finite and non-negative")
        if not isinstance(text, str) or not isinstance(event_id, str) or not event_id:
            raise TypeError("reply text and event_id must be non-empty strings")
        try:
            encoded = self._runtime.process_reply_and_save(
                cid, list(emotions), float(intensity), text, event_id,
                str(self.directory), timestamp,
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust reply emotion, relationship, memory and checkpoint transaction failed"
            ) from error
        if not isinstance(result, dict):
            raise RustEmotionRuntimeUnavailable("Rust reply transaction returned an invalid response")
        normalized = result.get("emotions")
        level = result.get("intensity")
        snapshot = result.get("snapshot")
        if (
            not isinstance(normalized, list)
            or any(not isinstance(item, str) for item in normalized)
            or isinstance(level, bool)
            or not isinstance(level, (int, float))
            or not math.isfinite(float(level))
            or not isinstance(snapshot, dict)
        ):
            raise RustEmotionRuntimeUnavailable("Rust reply transaction returned invalid fields")
        self._dirty_since.pop(cid, None)
        self._last_saved_at[cid] = timestamp
        return self._normalize_production_snapshot(snapshot)

    def observe_reply(self, character_id: str, emotions: Sequence[str], intensity: float, now: float) -> None:
        cid = self._id(character_id)
        self._runtime.observe_reply(cid, list(emotions), float(intensity), float(now))
        self._mark_dirty(cid, now)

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
            result = self._runtime.prepare_memory_event(
                self._id(character_id), str(kind), str(text or ""), float(impact),
                float(now), signal,
            )
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust emotional memory event preparation failed") from error
        if result is not None and not isinstance(result, dict):
            raise RustEmotionRuntimeUnavailable("Rust memory event preparation returned an invalid payload")
        return result

    def observe_memory(self, character_id: str, kind: str, text: str, impact: float,
                       now: float, signal: str | None = None) -> bool:
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("memory timestamp must be finite and non-negative")
        try:
            encoded = self._runtime.observe_memory_and_save(
                cid, str(kind), str(text or ""), float(impact), signal,
                f"memory:{uuid.uuid4().hex}", str(self.directory), timestamp,
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust memory preparation, transition and checkpoint failed"
            ) from error
        if not isinstance(result, dict) or not isinstance(result.get("applied"), bool):
            raise RustEmotionRuntimeUnavailable("Rust memory transaction returned an invalid response")
        if result["applied"]:
            snapshot = result.get("snapshot")
            if not isinstance(snapshot, dict):
                raise RustEmotionRuntimeUnavailable("Rust memory transaction returned no snapshot")
            self._dirty_since.pop(cid, None)
            self._last_saved_at[cid] = timestamp
            return True
        return False

    def snapshot(self, character_id: str, now: float) -> dict[str, Any]:
        view = self.view(character_id, now)
        state = json.loads(view.get("emotional_state_json", "{}"))
        if not isinstance(state, dict):
            raise RustEmotionRuntimeUnavailable("facade emotional-state projection is invalid")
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
        """Return the production DTO composed by the native Rust aggregate."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("snapshot timestamp must be finite and non-negative")
        try:
            result = self._runtime.production_snapshot(cid, timestamp, query)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust production snapshot projection failed"
            ) from error
        return self._normalize_production_snapshot(result)

    def production_snapshot_and_save(
        self, character_id: str, now: float, query: str | None = None,
    ) -> dict[str, Any]:
        """Project and durably save one exact aggregate generation in a native locked call."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("snapshot timestamp must be finite and non-negative")
        try:
            result = self._runtime.production_snapshot_and_save(
                cid, str(self.directory), timestamp, query
            )
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust production snapshot and checkpoint failed"
            ) from error
        self._dirty_since.pop(cid, None)
        self._last_saved_at[cid] = timestamp
        return self._normalize_production_snapshot(result)

    def production_snapshot_with_checkpoint(self, character_id: str, now: float, query: str | None = None) -> dict[str, Any]:
        """Project every requested frame, but checkpoint only pending mutations.

        Rendering reads must not force SQLite writes. Explicit mutations mark the
        character dirty; this method coalesces their checkpoint while shutdown
        remains a final durability boundary.
        """
        cid = self._id(character_id)
        timestamp = float(now)
        result = self.production_snapshot(cid, timestamp, query)
        if cid in self._dirty_since:
            self._request_save(cid, timestamp)
        return result

    @staticmethod
    def _normalize_production_snapshot(result: Any) -> dict[str, Any]:
        if not isinstance(result, dict):
            raise RustEmotionRuntimeUnavailable(
                "Rust production snapshot returned an invalid payload"
            )
        # Preserve the pre-migration Python tuple contract for these DTO collections.
        for key in ("secondary_emotions", "behaviors", "runtime_behaviors"):
            values = result.get(key)
            if isinstance(values, list):
                result[key] = [
                    tuple(item) if isinstance(item, list) and len(item) == 2 else item
                    for item in values
                ]
        return result

    def initiative_projection(self, character_id: str, now: float) -> dict[str, Any]:
        """Return the versioned native emotion projection consumed by Initiative."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("projection timestamp must be finite and non-negative")
        try:
            raw = self._runtime.initiative_projection_json(cid, timestamp)
            result = json.loads(raw)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust Initiative projection failed"
            ) from error
        if not isinstance(result, dict) or result.get("character_id") != cid:
            raise RustEmotionRuntimeUnavailable("Rust Initiative projection has invalid character scope")
        return result

    def capture_rollback_point(self, character_id: str, now: float) -> Path:
        """Ask the native Rust aggregate to persist its scoped rollback checkpoint."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("checkpoint timestamp must be finite and non-negative")
        path = self._runtime.capture_rollback_point(cid, str(self.directory), timestamp)
        if not isinstance(path, str) or not path:
            raise RustEmotionRuntimeUnavailable("native rollback checkpoint returned no path")
        return Path(path)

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
        self._mark_dirty(cid, now)

    def baseline_traits(self, character_id: str) -> dict[str, float]:
        """Read immutable Rust profile traits without advancing emotional runtime time."""
        cid = self._id(character_id)
        try:
            payload = self._runtime.baseline_traits(cid)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable("Rust baseline trait read failed") from error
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
            raise RustEmotionRuntimeUnavailable("Rust baseline traits returned an invalid payload")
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
                raise RustEmotionRuntimeUnavailable("aggregate snapshot body is invalid")
            snapshot = dict(snapshot)
            snapshot["runtime_config_json"] = config_json
            aggregate = dict(aggregate)
            aggregate["snapshot"] = snapshot
        self._runtime.restore_snapshot_json(
            cid, json.dumps(aggregate, allow_nan=False, ensure_ascii=False), timestamp
        )
        self._mark_dirty(cid, timestamp)


    def record_error_json(self, character_id: str, evidence_ids_json: str, now: int) -> int:
        cid = self._id(character_id)
        evidence_ids = json.loads(str(evidence_ids_json))
        if not isinstance(evidence_ids, list) or any(not isinstance(item, str) for item in evidence_ids):
            raise ValueError("evidence_ids_json must encode a list of strings")
        result = int(self._runtime.record_error_json(cid, json.dumps(evidence_ids), int(now)))
        self._mark_dirty(cid, float(now))
        return result

    def publish_reflection_json(self, character_id: str, payload: str, now: int) -> None:
        cid = self._id(character_id)
        hint = json.loads(str(payload))
        if not isinstance(hint, dict):
            raise ValueError("reflection payload must be an object")
        self._runtime.publish_reflection_json(
            cid, json.dumps(hint, allow_nan=False, ensure_ascii=False), int(now)
        )
        self._mark_dirty(cid, float(now))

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
        """Forward trusted confirmation data to the Rust-owned self-model policy."""
        cid = self._id(character_id)
        if not isinstance(capability, str) or not isinstance(evidence_id, str):
            raise TypeError("capability and evidence_id must be strings")
        if (
            isinstance(now, bool) or not isinstance(now, (int, float))
            or isinstance(confidence, bool) or not isinstance(confidence, (int, float))
        ):
            raise TypeError("now and confidence must be numeric")
        if limit is not None and not isinstance(limit, str):
            raise TypeError("limit must be a string or None")
        if not isinstance(correction, bool):
            raise TypeError("correction must be a boolean")
        try:
            encoded = self._runtime.record_user_confirmed_capability_json(
                cid, capability, evidence_id, float(now), float(confidence), limit, correction
            )
            result = json.loads(encoded)
        except Exception as error:
            raise RustEmotionRuntimeUnavailable(
                "Rust user-confirmed self-model evidence was rejected"
            ) from error
        if not isinstance(result, dict) or result.get("character_id") != cid:
            raise RustEmotionRuntimeUnavailable(
                "Rust user-confirmed evidence returned an invalid character-scoped result"
            )
        self._mark_dirty(cid, float(now))
        return result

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
        result = self._runtime.decide_behavior(
            cid, str(user_text or ""), dict(mood),
            str(mode_name or "chat"), str(initiative or "wait"),
        )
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
            raise RustEmotionRuntimeUnavailable("Rust behavior policy returned an invalid decision")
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
            raise RustEmotionRuntimeUnavailable(
                f"Rust {operation} returned invalid JSON"
            ) from error
        if not isinstance(records, list) or any(not isinstance(item, dict) for item in records):
            raise RustEmotionRuntimeUnavailable(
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
            raise RustEmotionRuntimeUnavailable("Rust emotional-memory read failed") from error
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
            raise RustEmotionRuntimeUnavailable("Rust emotional-memory recall failed") from error
        return self._decode_memory_records(payload, "emotional-memory recall")

    def view(self, character_id: str, now: float) -> dict[str, Any]:
        result = self._runtime.view(self._id(character_id), float(now))
        if not isinstance(result, dict):
            raise TypeError("facade view is not a JSON object")
        return result

    def _request_save(self, character_id: str, now: float) -> Path:
        """Coalesce automatic checkpoint requests while preserving explicit save semantics."""
        cid = self._id(character_id)
        timestamp = float(now)
        dirty_since = self._dirty_since.get(cid)
        last_saved = self._last_saved_at.get(cid)
        if (
            dirty_since is not None
            and last_saved is not None
            and 0.0 <= timestamp - last_saved < 1.0
            and 0.0 <= timestamp - dirty_since < 2.0
        ):
            return self.directory / f"{cid}.emotion.sqlite3"
        return self.save(cid, timestamp)

    def save(self, character_id: str, now: float) -> Path:
        """Force-persist the complete aggregate through the native Rust SQLite store."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        path = self._runtime.save_persisted_snapshot(
            cid, str(self.directory), timestamp
        )
        if not isinstance(path, str) or not path:
            raise RustEmotionRuntimeUnavailable("native persistence returned no SQLite store path")
        self._dirty_since.pop(cid, None)
        self._last_saved_at[cid] = timestamp
        return Path(path)

    def restore(self, character_id: str, now: float, library: object | None = None) -> float:
        """Restore the newest valid character-scoped SQLite generation through Rust."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("timestamp must be finite and non-negative")
        runtime_config_json = self._runtime_config_json(library, timestamp, cid)
        restored_at = self._runtime.restore_persisted_snapshot(
            cid, str(self.directory), timestamp, runtime_config_json
        )
        if (
            isinstance(restored_at, bool)
            or not isinstance(restored_at, (int, float))
            or not math.isfinite(float(restored_at))
            or float(restored_at) < 0
            or float(restored_at) > timestamp
        ):
            raise RustEmotionRuntimeUnavailable("native restore returned an invalid capture timestamp")
        return float(restored_at)

    def restore_rollback_point(self, character_id: str, now: float) -> float:
        """Restore the native Rust rollback checkpoint without Python state conversion."""
        cid = self._id(character_id)
        timestamp = float(now)
        if not math.isfinite(timestamp) or timestamp < 0:
            raise ValueError("rollback timestamp must be finite and non-negative")
        restored_at = self._runtime.restore_rollback_point(
            cid, str(self.directory), timestamp
        )
        if (
            isinstance(restored_at, bool)
            or not isinstance(restored_at, (int, float))
            or not math.isfinite(float(restored_at))
            or float(restored_at) < 0
            or float(restored_at) > timestamp
        ):
            raise RustEmotionRuntimeUnavailable("native rollback returned an invalid capture timestamp")
        return float(restored_at)
