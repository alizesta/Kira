"""Per-character Rust runtime integration for the production mood lifecycle.

The native Rust aggregate owns emotional mutations, semantic reads, memories,
relationships, learning, persistence and character open/close. Python supplies
application inputs and retains only a platform-facing adapter.
"""
from __future__ import annotations

import logging
import time
import threading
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
        # This lock protects registry metadata only; it is never held across a native call.
        # Per-character state synchronization lives in the Rust facade.
        self._registry_lock = threading.Lock()
        self._opening: dict[str, threading.Event] = {}
        self._runtimes: dict[str, RustEmotionRuntime] = {}
        # Baseline traits are immutable for an opened character; avoid a PyO3
        # mutex crossing on every animation/render tick.
        self._baseline_traits: dict[str, dict[str, float]] = {}

    def _classification_facade(self, character_id: str) -> RustEmotionRuntime:
        """Resolve the already-open character facade without Python-side state locks."""
        facade = self._runtimes.get(character_id)
        if facade is None and self is integration():
            # Open lazily through Mood; the native per-character mutex serializes access.
            from ..services.mood_service import MoodStateService

            with MoodStateService().character_scope(character_id):
                pass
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
            from ..services.mood_service import MoodStateService

            with MoodStateService().character_scope(character_id):
                pass
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    "trusted self-model writes require an open Rust runtime"
                )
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
            from ..services.mood_service import MoodStateService

            with MoodStateService().character_scope(character_id):
                pass
            if not character_id in self._runtimes:
                raise RustEmotionRuntimeError(
                    "self-model observations require an open Rust runtime"
                )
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
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError(
                f"Rust emotion runtime is not open for character {character_id}"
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
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError(
                f"Rust emotion runtime is not open for character {character_id}"
            )
        aggregate = self._runtimes.get(character_id)
        if aggregate is None:
            raise RustEmotionRuntimeError("authoritative Rust emotion aggregate is unavailable")
        try:
            return aggregate.unseen_model_signals(character_id, signals)
        except Exception as error:
            raise RustEmotionRuntimeError("Rust model-signal deduplication failed") from error

    def default_model_signal_weight(self, character_id: str) -> float:
        """Read the model-signal evidence weight from the open Rust runtime."""
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError(
                f"Rust emotion runtime is not open for character {character_id}"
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
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError(
                f"Rust emotion runtime is not open for character {character_id}"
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
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError(
                f"Rust behavior runtime is not open for character {character_id}"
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
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError("Rust production runtime is not open for this character")
        aggregate = self._runtimes.get(character_id)
        if aggregate is None:
            raise RustEmotionRuntimeError("opened Rust aggregate is unavailable")
        try:
            # Per-frame projection is read-only from the persistence perspective.
            # Mutations are checkpointed on a coalesced cadence; close_character
            # performs the mandatory final flush.
            return aggregate.production_snapshot_with_checkpoint(character_id, now, query)
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust authoritative read failed for {character_id}; refusing Python fallback"
            ) from error

    def initiative_projection(self, character_id: str, now: float) -> dict[str, Any]:
        """Return the Rust-owned versioned emotion DTO for Initiative."""
        aggregate = self._runtimes.get(character_id)
        if aggregate is None:
            raise RustEmotionRuntimeError("Rust production runtime is not open for this character")
        try:
            result = aggregate.initiative_projection(character_id, now)
            if result.get("character_id") != character_id or result.get("contract_version") != 1:
                raise ValueError("projection contract or character scope mismatch")
            return result
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust Initiative projection failed for character {character_id}; refusing Python fallback"
            ) from error

    def baseline_traits(self, character_id: str) -> dict[str, float]:
        """Return the immutable baseline traits from this character's Rust aggregate."""
        cid = RustEmotionRuntime._id(character_id)
        aggregate = self._runtimes.get(cid)
        if aggregate is None:
            raise RustEmotionRuntimeError(f"Rust aggregate is unavailable for character {cid}")
        cached = self._baseline_traits.get(cid)
        if cached is not None:
            return dict(cached)
        try:
            traits = aggregate.baseline_traits(cid)
            with self._registry_lock:
                cached = self._baseline_traits.setdefault(cid, dict(traits))
            return dict(cached)
        except (TypeError, ValueError, KeyError) as error:
            raise RustEmotionRuntimeError(
                f"Rust baseline traits are invalid for character {cid}"
            ) from error

    def open_character(self, character_id: str, source: Any) -> None:
        """Open one character; the registry lock coordinates creation only."""
        cid = RustEmotionRuntime._id(character_id)
        with self._registry_lock:
            if cid in self._runtimes:
                return
            ready = self._opening.get(cid)
            is_opener = ready is None
            if ready is None:
                ready = threading.Event()
                self._opening[cid] = ready

        if not is_opener:
            ready.wait()
            if cid in self._runtimes:
                return
            raise RustEmotionRuntimeError(
                f"concurrent Rust character open failed for {cid}"
            )

        try:
            if source is None:
                raise RustEmotionRuntimeError(f"legacy import source is unavailable for {cid}")
            runtime = RustEmotionRuntime.create(DATA_DIR / "emotion_runtime")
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
            with self._registry_lock:
                self._runtimes[cid] = runtime
                self._baseline_traits.pop(cid, None)
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust character lifecycle could not open {cid}; refusing Python fallback"
            ) from error
        finally:
            with self._registry_lock:
                self._opening.pop(cid, None)
                ready.set()

    def close_character(self, character_id: str, now: float | None = None) -> None:
        """Flush and close one character through Rust before releasing its adapter."""
        cid = RustEmotionRuntime._id(character_id)
        with self._registry_lock:
            runtime = self._runtimes.get(cid)
        if runtime is None:
            return
        try:
            runtime.close(cid, time.time() if now is None else float(now))
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust character lifecycle could not flush {cid}; runtime remains open"
            ) from error
        with self._registry_lock:
            if self._runtimes.get(cid) is runtime:
                self._runtimes.pop(cid, None)
                self._baseline_traits.pop(cid, None)

    def shutdown(self) -> None:
        """Flush every opened character before the application exits."""
        failures: list[tuple[str, Exception]] = []
        with self._registry_lock:
            opened_characters = tuple(self._runtimes)
        for character_id in opened_characters:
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
        with self._registry_lock:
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
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError("Rust runtime is not open for this character")
        aggregate = self._runtimes.get(character_id)
        if aggregate is None:
            raise RustEmotionRuntimeError("authoritative memory aggregate is unavailable")
        aggregate.observe_memory(character_id, kind, text, impact, now, signal)

    def observe_authoritative_memories(
        self, character_id: str, text: str, signals: list[str], now: float,
    ) -> None:
        """Apply Rust-selected interaction-memory candidates; Python only persists the DTOs."""
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError("Rust runtime is not open for interaction memories")
        aggregate = self._runtimes.get(character_id)
        if aggregate is None:
            raise RustEmotionRuntimeError("authoritative memory aggregate is unavailable")
        candidates = aggregate.interaction_memory_candidates(signals)
        for signal, impact in candidates:
            aggregate.observe_memory(character_id, "interaction", text, impact, now, signal)

    def reply_memory_impact(
        self, character_id: str, emotions: list[str], intensity: float, text: str,
    ) -> float | None:
        if not character_id in self._runtimes:
            raise RustEmotionRuntimeError("Rust runtime is not open for reply-memory decisions")
        aggregate = self._runtimes.get(character_id)
        if aggregate is None:
            raise RustEmotionRuntimeError("authoritative memory aggregate is unavailable")
        return aggregate.reply_memory_impact(emotions, intensity, text)

    def process_user_message(
        self, character_id: str, text: str, now: float, event_id: str,
    ) -> list[str]:
        cid = RustEmotionRuntime._id(character_id)
        aggregate = self._runtimes.get(cid)
        if aggregate is None:
            raise RustEmotionRuntimeError(f"Rust runtime is not open for character {cid}")
        try:
            return aggregate.process_user_message(cid, text, now, event_id)
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust user-message transaction failed for {cid}; no Python state fallback was used"
            ) from error

    def process_model_signals(
        self, character_id: str, signals: list[str], now: float, event_id: str,
    ) -> list[str]:
        cid = RustEmotionRuntime._id(character_id)
        aggregate = self._runtimes.get(cid)
        if aggregate is None:
            raise RustEmotionRuntimeError(f"Rust runtime is not open for character {cid}")
        try:
            return aggregate.process_model_signals(cid, signals, now, event_id)
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust model-signal transaction failed for {cid}; no Python state fallback was used"
            ) from error

    def process_reply(
        self, character_id: str, emotions: list[str], intensity: float,
        text: str, now: float, event_id: str,
    ) -> dict[str, Any]:
        cid = RustEmotionRuntime._id(character_id)
        aggregate = self._runtimes.get(cid)
        if aggregate is None:
            raise RustEmotionRuntimeError(f"Rust runtime is not open for character {cid}")
        try:
            return aggregate.process_reply(cid, emotions, intensity, text, now, event_id)
        except Exception as error:
            raise RustEmotionRuntimeError(
                f"Rust reply transaction failed for {cid}; no Python state fallback was used"
            ) from error

    def apply_event(
        self, character_id: str, event: dict[str, Any], now: float,
    ) -> Any:
        """Apply and durably checkpoint one canonical event under one native character lock."""
        cid = RustEmotionRuntime._id(character_id)
        aggregate = self._runtimes.get(cid)
        if aggregate is None:
            raise RustEmotionRuntimeError(f"Rust runtime is not open for character {cid}")
        payload = event.get("payload") if isinstance(event, dict) else None
        payload_kind = (
            str(payload.get("kind") or "unknown")
            if isinstance(payload, dict)
            else type(payload).__name__
        )
        event_id = (
            str(event.get("event_id") or "<missing>")
            if isinstance(event, dict)
            else "<invalid>"
        )
        checkpoint_dir = str(getattr(aggregate, "directory", "<unknown>"))
        try:
            return aggregate.apply_event_and_save(event, now)
        except Exception as error:
            # Keep the original PyO3/SQLite exception chain: this is the only
            # reliable way to distinguish an ABI mismatch from event validation
            # or a filesystem/SQLite checkpoint failure on the owner machine.
            _log.exception(
                "Rust emotion event transition/checkpoint failed; "
                "character_id=%s event_id=%s payload_kind=%s checkpoint_dir=%s",
                cid,
                event_id,
                payload_kind,
                checkpoint_dir,
            )
            raise RustEmotionRuntimeError(
                f"Rust event transition and checkpoint failed for {cid}"
            ) from error



_INTEGRATION: RustEmotionIntegration | None = None


def integration() -> RustEmotionIntegration:
    global _INTEGRATION
    if _INTEGRATION is None:
        _INTEGRATION = RustEmotionIntegration()
    return _INTEGRATION


