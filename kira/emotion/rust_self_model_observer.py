"""Opt-in KR-05/06 shadow observer: mirrors a finished turn into the Rust self-model.

Python stays authoritative. For a character whose Rust facade already exists (rollout enabled) this records
the turn's tool outcomes as evidence, counts failed tools as observed errors and offers the Python reflection
hint to Rust's bounded reflection rules. It never raises, never changes user-visible output and never
creates a facade of its own. A rejected reflection is reported, not treated as a failure: Rust enforces
cooldown and window limits that Python's single pending hint does not.
"""
from __future__ import annotations

import json
import logging
import math
import re
import time
from typing import Any, Mapping, Sequence

_log = logging.getLogger(__name__)

FAILED_STATUSES = frozenset({"error", "denied", "bad_args", "unknown_tool"})
MAX_EVIDENCE = 128            # mirrors the Rust self-model capacity
MAX_TOOLS_PER_TURN = 8        # bounded evidence growth per turn
MAX_ERROR_REFERENCES = 16     # Rust record_error limit
MAX_REFLECTION_REFERENCES = 12
MAX_CAPABILITY_EVIDENCE_REFERENCES = 16
DEFAULT_INFERRED_CAPABILITY_CONFIDENCE = 0.5
HINT_TTL_SECONDS = 3600
HINT_MAX_CHARS = 220
_UNSAFE = re.compile(r"[^A-Za-z0-9_.:-]+")


class SelfModelObservationError(RuntimeError):
    """The turn could not be mirrored; the self-model is left unchanged."""


def _unique_id(kind: str, now: float, index: int, label: object, taken: set[str]) -> str:
    clean = _UNSAFE.sub("-", str(label or "x"))[:40].strip("-") or "x"
    base = f"{kind}:{int(now)}:{index}:{clean}"
    candidate, counter = base, 1
    while candidate in taken:
        counter += 1
        candidate = f"{base}#{counter}"
    taken.add(candidate)
    return candidate


def _referenced_ids(model: Mapping[str, Any]) -> set[str]:
    referenced: set[str] = set()
    for estimate in model.get("capabilities") or []:
        referenced.update(str(item) for item in estimate.get("evidence_ids") or [])
    for limit in model.get("limits") or []:
        referenced.update(str(item) for item in limit.get("evidence_ids") or [])
    hint = model.get("active_hint")
    if isinstance(hint, Mapping):
        referenced.update(str(item) for item in hint.get("evidence_ids") or [])
    referenced.update(str(item) for item in model.get("last_reflection_evidence_ids") or [])
    for group in model.get("reflection_evidence_history") or []:
        referenced.update(str(item) for item in group or [])
    return referenced


def _make_room(model: dict[str, Any], needed: int) -> None:
    """Drop the oldest evidence that nothing references; refuse rather than break a reference."""
    evidence = model.setdefault("evidence", [])
    overflow = len(evidence) + needed - MAX_EVIDENCE
    if overflow <= 0:
        return
    referenced = _referenced_ids(model)
    kept: list[Any] = []
    for item in evidence:
        if overflow > 0 and str(item.get("id")) not in referenced:
            overflow -= 1
            continue
        kept.append(item)
    if overflow > 0:
        raise SelfModelObservationError("self-model evidence is full of referenced records")
    model["evidence"] = kept


def observe_turn(
    runtime: Any,
    character_id: str,
    tools: Sequence[Mapping[str, Any]] | None,
    hint: Mapping[str, Any] | None,
    now: float,
) -> dict[str, Any]:
    """Mirror one finished turn into `runtime` (a Rust SelfAwarenessRuntime) for one character.

    `tools` are the turn's tool summaries (`{"tool", "status", ...}`); `hint` is the Python reflection
    hint that was stored this turn (`{"signature", "text"}`) or None. Returns a small report.
    """
    timestamp = float(now)
    if not math.isfinite(timestamp) or timestamp < 0:
        raise ValueError("timestamp must be finite and non-negative")
    whole = int(timestamp)
    tool_list = [item for item in (tools or []) if isinstance(item, Mapping)][:MAX_TOOLS_PER_TURN]
    hint_text = ""
    if isinstance(hint, Mapping):
        hint_text = " ".join(str(hint.get("text") or "").split())[:HINT_MAX_CHARS]
    if not tool_list and not hint_text:
        return {"evidence": 0, "errors": 0, "hint": None}

    aggregate = json.loads(runtime.snapshot_json(character_id, timestamp))
    model = aggregate["snapshot"]["self_model"]
    taken = {str(item.get("id")) for item in model.get("evidence") or []}

    added: list[dict[str, Any]] = []
    tool_ids: list[str] = []
    failed_ids: list[str] = []
    capability_updates: list[dict[str, Any]] = []
    limit_updates: list[dict[str, Any]] = []
    correction_ids: list[str] = []
    reflection_ids: list[str] = []
    for index, tool in enumerate(tool_list):
        status = str(tool.get("status", "")).lower()
        failed = status in FAILED_STATUSES
        source = str(tool.get("source", "tool_result")).lower()
        if source not in {"direct_observation", "tool_result", "user_confirmation"}:
            source = "tool_result"
        if failed and source == "user_confirmation":
            source = "tool_result"
        evidence_id = _unique_id("tool", timestamp, index, tool.get("tool"), taken)
        added.append({"id": evidence_id, "source": source, "observed_at": whole})
        tool_ids.append(evidence_id)
        if failed:
            failed_ids.append(evidence_id)
        elif source != "user_confirmation":
            reflection_ids.append(evidence_id)
        if tool.get("verified_correction") is True and source == "user_confirmation":
            correction_ids.append(evidence_id)

        capability = " ".join(str(tool.get("capability") or "").split())[:64]
        if capability and not failed:
            raw_confidence = tool.get("confidence", DEFAULT_INFERRED_CAPABILITY_CONFIDENCE)
            try:
                confidence = float(raw_confidence)
            except (TypeError, ValueError):
                confidence = 0.0
            if math.isfinite(confidence) and 0.0 < confidence <= 1.0:
                previous = next(
                    (item for item in model.get("capabilities") or []
                     if str(item.get("capability", "")).casefold() == capability.casefold()),
                    {},
                )
                verified = source == "user_confirmation"
                previous_verified = previous.get("evidence_status") == "verified"
                if verified or not previous_verified:
                    evidence_ids = list(dict.fromkeys(
                        [str(item) for item in previous.get("evidence_ids") or []] + [evidence_id]
                    ))[-MAX_CAPABILITY_EVIDENCE_REFERENCES:]
                    capability_updates.append({
                        "capability": capability,
                        "confidence": confidence,
                        "evidence_count": len(evidence_ids),
                        "evidence_status": "verified" if verified else "inferred",
                        "evidence_ids": evidence_ids,
                        "last_verified_at": whole if verified else 0,
                    })

        limit_description = " ".join(str(tool.get("limit") or "").split())[:180]
        if capability and limit_description:
            raw_confidence = tool.get("limit_confidence", DEFAULT_INFERRED_CAPABILITY_CONFIDENCE)
            try:
                confidence = float(raw_confidence)
            except (TypeError, ValueError):
                confidence = 0.0
            previous_limit = next(
                (item for item in model.get("limits") or []
                 if str(item.get("capability", "")).casefold() == capability.casefold()
                 and str(item.get("description", "")).casefold() == limit_description.casefold()),
                {},
            )
            verified = source == "user_confirmation"
            if math.isfinite(confidence) and 0.0 < confidence <= 1.0 and (
                verified or previous_limit.get("evidence_status") != "verified"
            ):
                previous_ids = [str(item) for item in previous_limit.get("evidence_ids") or []]
                evidence_ids = list(dict.fromkeys(previous_ids + [evidence_id]))[-MAX_CAPABILITY_EVIDENCE_REFERENCES:]
                limit_updates.append({
                    "capability": capability,
                    "description": limit_description,
                    "confidence": confidence,
                    "evidence_status": "verified" if verified else "inferred",
                    "evidence_ids": evidence_ids,
                    "last_verified_at": whole if verified else 0,
                })

    for estimate in capability_updates:
        capabilities = model.setdefault("capabilities", [])
        existing_index = next(
            (index for index, item in enumerate(capabilities)
             if str(item.get("capability", "")).casefold() == estimate["capability"].casefold()),
            None,
        )
        if existing_index is None:
            capabilities.append(estimate)
        else:
            capabilities[existing_index] = estimate
    for limit in limit_updates:
        limits = model.setdefault("limits", [])
        existing_index = next(
            (index for index, item in enumerate(limits)
             if str(item.get("capability", "")).casefold() == limit["capability"].casefold()
             and str(item.get("description", "")).casefold() == limit["description"].casefold()),
            None,
        )
        if existing_index is None:
            limits.append(limit)
        else:
            limits[existing_index] = limit

    reflection_ids = reflection_ids[:MAX_REFLECTION_REFERENCES]
    if hint_text and not reflection_ids:
        evidence_id = _unique_id("reply", timestamp, 0, (hint or {}).get("signature"), taken)
        added.append({"id": evidence_id, "source": "direct_observation", "observed_at": whole})
        reflection_ids = [evidence_id]

    _make_room(model, len(added))
    model.setdefault("evidence", []).extend(added)
    runtime.replace_self_model_json(
        character_id, json.dumps(model, allow_nan=False, ensure_ascii=False), timestamp
    )

    errors = 0
    if failed_ids:
        runtime.record_error_json(
            character_id, json.dumps(failed_ids[:MAX_ERROR_REFERENCES]), whole
        )
        errors = 1
    corrections = 0
    if correction_ids:
        runtime.record_verified_correction(
            character_id, correction_ids[:MAX_ERROR_REFERENCES], whole
        )
        corrections = 1
    outcome: str | None = None
    if hint_text:
        payload = {
            "text": hint_text,
            "evidence_ids": reflection_ids,
            "created_at": whole,
            "expires_at": whole + HINT_TTL_SECONDS,
        }
        try:
            runtime.publish_reflection_json(
                character_id, json.dumps(payload, allow_nan=False, ensure_ascii=False), whole
            )
            outcome = "published"
        except ValueError as exc:
            outcome = f"rejected: {exc}"
    runtime.save(character_id, timestamp)
    return {
        "evidence": len(added),
        "capabilities": len(capability_updates),
        "limits": len(limit_updates),
        "errors": errors,
        "verified_corrections": corrections,
        "hint": outcome,
    }


def observe_finished_turn(
    character_id: str,
    tools: Sequence[Mapping[str, Any]] | None,
    hint: Mapping[str, Any] | None,
    now: float | None = None,
) -> dict[str, Any] | None:
    """Mirror a finished turn if this character's Rust facade is live. Never raises."""
    try:
        from .rust_runtime_integration import integration

        mirror = integration()
        report = mirror.observe_self_model_turn(
            character_id, tools, hint, time.time() if now is None else now
        )
        if report is None:
            return None
        if report.get("hint") and str(report["hint"]).startswith("rejected"):
            _log.info("Rust self-model reflection for %s: %s", character_id, report["hint"])
        return report
    except Exception as exc:  # noqa: BLE001 - diagnostic only; Python output is unaffected
        _log.warning("Rust self-model observation skipped for %s: %s", character_id, exc)
        return None
