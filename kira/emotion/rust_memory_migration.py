"""Loss-aware migration of legacy Python emotional memories into Rust CharacterState records.

Pure functions: no Rust import, no file I/O. Malformed records are dropped and reported, never
silently coerced into something the Python source did not contain. Python stays authoritative.
"""
from __future__ import annotations

import hashlib
import json
import math
import re
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from typing import Any

MAX_MEMORIES = 120
MAX_TEXT_CHARS = 280
_U32_MAX = 4_294_967_295
_ID_RX = re.compile(r"^[A-Za-z0-9_-]{1,80}$")
SUPPORTED_SIGNALS = frozenset({
    "down", "stressed", "hostile", "frustrated", "praise", "flirt", "thanks", "excited",
    "joke", "apology", "goodbye", "jealous", "bored", "achievement", "hurt", "gaming",
})


@dataclass
class MemoryMigrationReport:
    migrated: int = 0
    dropped: list[dict[str, Any]] = field(default_factory=list)
    adjusted: list[dict[str, Any]] = field(default_factory=list)

    @property
    def lossless(self) -> bool:
        return not self.dropped and not self.adjusted


def _finite(value: object) -> float | None:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    number = float(value)
    return number if math.isfinite(number) else None


def _counter(value: object) -> int | None:
    number = _finite(value)
    if number is None or number < 0:
        return None
    return min(int(number), _U32_MAX)


def memory_id(character_id: str, kind: str, signal: str | None, text: str) -> str:
    """Deterministic ID so repeated migration of the same record is idempotent."""
    digest = hashlib.sha256(f"{character_id}\x1f{kind}\x1f{signal or ''}\x1f{text}".encode("utf-8")).hexdigest()
    return f"legacy-{digest[:32]}"


def migrate_legacy_memories(
    character_id: str,
    memories: Sequence[Mapping[str, Any]] | None,
    now: float,
) -> tuple[str, MemoryMigrationReport]:
    """Return (rust_restore_json, report). Raises ValueError for an invalid scope or clock."""
    if not isinstance(character_id, str) or not _ID_RX.match(character_id):
        raise ValueError("invalid character_id")
    now_value = _finite(now)
    if now_value is None or now_value < 0:
        raise ValueError("invalid now")
    now_s = int(now_value)
    report = MemoryMigrationReport()
    if memories is None:
        return "[]", report
    if isinstance(memories, (str, bytes)) or not isinstance(memories, Sequence):
        raise ValueError("memories must be a sequence")

    records: list[dict[str, Any]] = []
    seen: set[str] = set()
    for index, raw in enumerate(memories):
        def drop(reason: str) -> None:
            report.dropped.append({"index": index, "reason": reason})

        if not isinstance(raw, Mapping):
            drop("not_a_mapping")
            continue
        kind = raw.get("kind", "interaction")
        if kind not in ("interaction", "kira_emotion"):
            drop("unsupported_kind")
            continue
        text = str(raw.get("text") or "").strip()
        if not text:
            drop("empty_text")
            continue
        if len(text) > MAX_TEXT_CHARS:
            text = text[:MAX_TEXT_CHARS].strip()
            report.adjusted.append({"index": index, "field": "text", "reason": "truncated"})
        impact = _finite(raw.get("impact", 0.0))
        if impact is None:
            drop("invalid_impact")
            continue
        if not 0.0 <= impact <= 100.0:
            impact = min(100.0, max(0.0, impact))
            report.adjusted.append({"index": index, "field": "impact", "reason": "clamped"})
        signal = raw.get("signal")
        if kind == "kira_emotion":
            signal = None
        elif signal not in (None, "") and signal not in SUPPORTED_SIGNALS:
            report.adjusted.append({"index": index, "field": "signal", "reason": "unsupported_signal_removed"})
            signal = None
        elif signal == "":
            signal = None

        created = _finite(raw.get("created", 0.0))
        reinforced = _finite(raw.get("reinforced_at", raw.get("created", 0.0)))
        recalled = _finite(raw.get("last_recalled", 0.0))
        if created is None or reinforced is None or recalled is None or min(created, reinforced, recalled) < 0:
            drop("invalid_timestamp")
            continue
        created_s, reinforced_s, recalled_s = int(created), int(reinforced), int(recalled)
        if max(created_s, reinforced_s, recalled_s) > now_s:
            drop("timestamp_in_future")
            continue
        if reinforced_s < created_s:
            drop("reinforced_before_created")
            continue
        recall_count, reinforcements = _counter(raw.get("recall_count", 0)), _counter(raw.get("reinforcements", 0))
        if recall_count is None or reinforcements is None:
            drop("invalid_counter")
            continue

        mid = memory_id(character_id, kind, signal, text)
        if mid in seen:
            drop("duplicate")
            continue
        seen.add(mid)
        records.append({
            "character_id": character_id,
            "id": mid,
            "kind": kind,
            "provenance": ({"user_interaction": {"signal": signal}} if kind == "interaction" else "character_reply"),
            "text": text,
            "created_at": created_s,
            "reinforced_at": reinforced_s,
            "last_recalled_at": recalled_s,
            "recall_count": recall_count,
            "reinforcements": reinforcements,
            "speaker": "user" if kind == "interaction" else "assistant",
            "impact": impact,
        })

    if len(records) > MAX_MEMORIES:
        overflow = len(records) - MAX_MEMORIES
        for _ in range(overflow):
            report.dropped.append({"index": None, "reason": "over_capacity_oldest_evicted"})
        records = records[overflow:]
    report.migrated = len(records)
    return json.dumps(records, ensure_ascii=False, separators=(",", ":")), report


def apply_legacy_memories(rust_state: Any, character_id: str, memories, now: float) -> MemoryMigrationReport:
    """Restore migrated records into a scoped Rust CharacterState (PyO3 object). Atomic on failure."""
    payload, report = migrate_legacy_memories(character_id, memories, now)
    rust_state.restore_emotional_memories_json(payload, int(now))
    return report
