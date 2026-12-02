# kira-voice-asr-host

Persistent, process-isolated native Shenava Koochik offline CTC recognizer.

## Process boundary

- Uses the upstream `sherpa-onnx = 2.0.3` Rust API in a separate worker executable. Python, Qt, CPAL/WASAPI and the audio runtime do not load Sherpa/ONNX Runtime into their process.
- Configures the same inference contract as Kira's current Python path: NeMo CTC, CPU provider, 16 kHz, 80 feature dimensions and `KIRA_ASR_THREADS` clamped to 1–8 (default 4).
- Uses model and token paths passed by the Python supervisor from Kira's shared Hugging Face cache. The worker does not download, bundle or redistribute models.
- Stdout is JSON Lines only. The first message is a readiness handshake; each request returns a typed result with job ID, turn epoch, text, error code and inference duration.
- Shenava is offline CTC. This worker advertises final-transcript support only; it does not claim streaming partial transcripts. The Python supervisor rejects a host that advertises partial support.
- Requests are serialized within one process. A supervisor owns the inference deadline and cancels an active native decode by terminating the worker process. Capture runs on a separate thread and does not wait for inference.
- Input is bounded to 25 seconds to match the runtime VAD contract, must be mono F32 at 16 kHz, and must contain finite values.

## Runtime selection and limits

The native backend is deliberately opt-in until the Windows owner build and model
compatibility checks pass:

- Set `KIRA_ASR_RUST=1` to select this native host. When unset or false, Kira keeps
  using the existing Python Sherpa-ONNX adapter.
- `KIRA_ASR_THREADS` selects 1–8 CPU inference threads (default 4).
- `KIRA_ASR_TIMEOUT_SECONDS` selects the inference deadline (default 30 seconds,
  clamped to 5–120 seconds). A timeout kills the isolated host; the next request
  starts a fresh process from the already-cached model.
- `KIRA_VOICE_ASR_HOST` optionally overrides the executable path. Otherwise Kira
  resolves the release binary under `rust/target/release`.
- The Python Listener uses a bounded background inference queue and continues
  draining microphone blocks while offline CTC runs. The current utterance queue
  and capture-to-host handoff are still supervised from Python; moving the scheduler
  fully into the Rust runtime remains a Task 4 integration item.

## Protocol

Readiness:
```json
{"kind":"ready","ok":true,"inference_ms":123.4}
```

Transcribe request:
```json
{"op":"transcribe","job_id":12,"turn_epoch":4,"sample_rate":16000,"samples":[0.0,0.1]}
```

Final transcript response:
```json
{"kind":"result","ok":true,"job_id":12,"turn_epoch":4,"text":"سلام","inference_ms":45.6}
```

Shutdown request: `{"op":"shutdown"}` or close stdin.

## Build and verification

The Windows owner build script produces `rust/target/release/kira_voice_asr_host.exe`. The crate uses the upstream Sherpa-ONNX Rust wrapper and native library through the shared `kira-voice-asr-protocol` workspace crate; clean Windows linking, model compatibility, and exact Persian transcript parity remain owner probes. No build, model load, inference benchmark, or audio fixture was run by the agent.

Do not enable the native ASR backend until the owner build and Python-vs-Rust Shenava corpus check pass. The Python adapter remains the rollback path during migration.
