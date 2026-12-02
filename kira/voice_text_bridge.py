"""Opt-in bridge to the native kira_voice_text extension.

The Python implementation remains authoritative by default. Set
KIRA_VOICE_TEXT_RUST=1 (or voice_text_rust_enabled=True in a caller's
settings) only after building the optional Rust extension and accepting parity.
"""
from __future__ import annotations

import array
import functools
import importlib
import io
import os
import sys
import wave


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


def call_rust(name, *args, settings=None):
    if not rust_enabled(settings):
        return None
    module = _extension()
    function = getattr(module, name, None) if module is not None else None
    if not callable(function):
        return None
    try:
        return function(*args)
    except (RuntimeError, ValueError, TypeError, OverflowError):
        # A native parity failure must never disable the existing Python voice path.
        return None


def apply_audio_effects_wav(payload, profile, settings=None):
    if not payload or not rust_enabled(settings):
        return None
    if abs(float(profile.get("gain_db", 0.0))) < 1e-5 and abs(float(profile.get("pitch_semitones", 0.0))) < 0.025:
        return bytes(payload)
    try:
        with wave.open(io.BytesIO(bytes(payload)), "rb") as source:
            channels = source.getnchannels()
            width = source.getsampwidth()
            rate = source.getframerate()
            if source.getcomptype() != "NONE" or width != 2:
                return None
            samples = array.array("h")
            samples.frombytes(source.readframes(source.getnframes()))
        if sys.byteorder != "little":
            samples.byteswap()
        result = call_rust(
            "apply_pcm_effects_i16",
            samples.tolist(),
            int(channels),
            float(profile.get("gain_db", 0.0)),
            float(profile.get("pitch_semitones", 0.0)),
            settings=settings,
        )
        if result is None:
            return None
        output_samples = array.array("h", result)
        if sys.byteorder != "little":
            output_samples.byteswap()
        output = io.BytesIO()
        with wave.open(output, "wb") as target:
            target.setnchannels(channels)
            target.setsampwidth(2)
            target.setframerate(rate)
            target.writeframes(output_samples.tobytes())
        return output.getvalue()
    except (OSError, EOFError, ValueError, TypeError, wave.Error):
        return None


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
