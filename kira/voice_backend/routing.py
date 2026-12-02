"""Versioned Voice settings and deterministic Local/Live route policy."""
from __future__ import annotations

from dataclasses import dataclass
import importlib
import json
from typing import Any, Mapping

from .settings_map import VOICE_SETTING_KEYS, voice_settings_snapshot

VOICE_SETTINGS_SCHEMA_VERSION = 1
MAX_VOICE_SETTINGS_BYTES = 64 * 1024
MAX_VOICE_SETTINGS_KEYS = 64


@dataclass(frozen=True, slots=True)
class VoiceRouteDecision:
    requested: str
    active: str
    fallback_reason: str = ""


def _native_policy():
    try:
        module = importlib.import_module("kira_voice_tts_bridge")
    except (ImportError, OSError):
        return None
    function = getattr(module, "resolve_route", None)
    return function if callable(function) else None


def resolve_voice_route(
    requested: str,
    *,
    local_ready: bool,
    gemini_live_ready: bool,
    allow_local_fallback: bool = False,
) -> VoiceRouteDecision:
    route = str(requested or "").strip().casefold()
    if route not in {"local", "gemini_live"}:
        raise ValueError("route must be 'local' or 'gemini_live'")
    native = _native_policy()
    if native is not None:
        try:
            active, reason = native(
                route, bool(local_ready), bool(gemini_live_ready), bool(allow_local_fallback)
            )
            if active not in {"local", "gemini_live"}:
                raise RuntimeError("native route policy returned an invalid route")
            return VoiceRouteDecision(route, active, str(reason or ""))
        except (RuntimeError, ValueError, TypeError, OverflowError):
            # Keep route selection available during a native-extension rollback.
            pass
    if route == "local":
        if not local_ready:
            raise RuntimeError("local voice route is unavailable")
        return VoiceRouteDecision(route, route)
    if gemini_live_ready:
        return VoiceRouteDecision(route, route)
    if allow_local_fallback and local_ready:
        return VoiceRouteDecision(route, "local", "gemini_live_unavailable")
    raise RuntimeError("Gemini Live is unavailable and local fallback is disabled")


def versioned_voice_settings_snapshot(settings: Mapping[str, Any]) -> dict[str, Any]:
    """Translate legacy settings keys into a bounded v1 bridge payload."""
    values = voice_settings_snapshot(settings)
    if len(values) > MAX_VOICE_SETTINGS_KEYS:
        raise ValueError("Voice settings snapshot has too many keys")
    payload = {"schema_version": VOICE_SETTINGS_SCHEMA_VERSION, "values": values}
    encoded = json.dumps(payload, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    if len(encoded.encode("utf-8")) > MAX_VOICE_SETTINGS_BYTES:
        raise ValueError("Voice settings snapshot exceeds the size limit")
    native = None
    try:
        module = importlib.import_module("kira_voice_tts_bridge")
        native = getattr(module, "validate_settings_snapshot", None)
    except (ImportError, OSError):
        native = None
    if callable(native):
        try:
            validated = json.loads(native(encoded))
            if not isinstance(validated, dict) or validated.get("schema_version") != VOICE_SETTINGS_SCHEMA_VERSION:
                raise ValueError("Native Voice settings validator returned an invalid snapshot")
            return validated
        except (RuntimeError, ValueError, TypeError, OverflowError, json.JSONDecodeError):
            # Python performs the same allow-list and size checks for rollback.
            pass
    return payload


def apply_versioned_voice_settings(settings: dict[str, Any], payload: Mapping[str, Any]) -> dict[str, Any]:
    if not isinstance(settings, dict):
        raise TypeError("settings must be a mutable dictionary")
    if not isinstance(payload, Mapping) or payload.get("schema_version") != VOICE_SETTINGS_SCHEMA_VERSION:
        raise ValueError("unsupported Voice settings snapshot version")
    values = payload.get("values")
    if not isinstance(values, Mapping) or len(values) > MAX_VOICE_SETTINGS_KEYS:
        raise ValueError("Voice settings snapshot values are invalid")
    unknown = set(values) - set(VOICE_SETTING_KEYS)
    if unknown:
        raise ValueError("Voice settings snapshot contains unsupported keys")
    for key, value in values.items():
        settings[key] = value
    return settings
