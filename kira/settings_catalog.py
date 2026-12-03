"""Typed UI-facing setting metadata derived from the canonical settings schema.

The catalogue deliberately does not own persistence or defaults. DEFAULTS,
SETTING_CHOICES and SETTING_RANGES in settings_schema remain the source of truth.
"""
from __future__ import annotations

from copy import deepcopy
from dataclasses import dataclass
from typing import Any, Literal

from .settings_schema import DEFAULTS, SETTING_CHOICES, SETTING_RANGES, SETTINGS_SCHEMA_VERSION

SettingScope = Literal["global", "character"]
ApplyMode = Literal["live", "next_use", "restart"]

_SECRET_PARTS = frozenset({
    "api_key", "apikey", "secret", "client_secret", "password", "passwd",
    "access_token", "refresh_token", "credential", "credentials", "private_key",
})
_RUNTIME_ONLY_KEYS = frozenset({
    "api_registry", "ollama_models", "model_catalog_refreshed_at", "model_tests",
    "route_notes", "character_initiative_history",
})
_CHARACTER_DEFAULTS: dict[str, tuple[str, Any]] = {
    "character_notes": ("string", ""),
    "character_initiative": ("boolean", False),
    "character_voice": ("object", {}),
    "character_resources": ("object", {}),
    "character_tts_profiles": ("object", {}),
}


@dataclass(frozen=True, slots=True)
class SettingSpec:
    key: str
    value_type: str
    default: Any
    scope: SettingScope
    minimum: int | float | None
    maximum: int | float | None
    choices: tuple[Any, ...]
    label_key: str
    help_key: str
    group: str
    requires: tuple[str, ...]
    apply_mode: ApplyMode
    sensitive: bool

    def to_public_dict(self) -> dict[str, Any]:
        """Return UI-safe metadata; never include a stored credential as a default."""
        return {
            "key": self.key,
            "type": self.value_type,
            "default": "" if self.sensitive else deepcopy(self.default),
            "scope": self.scope,
            "min": self.minimum,
            "max": self.maximum,
            "choices": list(self.choices),
            "label_key": self.label_key,
            "help_key": self.help_key,
            "group": self.group,
            "requires": list(self.requires),
            "apply_mode": self.apply_mode,
            "sensitive": self.sensitive,
        }


def _is_sensitive(key: str) -> bool:
    parts = key.casefold().replace("{provider_id}", "provider_id").split(".")
    return any(part in _SECRET_PARTS or part.endswith("_api_key") for part in parts)


def _group_for(key: str) -> str:
    lowered = key.casefold()
    if lowered.startswith("appearance.") or lowered in {"window_effect", "ui_engine"}:
        return "appearance"
    if lowered.startswith("providers.") or lowered.startswith(("routes.", "role_")) or lowered in {
        "provider_order", "network_policy", "manual_route_id", "default_route_id",
        "route_free_only", "route_cooldown", "failover_enabled", "chat_first_byte_timeout",
        "chat_model_cooldown_seconds",
    }:
        return "connections"
    if lowered.startswith(("desktop_vision_", "eye_", "vision_", "game_")):
        return "eye"
    if lowered.startswith("news_"):
        return "news"
    if lowered.startswith(("tools_", "agent_", "mcp_", "brain_")) or lowered == "active_modes":
        return "skills"
    if lowered.startswith("character_") or lowered == "active_character_id":
        return "characters"
    if lowered.startswith(("voice_", "local_voice_", "gemini_live_", "gemini_tts_", "tts_", "stt_", "mic_", "wake_", "barge_", "stream_speech", "speak_replies", "output_device", "input_device")):
        return "voice"
    if lowered in {"assistant_name", "persona", "model", "ollama_url", "temperature", "web_search", "web_fallback", "image_search", "web_depth"} or lowered.startswith("web_"):
        return "assistant"
    return "preferences"


def _apply_mode(key: str, group: str) -> ApplyMode:
    if key in {"window_effect", "start_with_windows", "ui_engine"}:
        return "restart"
    if group == "connections" or key in {
        "model", "ollama_url", "temperature", "persona", "assistant_name",
        "gemini_live_provider", "gemini_live_model",
    }:
        return "next_use"
    return "live"


def _value_type(value: Any) -> str:
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, int):
        return "integer"
    if isinstance(value, float):
        return "number"
    if isinstance(value, str):
        return "string"
    if isinstance(value, list):
        return "array"
    if isinstance(value, dict):
        return "object"
    return "any"


def _make_spec(
    key: str,
    default: Any,
    *,
    scope: SettingScope = "global",
    value_type: str | None = None,
    choices: tuple[Any, ...] | None = None,
) -> SettingSpec:
    group = _group_for(key)
    sensitive = _is_sensitive(key)
    minimum, maximum = SETTING_RANGES.get(key, (None, None))
    choice_values = choices if choices is not None else tuple(sorted(SETTING_CHOICES.get(key, ()), key=str))
    return SettingSpec(
        key=key,
        value_type=value_type or _value_type(default),
        default=deepcopy(default),
        scope=scope,
        minimum=minimum,
        maximum=maximum,
        choices=choice_values,
        label_key=f"settings.{key.replace('.', '_')}.label",
        help_key=f"settings.{key.replace('.', '_')}.help",
        group=group,
        requires=(),
        apply_mode=_apply_mode(key, group),
        sensitive=sensitive,
    )


def _walk_fixed_mapping(prefix: str, value: dict[str, Any]) -> list[SettingSpec]:
    specs: list[SettingSpec] = []
    for child_key, child_value in value.items():
        key = f"{prefix}.{child_key}" if prefix else child_key
        if key in _RUNTIME_ONLY_KEYS:
            continue
        if isinstance(child_value, dict) and child_value:
            specs.extend(_walk_fixed_mapping(key, child_value))
        else:
            specs.append(_make_spec(key, child_value))
    return specs


def build_setting_specs() -> tuple[SettingSpec, ...]:
    """Build stable metadata for scalar/fixed settings and extensible provider templates."""
    specs: list[SettingSpec] = []
    for key, default in DEFAULTS.items():
        if key == "settings_version" or key in _RUNTIME_ONLY_KEYS:
            continue
        if key in _CHARACTER_DEFAULTS:
            value_type, character_default = _CHARACTER_DEFAULTS[key]
            specs.append(_make_spec(
                key, character_default, scope="character", value_type=value_type
            ))
            continue
        if key == "providers" and isinstance(default, dict):
            for provider_config in default.values():
                if isinstance(provider_config, dict):
                    specs.extend(_walk_fixed_mapping(
                        "providers.{provider_id}", provider_config
                    ))
            continue
        if isinstance(default, dict) and default:
            specs.extend(_walk_fixed_mapping(key, default))
        else:
            specs.append(_make_spec(key, default))
    return tuple(specs)


SETTING_SPECS = build_setting_specs()
SETTING_SPEC_BY_KEY = {spec.key: spec for spec in SETTING_SPECS}
SETTING_GROUPS = tuple(dict.fromkeys(spec.group for spec in SETTING_SPECS))
SENSITIVE_SETTING_KEYS = frozenset(spec.key for spec in SETTING_SPECS if spec.sensitive)


def resolve_setting_spec(key: str) -> tuple[SettingSpec, str] | None:
    """Resolve an exact setting path or a concrete provider path to its template."""
    if not isinstance(key, str) or not key or len(key) > 256:
        return None
    exact = SETTING_SPEC_BY_KEY.get(key)
    if exact is not None:
        return exact, key
    for spec in SETTING_SPECS:
        if "{provider_id}" not in spec.key:
            continue
        prefix, suffix = spec.key.split("{provider_id}", 1)
        if key.startswith(prefix) and key.endswith(suffix):
            provider_id = key[len(prefix):len(key) - len(suffix)] if suffix else key[len(prefix):]
            if provider_id and "." not in provider_id and "/" not in provider_id:
                return spec, key
    return None


def exportable_settings(settings: dict[str, Any]) -> dict[str, Any]:
    """Deep-copy settings while omitting secrets and process-local observations."""
    def clean(value: Any) -> Any:
        if isinstance(value, dict):
            result: dict[str, Any] = {}
            for raw_key, raw_value in value.items():
                key = str(raw_key)
                if key in _RUNTIME_ONLY_KEYS or _is_sensitive(key):
                    continue
                result[key] = clean(raw_value)
            return result
        if isinstance(value, (list, tuple)):
            return [clean(item) for item in value]
        return deepcopy(value)

    return {
        "format": "kira-settings",
        "schema_version": SETTINGS_SCHEMA_VERSION,
        "settings": clean(settings),
    }
