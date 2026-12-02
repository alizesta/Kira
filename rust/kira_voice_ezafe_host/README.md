# kira-voice-ezafe-host

Persistent, process-isolated Persian ezafe inference worker.

## Runtime design

- Runs the quantized `abreza/persian-ezafe-albert` ONNX model in its own executable process.
- Uses the matching fast-tokenizer `tokenizer.json` through Rust `tokenizers`, including byte offsets and the same 512-token maximum as the Python reference.
- Uses the pinned `ort = 2.0.0-rc.10` / ONNX Runtime 1.22 build. It is isolated from Python's independently installed ONNX Runtime to avoid loading two ORT builds into one process.
- Accepts model and tokenizer paths from Kira's shared Hugging Face cache. It does not download, bundle, or redistribute model weights.
- Uses JSON Lines on stdin/stdout. The first line is a readiness response containing cold-load milliseconds. Each later response contains the transformed text and inference milliseconds. Diagnostics are not written to stdout.
- A single mutable ONNX session is owned by the worker loop. Requests are serialized; Piper and the audio callback do not call the ORT session directly.

## Build

From the repository root on Windows:

```powershell
scripts\build_rust_extension.bat
```

This builds the worker at `rust/target/release/kira_voice_ezafe_host.exe`.

The owner-managed Cargo build is required before enabling the Rust backend. The agent does not run Cargo build/test/clippy or CI.

## Opt-in

The Python bridge keeps its existing Python/ONNX fallback as the default. To use the native worker after building it:

```powershell
$env:KIRA_TTS_EZAFE = "1"
$env:KIRA_TTS_EZAFE_RUST = "1"
```

Optionally set `KIRA_VOICE_EZAFE_HOST` to an explicit worker executable path.

When `KIRA_TTS_EZAFE_RUST=1`, the voice path does not import `transformers`; initialization or inference failure returns the source text unchanged and does not block Piper. A failed initialization is retried with bounded exponential backoff (5 seconds to 300 seconds). Set `KIRA_TTS_EZAFE_RUST=0` to restore the Python reference backend.

## Model licensing and acceptance

No weights are bundled. The inspected Hugging Face model card and repository metadata do not declare a model license, so the owner must verify the model's terms before distribution or production enablement. Keep the native backend opt-in until the owner has checked:

1. Cargo build and worker startup on the target Windows machine.
2. Exact insertion-position parity against `tests/fixtures/persian_ezafe_gold.json`.
3. Cold-load and per-call timings reported by `kira.voice` / `kira.persian_ezafe.status()`.
4. Failure fallback behavior with the model cache unavailable and the worker executable missing.

The Python backend remains available for rollback and reference comparison.
