"""Per-character Rust authority integration for the production mood lifecycle.

The native Rust aggregate owns emotional mutations, semantic reads, memories,
relationships, learning and restart recovery. Python supplies raw legacy files once
and persists validated aggregate envelopes; no Python emotion runtime remains.
"""
from __future__ import annotations

import json
import logging
import math
import threading
import time
import weakref
from pathlib import Path
from typing import Any, Callable

from ..config import DATA_DIR
from .rust_authority import RustAuthorityError, RustAuthorityGate
from .rust_self_awareness_shadow import RustSelfAwarenessShadow

_log = logging.getLogger(__name__)


class RustMoodShadowIntegration:
    """Owns each character's Rust aggregate, migration checkpoint and authority lifecycle."""

    def __init__(self, settings_path: str | Path | None = None) -> None:
        del settings_path
        self._lock = threading.RLock()
        self._character_locks: weakref.WeakValueDictionary[str, threading.RLock] = weakref.WeakValueDictionary()
        self._feedback_shadows: dict[str, RustSelfAwarenessShadow] = {}
        self._authority = RustAuthorityGate()
        self._authority_mutations: dict[str, int] = {}

    def _classification_facade(self, character_id: str) -> RustSelfAwarenessShadow:
        """Resolve the character facade without inverting mood/integration lock order."""
        with self._lock_for(character_id):
            facade = self._feedback_shadows.get(character_id)
        if facade is None and self is integration():
            # mood.character_scope() may register the facade and acquires the mood
            # transition lock. Never enter it while holding the integration lock.
            from .. import mood

            with mood.character_scope(character_id):
                pass
            with self._lock_for(character_id):
                facade = self._feedback_shadows.get(character_id)
        if facade is None:
            raise RustAuthorityError(
                f"Rust emotion aggregate is not initialized for {character_id}"
            )
        return facade

    def classify_user_message(self, character_id: str, text: str) -> list[str]:
        facade = self._classification_facade(character_id)
        try:
            return facade.classify_user_message(text)
        except Exception as error:
            raise RustAuthorityError(
                f"Rust user-state classification failed for {character_id}"
            ) from error

    def classify_feedback(self, character_id: str, text: str) -> str | None:
        facade = self._classification_facade(character_id)
        try:
            return facade.classify_feedback(text)
        except Exception as error:
            raise RustAuthorityError(
                f"Rust feedback classification failed for {character_id}"
            ) from error

    def is_authoritative(self, character_id: str) -> bool:
        with self._lock_for(character_id):
            return self._authority.is_enabled(character_id)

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
        """Serialize an explicit trusted user-confirmation event into this character's facade."""
        if self is integration() and not self._authority.is_enabled(character_id):
            from .. import mood

            with mood.character_scope(character_id):
                pass
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError(
                    "trusted self-model writes require active Rust authority; Python rollback mode is read-only"
                )
        with self._lock_for(character_id):
            facade = self._feedback_shadows.get(character_id)
            if facade is None:
                raise RustAuthorityError("character-scoped Rust self-model facade is unavailable")
            try:
                if self._authority.is_enabled(character_id):
                    self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
                return facade.record_user_confirmed_capability(
                    character_id, capability, evidence_id, now,
                    confidence=confidence, limit=limit, correction=correction,
                )
            except Exception as error:
                raise RustAuthorityError(
                    f"verified self-model evidence was rejected for {character_id}"
                ) from error

    def observe_self_model_turn(
        self,
        character_id: str,
        tools: Any,
        hint: Any,
        now: float,
    ) -> dict[str, Any] | None:
        """Record one finished turn through the character's Rust self-model facade."""
        from .rust_self_model_observer import observe_turn

        if self is integration() and not self._authority.is_enabled(character_id):
            from .. import mood

            with mood.character_scope(character_id):
                pass
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError(
                    "self-model observations require active Rust authority; Python rollback mode is read-only"
                )
        with self._lock_for(character_id):
            facade = self._feedback_shadows.get(character_id)
            if facade is None:
                if self._authority.is_enabled(character_id):
                    raise RustAuthorityError("authoritative Rust self-model facade is unavailable")
                return None
            if self._authority.is_enabled(character_id):
                self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
            return observe_turn(facade, character_id, tools, hint, now)

    def normalize_reply_emotions(
        self, character_id: str, emotions: list[str], intensity: float,
    ) -> tuple[list[str], float]:
        """Apply the canonical Rust reply-emotion allowlist and intensity bounds."""
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError(
                    f"Rust emotion authority is not active for character {character_id}"
                )
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError(
                    f"Rust emotion aggregate is unavailable for character {character_id}"
                )
            try:
                return aggregate.normalize_reply_emotions(emotions, intensity)
            except Exception as error:
                raise RustAuthorityError(
                    f"Rust reply metadata normalization failed for character {character_id}"
                ) from error

    def unseen_model_signals(self, character_id: str, signals: list[str]) -> list[str]:
        """Filter model proposals against the character's current Rust signal window."""
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError(
                    f"Rust emotion authority is not active for character {character_id}"
                )
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("authoritative Rust emotion aggregate is unavailable")
            try:
                return aggregate.unseen_model_signals(character_id, signals)
            except Exception as error:
                raise RustAuthorityError("Rust model-signal deduplication failed") from error

    def default_model_signal_weight(self, character_id: str) -> float:
        """Read the model-signal evidence weight from the active Rust authority."""
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError(
                    f"Rust emotion authority is not active for character {character_id}"
                )
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError(
                    f"Rust emotion aggregate is unavailable for character {character_id}"
                )
            try:
                return aggregate.default_model_signal_weight()
            except Exception as error:
                raise RustAuthorityError("Rust model-signal policy is unavailable") from error

    def classify_reply_emotion(
        self, character_id: str, text: str, library: Any, config: dict[str, Any],
    ) -> tuple[str, int] | None:
        """Run reply keyword fallback in Rust; Python has no classifier fallback."""
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError(
                    f"Rust emotion authority is not active for character {character_id}"
                )
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError(
                    f"Rust emotion aggregate is unavailable for character {character_id}"
                )
            try:
                return aggregate.classify_reply_emotion(text, library, config)
            except Exception as error:
                raise RustAuthorityError(
                    f"Rust reply emotion classification failed for character {character_id}; refusing Python fallback"
                ) from error

    def decide_behavior(
        self, character_id: str, user_text: str, mood: dict[str, Any],
        mode_name: str = "chat", initiative: str = "wait",
    ) -> dict[str, Any]:
        """Run the registered character's deterministic delivery policy in Rust."""
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError(
                    f"Rust behavior authority is not active for character {character_id}"
                )
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError(
                    f"Rust behavior aggregate is unavailable for character {character_id}"
                )
            payload = dict(mood)
            supplied_scope = payload.get("character_id")
            if supplied_scope is not None and supplied_scope != character_id:
                raise RustAuthorityError("behavior input character scope mismatch")
            payload["character_id"] = character_id
            try:
                return aggregate.decide_behavior(
                    character_id, user_text, payload, mode_name, initiative
                )
            except Exception as error:
                raise RustAuthorityError(
                    f"Rust behavior decision failed for character {character_id}; refusing Python fallback"
                ) from error

    def authoritative_snapshot(
        self, character_id: str, now: float, query: str | None = None,
    ) -> dict[str, Any]:
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("Rust production authority is not accepted for this character")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("accepted Rust authority aggregate is unavailable")
            try:
                # A semantic read advances time and may expire transient self-model state.
                # Persist that generation before returning it to the production caller.
                self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
                result = aggregate.production_snapshot(character_id, now, query)
                aggregate.save(character_id, now)
                return result
            except Exception as error:
                raise RustAuthorityError(
                    f"Rust authoritative read failed for {character_id}; refusing Python fallback"
                ) from error

    def baseline_traits(self, character_id: str) -> dict[str, float]:
        """Return the immutable baseline traits from this character's Rust aggregate."""
        cid = RustAuthorityGate._validate_id(character_id)
        with self._lock_for(cid):
            aggregate = self._feedback_shadows.get(cid)
            if aggregate is None:
                raise RustAuthorityError(f"Rust aggregate is unavailable for character {cid}")
            try:
                payload = json.loads(aggregate.snapshot_json(cid, time.time()))
                snapshot = payload.get("snapshot", {})
                profile = snapshot.get("profile", {}) if isinstance(snapshot, dict) else {}
                traits = profile.get("baseline_traits") if isinstance(profile, dict) else None
                if not isinstance(traits, dict):
                    raise ValueError("baseline trait map is missing")
                return {str(name): float(value) for name, value in traits.items()}
            except (TypeError, ValueError, KeyError) as error:
                raise RustAuthorityError(
                    f"Rust baseline traits are invalid for character {cid}"
                ) from error

    def set_authority_enabled(
        self,
        character_id: str,
        enabled: bool,
        acceptance: dict[str, bool] | None = None,
        runtime: Any | None = None,
        *,
        owner_approved_unverified: bool = False,
        clear_rollback_disable: bool = False,
    ) -> None:
        if enabled is not True:
            raise RustAuthorityError("Rust is the only supported emotion authority; disabling it is prohibited")
        if owner_approved_unverified is not True:
            raise RustAuthorityError("verified activation is blocked until runtime acceptance is authorized")
        if not isinstance(clear_rollback_disable, bool):
            raise TypeError("clear_rollback_disable must be a boolean")
        if self.is_authority_rollback_disabled(character_id) and not clear_rollback_disable:
            raise RustAuthorityError(
                "this character was explicitly rolled back; manual re-enable must clear the rollback marker"
            )
        if runtime is None:
            raise RustAuthorityError("native legacy import requires a read-only character file source")
        if enabled:
            with self._lock_for(character_id):
                if self._authority.is_enabled(character_id):
                    if clear_rollback_disable:
                        self._clear_authority_rollback_disabled_marker(character_id)
                    return
        with self._lock_for(character_id):
            if self._authority.is_enabled(character_id):
                return
            try:
                aggregate = self._feedback_shadows.get(character_id)
                if aggregate is None:
                    aggregate = self._ensure_memory_facade(runtime, time.time(), character_id)
                    self._feedback_shadows[character_id] = aggregate
                now = time.time()
                aggregate.capture_rollback_point(character_id, now=now)
                aggregate.save(character_id, now)
                self._mark_authority_active(
                    character_id, now,
                    owner_approved_unverified=True,
                )
                self._authority.set_enabled(
                    character_id, True, acceptance,
                    owner_approved_unverified=True,
                )
            except Exception:
                try:
                    self._clear_authority_active_marker(character_id)
                except Exception:
                    _log.exception("Unable to clear failed Rust authority marker for %s", character_id)
                self._discard_character_shadows(character_id, runtime)
                raise

            if clear_rollback_disable:
                self._clear_authority_rollback_disabled_marker(character_id)
            if hasattr(runtime, "memory_observer"):
                runtime.memory_observer = None
            if hasattr(runtime, "memory_recall_observer"):
                runtime.memory_recall_observer = None
            self._authority_mutations[character_id] = 0

    def rollback_authoritative_character(
        self, character_id: str, runtime: Any | None = None, now: float | None = None,
    ) -> dict[str, Any]:
        """Reject rollback to the retired Python emotion authority."""
        raise RustAuthorityError(
            f"Python emotion rollback is disabled for {character_id}; Rust remains the sole authority"
        )

    def _authority_marker_path(self, character_id: str) -> Path:
        return DATA_DIR / "rust_feedback_shadow" / f"{character_id}.authority.active.json"

    def has_active_authority_marker(self, character_id: str) -> bool:
        """Return whether this character has a durable interrupted-authority marker."""
        cid = RustAuthorityGate._validate_id(character_id)
        with self._lock_for(cid):
            return self._authority_marker_path(cid).is_file()

    def _authority_disabled_path(self, character_id: str) -> Path:
        return DATA_DIR / "rust_feedback_shadow" / f"{character_id}.authority.disabled.json"

    def is_authority_rollback_disabled(self, character_id: str) -> bool:
        cid = RustAuthorityGate._validate_id(character_id)
        path = self._authority_disabled_path(cid)
        if not path.exists():
            return False
        try:
            payload = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError, RecursionError) as error:
            raise RustAuthorityError(
                f"Rust authority rollback marker is unreadable for {cid}; refusing automatic reactivation"
            ) from error
        if (
            not isinstance(payload, dict)
            or set(payload) != {"schema_version", "character_id", "disabled_at"}
            or payload.get("schema_version") != 1
            or payload.get("character_id") != cid
            or isinstance(payload.get("disabled_at"), bool)
            or not isinstance(payload.get("disabled_at"), (int, float))
            or not math.isfinite(float(payload["disabled_at"]))
            or float(payload["disabled_at"]) < 0
        ):
            raise RustAuthorityError(
                f"Rust authority rollback marker failed validation for {cid}"
            )
        return True

    def _write_authority_rollback_disabled_marker(self, character_id: str, disabled_at: float) -> None:
        cid = RustAuthorityGate._validate_id(character_id)
        marker = {"schema_version": 1, "character_id": cid, "disabled_at": float(disabled_at)}
        path = self._authority_disabled_path(cid)
        RustSelfAwarenessShadow._atomic_write(
            path,
            json.dumps(marker, allow_nan=False, ensure_ascii=False, separators=(",", ":")),
        )
        try:
            saved = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError, RecursionError) as error:
            raise RustAuthorityError("Rust authority rollback marker read-back failed") from error
        if saved != marker:
            raise RustAuthorityError("Rust authority rollback marker did not match its write")

    def _clear_authority_rollback_disabled_marker(self, character_id: str) -> None:
        try:
            RustSelfAwarenessShadow._durable_unlink(
                self._authority_disabled_path(character_id)
            )
        except Exception as error:
            raise RustAuthorityError(
                f"could not durably clear explicit rollback marker for {character_id}"
            ) from error

    def _mark_authority_active(
        self,
        character_id: str,
        captured_at: float,
        *,
        owner_approved_unverified: bool = False,
    ) -> None:
        marker = {
            "schema_version": 2,
            "character_id": character_id,
            "captured_at": float(captured_at),
            "rollback_journal": f"{character_id}.authority.rollback.json",
            "owner_approved_unverified": bool(owner_approved_unverified),
        }
        path = self._authority_marker_path(character_id)
        encoded = json.dumps(marker, allow_nan=False, ensure_ascii=False, separators=(",", ":"))
        RustSelfAwarenessShadow._atomic_write(path, encoded)
        try:
            saved = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError) as error:
            raise RustAuthorityError("durable Rust authority marker read-back failed") from error
        if saved != marker:
            raise RustAuthorityError("durable Rust authority marker did not match its write")

    def _clear_authority_active_marker(self, character_id: str) -> None:
        path = self._authority_marker_path(character_id)
        try:
            RustSelfAwarenessShadow._durable_unlink(path)
        except Exception as error:
            raise RustAuthorityError(
                f"could not durably clear interrupted-authority marker for {character_id}"
            ) from error

    def recover_interrupted_authority(self, character_id: str, runtime: Any | None = None) -> bool:
        """Restore the latest acknowledged Rust generation without Python projection."""
        del runtime  # Compatibility parameter; Rust recovery must not construct Python emotion state.
        cid = RustAuthorityGate._validate_id(character_id)
        marker_path = self._authority_marker_path(cid)
        with self._lock_for(cid):
            if not marker_path.exists():
                return False
            self._authority.set_enabled(cid, False)
            self._authority_mutations.pop(cid, None)
            try:
                marker = json.loads(marker_path.read_text(encoding="utf-8"))
            except (OSError, ValueError, TypeError, RecursionError) as error:
                raise RustAuthorityError(
                    f"interrupted-authority marker is unreadable for {cid}; refusing startup"
                ) from error

            legacy_marker = {"schema_version", "character_id", "captured_at", "rollback_journal"}
            owner_marker = legacy_marker | {"owner_approved_unverified"}
            schema = marker.get("schema_version") if isinstance(marker, dict) else None
            valid_marker = (
                isinstance(marker, dict)
                and (
                    (schema == 1 and set(marker) == legacy_marker)
                    or (
                        schema == 2 and set(marker) == owner_marker
                        and isinstance(marker.get("owner_approved_unverified"), bool)
                    )
                )
                and marker.get("character_id") == cid
                and marker.get("rollback_journal") == f"{cid}.authority.rollback.json"
            )
            raw_time = marker.get("captured_at") if isinstance(marker, dict) else None
            if not valid_marker or isinstance(raw_time, bool) or not isinstance(raw_time, (int, float)):
                raise RustAuthorityError(f"interrupted-authority marker failed validation for {cid}")
            captured_at = float(raw_time)
            recovery_time = time.time()
            if not math.isfinite(captured_at) or captured_at < 0 or captured_at > recovery_time:
                raise RustAuthorityError(f"interrupted-authority marker timestamp is invalid for {cid}")

            sidecar = DATA_DIR / "rust_feedback_shadow" / f"{cid}.self_awareness.shadow.json"
            candidates = (
                RustSelfAwarenessShadow._read_valid_envelope(sidecar, cid),
                RustSelfAwarenessShadow._read_valid_envelope(
                    sidecar.with_name(sidecar.name + ".bak"), cid,
                ),
            )
            valid_candidates = [
                item for item in candidates
                if isinstance(item, dict)
                and set(item) == {"schema_version", "character_id", "captured_at", "aggregate"}
                and item.get("schema_version") == RustSelfAwarenessShadow.ENVELOPE_SCHEMA
                and isinstance(item.get("aggregate"), dict)
                and captured_at <= float(item["captured_at"]) <= recovery_time
            ]
            envelope = max(valid_candidates, key=lambda item: float(item["captured_at"])) if valid_candidates else None
            if envelope is None:
                raise RustAuthorityError(
                    f"latest durable Rust aggregate is missing, stale or invalid for {cid}; refusing Python fallback"
                )

            aggregate = envelope["aggregate"]
            snapshot = aggregate.get("snapshot")
            profile = snapshot.get("profile") if isinstance(snapshot, dict) else None
            if (
                aggregate.get("schema_version") != 4
                or aggregate.get("character_id") != cid
                or not isinstance(snapshot, dict)
                or snapshot.get("schema_version") != 3
                or snapshot.get("character_id") != cid
                or not isinstance(profile, dict)
                or profile.get("id") != cid
                or not isinstance(profile.get("baseline_traits"), dict)
                or not isinstance(profile.get("display_name"), str)
            ):
                raise RustAuthorityError(f"durable Rust aggregate profile is invalid for {cid}")

            try:
                recovery_shadow = RustSelfAwarenessShadow.create(sidecar.parent)
                recovery_shadow.register(
                    cid,
                    profile["display_name"],
                    profile["baseline_traits"],
                    recovery_time,
                    identity_version=profile.get("identity_version", 1),
                )
                from .library import Library

                recovery_shadow.restore_snapshot_json(
                    cid,
                    json.dumps(aggregate, allow_nan=False, ensure_ascii=False),
                    recovery_time,
                    library=Library.load(),
                )
                restored = json.loads(recovery_shadow.snapshot_json(cid, recovery_time))
                if (
                    not isinstance(restored, dict)
                    or restored.get("schema_version") != 4
                    or restored.get("character_id") != cid
                ):
                    raise RustAuthorityError("native aggregate read-back failed")
            except Exception as error:
                raise RustAuthorityError(
                    f"latest durable Rust aggregate could not be restored for {cid}; refusing Python fallback"
                ) from error

            self._discard_character_shadows(cid)
            owner_approved = schema == 2 and marker.get("owner_approved_unverified") is True
            if owner_approved and not self.is_authority_rollback_disabled(cid):
                self._feedback_shadows[cid] = recovery_shadow
                self._authority.set_enabled(cid, True, owner_approved_unverified=True)
                self._authority_mutations[cid] = 0
                _log.warning("Resumed Rust authority for %s directly from its durable aggregate", cid)
                return True

            self._clear_authority_active_marker(cid)
            _log.warning("Recovered Rust aggregate for %s; authority remains disabled", cid)
            return True

    @staticmethod
    def authority_required_gates() -> tuple[str, ...]:
        return RustAuthorityGate.required_gates()

    def _lock_for(self, character_id: str) -> threading.RLock:
        character_id = RustAuthorityGate._validate_id(character_id)
        with self._lock:
            lock = self._character_locks.get(character_id)
            if lock is None:
                lock = threading.RLock()
                self._character_locks[character_id] = lock
            return lock

    def _discard_character_shadows(self, character_id: str, runtime: Any | None = None) -> None:
        """Discard only an unaccepted per-character aggregate and legacy source callbacks."""
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                self._feedback_shadows.pop(character_id, None)
            if runtime is not None:
                if hasattr(runtime, "memory_observer"):
                    runtime.memory_observer = None
                if hasattr(runtime, "memory_recall_observer"):
                    runtime.memory_recall_observer = None

    def set_enabled(self, character_id: str, enabled: bool) -> None:
        """The legacy diagnostic rollout no longer controls production emotion state."""
        if enabled:
            raise RustAuthorityError("diagnostic emotion shadows have been retired")

    def _ensure_memory_facade(
        self, runtime: Any, now: float, character_id: str,
    ) -> RustSelfAwarenessShadow:
        """Create or restore the one native aggregate for this character."""
        with self._lock_for(character_id):
            shadow = self._feedback_shadows.get(character_id)
            if shadow is not None:
                return shadow
            runtime_lock = getattr(runtime, "_lock", None)
            if runtime_lock is None:
                raise RustAuthorityError("legacy file source has no synchronization lock")
            directory = DATA_DIR / "rust_feedback_shadow"
            shadow = RustSelfAwarenessShadow.create(directory)
            sidecar = directory / f"{character_id}.self_awareness.shadow.json"
            backup = sidecar.with_name(sidecar.name + ".bak")
            has_durable_state = sidecar.exists() or backup.exists()
            legacy_file_paths = None
            if not has_durable_state:
                runtime_path = getattr(runtime, "path", None)
                legacy_path = getattr(runtime, "legacy_path", None)
                if runtime_path is None or legacy_path is None:
                    raise RustAuthorityError("legacy file adapter is missing migration paths")
                with runtime_lock:
                    legacy_file_paths = (str(runtime_path), str(legacy_path))
            shadow.register(
                character_id,
                character_id,
                getattr(runtime, "base_traits", {}),
                now,
                getattr(runtime, "library", None),
                legacy_file_paths=legacy_file_paths,
            )
            if has_durable_state:
                shadow.restore(character_id, now, getattr(runtime, "library", None))
            shadow.save(character_id, now)
            self._feedback_shadows[character_id] = shadow
            return shadow

    def observe_authoritative_memory(
        self, character_id: str, kind: str, text: str, impact: float,
        now: float, signal: str | None = None,
    ) -> None:
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("Rust authority is not accepted for this character")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("authoritative memory aggregate is unavailable")
            applied = aggregate.observe_memory(character_id, kind, text, impact, now, signal)
            if applied:
                self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1

    def observe_authoritative_memories(
        self, character_id: str, text: str, signals: list[str], now: float,
    ) -> None:
        """Apply Rust-selected interaction-memory candidates; Python only persists the DTOs."""
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("Rust authority is not active for interaction memories")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("authoritative memory aggregate is unavailable")
            candidates = aggregate.interaction_memory_candidates(signals)
            for signal, impact in candidates:
                applied = aggregate.observe_memory(character_id, "interaction", text, impact, now, signal)
                if applied:
                    self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1

    def reply_memory_impact(
        self, character_id: str, emotions: list[str], intensity: float, text: str,
    ) -> float | None:
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("Rust authority is not active for reply-memory decisions")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("authoritative memory aggregate is unavailable")
            return aggregate.reply_memory_impact(emotions, intensity, text)

    def verify_feedback_event(
        self, character_id: str, runtime: Any, emotion_shadow: Any,
        event: dict[str, Any], now: float, python_operation: Callable[[], Any],
    ) -> Any:
        """Apply feedback exactly once to the Rust aggregate; Python callbacks are never invoked."""
        del runtime, emotion_shadow, python_operation
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("Rust authority is not active for feedback")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("Rust learning aggregate is unavailable")
            if not aggregate.apply_event(event):
                return None
            self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
            aggregate.save(character_id, now)
            return aggregate.production_snapshot(character_id, now)

    def verify_event(
        self, character_id: str, shadow: Any, event: dict[str, Any],
        now: float, python_operation: Callable[[], Any], *, compare_events: bool = True,
    ) -> Any:
        """Apply one canonical event to Rust only; never call or fall back to Python."""
        del shadow, python_operation, compare_events
        with self._lock_for(character_id):
            if not self._authority.is_enabled(character_id):
                raise RustAuthorityError("Rust authority is not active for canonical events")
            aggregate = self._feedback_shadows.get(character_id)
            if aggregate is None:
                raise RustAuthorityError("Rust emotional aggregate is unavailable")
            if not aggregate.apply_event(event):
                return None
            self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
            aggregate.save(character_id, now)
            return aggregate.production_snapshot(character_id, now)


_INTEGRATION: RustMoodShadowIntegration | None = None
_INTEGRATION_LOCK = threading.Lock()


def integration() -> RustMoodShadowIntegration:
    global _INTEGRATION
    with _INTEGRATION_LOCK:
        if _INTEGRATION is None:
            _INTEGRATION = RustMoodShadowIntegration()
        return _INTEGRATION


def set_rust_rollout_enabled(character_id: str, enabled: bool) -> None:
    """Reject attempts to re-enable the retired diagnostic shadow; Rust is authoritative."""
    integration().set_enabled(character_id, enabled)
