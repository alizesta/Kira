"""Qt-free Voice backend boundary.

The package keeps imports lightweight; Qt is not used here.
"""
from .contracts import (
    DeviceStatus,
    EndpointId,
    EngineStatus,
    Levels,
    RouteState,
    VoiceBackend,
    VoiceError,
    VoiceEvent,
)
from .rust import RustVoiceBackend
from .routing import (
    VOICE_SETTINGS_SCHEMA_VERSION,
    VoiceRouteDecision,
    apply_versioned_voice_settings,
    resolve_voice_route,
    versioned_voice_settings_snapshot,
)
from .native_flags import (
    NativeFlagResolver,
    NativeFlagState,
    resolve_native_flag,
    resolve_native_flags,
    set_native_settings_provider,
)
from .settings_map import (
    VOICE_SETTING_KEYS,
    VOICE_SETTING_SPECS,
    apply_page_values,
    apply_voice_settings,
    collect_page_values,
    voice_settings_snapshot,
)

__all__ = [
    "DeviceStatus",
    "EndpointId",
    "EngineStatus",
    "RustVoiceBackend",
    "Levels",
    "NativeFlagResolver",
    "NativeFlagState",
    "RouteState",
    "VOICE_SETTING_KEYS",
    "VOICE_SETTING_SPECS",
    "VoiceBackend",
    "VoiceRouteDecision",
    "VOICE_SETTINGS_SCHEMA_VERSION",
    "VoiceError",
    "VoiceEvent",
    "apply_page_values",
    "apply_versioned_voice_settings",
    "apply_voice_settings",
    "collect_page_values",
    "resolve_native_flag",
    "resolve_voice_route",
    "resolve_native_flags",
    "set_native_settings_provider",
    "voice_settings_snapshot",
    "versioned_voice_settings_snapshot",
]
