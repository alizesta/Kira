"""Thin Python transport adapter for the Rust-owned Self-Model evidence policy."""
from __future__ import annotations

import json
import logging
import math
from collections.abc import Mapping, Sequence
from typing import Any

_log = logging.getLogger(__name__)


def observe_turn(
    runtime: Any,
    character_id: str,
    tools: Sequence[Mapping[str, Any]] | None,
    hint: Mapping[str, Any] | None,
    now: float,
) -> dict[str, Any]:
    """Forward raw per-turn observations to the native character-scoped policy."""
    timestamp = float(now)
    if not math.isfinite(timestamp) or timestamp < 0:
        raise ValueError("timestamp must be finite and non-negative")
    native = getattr(runtime, "_runtime", None)
    if native is None or not callable(getattr(native, "observe_tool_evidence_json", None)):
        raise RuntimeError("Rust self-model evidence observer is unavailable")
    tool_payload = [
        dict(item) for item in (tools or [])
        if isinstance(item, Mapping)
    ][:8]
    tools_json = json.dumps(tool_payload, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
    hint_json = (
        json.dumps(dict(hint), ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        if isinstance(hint, Mapping) else None
    )
    result = native.observe_tool_evidence_json(character_id, tools_json, hint_json, timestamp)
    report = json.loads(result)
    if not isinstance(report, dict):
        raise RuntimeError("Rust self-model observer returned an invalid report")
    return report


def observe_finished_turn(
    character_id: str,
    tools: Sequence[Mapping[str, Any]] | None,
    hint: Mapping[str, Any] | None,
    now: float | None = None,
) -> dict[str, Any] | None:
    """Mirror one finished turn through the character's active Rust facade."""
    try:
        from .rust_runtime_integration import integration
        import time

        report = integration().observe_self_model_turn(
            character_id, tools, hint, time.time() if now is None else now
        )
        if report is None:
            return None
        if report.get("hint") and str(report["hint"]).startswith("rejected"):
            _log.info("Rust self-model reflection for %s: %s", character_id, report["hint"])
        return report
    except Exception as exc:  # noqa: BLE001 - diagnostic only; application output is unaffected
        _log.warning("Rust self-model observation skipped for %s: %s", character_id, exc)
        return None
