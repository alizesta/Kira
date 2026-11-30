"""Per-character Rust authority integration for the production mood lifecycle.

The native Rust aggregate owns emotional mutations, semantic reads, memories,
relationships, learning, durable persistence and restart recovery. Python supplies
application lifecycle inputs and retains only a thin platform-facing adapter.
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
                result = facade.record_user_confirmed_capability(
                    character_id, capability, evidence_id, now,
                    confidence=confidence, limit=limit, correction=correction,
                )
                if self._authority.is_enabled(character_id):
                    self._authority_mutations[character_id] = self._authority_mutations.get(character_id, 0) + 1
                return result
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
                return aggregate.baseline_traits(cid)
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

    def _persistence_facade(self, character_id: str) -> RustSelfAwarenessShadow:
        """Resolve a Rust-backed file adapter; marker operations do not require a registered character."""
        cid = RustAuthorityGate._validate_id(character_id)
        with self._lock_for(cid):
            facade = self._feedback_shadows.get(cid)
        if facade is not None:
            return facade
        return RustSelfAwarenessShadow.create(DATA_DIR / "rust_feedback_shadow")

    def has_active_authority_marker(self, character_id: str) -> bool:
        cid = RustAuthorityGate._validate_id(character_id)
        try:
            return self._persistence_facade(cid).has_authority_active_marker(cid)
        except Exception as error:
            raise RustAuthorityError(
                f"Rust authority marker could not be inspected for {cid}"
            ) from error

    def is_authority_rollback_disabled(self, character_id: str) -> bool:
        cid = RustAuthorityGate._validate_id(character_id)
        try:
            return self._persistence_facade(cid).is_authority_rollback_disabled(cid)
        except Exception as error:
            raise RustAuthorityError(
                f"Rust authority rollback marker failed validation for {cid}"
            ) from error

    def _write_authority_rollback_disabled_marker(
        self, character_id: str, disabled_at: float,
    ) -> None:
        cid = RustAuthorityGate._validate_id(character_id)
        try:
            self._persistence_facade(cid).write_authority_rollback_disabled_marker(
                cid, float(disabled_at)
            )
        except Exception as error:
            raise RustAuthorityError(
                f"could not persist explicit rollback marker for {cid}"
            ) from error

    def _clear_authority_rollback_disabled_marker(self, character_id: str) -> None:
        cid = RustAuthorityGate._validate_id(character_id)
        try:
            self._persistence_facade(cid).clear_authority_rollback_disabled_marker(cid)
        except Exception as error:
            raise RustAuthorityError(
                f"could not durably clear explicit rollback marker for {cid}"
            ) from error

    def _mark_authority_active(
        self,
        character_id: str,
        captured_at: float,
        *,
        owner_approved_unverified: bool = False,
    ) -> None:
        cid = RustAuthorityGate._validate_id(character_id)
        try:
            self._persistence_facade(cid).write_authority_active_marker(
                cid, float(captured_at), owner_approved_unverified
            )
        except Exception as error:
            raise RustAuthorityError(
                f"durable Rust authority marker could not be written for {cid}"
            ) from error

    def _clear_authority_active_marker(self, character_id: str) -> None:
        cid = RustAuthorityGate._validate_id(character_id)
        try:
            self._persistence_facade(cid).clear_authority_active_marker(cid)
        except Exception as error:
            raise RustAuthorityError(
                f"could not durably clear interrupted-authority marker for {cid}"
            ) from error

    def recover_interrupted_authority(
        self, character_id: str, runtime: Any | None = None,
    ) -> bool:
        """Restore the latest acknowledged Rust generation without Python file I/O."""
        del runtime  # Compatibility parameter; Rust recovery never reconstructs Python emotion state.
        cid = RustAuthorityGate._validate_id(character_id)
        with self._lock_for(cid):
            if not self.has_active_authority_marker(cid):
                return False
            self._authority.set_enabled(cid, False)
            self._authority_mutations.pop(cid, None)

            recovery_time = time.time()
            recovery_shadow = RustSelfAwarenessShadow.create(
                DATA_DIR / "rust_feedback_shadow"
            )
            try:
                from .library import Library

                recovered = recovery_shadow.recover_interrupted_authority(
                    cid, recovery_time, library=Library.load()
                )
                if recovered is None:
                    raise RustAuthorityError("active authority marker disappeared during recovery")
                _, owner_approved = recovered
                restored = json.loads(
                    recovery_shadow.snapshot_json(cid, recovery_time)
                )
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
