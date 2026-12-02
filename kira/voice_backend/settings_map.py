"""Declarative mapping between Voice widgets, legacy settings and Bridge snapshots.

The map deliberately excludes character_tts_profiles: that nested character-owned
schema is maintained by VoiceApplicationService and must not be rewritten by
generic page snapshots.
"""
from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Mapping


@dataclass(frozen=True, slots=True)
class VoiceSettingSpec:
    setting_key: str
    control: str | None = None
    read_method: str = "value"
    transform: str = "identity"
    fallback: Any = None
    fallback_if_empty: bool = False


# Every key written by VoiceSettingsController.collect_voice_settings() is
# represented here, along with controls that are persisted elsewhere today.
VOICE_SETTING_SPECS: tuple[VoiceSettingSpec, ...] = (
    VoiceSettingSpec("voice_rate", "rate"),
    VoiceSettingSpec("voice_volume", "volume", transform="percent_to_unit"),
    VoiceSettingSpec("output_device", "out_device", "currentData", fallback="", fallback_if_empty=True),
    VoiceSettingSpec("mic_device", "mic_device", "currentData", fallback="", fallback_if_empty=True),
    VoiceSettingSpec("mic_gain", "mic_gain"),
    VoiceSettingSpec("mic_sensitivity", "mic_sens"),
    VoiceSettingSpec("stt_language", "stt_lang", "currentText"),
    VoiceSettingSpec("stream_speech", "stream_chk", "isChecked"),
    VoiceSettingSpec("voice_engine", "voice_engine", "currentData", fallback="local", fallback_if_empty=True),
    VoiceSettingSpec("tts_engine", "tts_engine", "currentData"),  # collected for completeness, then normalized to the legacy local engine
    VoiceSettingSpec("default_tts_backend", "tts_backend", "currentData"),
    VoiceSettingSpec("gemini_voice", "gemini_voice", "currentData", fallback="Zephyr", fallback_if_empty=True),
    VoiceSettingSpec("kitten_model", "kitten_model", "currentData", fallback="mini", fallback_if_empty=True),
    VoiceSettingSpec("gemini_live_provider", "gemini_provider", "currentData", fallback="", fallback_if_empty=True),
    VoiceSettingSpec("gemini_live_model", "gemini_model", "currentText", transform="strip", fallback="gemini-3.8-live", fallback_if_empty=True),
    VoiceSettingSpec("voice_local_fallback", "local_fallback_chk", "isChecked"),
    VoiceSettingSpec("local_voice_asr_backend", "asr_backend", "currentData", fallback="", fallback_if_empty=True),
    VoiceSettingSpec("local_voice_asr_model", "asr_model", "currentData", fallback="", fallback_if_empty=True),
    VoiceSettingSpec("realtime_asr_enabled", "real_time_asr_chk", "isChecked"),
    VoiceSettingSpec("barge_in", "barge_chk", "isChecked"),
    VoiceSettingSpec("wake_timeout", "wake_timeout"),
    VoiceSettingSpec("speak_replies", "speak_chk", "isChecked"),
    VoiceSettingSpec("local_voice_asr", "local_asr_chk", "isChecked"),
    VoiceSettingSpec("local_voice_tts", "local_tts_chk", "isChecked"),
    VoiceSettingSpec("local_voice_tts_model", "local_tts_model", "currentData", fallback="", fallback_if_empty=True),
    # Settings that have no dedicated page control yet still round-trip.
    VoiceSettingSpec("gemini_live_proactive_audio"),
    VoiceSettingSpec("gemini_tts_model"),
    VoiceSettingSpec("voice_native_components"),
)

VOICE_SETTING_KEYS = tuple(spec.setting_key for spec in VOICE_SETTING_SPECS)
CHARACTER_TTS_PROFILES_KEY = "character_tts_profiles"


def voice_settings_snapshot(settings: Mapping[str, Any]) -> dict[str, Any]:
    """Copy only Voice settings, leaving unrelated and character-specific data alone."""
    return {key: settings[key] for key in VOICE_SETTING_KEYS if key in settings}


def apply_voice_settings(
    settings: dict[str, Any],
    values: Mapping[str, Any],
    *,
    include_unknown: bool = False,
) -> dict[str, Any]:
    """Apply mapped keys only; character profiles and unrelated settings stay untouched."""
    if not isinstance(settings, dict):
        raise TypeError("settings must be a mutable dictionary")
    if not isinstance(values, Mapping):
        raise TypeError("voice settings update must be a mapping")
    allowed = set(VOICE_SETTING_KEYS)
    if include_unknown:
        allowed.update(key for key in values if key != CHARACTER_TTS_PROFILES_KEY)
    for key, value in values.items():
        if key in allowed and key != CHARACTER_TTS_PROFILES_KEY:
            settings[key] = value
    return settings


def collect_page_values(page: Any) -> dict[str, Any]:
    """Read all mapped controls from a VoicePage-like object without importing Qt."""
    values: dict[str, Any] = {}
    for spec in VOICE_SETTING_SPECS:
        if not spec.control:
            continue
        widget = getattr(page, spec.control, None)
        if widget is None:
            continue
        reader = getattr(widget, spec.read_method, None)
        if not callable(reader):
            continue
        value = reader()
        if spec.transform == "percent_to_unit":
            value = float(value) / 100.0
        elif spec.transform == "strip":
            value = str(value or "").strip()
        if spec.fallback_if_empty and (value is None or value == ""):
            value = spec.fallback
        values[spec.setting_key] = value
    return values


def apply_page_values(settings: dict[str, Any], page: Any) -> dict[str, Any]:
    """Collect and persist VoicePage values with the legacy key names unchanged."""
    values = collect_page_values(page)
    selected_backend = str(values.get("default_tts_backend") or "").strip().lower()
    if selected_backend not in {"piper", "kitten", "gemini_cloud"}:
        selected_backend = str(settings.get("default_tts_backend") or "piper").strip().lower()
        values["default_tts_backend"] = selected_backend
    values["tts_engine"] = (
        selected_backend if selected_backend in {"piper", "kitten"}
        else str(settings.get("tts_engine") or "piper").strip().lower()
    )
    return apply_voice_settings(settings, values)
