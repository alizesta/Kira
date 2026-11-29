"""Per-character Rust emotional-memory mirror. Python stays authoritative; Rust never owns output."""
from __future__ import annotations

import importlib
import json
import threading
from collections.abc import Callable, Mapping, Sequence
from typing import Any

from .rust_memory_migration import apply_legacy_memories, memory_id, migrate_legacy_memories
from .rust_shadow import RustEmotionUnavailable


def _clamp(value: float) -> float:
    return max(0.0, min(100.0, float(value)))


class RustMemoryShadow:
    """Mirrors Python `EmotionalRuntime._memory` calls into a scoped Rust CharacterState."""

    def __init__(self, state: Any, character_id: str, source: Callable[[], Sequence[Mapping[str, Any]]]) -> None:
        self._state = state
        self._character_id = character_id
        self._source = source
        self._lock = threading.RLock()
        self.faulted: str | None = None

    @classmethod
    def create(
        cls,
        character_id: str,
        python_memories: Sequence[Mapping[str, Any]],
        now: float,
        source: Callable[[], Sequence[Mapping[str, Any]]],
    ) -> "RustMemoryShadow":
        try:
            extension = importlib.import_module("kira_emotional_engine")
        except ImportError as exc:
            raise RustEmotionUnavailable("Rust emotional extension is unavailable") from exc
        state_type = getattr(extension, "CharacterState", None)
        if state_type is None or not hasattr(state_type, "restore_emotional_memories_json"):
            raise RustEmotionUnavailable("Rust extension lacks scoped emotional-memory restore")
        state = state_type(character_id, character_id)
        apply_legacy_memories(state, character_id, python_memories, now)
        return cls(state, character_id, source)

    def reseed(self, now: float) -> None:
        """Rebuild the disposable memory mirror after an authoritative Python reset."""
        with self._lock:
            try:
                replacement = type(self).create(
                    self._character_id, self._source(), now, self._source,
                )
                self._state = replacement._state
                self.faulted = None
            except Exception as error:
                self.faulted = f"{type(error).__name__}: {error}"

    def observe(self, kind: str, text: str, impact: float, now: float, signal: str | None) -> None:
        """Mirror one Python `_memory` call. Any failure marks the mirror faulted (compare fails)."""
        with self._lock:
            if self.faulted:
                return
            try:
                text = str(text or "").strip()[:280]
                if not text:
                    return
                signal = None if kind == "kira_emotion" else signal
                now_s = int(now)
                record = {
                    "character_id": self._character_id,
                    "id": memory_id(self._character_id, kind, signal, text),
                    "kind": kind,
                    "provenance": ({"user_interaction": {"signal": signal}}
                                   if kind == "interaction" else "character_reply"),
                    "text": text,
                    "created_at": now_s, "reinforced_at": now_s, "last_recalled_at": 0,
                    "recall_count": 0, "reinforcements": 0,
                    "speaker": "user" if kind == "interaction" else "assistant",
                    "impact": _clamp(impact),
                }
                self._state.create_emotional_memory_json(json.dumps(record, ensure_ascii=False), now_s)
            except Exception as error:  # fail closed: parity comparison will reject this mirror
                self.faulted = f"{type(error).__name__}: {error}"

    def compare(self, now: float) -> dict[str, Any]:
        """Compare the Rust store with Python's current memories (order, content, counters, recall)."""
        with self._lock:
            if self.faulted:
                return {"equal": False, "differences": [("faulted", self.faulted)]}
            now_s = int(now)
            payload, report = migrate_legacy_memories(self._character_id, self._source(), now)
            expected = json.loads(payload)
            actual = json.loads(self._state.emotional_memories_json(now_s))
            differences: list[tuple[str, Any]] = []
            if report.dropped:
                differences.append(("python_records_unmigratable", report.dropped))
            if len(expected) != len(actual):
                differences.append(("count", (len(expected), len(actual))))
            for index, (want, got) in enumerate(zip(expected, actual)):
                for key in ("kind", "provenance", "text", "created_at", "reinforced_at",
                            "reinforcements", "speaker"):
                    if want[key] != got[key]:
                        differences.append((f"{index}.{key}", (want[key], got[key])))
                if abs(float(want["impact"]) - float(got["impact"])) > 1e-6:
                    differences.append((f"{index}.impact", (want["impact"], got["impact"])))
            return {"equal": not differences, "differences": differences}

    def recall(self, query: str | None, now: float, limit: int = 4) -> list[dict[str, Any]]:
        with self._lock:
            return json.loads(self._state.recall_emotional_memories_json(query, int(now), int(limit)))

    def compare_recall(self, python_recalled: Sequence[Mapping[str, Any]], query: str | None,
                       now: float, limit: int = 4) -> dict[str, Any]:
        """Ranked recall parity: same texts in the same order."""
        rust_texts = [item["text"] for item in self.recall(query, now, limit)]
        python_texts = [str(item.get("text") or "") for item in python_recalled]
        return {"equal": rust_texts == python_texts,
                "differences": [] if rust_texts == python_texts else [("recall_order", (python_texts, rust_texts))]}
