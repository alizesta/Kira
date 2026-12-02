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
    output_path = Path(str(value.get("output_path") or "")).resolve()
    if not isinstance(request_id, int) or request_id <= 0:
        raise ValueError("request_id must be positive")
    if not isinstance(turn_epoch, int) or turn_epoch < 0:
        raise ValueError("turn_epoch is invalid")
    if not isinstance(sentence_index, int) or not 0 <= sentence_index <= 1_000_000:
        raise ValueError("sentence_index is invalid")
    if not isinstance(text, str) or not text.strip() or len(text) > MAX_TEXT_CHARS:
        raise ValueError("TTS text is empty or exceeds the size limit")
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
            from . import local_voice
            local_voice.ensure_tts_ready(request.get("model_path") or "")
            prosody = dict(request["prosody"])
            payload = local_voice.synthesize_persian(
                request["text"],
                request.get("model_path") or "",
                rate=request["rate"],
                prosody=prosody,
                postprocess=True,
            )
            if not isinstance(payload, (bytes, bytearray)) or not payload.startswith(b"RIFF"):
                raise RuntimeError("Piper returned an invalid WAV payload")
            if not 44 <= len(payload) <= MAX_WAV_BYTES:
                raise RuntimeError("Piper WAV payload is empty or exceeds the 64 MiB limit")
            temporary = output_path.with_name(output_path.name + ".tmp")
            with open(temporary, "wb") as stream:
                stream.write(payload)
                stream.flush()
                os.fsync(stream.fileno())
            os.replace(temporary, output_path)
            _send({
                "kind": "result", "ok": True,
                "request_id": request["request_id"],
                "turn_epoch": request["turn_epoch"],
                "sentence_index": request["sentence_index"],
                "size": len(payload),
                "sha256": hashlib.sha256(payload).hexdigest(),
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
