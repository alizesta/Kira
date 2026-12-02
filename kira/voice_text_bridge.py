"""Opt-in bridge to the native kira_voice_text extension.

The Python implementation remains authoritative by default. Set
KIRA_VOICE_TEXT_RUST=1 (or voice_text_rust_enabled=True in a caller's
settings) only after building the optional Rust extension and accepting parity.
"""
from __future__ import annotations

import functools
import importlib
import logging

from .voice_backend.native_flags import resolve_native_flag


_LOGGER = logging.getLogger(__name__)


def rust_enabled(settings=None) -> bool:
    if settings is not None:
        try:
            if "voice_text_rust_enabled" in settings:
                return bool(settings.get("voice_text_rust_enabled", False))
        except (AttributeError, TypeError):
            pass
    return os.environ.get("KIRA_VOICE_TEXT_RUST", "").strip().lower() in {"1", "true", "yes", "on"}


@functools.lru_cache(maxsize=1)
def _extension():
    try:
        return importlib.import_module("kira_voice_text")
    except ImportError:
        return None


def call_rust(name, *args, settings=None, log_failure=False):
    if not rust_enabled(settings):
        return None
    module = _extension()
    function = getattr(module, name, None) if module is not None else None
    if not callable(function):
        return None
    try:
        return function(*args)
    except (RuntimeError, ValueError, TypeError, OverflowError) as exc:
        # Keep the Python rollback path, but never hide a native processing failure.
        if log_failure:
            _LOGGER.warning("Rust voice-text operation %s failed; using Python fallback: %s", name, exc)
        return None


def apply_audio_effects_wav(payload, profile, settings=None):
    if not payload or not rust_enabled(settings):
        return None
    gain_db = float(profile.get("gain_db", 0.0))
    pitch_semitones = float(profile.get("pitch_semitones", 0.0))
    if abs(gain_db) < 1e-5 and abs(pitch_semitones) < 0.025:
        return bytes(payload)
    return call_rust(
        "apply_audio_effects_wav",
        bytes(payload),
        gain_db,
        pitch_semitones,
        settings=settings,
        log_failure=True,
    )

def new_stream_splitter(settings=None):
    if not rust_enabled(settings):
        return None
    module = _extension()
    factory = getattr(module, "StreamSplitter", None) if module is not None else None
    if not callable(factory):
        return None
    try:
        return factory()
    except (RuntimeError, TypeError):
        return None
