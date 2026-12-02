"""Long-lived Python Piper host used by the Rust TTS scheduler.

The host is deliberately isolated from Kira's UI and CPAL process because
Piper/eSpeak-NG runtime and licensing remain conditional in the architecture
spike. It exchanges bounded JSONL commands and writes WAV payloads to a
Rust-created temporary path.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import sys

MAX_LINE_BYTES = 16 * 1024 * 1024
MAX_WAV_BYTES = 64 * 1024 * 1024
MAX_TEXT_CHARS = 32_000

CACHE_VERSION = 2
CACHE_MAX_ENTRIES = 256
CACHE_MAX_BYTES = 512 * 1024 * 1024


def _atomic_write(path: Path, payload: bytes) -> None:
    temporary = path.with_name(path.name + ".tmp")
    try:
        with open(temporary, "wb") as stream:
            stream.write(payload)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
    finally:
        try:
            temporary.unlink(missing_ok=True)
        except OSError:
            pass


def _cache_identity(request: dict) -> str:
    identity = {
        "version": CACHE_VERSION,
        "character_id": request["character_id"],
        "voice_id": request.get("voice_id") or "",
        "text": request["text"],
        "model_path": request.get("model_path") or "",
        "rate": request.get("rate", 0),
        "prosody": request["prosody"],
    }
    encoded = json.dumps(
        identity, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False
    ).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def _prepare_piper_model(local_voice, request: dict) -> str:
    """Preserve the desktop path's selected-voice to Mana fallback behavior."""
    selected = str(request.get("model_path") or "").strip()
    try:
        local_voice.ensure_tts_ready(selected)
        return selected
    except Exception as selected_error:
        if not selected:
            raise
        try:
            local_voice.ensure_tts_ready("")
        except Exception as fallback_error:
            raise RuntimeError(
                "مدل Piper انتخاب‌شده آماده نشد و صدای پیش‌فرض Mana هم قابل بارگذاری نیست؛ "
                f"مدل انتخابی: {type(selected_error).__name__}: {selected_error}؛ "
                f"مدل پیش‌فرض: {type(fallback_error).__name__}: {fallback_error}"
            ) from fallback_error
        request["model_path"] = ""
        return ""


def _load_cache(cache_dir: Path, key: str) -> bytes | None:
    wav_path = cache_dir / (key + ".wav")
    meta_path = cache_dir / (key + ".json")
    try:
        metadata = json.loads(meta_path.read_text(encoding="utf-8"))
        if not isinstance(metadata, dict) or metadata.get("version") != CACHE_VERSION or metadata.get("key") != key:
            raise ValueError("cache metadata mismatch")
        if not wav_path.is_file():
            raise ValueError("cache WAV is missing")
        size = wav_path.stat().st_size
        if not 44 <= size <= MAX_WAV_BYTES or metadata.get("size") != size:
            raise ValueError("cache WAV size is invalid")
        payload = wav_path.read_bytes()
        digest = hashlib.sha256(payload).hexdigest()
        if not payload.startswith(b"RIFF") or metadata.get("sha256") != digest:
            raise ValueError("cache WAV integrity check failed")
        os.utime(wav_path, None)
        os.utime(meta_path, None)
        return payload
    except (OSError, ValueError, TypeError, json.JSONDecodeError):
        for path in (wav_path, meta_path):
            try:
                path.unlink(missing_ok=True)
            except OSError:
                pass
        return None


def _store_cache(cache_dir: Path, key: str, payload: bytes) -> None:
    if not 44 <= len(payload) <= MAX_WAV_BYTES or not payload.startswith(b"RIFF"):
        return
    try:
        cache_dir.mkdir(parents=True, exist_ok=True)
        digest = hashlib.sha256(payload).hexdigest()
        _atomic_write(cache_dir / (key + ".wav"), payload)
        metadata = json.dumps(
            {"version": CACHE_VERSION, "key": key, "size": len(payload), "sha256": digest},
            separators=(",", ":"), sort_keys=True,
        ).encode("utf-8")
        _atomic_write(cache_dir / (key + ".json"), metadata)
        entries = []
        total_bytes = 0
        # A crash between publishing the WAV and its metadata can leave an
        # orphan; remove it so the byte cap also covers interrupted writes.
        for wav_path in cache_dir.glob("*.wav"):
            if not wav_path.with_suffix(".json").is_file():
                try:
                    wav_path.unlink(missing_ok=True)
                except OSError:
                    pass
        for meta_path in cache_dir.glob("*.json"):
            wav_path = meta_path.with_suffix(".wav")
            try:
                size = wav_path.stat().st_size
                stamp = min(meta_path.stat().st_mtime, wav_path.stat().st_mtime)
            except OSError:
                try:
                    meta_path.unlink(missing_ok=True)
                except OSError:
                    pass
                continue
            entries.append((stamp, meta_path, wav_path, size))
            total_bytes += size
        entries.sort(key=lambda item: item[0])
        while len(entries) > CACHE_MAX_ENTRIES or total_bytes > CACHE_MAX_BYTES:
            _stamp, old_meta, old_wav, size = entries.pop(0)
            for old_path in (old_meta, old_wav):
                try:
                    old_path.unlink(missing_ok=True)
                except OSError:
                    pass
            total_bytes -= size
    except OSError:
        # Cache failures must never turn a valid synthesis into a failed utterance.
        return


def _publish_output(output_path: Path, payload: bytes) -> None:
    _atomic_write(output_path, payload)




def _send(payload: dict) -> None:
    sys.stdout.write(json.dumps(payload, ensure_ascii=False, separators=(",", ":"), allow_nan=False) + "\n")
    sys.stdout.flush()


def _validate_request(value: object, temp_dir: Path) -> tuple[dict, Path]:
    if not isinstance(value, dict) or value.get("op") != "synthesize":
        raise ValueError("unsupported Piper host command")
    request_id = value.get("request_id")
    turn_epoch = value.get("turn_epoch")
    sentence_index = value.get("sentence_index")
    text = value.get("text")
    character_id = value.get("character_id")
    voice_id = value.get("voice_id", "")
    output_path = Path(str(value.get("output_path") or "")).resolve()
    if not isinstance(request_id, int) or request_id <= 0:
        raise ValueError("request_id must be positive")
    if not isinstance(turn_epoch, int) or turn_epoch < 0:
        raise ValueError("turn_epoch is invalid")
    if not isinstance(sentence_index, int) or not 0 <= sentence_index <= 1_000_000:
        raise ValueError("sentence_index is invalid")
    if not isinstance(text, str) or not text.strip() or len(text) > MAX_TEXT_CHARS:
        raise ValueError("TTS text is empty or exceeds the size limit")
    if not isinstance(character_id, str) or not character_id.strip() or len(character_id) > 80 or "\\x00" in character_id:
        raise ValueError("TTS character_id is invalid")
    if not isinstance(voice_id, str) or len(voice_id) > 1024 or "\\x00" in voice_id:
        raise ValueError("TTS voice_id is invalid")
    if output_path.parent != temp_dir or output_path.suffix.lower() != ".wav":
        raise ValueError("output path is outside the Rust-owned temporary directory")
    rate = value.get("rate", 0)
    if not isinstance(rate, int) or not -50 <= rate <= 50:
        raise ValueError("Piper rate is outside the supported range")
    prosody = value.get("prosody")
    if not isinstance(prosody, dict):
        raise ValueError("prosody must be an object")
    for key, low, high in (
        ("pitch_semitones", -0.55, 0.55),
        ("length_scale", 0.5, 1.5),
        ("noise_scale", 0.5, 0.9),
        ("noise_w", 0.6, 0.95),
    ):
        number = prosody.get(key)
        if not isinstance(number, (int, float)) or not math.isfinite(number) or not low <= number <= high:
            raise ValueError(f"prosody field {key} is outside the supported range")
    model_path = value.get("model_path", "")
    if not isinstance(model_path, str) or len(model_path) > 1024 or "\x00" in model_path:
        raise ValueError("model path is invalid")
    return value, output_path


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--temp-dir", required=True)
    args = parser.parse_args()
    temp_dir = Path(args.temp_dir).resolve()
    temp_dir.mkdir(parents=True, exist_ok=True)

    try:
        from . import local_voice
        local_voice.ensure_piper_runtime()
    except Exception as exc:
        _send({
            "kind": "ready", "ok": False, "error_code": "runtime_missing",
            "error": f"{type(exc).__name__}: {exc}",
        })
        return 2

    _send({"kind": "ready", "ok": True})
    for line in sys.stdin:
        if len(line.encode("utf-8", errors="replace")) > MAX_LINE_BYTES or not line.endswith("\n"):
            _send({"kind": "result", "ok": False, "request_id": 0, "turn_epoch": 0,
                   "sentence_index": 0, "error_code": "validation_failed",
                   "error": "Piper request exceeded the bounded JSON-line limit"})
            continue
        request = {}
        output_path = None
        try:
            request = json.loads(line)
            request, output_path = _validate_request(request, temp_dir)
            cache_dir = temp_dir / "cache"
            cache_key = _cache_identity(request)
            payload = _load_cache(cache_dir, cache_key)
            cache_hit = payload is not None
            if payload is None:
                from . import local_voice
                original_model = str(request.get("model_path") or "").strip()
                model_path = _prepare_piper_model(local_voice, request)
                if model_path != original_model:
                    # The fallback voice has a different identity and must never
                    # reuse a cache entry created for the unavailable selection.
                    cache_key = _cache_identity(request)
                    payload = _load_cache(cache_dir, cache_key)
                    cache_hit = payload is not None
                if payload is None:
                    prosody = dict(request["prosody"])
                    payload = local_voice.synthesize_persian(
                        request["text"],
                        model_path,
                        rate=request["rate"],
                        prosody=prosody,
                        postprocess=True,
                    )
                if not isinstance(payload, (bytes, bytearray)) or not payload.startswith(b"RIFF"):
                    raise RuntimeError("Piper returned an invalid WAV payload")
                if not 44 <= len(payload) <= MAX_WAV_BYTES:
                    raise RuntimeError("Piper WAV payload is empty or exceeds the 64 MiB limit")
                payload = bytes(payload)
                _store_cache(cache_dir, cache_key, payload)
            _publish_output(output_path, payload)
            _send({
                "kind": "result", "ok": True,
                "request_id": request["request_id"],
                "turn_epoch": request["turn_epoch"],
                "sentence_index": request["sentence_index"],
                "size": len(payload),
                "sha256": hashlib.sha256(payload).hexdigest(),
                "cache_hit": cache_hit,
            })
        except Exception as exc:
            if output_path is not None:
                try:
                    output_path.unlink(missing_ok=True)
                    output_path.with_name(output_path.name + ".tmp").unlink(missing_ok=True)
                except OSError:
                    pass
            _send({
                "kind": "result", "ok": False,
                "request_id": request.get("request_id", 0) if isinstance(request, dict) else 0,
                "turn_epoch": request.get("turn_epoch", 0) if isinstance(request, dict) else 0,
                "sentence_index": request.get("sentence_index", 0) if isinstance(request, dict) else 0,
                "error_code": "inference_failed",
                "error": f"{type(exc).__name__}: {exc}",
            })
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
