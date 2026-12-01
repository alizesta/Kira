"""Per-character Rust runtime integration for the production mood lifecycle.

The native Rust aggregate owns emotional mutations, semantic reads, memories,
relationships, learning, persistence and character open/close. Python supplies
application inputs and retains only a platform-facing adapter.
"""
from __future__ import annotations

import json
import logging
import math
import threading
import time
import weakref
from pathlib import Path
from typing import Any

from ..config import DATA_DIR
from .rust_errors import RustEmotionRuntimeError
from .rust_emotion_runtime import RustEmotionRuntime

_log = logging.getLogger(__name__)


class RustEmotionIntegration:
    """Thin Python adapter for character-scoped Rust runtime instances."""

    def __init__(self, settings_path: str | Path | None = None) -> None:
        del settings_path
        self._lock = threading.RLock()
        self._character_locks: weakref.WeakValueDictionary[str, threading.RLock] = weakref.WeakValueDictionary()
        self._runtimes: dict[str, RustEmotionRuntime] = {}

    def _classification_facade(self, character_id: str) -> RustEmotionRuntime:
        """Resolve the character facade without inverting mood/integration lock order."""
        with self._lock_for(character_id):
            facade = self._runtimes.get(character_id)
        if facade is None and self is integration():
            # mood.character_scope() may register the facade and acquires the mood
            # transition lock. Never enter it while holding the integration lock.
            from .. import mood

            with mood.character_scope(character_id):
                pass
            with self._lock_for(character_id):
                facade = self._runtimes.get(character_id)
        if facade is None:
            raise RustEmotionRuntimeError(
                f"Rust emotion aggregate is not initialized for {character_id}"
            )
        return facade

    def classify_user_message(self, character_id: str, text: str) -> list[str]:
        facade = self._classification_facade(character_id)
        try:
            return facade.classify_user_message(text)
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust user-state classification failed for {character_id}"
            ) from error

    def classify_feedback(self, character_id: str, text: str) -> str | None:
        facade = self._classification_facade(character_id)
        try:
            return facade.classify_feedback(text)
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust feedback classification failed for {character_id}"
            ) from error

    def is_open(self, character_id: str) -> bool:
        with self._lock_for(character_id):
            return character_id in self._runtimes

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
        if self is integration() and not character_id in self._runtimes:
            from .. import mood

            with mood.character_scope(character_id):
                pass
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    "trusted self-model writes require active Rust authority; Python rollback mode is read-only"
                )
        with self._lock_for(character_id):
            facade = self._runtimes.get(character_id)
            if facade is None:
                raise RustEmotionRuntimeError("character-scoped Rust self-model facade is unavailable")
            try:
                result = facade.record_user_confirmed_capability(
                    character_id, capability, evidence_id, now,
                    confidence=confidence, limit=limit, correction=correction,
                )
                facade.save(character_id, now)
                return result
            except Exception as error:
                raise RustEmotionRuntimeError(
                    f"verified self-model evidence was rejected for {character_id}"
                ) from error

    def observe_self_model_turn(
        self,
        character_id: str,
        tools: Any,
        hint: Any,
        now: float,
    ) -> dict[str, Any]:
        """Record one finished turn through the character's Rust self-model facade."""
        from .rust_self_model_observer import observe_turn

        if self is integration() and not character_id in self._runtimes:
            from .. import mood

            with mood.character_scope(character_id):
                pass
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    "self-model observations require active Rust authority; Python rollback mode is read-only"
                )
        with self._lock_for(character_id):
            facade = self._runtimes.get(character_id)
            if facade is None:
                raise RustEmotionRuntimeError("authoritative Rust self-model facade is unavailable")
            report = observe_turn(facade, character_id, tools, hint, now)
            facade.save(character_id, now)
            return report

    def normalize_reply_emotions(
        self, character_id: str, emotions: list[str], intensity: float,
    ) -> tuple[list[str], float]:
        """Apply the canonical Rust reply-emotion allowlist and intensity bounds."""
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    f"Rust emotion authority is not active for character {character_id}"
                )
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError(
                    f"Rust emotion aggregate is unavailable for character {character_id}"
                )
            try:
                return aggregate.normalize_reply_emotions(emotions, intensity)
            except Exception as error:
                raise RustEmotionRuntimeError(
                    f"Rust reply metadata normalization failed for character {character_id}"
                ) from error

    def unseen_model_signals(self, character_id: str, signals: list[str]) -> list[str]:
        """Filter model proposals against the character's current Rust signal window."""
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    f"Rust emotion authority is not active for character {character_id}"
                )
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError("authoritative Rust emotion aggregate is unavailable")
            try:
                return aggregate.unseen_model_signals(character_id, signals)
            except Exception as error:
                raise RustEmotionRuntimeError("Rust model-signal deduplication failed") from error

    def default_model_signal_weight(self, character_id: str) -> float:
        """Read the model-signal evidence weight from the active Rust authority."""
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    f"Rust emotion authority is not active for character {character_id}"
                )
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError(
                    f"Rust emotion aggregate is unavailable for character {character_id}"
                )
            try:
                return aggregate.default_model_signal_weight()
            except Exception as error:
                raise RustEmotionRuntimeError("Rust model-signal policy is unavailable") from error

    def classify_reply_emotion(
        self, character_id: str, text: str, library: Any, config: dict[str, Any],
    ) -> tuple[str, int] | None:
        """Run reply keyword fallback in Rust; Python has no classifier fallback."""
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    f"Rust emotion authority is not active for character {character_id}"
                )
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError(
                    f"Rust emotion aggregate is unavailable for character {character_id}"
                )
            try:
                return aggregate.classify_reply_emotion(text, library, config)
            except Exception as error:
                raise RustEmotionRuntimeError(
                    f"Rust reply emotion classification failed for character {character_id}; refusing Python fallback"
                ) from error

    def decide_behavior(
        self, character_id: str, user_text: str, mood: dict[str, Any],
        mode_name: str = "chat", initiative: str = "wait",
    ) -> dict[str, Any]:
        """Run the registered character's deterministic delivery policy in Rust."""
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    f"Rust behavior authority is not active for character {character_id}"
                )
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError(
                    f"Rust behavior aggregate is unavailable for character {character_id}"
                )
            payload = dict(mood)
            supplied_scope = payload.get("character_id")
            if supplied_scope is not None and supplied_scope != character_id:
                raise RustEmotionRuntimeError("behavior input character scope mismatch")
            payload["character_id"] = character_id
            try:
                return aggregate.decide_behavior(
                    character_id, user_text, payload, mode_name, initiative
                )
            except Exception as error:
                raise RustEmotionRuntimeError(
                    f"Rust behavior decision failed for character {character_id}; refusing Python fallback"
                ) from error

    def authoritative_snapshot(
        self, character_id: str, now: float, query: str | None = None,
    ) -> dict[str, Any]:
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError("Rust production authority is not accepted for this character")
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError("accepted Rust authority aggregate is unavailable")
            try:
                # A semantic read advances time and may expire transient self-model state.
                # Persist that generation before returning it to the production caller.
                result = aggregate.production_snapshot(character_id, now, query)
                aggregate.save(character_id, now)
                return result
            except Exception as error:
                raise RustEmotionRuntimeError(
                    f"Rust authoritative read failed for {character_id}; refusing Python fallback"
                ) from error

    def baseline_traits(self, character_id: str) -> dict[str, float]:
        """Return the immutable baseline traits from this character's Rust aggregate."""
        cid = RustEmotionRuntime._id(character_id)
        with self._lock_for(cid):
            aggregate = self._runtimes.get(cid)
            if aggregate is None:
                raise RustEmotionRuntimeError(f"Rust aggregate is unavailable for character {cid}")
            try:
                return aggregate.baseline_traits(cid)
            except (TypeError, ValueError, KeyError) as error:
                raise RustEmotionRuntimeError(
                    f"Rust baseline traits are invalid for character {cid}"
                ) from error

    def _lock_for(self, character_id: str) -> threading.RLock:
        character_id = RustEmotionRuntime._id(character_id)
        with self._lock:
            lock = self._character_locks.get(character_id)
            if lock is None:
                lock = threading.RLock()
                self._character_locks[character_id] = lock
            return lock

    def open_character(self, character_id: str, source: Any) -> None:
        """Open or restore one character through the native Rust lifecycle API."""
        cid = RustEmotionRuntime._id(character_id)
        with self._lock_for(cid):
            if cid in self._runtimes:
                return
            if source is None:
                raise RustEmotionRuntimeError(f"legacy import source is unavailable for {cid}")
            runtime = RustEmotionRuntime.create(DATA_DIR / "emotion_runtime")
            try:
                runtime.open(
                    cid,
                    cid,
                    getattr(source, "base_traits", {}),
                    time.time(),
                    getattr(source, "library", None),
                    str(getattr(source, "path", "")),
                    str(getattr(source, "legacy_path", "")),
                    DATA_DIR / "rust_feedback_shadow",
                )
            except Exception as error:
                raise RustEmotionRuntimeError(
                    f"Rust character lifecycle could not open {cid}; refusing Python fallback"
                ) from error
            self._runtimes[cid] = runtime

    def close_character(self, character_id: str, now: float | None = None) -> None:
        """Flush and close one character through Rust before releasing its adapter."""
        cid = RustEmotionRuntime._id(character_id)
        with self._lock_for(cid):
            runtime = self._runtimes.get(cid)
            if runtime is None:
                return
            try:
                runtime.close(cid, time.time() if now is None else float(now))
            except Exception as error:
                raise RustEmotionRuntimeError(
                    f"Rust character lifecycle could not flush {cid}; runtime remains open"
                ) from error
            self._runtimes.pop(cid, None)

    def shutdown(self) -> None:
        """Flush every opened character before the application exits."""
        failures: list[tuple[str, Exception]] = []
        for character_id in tuple(self._runtimes):
            try:
                self.close_character(character_id)
            except Exception as error:
                failures.append((character_id, error))
                _log.exception("Could not flush Rust emotion runtime for %s", character_id)
        if failures:
            characters = ", ".join(character_id for character_id, _ in failures)
            raise RustEmotionRuntimeError(
                f"Rust emotion shutdown flush failed for: {characters}"
            ) from failures[0][1]

    def _discard_character_runtime(self, character_id: str, source: Any | None = None) -> None:
        """Discard only an unopened adapter; never discard an active Rust character."""
        with self._lock_for(character_id):
            if character_id not in self._runtimes:
                self._runtimes.pop(character_id, None)
            if source is not None:
                if hasattr(source, "memory_observer"):
                    source.memory_observer = None
                if hasattr(source, "memory_recall_observer"):
                    source.memory_recall_observer = None

    def _ensure_memory_facade(
        self, source: Any, now: float, character_id: str,
    ) -> RustEmotionRuntime:
        """Open or resolve the one native aggregate for this character."""
        cid = RustEmotionRuntime._id(character_id)
        with self._lock_for(cid):
            runtime = self._runtimes.get(cid)
            if runtime is not None:
                return runtime
            self.open_character(cid, source)
            runtime = self._runtimes.get(cid)
            if runtime is None:
                raise RustEmotionRuntimeError(f"Rust character runtime was not opened for {cid}")
            return runtime

    def observe_authoritative_memory(
        self, character_id: str, kind: str, text: str, impact: float,
        now: float, signal: str | None = None,
    ) -> None:
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError("Rust authority is not accepted for this character")
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError("authoritative memory aggregate is unavailable")
            aggregate.observe_memory(character_id, kind, text, impact, now, signal)

    def observe_authoritative_memories(
        self, character_id: str, text: str, signals: list[str], now: float,
    ) -> None:
        """Apply Rust-selected interaction-memory candidates; Python only persists the DTOs."""
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError("Rust authority is not active for interaction memories")
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError("authoritative memory aggregate is unavailable")
            candidates = aggregate.interaction_memory_candidates(signals)
            for signal, impact in candidates:
                aggregate.observe_memory(character_id, "interaction", text, impact, now, signal)

    def reply_memory_impact(
        self, character_id: str, emotions: list[str], intensity: float, text: str,
    ) -> float | None:
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError("Rust authority is not active for reply-memory decisions")
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError("authoritative memory aggregate is unavailable")
            return aggregate.reply_memory_impact(emotions, intensity, text)

    def apply_event(
        self, character_id: str, event: dict[str, Any], now: float,
    ) -> Any:
        """Apply one canonical event to the native character aggregate and persist it."""
        with self._lock_for(character_id):
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError("Rust authority is not active for canonical events")
            aggregate = self._runtimes.get(character_id)
            if aggregate is None:
                raise RustEmotionRuntimeError("Rust emotional aggregate is unavailable")
            if not aggregate.apply_event(event):
                return None
            aggregate.save(character_id, now)
            result = aggregate.production_snapshot(character_id, now)
            # The projection advances time and may expire transient state; persist
            # that post-projection generation as well as the canonical event.
            aggregate.save(character_id, now)
            return result



_INTEGRATION: RustEmotionIntegration | None = None
_INTEGRATION_LOCK = threading.Lock()


def integration() -> RustEmotionIntegration:
    global _INTEGRATION
    with _INTEGRATION_LOCK:
        if _INTEGRATION is None:
            _INTEGRATION = RustEmotionIntegration()
        return _INTEGRATION


