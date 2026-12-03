"""Deterministic opt-in and availability resolution for native Voice components.

Precedence is: explicit environment override > voice_native_components setting >
legacy setting > disabled default. An explicit false environment value is an
override too; it prevents an older persisted opt-in from re-enabling a backend.
"""
from __future__ import annotations

from dataclasses import dataclass
import importlib
import os
from collections.abc import Callable, Mapping
from typing import Any


_COMPONENT_ENV = {
    "asr": "KIRA_ASR_RUST",
    "tts": "KIRA_TTS_RUST",
    "voice_text": "KIRA_VOICE_TEXT_RUST",
    "gemini_live_audio": "KIRA_GEMINI_LIVE_RUST",
    "gemini_live_transport": "KIRA_GEMINI_LIVE_TRANSPORT_RUST",
    "local_voice": "KIRA_VOICE_LOCAL_RUST",
}

_COMPONENT_ALIASES = {
    "local_asr": "asr",
    "local_tts": "tts",
    "text": "voice_text",
    "gemini_audio": "gemini_live_audio",
    "gemini_transport": "gemini_live_transport",
    "local_full_duplex": "local_voice",
}

_TRUE = frozenset({"1", "true", "yes", "on", "enabled"})
_FALSE = frozenset({"0", "false", "no", "off", "disabled"})


@dataclass(frozen=True, slots=True)
class NativeFlagState:
    component: str
    enabled: bool
    available: bool
    effective: bool
    source: str
    reason: str = ""
    environment_key: str = ""


def _as_bool(value: Any) -> bool | None:
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return bool(value) if value in (0, 1) else None
    if isinstance(value, str):
        normalized = value.strip().casefold()
        if normalized in _TRUE:
            return True
        if normalized in _FALSE:
            return False
    return None


def _extension_available(module_name: str, required_symbol: str | None = None) -> tuple[bool, str]:
    try:
        module = importlib.import_module(module_name)
    except (ImportError, OSError) as exc:
        return False, f"{module_name} unavailable: {type(exc).__name__}: {exc}"
    if required_symbol and not callable(getattr(module, required_symbol, None)):
        return False, f"{module_name}.{required_symbol} is unavailable"
    return True, ""


def _probe_asr() -> tuple[bool, str]:
    try:
        from ..native_shenava import RustRuntimeShenavaWorker, ShenavaNativeWorker
        if RustRuntimeShenavaWorker.available():
            return True, ""
        try:
            ShenavaNativeWorker.resolve_host_path()
            return True, ""
        except (FileNotFoundError, OSError) as exc:
            return False, str(exc)
    except (ImportError, OSError) as exc:
        return False, f"Native ASR host unavailable: {type(exc).__name__}: {exc}"


def _probe_tts() -> tuple[bool, str]:
    return _extension_available("kira_voice_tts_bridge", "TtsRuntime")


def _probe_voice_text() -> tuple[bool, str]:
    module_ok, reason = _extension_available("kira_voice_text")
    if not module_ok:
        return False, reason
    module = importlib.import_module("kira_voice_text")
    required = ("clean_for_speech", "split_sentences", "normalize_fa")
    missing = [name for name in required if not callable(getattr(module, name, None))]
    if missing:
        return False, "kira_voice_text is missing: " + ", ".join(missing)
    return True, ""


def _probe_local_voice() -> tuple[bool, str]:
    return _extension_available("kira_voice_tts_bridge", "LocalVoiceRuntime")


def _probe_live_audio() -> tuple[bool, str]:
    return _extension_available("kira_voice_live_bridge", "LiveAudioRuntime")


def _probe_live_transport() -> tuple[bool, str]:
    return _extension_available("kira_voice_live_bridge", "GeminiLiveTransport")


_DEFAULT_PROBES: dict[str, Callable[[], tuple[bool, str]]] = {
    "asr": _probe_asr,
    "tts": _probe_tts,
    "voice_text": _probe_voice_text,
    "gemini_live_audio": _probe_live_audio,
    "gemini_live_transport": _probe_live_transport,
    "local_voice": _probe_local_voice,
}


_LEGACY_SETTINGS = {
    "asr": (("local_voice_asr_runtime",), frozenset({"rust", "native"})),
    "tts": (("local_voice_tts_runtime",), frozenset({"rust", "native"})),
    "voice_text": (("voice_text_rust_enabled",), frozenset({"1", "true", "yes", "on"})),
    "local_voice": (("local_voice_runtime",), frozenset({"rust", "native"})),
}


class NativeFlagResolver:
    """Resolve native feature flags from injected settings/environment/probes."""

    def __init__(
        self,
        *,
        environ: Mapping[str, str] | None = None,
        probes: Mapping[str, Callable[[], tuple[bool, str]]] | None = None,
    ) -> None:
        # Keep os.environ live by default so runtime overrides remain observable.
        self._environ = environ
        self._probes = dict(_DEFAULT_PROBES)
        self._settings_provider: Callable[[], Any] | None = None
        if probes:
            self._probes.update(probes)

    def set_settings_provider(self, provider: Callable[[], Any] | None) -> None:
        if provider is not None and not callable(provider):
            raise TypeError("settings provider must be callable")
        self._settings_provider = provider

    @staticmethod
    def normalize_component(component: str) -> str:
        value = str(component or "").strip().casefold()
        value = _COMPONENT_ALIASES.get(value, value)
        if value not in _COMPONENT_ENV:
            raise ValueError(f"Unknown native Voice component: {component!r}")
        return value

    def _environment(self) -> Mapping[str, str]:
        return self._environ if self._environ is not None else os.environ

    @staticmethod
    def _setting_value(settings: Any, component: str) -> tuple[bool, bool, str]:
        if not isinstance(settings, Mapping):
            return False, False, ""
        configured = settings.get("voice_native_components")
        if isinstance(configured, Mapping) and component in configured:
            raw = configured[component]
            if isinstance(raw, Mapping):
                raw = raw.get("enabled")
            parsed = _as_bool(raw)
            if parsed is not None:
                return True, parsed, "settings"
        if component in _LEGACY_SETTINGS:
            keys, true_values = _LEGACY_SETTINGS[component]
            for key in keys:
                if key not in settings:
                    continue
                raw = settings.get(key)
                if isinstance(raw, str):
                    return True, raw.strip().casefold() in true_values, "legacy"
                parsed = _as_bool(raw)
                if parsed is not None:
                    return True, parsed, "legacy"
        return False, False, ""

    def resolve(self, component: str, settings: Any = None) -> NativeFlagState:
        if settings is None and self._settings_provider is not None:
            try:
                settings = self._settings_provider()
            except Exception:
                settings = None
        key = self.normalize_component(component)
        env_key = _COMPONENT_ENV[key]
        environ = self._environment()
        raw_env = environ.get(env_key)
        if raw_env is not None and str(raw_env).strip() != "":
            parsed = _as_bool(raw_env)
            if parsed is None:
                enabled, source = False, "environment"
                config_reason = f"{env_key} has an invalid boolean value"
            else:
                enabled, source = parsed, "environment"
                config_reason = ""
        else:
            has_setting, setting_value, setting_source = self._setting_value(settings, key)
            if has_setting:
                enabled, source = setting_value, setting_source
                config_reason = ""
            else:
                enabled, source = False, "default"
                config_reason = ""

        probe = self._probes.get(key)
        if probe is None:
            available, availability_reason = False, "No availability probe is registered"
        else:
            try:
                available, availability_reason = probe()
                available = bool(available)
                availability_reason = str(availability_reason or "")
            except Exception as exc:  # capability probing must never break app startup
                available = False
                availability_reason = f"Availability probe failed: {type(exc).__name__}: {exc}"

        effective = enabled and available
        reason = config_reason
        if not reason and not available:
            reason = availability_reason or "Native component is unavailable"
        if not enabled and reason:
            reason = f"Disabled by configuration; {reason}"
        elif not enabled and not reason:
            reason = "Disabled by configuration"
        return NativeFlagState(
            component=key,
            enabled=enabled,
            available=available,
            effective=effective,
            source=source,
            reason=reason,
            environment_key=env_key,
        )

    def resolve_all(self, settings: Any = None) -> dict[str, NativeFlagState]:
        return {name: self.resolve(name, settings) for name in _COMPONENT_ENV}


_default_resolver = NativeFlagResolver()


def resolve_native_flags(settings: Any = None) -> NativeFlagResolver:
    """Return the shared resolver; optional settings are supplied at each lookup."""
    return _default_resolver


def set_native_settings_provider(provider: Callable[[], Any] | None) -> None:
    """Provide shared app settings for legacy call sites that cannot pass them explicitly."""
    _default_resolver.set_settings_provider(provider)


def resolve_native_flag(component: str, settings: Any = None) -> NativeFlagState:
    return _default_resolver.resolve(component, settings)
