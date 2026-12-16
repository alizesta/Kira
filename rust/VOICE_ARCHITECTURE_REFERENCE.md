# Rust Voice Architecture and Migration Evidence

> Consolidated voice-engine spike, Rust voice architecture, Gemini Live protocol exploration and stack audit. These are design/assessment records; they do not imply that every proposed component is implemented or accepted.


---

# Source: `rust/GEMINI_LIVE_PROTOCOL_SPIKE.md`

# Gemini Live Native Transport — Protocol & Feasibility Spike (Task 6B)

**Branch:** `new-main`  
**Date:** 2026-12-02  
**Status:** Protocol/source review and opt-in Rust/Tokio transport implementation complete; owner build, parity, TLS and Windows acceptance remain pending.  
**Scope:** Record the wire contract and implementation boundary for the native transport. The Rust path remains opt-in; the Python SDK remains the production default until owner acceptance.

## 1. Decision summary

**GO — implement a direct Gemini Developer API WebSocket transport in Rust/Tokio, behind an explicit opt-in and the existing Task 6A device owner.** Do not assume an official Google Rust Live SDK exists. Use the documented JSON WebSocket protocol directly.

Keep the Google GenAI Python SDK path as the default rollback until the native transport passes wire-parity, reconnect, Windows TLS, and hardware acceptance. Task 6B must not change Local ASR, Piper/Kitten synthesis, or route-selection policy.

The transport is a network/session owner, not an audio-device owner:
- Reuse the existing `kira_voice_live_bridge` and `kira_voice_runtime` device owner.
- In the final native path, the Rust transport worker reads capture packets from the Rust runtime and submits received PCM directly to its playback queue. Python must not shuttle PCM between the device bridge and network bridge.
- Python remains responsible for UI, camera/screen frame production, settings/provider selection, and translating typed Rust events into existing Qt signals.
- Network I/O, JSON/base64 work, reconnect timers, and message pacing run on Tokio worker tasks. No network, allocation, JSON parsing, or blocking operation is allowed in CPAL callbacks.

## 2. Gemini Developer API endpoint and wire format

Kira currently uses a Google AI Studio / Gemini Developer API key from the selected Google provider. The documented raw WebSocket endpoint is:

```text
wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key=<URL-ENCODED-API-KEY>
```

The endpoint is the Gemini Developer API `v1beta` surface, not the Vertex AI regional `aiplatform.googleapis.com` endpoint. The model resource in setup is `models/<model-id>`. The first WebSocket text frame must contain `setup`; the client must wait for `setupComplete` before sending any other client message.

All application messages are UTF-8 JSON text frames using the documented camelCase field names. Audio/video bytes are base64 inside JSON `Blob` objects; they are not raw binary WebSocket frames and not protobuf binary serialization. Parse server messages as JSON and ignore unknown fields for forward compatibility.

### Client message envelope

Exactly one top-level message type is sent per frame:

| Field | Purpose | Kira use |
|---|---|---|
| `setup` | Initial session configuration; first frame only | Required |
| `realtimeInput` | Streaming audio, video, or text | Audio and JPEG video |
| `clientContent` | Ordered conversation-history content | Not needed for normal live microphone streaming; optional future history seeding |
| `toolResponse` | Function-call results | No Live tools are currently configured; preserve a typed unsupported/forward-compatible event boundary |
| `contextUpdate` | Mid-session system instruction/tool update on models that support it | Not required for initial parity; do not assume all selected models support it |

### Server message envelope

Handle each field independently; unknown fields must not terminate the session.

| Field | Required behavior |
|---|---|
| `setupComplete` | Mark the connection ready; only now start sending input |
| `serverContent` | Process model audio parts, nested input/output transcriptions, `interrupted`, `generationComplete`, and `turnComplete` |
| Top-level `inputTranscription` / `outputTranscription` | Accept transcript fragments independently of `serverContent`; aggregate by role and flush on the matching server turn completion |
| `sessionResumptionUpdate` | Update or invalidate the current opaque resumption handle |
| `goAway` | Begin proactive reconnect using the latest valid handle and the supplied `timeLeft` |
| `toolCall` / `toolCallCancellation` | Preserve as typed protocol events; no Kira Live tool execution is enabled by this task |
| `usageMetadata` / `voiceActivity` | Optional diagnostics/events; absence is normal |

## 3. Setup configuration parity

The Rust setup payload must preserve the current Python `build_live_connect_config()` behavior and the current settings:
- `model = "models/" + selected_model`
- `generationConfig.responseModalities = ["AUDIO"]`
- `systemInstruction.parts[].text` from the current active character/system prompt
- `speechConfig.voiceConfig.prebuiltVoiceConfig.voiceName` from `gemini_voice`; preserve the current language code when configured
- `inputAudioTranscription` and `outputAudioTranscription`
- `realtimeInputConfig.automaticActivityDetection` with current start/end sensitivity, 40 ms prefix padding and 480 ms silence duration
- `realtimeInputConfig.activityHandling = START_OF_ACTIVITY_INTERRUPTS`
- `realtimeInputConfig.turnCoverage = TURN_INCLUDES_ONLY_ACTIVITY`
- `proactivity.proactiveAudio` only when enabled and supported by the selected model. Kira currently excludes `gemini-3.1-flash-live-preview` from this config.

Enable `sessionResumption` in setup for the native transport. Also enable default `contextWindowCompression.slidingWindow = {}` when the supplied config does not already define it; preserve an explicit caller-provided compression policy. This supports long-running sessions while retaining a model-specific setup compatibility gate. Do not silently add unsupported model fields; compare the serialized setup and verify every selectable model before cutover.

## 4. Realtime audio and video

### Audio input

- PCM signed 16-bit little-endian, mono, 16 kHz.
- Existing Task 6A packet: 640 samples = 1,280 bytes = 40 ms.
- JSON shape: `realtimeInput.audio` with `mimeType: "audio/pcm;rate=16000"` and base64 `data`.
- Pace from the Rust capture clock at 40 ms intervals. Do not send a backlog as a burst after a slow network write.
- Use a bounded queue; discard the oldest pending audio under sustained congestion so latency does not grow without bound. Count dropped packets and expose the count as telemetry.
- When capture is intentionally stopped while automatic VAD is enabled, send `realtimeInput.audioStreamEnd = true` to flush server-side audio. Normal Local/Live route transitions must not close the shared microphone unexpectedly.

### Audio output

- Decode `serverContent.modelTurn.parts[].inlineData.data` from base64.
- Expected PCM is signed 16-bit little-endian, mono, 24 kHz.
- Preserve sample alignment; reject or explicitly trim an incomplete final sample rather than passing malformed PCM to the device owner.
- Submit decoded samples directly to the existing Rust playback queue. Do not create a second output stream or a second unbounded queue.
- Keep the current 60-packet / 2.4-second output bound as the initial compatibility ceiling; stale audio is discarded on interruption and on a non-resumable session reset.

### Video input

- Continue accepting JPEG frames from the existing Python vision/UI path.
- Send one image per `realtimeInput.video` message with `mimeType: "image/jpeg"`.
- Preserve the existing maximum of 1 frame/second and 128 KiB per JPEG; the video queue remains one-slot/drop-oldest.
- Do not move screen capture, privacy/allowlist checks, JPEG encoding, or UI permissions into the transport.
- Audio and video are concurrent realtime streams; the API does not promise a total order between modalities. Use one bounded send scheduler to prevent concurrent WebSocket writes, but do not claim cross-modality ordering.

## 5. Interruption, turn completion and transcription

- On `serverContent.interrupted == true`, advance the shared playback epoch immediately and discard queued/tail audio. This must use the Task 6A shared epoch; do not wait for the next network or playback poll.
- Distinguish `generationComplete` from `turnComplete`. The former means generation ended; the latter means the server turn is complete (and may be delayed while playback is being accounted for).
- Input and output transcriptions may arrive independently of audio/model parts; do not assume strict event ordering. Accumulate final transcript fragments by role and emit the same `(role, text)` contract currently used by `GeminiLiveWorker`.
- Preserve `languageCode` when available for diagnostics, but do not change the existing transcript UI contract in this task.
- A barge-in must never stop microphone capture. Only stale playback is cancelled.

## 6. GoAway and session resumption

- Store the latest `sessionResumptionUpdate.newHandle` only when `resumable == true` and the handle is non-empty. Treat a non-resumable update as invalidating the previous handle; never resume from a stale checkpoint.
- Treat the handle as opaque, sensitive, in-memory session state. Do not log it, persist it in settings, or send it to analytics.
- On `goAway`, read `timeLeft`, stop scheduling stale output, and establish the replacement connection early enough to finish setup before the server closes the old connection. Keep the Rust audio device owner alive throughout the handoff.
- The replacement setup carries `sessionResumption.handle`. A successful resume continues the existing server-side context; do not replay already-consumed audio or duplicate transcript turns.
- If there is no valid handle, or the server rejects resumption, start a fresh session only under the explicit reconnect policy and emit a recoverable session-reset event. Do not silently claim context continuity.
- Initial implementation should use standard handle-based resumption. Transparent resumption/replay (including `lastConsumedClientMessageIndex`) is a separate gated enhancement: it requires protocol confirmation for the selected Gemini Developer API models, a bounded replay log, exact message-index accounting, and duplicate-free tests. Do not enable transparent replay speculatively.
- Google documents resumption handles as valid for two hours after session termination. Treat expired/invalid handles as a fresh-session condition, not as a fatal audio-device error.

## 7. Reconnect and failure policy

Use a single session state machine: `Disconnected → Connecting → AwaitSetup → Ready → Resuming/Backoff → Stopped`. One Tokio session task owns both split WebSocket halves and serializes all sends while selecting incoming frames, paced microphone packets, queued video frames and cancellation. The audio and video inputs remain bounded; no concurrent writer can reorder or race WebSocket sends.

- Reconnect proactively on `goAway`; also recover from transient network loss, WebSocket abnormal closure, and retryable server errors.
- Use bounded exponential backoff with jitter and a maximum attempt budget. Reset the budget only after a stable session interval, not after a successful TCP/WebSocket handshake alone.
- Keep device capture alive while reconnecting. The capture queue stays bounded and drops old audio; do not replay stale microphone audio after reconnect unless transparent resumption is separately implemented and accepted.
- Flush pending output and advance the playback epoch on disconnect so old audio cannot play after a new session starts.
- Treat invalid API key/authentication, unsupported model/configuration, malformed setup, and non-retryable policy/protocol errors as fatal. Treat transient network failures and retryable server failures as recoverable. Preserve the original error code/message in a typed event; never turn an error into silent-success.
- Add a receive/turn watchdog so a connected-but-silent session can be surfaced and recovered according to policy; it must distinguish normal proactive-audio silence and `waitingForInput` from a genuinely stalled turn.
- Shutdown must cancel all Tokio tasks, close the WebSocket, flush output, and release the Rust device owner exactly once.

## 8. API-key and transport security

- Read the key only from the already-selected Google provider in Kira's settings. Do not add a second key store or silently choose a different provider.
- For the Gemini Developer API raw WebSocket endpoint, the documented standard-key method is the URL query parameter `?key=`; URL-encode it correctly. Never print the complete URL, key, authorization value, or resumption handle in logs, errors, panic messages, or telemetry. Redact query credentials from tracing.
- Keep TLS certificate validation enabled. The Windows trust-store/proxy behavior of the selected Rust WebSocket TLS backend is an explicit owner probe.
- The desktop app currently connects server-to-server from the user's machine using its existing provider key. Ephemeral tokens are primarily recommended for client-to-server deployments and require a trusted backend to provision them; Kira has no such token-provisioning backend in this path. Do not invent one as part of Task 6B. Revisit ephemeral tokens if a trusted Kira backend is introduced.
- Do not persist the API key, raw audio, video frames, or session handle in the tracker/logs.

## 9. Rust implementation boundary and dependency candidates

No official Rust Gemini Live SDK is assumed. The opt-in bridge currently declares these dependency constraints in `rust/kira_voice_live_bridge/Cargo.toml`:
- `tokio = "1"`: async runtime and cancellation-aware worker tasks.
- `tokio-tungstenite = "0.26"` with `rustls-tls-native-roots`: TLS WebSocket client.
- `futures-util = "0.3"`: split sink/stream and asynchronous stream utilities.
- `serde_json = "1.0"`: JSON message envelopes and forward-compatible parsing.
- `base64 = "0.22"`: JSON Blob encoding/decoding.
- `url = "2.5"`: URL-safe API-key query encoding.

These are manifest constraints, not a fully resolved lockfile. Exact patch versions, MSRV compatibility, transitive licenses and Windows native-root/proxy behavior remain owner review items. Rustls is selected to avoid an OpenSSL packaging dependency; Cargo.lock has not been regenerated by the agent.

Proposed boundary:
- A Rust `GeminiLiveTransport` owns WebSocket lifecycle, setup serialization, bounded outbound queues, send pacing, receive parsing, session handles, reconnect policy and typed events.
- The existing Rust audio runtime remains the only device owner; the transport calls its internal packet interfaces directly.
- PyO3 exposes start/stop, send-video-frame, update/replace session config only where supported, drain-events and telemetry. It does not expose PCM packets to Python.
- Event payloads include Connected, Reconnecting, SessionResumed, SessionReset, Transcript, PlaybackInterrupted, Usage, RecoverableError, FatalError and Stopped. Events contain no API key, resumption handle, or PCM.

## 10. Required parity and acceptance probes

Before enabling the native transport by default:
1. Compare Python SDK setup configuration with the raw Rust `setup` JSON for every selectable model, including the 3.1 no-proactivity exception.
2. Verify setup handshake timeout, rejection, wrong model, invalid key, malformed/unknown server fields and clean close.
3. Verify continuous 16 kHz audio, 24 kHz output, sample alignment, 40 ms pacing, bounded queues, backpressure and no catch-up bursts.
4. Verify JPEG 1 FPS/128 KiB cap and that video permissions/disable events immediately clear queued frames.
5. Verify input/output transcript fragments, out-of-order transcript messages, `interrupted`, `generationComplete`, `turnComplete`, and proactive-audio silence.
6. Simulate `goAway` with different `timeLeft` values, resumable and non-resumable checkpoints, successful resumption, expired/rejected handles and fallback to a new session.
7. Simulate transient disconnects, DNS/TLS failures, server 5xx, rate limiting, auth failure, malformed frames, receive stalls and cancellation during connect/reconnect.
8. Verify microphone capture remains active and playback epoch flush is immediate across reconnect and barge-in.
9. Verify Windows x64/MSVC TLS roots, proxy behavior, clean shutdown, repeated start/stop and no leaked tasks/streams.
10. Compare transcript/audio/turn behavior with the Python SDK path on the same models/settings; record first-audio latency and reconnect duration.

**No build, test, network session, TLS probe, model session, Windows hardware run or benchmark was performed for this spike.** All probes above remain owner/implementation gates.

## 11. Implementation progress (2026-12-02)

The first implementation slice is now present on `new-main`:

- Added `GeminiLiveTransport` in `rust/kira_voice_live_bridge/src/transport.rs`, exposed through PyO3. It owns the existing `LiveAudioRuntime` and a Tokio worker; the WebSocket sink has a single owner and network work is outside device callbacks.
- Added raw Gemini Developer API `v1beta` WebSocket setup/authentication, JSON text frames, base64 audio/video, setup handshake, 40 ms input pacing, variable-chunk output reassembly into exact 960-sample packets, 1 FPS bounded JPEG handoff, transcription aggregation, turn-completion events and immediate shared-epoch interruption.
- Added standard session resumption, stale-handle rejection fallback, `goAway.timeLeft`-aware reconnect, bounded jittered exponential retry (five attempts; budget reset after a stable 30-second session), a 45-second response watchdog after input transcription, cancellation-aware connect/setup/backoff/send deadlines, and fatal propagation of device/runtime failures.
- Static hardening: stop now cancels an established but silent WebSocket session; incoming WebSocket message/frame limits are enforced at the protocol layer (8 MiB); streamed output packets are accepted only for the current shared playback epoch; both nested and top-level transcript event shapes are handled; interrupted frames cannot enqueue stale model audio.
- Native setup is derived from the existing Google GenAI Pydantic config using JSON-mode camelCase serialization, then Rust adds session resumption and default sliding-window context compression only when no explicit compression config exists.
- Added opt-in Python routing via `KIRA_GEMINI_LIVE_TRANSPORT_RUST=1`. The Python worker retains UI/video/privacy handling and consumes typed JSON events; it does not exchange PCM with the native transport. The Google GenAI Python SDK route remains the default.
- Added Rust unit tests for exact PCM packet reassembly/padding/interruption flush, API-key URL encoding, setup/resumption payload, reconnect duration parsing and retry classification, plus Python tests for opt-in and SDK setup serialization. Updated the Windows build helper to import-smoke-check both PyO3 classes.
- Added candidate dependencies in `rust/kira_voice_live_bridge/Cargo.toml`: `base64 0.22`, `futures-util 0.3`, `tokio 1`, `tokio-tungstenite 0.26` with `rustls-tls-native-roots`, and `url 2.5`. Exact resolved versions/transitive licenses remain subject to owner Cargo.lock generation and review.
- Static source review only. No Rust/Python tests, Cargo build, Clippy, Cargo.lock generation, PyO3 import, TLS connection, Google Live session, reconnect simulation, Windows device test or benchmark was executed. Native mode remains opt-in and is not accepted for production cutover.

## References

- [Gemini Live API overview](https://ai.google.dev/gemini-api/docs/live) — transport, audio/video formats and implementation approaches.
- [Raw WebSocket quickstart](https://ai.google.dev/gemini-api/docs/live-api/get-started-websocket) — Gemini Developer API endpoint, API-key query parameter, setup-first handshake, JSON/base64 audio/video and server message examples.
- [Live API WebSocket reference](https://ai.google.dev/api/live) — setup, realtime input, server content, transcription, interruption, GoAway, resumption and proactivity fields.
- [Session management](https://ai.google.dev/gemini-api/docs/live-api/session-management) — connection lifetime, GoAway and handle-based resumption.
- [Ephemeral tokens](https://ai.google.dev/gemini-api/docs/live-api/ephemeral-tokens) — short-lived credentials and constrained Live setup.
- [Google Gen AI Python SDK](https://github.com/googleapis/python-genai) — current Kira reference transport/API behavior.


---

# Source: `rust/VOICE_ENGINE_SPIKE.md`

# Voice Engine & Dependency Feasibility Spike (Task 0B)

**Branch:** `new-main`  
**Date:** 2026-12-02  
**Status:** Source/documentation review complete; all executable probes are **OWNER PROBE PENDING**.  
**Method:** Inspected the current Kira voice stack, Cargo workspace, architecture/audit documents, upstream project documentation and upstream source/license files. No local build, native probe, audio-device test, model download or hardware benchmark was run. No production behavior or Cargo dependency was changed.

## Executive decisions

| Area | Decision | Confidence / gate |
|---|---|---|
| Sherpa-ONNX / Shenava ASR | **GO — preferred Rust integration**, using the upstream `sherpa-onnx` Rust crate or C API behind an engine-host boundary. | Upstream has maintained Rust examples and Windows x64 support. Exact `OfflineRecognizer::from_nemo_ctc` parity, DLL packaging and MSVC linking remain owner probes. |
| Piper / Mana TTS | **CONDITIONAL / NO-GO for in-process redistribution by default.** Keep the current Python route until license and native-host decisions are accepted. | Current upstream Piper distribution is GPL-3.0; eSpeak-NG is GPL-3.0. Confirm the exact deployed Piper revision, phonemizer linkage and Mana voice/model license before bundling. A separate process is a technical isolation boundary, not a legal workaround. |
| Kitten TTS | **NO-GO as a Persian replacement. GO only as optional English engine** if its exact model/license is approved. | Kira currently documents/routes Kitten as English-only. The upstream project code is Apache-2.0, but model weights have separate licenses. No direct Rust API for the current `kittenml` Python runtime was established. Sherpa-ONNX has separate English Kitten TTS examples, which do not establish Persian support or parity with Kira's installed Kitten path. |
| Persian Ezafe ALBERT | **CONDITIONAL GO** for Rust `tokenizers` + ONNX Runtime, behind a non-fatal worker. | Fast-tokenizer offsets are required and the existing code depends on them. Model-card license, exact output parity and runtime coexistence are unverified. Keep Python fallback until golden-vector and owner probes pass. |
| ONNX Runtime | **Do not load multiple uncoordinated ORT builds into the same process.** Prefer one pinned ABI/runtime per process; isolate incompatible/native-risk engines in a persistent worker process. | Sherpa's Rust crate supports static/shared linking; the current Kira Python packages independently depend on ONNX Runtime. Exact Sherpa/Piper/Kitten/ALBERT runtime versions and DLL identities are not pinned together. |
| Windows audio backend | **GO — CPAL/WASAPI as the first backend candidate**, with a small Windows notification adapter for hot-plug. | CPAL documents WASAPI support on Windows 10+ and MSRV 1.85 in current upstream. CPAL enumeration alone is not a sufficient hot-plug contract; use Windows endpoint notifications and debounced re-enumeration/reopen. |
| Engine hosting | **Hybrid, process-isolated native inference; device runtime remains the single in-process device owner.** | Protects capture/device ownership from inference crashes and DLL/runtime collisions. IPC protocol and packaging are later implementation work; no production behavior changes in 0B. |

## 1. Sherpa-ONNX and Shenava

**Current Kira path:** `kira/local_voice.py` calls the Python `sherpa_onnx` binding and `OfflineRecognizer.from_nemo_ctc`. The audited configuration is 16 kHz audio, 80 feature dimensions, CPU provider and 1–8 threads (default 4). Shenava is an offline CTC model; the current listener's optional partial preview re-decodes the utterance and is disabled by default.

**Evidence:** The upstream [sherpa-onnx repository](https://github.com/k2-fsa/sherpa-onnx) documents Windows x64 and Rust support. Its [Rust API examples](https://github.com/k2-fsa/sherpa-onnx/tree/master/rust-api-examples) use the maintained `sherpa-onnx` crate (upstream example currently declares 2.0.3), and demonstrate static or shared native linking. The project also exposes a C API and C API examples. Upstream project license is Apache-2.0.

**Decision:** Prefer the upstream Rust API where the Nemo CTC configuration exactly covers the current Shenava model. If the Rust wrapper does not expose a required option, use the upstream C API through a narrow FFI adapter rather than creating a new inference implementation. Keep all inference off the device callback and behind a typed worker boundary.

**Owner probes required:**
- Build a minimal Windows MSVC Rust program against the selected crate/release and load the exact Shenava model/configuration.
- Compare the Rust and Python outputs on a fixed Persian audio corpus (transcript, sample rate, feature dimension, CPU provider, thread count).
- Verify native DLL/static-library packaging on a clean Windows machine and shutdown/repeated-create behavior.
- Verify the actual model/weights license and retain its attribution/terms.

**Go/no-go:** GO for integration design; production cutover is blocked on the above probes and golden parity.

## 2. Piper, Persian phonemization and Mana

**Current Kira path:** `requirements-voice-local.txt` installs `piper-tts`; `kira/local_voice.py` uses the Python Piper wrapper. The configured Persian voice is Mana. The current pipeline consumes Piper WAV output and performs sentence/clause handling in Python.

**Evidence:** The current upstream [OHF-Voice/piper1-gpl](https://github.com/OHF-Voice/piper1-gpl) carries GPL-3.0 terms. [eSpeak-NG](https://github.com/espeak-ng/espeak-ng) also carries GPL-3.0 terms. Piper's native C++ implementation and the phonemizer path therefore need a distribution-level license review; the existence of a Rust binding or process boundary does not remove those obligations.

**Decision:** Do not statically or dynamically link Piper/eSpeak-NG into the proprietary Kira executable until the owner explicitly accepts the licensing consequences or selects a suitably licensed alternative. Preserve the current Python integration as a compatibility route. If approved, host Piper in its own long-lived worker process and exchange typed synthesis requests/results; do not invoke synthesis from an audio callback.

**Owner probes / evidence still needed:**
- Identify the exact installed `piper-tts` version, source revision, native binaries and whether eSpeak-NG/`piper-phonemize` is linked or spawned.
- Inspect the Mana model's `.onnx` and `.onnx.json` license/redistribution terms.
- Confirm Persian phonemization output and sidecar handling against existing Kira golden vectors.
- Confirm the upstream native API and Windows packaging for the exact selected revision.

**Go/no-go:** Conditional only. No Piper Cargo dependency is approved or added by this spike.

## 3. Kitten TTS

**Current Kira path:** `requirements-voice-kitten.txt` and `requirements-voice-kitten-engine.txt` install the optional Python Kitten stack; Kira's current architecture/audit explicitly routes Persian/Arabic text to Piper and treats Kitten as English-only.

**Evidence:** [KittenML/KittenTTS](https://github.com/KittenML/KittenTTS) states that repository code is Apache-2.0, while model repositories carry separate terms. Its newer Kitten TTS 2 family has multilingual model variants, but those are not evidence that Kira's currently installed 0.8 engine or selected weights support Persian. Sherpa-ONNX's Rust examples include English Kitten TTS examples, but that is a distinct integration route and does not prove equivalence with Kira's current Python package.

**Decision:** Keep Kitten optional and English-only for the current migration. Do not make it the Persian voice engine or bundle a new Kitten TTS 2 model in this task. If later evaluated, select one exact model and check its model-card license separately from the Apache-2.0 code license.

**Owner probes required:** exact model/license audit, Windows CPU load/synthesis probe, output-format parity and confirmation of language coverage for the exact chosen weights.

**Go/no-go:** NO-GO for Persian replacement; conditional GO for the existing optional English route.

## 4. ONNX Runtime strategy (Sherpa, Piper, Kitten, Ezafe)

Kira's Python dependency sets currently include `onnxruntime>=1.20,<2`; Sherpa's native binaries may carry or link their own ONNX Runtime build; Piper and Kitten have independent native/runtime packaging; Ezafe currently imports `onnxruntime` directly. Treating all of these as one interchangeable DLL without checking the ABI and packaging is unsafe.

The Rust `ort` wrapper is a candidate for the ALBERT Ezafe model, but its current upstream main branch targets ONNX Runtime 1.31 and Rust 1.92. Kira's Rust workspace declares Rust 1.85. Therefore **do not take the latest `ort` release blindly**: select and pin a release compatible with the workspace MSRV and with the chosen ONNX Runtime binary, or defer the Rust Ezafe adapter.

**Chosen strategy:**
1. Device I/O and real-time queues live in the single `kira_voice_runtime` owner process.
2. Native inference runs in a persistent engine-host process when its library/runtime version differs, has uncertain crash behavior, or carries a separate license boundary.
3. Within one engine-host process, load one explicitly pinned ONNX Runtime build only. Do not mix a Sherpa statically bundled ORT with an unrelated dynamically loaded ORT in the same process unless the owner probe proves the exact combination safe.
4. Keep Python Ezafe/Piper/Kitten fallbacks until the corresponding Rust worker passes parity and Windows packaging checks.
5. Record the exact crate version, native ORT version, DLL filename/hash, architecture and model license in the task that introduces each dependency.

**Owner probes required:** determine the ORT version and linkage mode shipped by each currently installed Python wheel/native Sherpa package; build a small Windows host with the chosen `ort` version; verify no duplicate/conflicting ORT DLLs are loaded; test repeated initialization/shutdown and worker crash recovery.

## 5. Persian Ezafe ALBERT and tokenizer

**Current Kira path:** `kira/persian_ezafe.py` loads `abreza/persian-ezafe-albert` from the shared Hugging Face cache, uses `transformers.AutoTokenizer(..., use_fast=True)` with offset mappings, truncates to 512 tokens, and runs a CPU ONNX session. It is explicitly non-fatal: on any initialization/inference error, original text is returned. Retry cooldown is bounded.

**Decision:** `tokenizers` is the correct Rust tokenizer candidate because the port requires fast-tokenizer offset mappings; a tokenizer that only returns token IDs is insufficient. Keep the same model revision, truncation, offsets, word-span mapping, trailing punctuation rules and fallback semantics. Run inference through the single pinned ONNX runtime chosen above, preferably in an engine-host process until runtime coexistence is proven.

**Owner probes required:** inspect the exact model repository license and files; compare token IDs/offset mappings and insertion positions against the existing Persian golden corpus; confirm Windows CPU ONNX loading and no network access after cache warmup.

**Go/no-go:** Conditional GO after model license, runtime pin and exact offset parity are established.

## 6. Windows capture/playback: CPAL, WASAPI and hot-plug

**Evidence:** [CPAL](https://github.com/RustAudio/cpal) is a low-level Rust audio I/O library. Its upstream documentation lists WASAPI as the Windows default backend, Windows 10+ support and Rust 1.85 MSRV for WASAPI. It provides device enumeration, default input/output lookup and stream callbacks. The documented API is not, by itself, a complete endpoint hot-plug notification contract.

**Decision:** Start with CPAL's WASAPI backend for capture and playback. Keep device enumeration and opening inside the Rust device owner. Add a Windows-specific `IMMNotificationClient` notifier (or a debounced polling fallback if the COM notification adapter proves too risky) to signal endpoint changes; the notifier must not perform stream work itself. On invalidation, close/reopen on a worker thread, preserve the existing first-callback watchdog and retry the Windows default once.

Do not enable ASIO for the default path: it adds driver/SDK and LLVM/Clang packaging requirements and is not needed to meet the current Windows WASAPI contract.

**Owner probes required:** enumerate default and explicit endpoints; simultaneous full-duplex capture/playback; USB/Bluetooth disconnect/reconnect; default-device change; endpoint opens but callback never arrives; `AUDCLNT_E_DEVICE_INVALIDATED`; clean shutdown. Confirm callback behavior is bounded and allocation-free with the runtime's preallocated buffers.

**Go/no-go:** GO as the first backend candidate, subject to Windows owner probes before Task 2 production integration.

## 7. Candidate dependency and license register

Versions below are candidate pins/observations, not additions to Cargo.toml. Resolve exact compatible versions in the implementation task after owner probes.

| Component | Candidate / observed version | License evidence | Decision |
|---|---|---|---|
| `sherpa-onnx` | Upstream Rust example currently uses 2.0.3 | Apache-2.0 upstream project | Preferred ASR integration; pin after Windows probe |
| `cpal` | Upstream Sherpa example uses 0.16; current CPAL upstream is 0.19 / MSRV 1.85 | Apache-2.0 | Start with 0.16-compatible API review; select exact pin in Task 2 |
| `ort` | Current upstream main targets ORT 1.31 / Rust 1.92 | MIT OR Apache-2.0 | Do not use current main with workspace Rust 1.85; pin compatible release after ABI probe |
| `tokenizers` | Version not pinned | Apache-2.0 upstream project | Candidate for offsets; verify MSRV and parity |
| Piper | Current OHF upstream | GPL-3.0 | Conditional; legal/distribution review required |
| eSpeak-NG | Current upstream | GPL-3.0 | Conditional; legal/distribution review required |
| KittenTTS code | Current KittenML upstream | Apache-2.0 | Code license does not grant model-weight rights |
| Kitten model weights | Exact Kira model not yet identified in this spike | Separate model-card terms | Pending exact model selection |
| Ezafe ALBERT weights | `abreza/persian-ezafe-albert` | Model-card license not yet verified | Pending; do not redistribute until checked |
| Shenava weights | Exact model revision not captured in this spike | Model-card license not yet verified | Pending; do not redistribute until checked |
| Windows notifier | Windows SDK COM API / `windows` crate | Windows crate license to verify at pin time | Keep optional, isolated adapter |

No Cargo dependency was added. The existing `kira_voice_runtime` crate remains dependency-free.

## 8. Risk closure / gates

- **R1 — Multiple ONNX Runtime copies/versions:** Decision recorded: one pinned runtime per process; isolate incompatible native engines. Exact binaries and ABI remain owner-probe pending.
- **R2 — Piper/eSpeak-NG copyleft and phonemizer:** Decision recorded: no in-process redistribution/linking by default; require explicit license acceptance or alternative engine. Exact Mana/phonemizer distribution terms remain pending.
- **R3 — Sherpa Rust/C API and Windows native packaging:** Decision recorded: prefer maintained upstream Rust API, C API fallback; verify exact Shenava Nemo CTC parity and MSVC deployment with owner probes.
- **Hot-plug:** CPAL/WASAPI plus Windows endpoint notification adapter selected as candidate; owner device probe required.
- **No measured claims:** no latency, throughput, quality or memory improvement is claimed.

## 9. Owner probe checklist (not run by agent)

- [ ] Windows MSVC build of minimal Sherpa Rust Nemo-CTC recognizer.
- [ ] Shenava Python-vs-Rust transcript parity corpus.
- [ ] Piper native API, Mana model license and Persian phonemization check.
- [ ] Kitten exact model license and Windows CPU probe (English-only).
- [ ] Ezafe tokenizer offset parity, model license and ONNX DLL compatibility.
- [ ] CPAL full-duplex, hot-plug, default-device change and invalidation recovery.
- [ ] Capture remains alive when an inference worker is deliberately terminated.
- [ ] Confirm all shipped DLLs, model weights and sidecar files have recorded versions, hashes and licenses.


---

# Source: `rust/VOICE_RUST_ARCHITECTURE_FA.md`

# معماری Voice Runtime بومی کیرا (Rust)

> **وضعیت:** طراحی مرجع. هیچ عدد عملکردی اندازه‌گیری نشده است (قانون ۱۵ تراکر)؛ همه‌ی اعداد «هدف طراحی» هستند.
> **بروزرسانی:** ۲۰۲۶-۱۲-۰۲ · **شاخه:** `new-main`
> **اسناد مرتبط:** `PROJECT_TRACKER.md` (قوانین و تسک‌ها)، `VOICE_STACK_AUDIT.md` (وضعیت فعلی + نقشه‌ی مهاجرت)، `PYTHON_BRIDGE.md` (قرارداد PyO3 موجود).

---

## 1. هدف و انتظار واقع‌بینانه

**مشکل (از Task 0):** دو پشته‌ی جدا برای صدا (Local و Gemini Live)، هر دو با callback و صف پایتونی؛ پخش محلی با Qt؛ بعد از هر جمله‌ی TTS یک پروسه‌ی `ffmpeg` برای pitch و چند بار encode/decode‌ی WAV؛ ezafe با `transformers` فقط برای tokenizer؛ تشخیص barge-in با تخمین پایتونی سطح خروجی.

**هدف:** یک صاحب دستگاه، callback امن، barge-in بدون AEC، حذف پردازش‌های بیهوده‌ی هر جمله، مرز خطای مشخص، و امکان rollback.

**انتظار صادقانه:** مدل‌ها (sherpa-onnx، Piper، ALBERT) از قبل native هستند؛ سرعت inference با Rust تغییر نمی‌کند. سود از این‌ها می‌آید: تأخیر پس‌پردازش هر جمله، پایداری دستگاه، تأخیر barge-in، حافظه/زمان شروع (حذف `transformers`)، و ساعت پخش دقیق برای لب‌زنی.

## 2. نمای لایه‌ها

```
┌──────────────────── Python (Qt / برنامه) ────────────────────────┐
│ UI · تنظیمات · LLM/شخصیت/حافظه · voice_application (facade نازک)  │
└──────▲──────────── commands ───────┬──── events + levels ─────────┘
       │ PyO3 (catch_unwind، بدون PCM) │
┌──────┴────────────────────────────▼───────────────────────────────┐
│ kira_voice_runtime                                                 │
│  runtime/   session · turn-epoch · routing(Local|Live) · recovery  │
│  turn/      segmenter · hold/merge · تصمیم barge-in                │
│  asr/       EngineHost → sherpa-onnx                               │
│  tts/       صف جمله · SentenceSynth → piper | kitten | cloud-wav   │
│  playback/  mixer · scheduler · flush · level tap                  │
│  dsp/       resampler · gain · pitch(WSOLA) · denoise(اختیاری)     │
│  devices/   capture · playback · endpoint identity · hot-plug      │
│  providers/ gemini_live (6A bridge · 6B transport اختیاری)         │
│  cache/ · telemetry/                                               │
└──────▲─────────────────────────────────────────────────────────────┘
       │ وابستگی کتابخانه‌ای
┌──────┴──────────────────────────────────────────────────────────┐
│ kira_voice_text  (بدون وابستگی صوتی؛ rlib + PyO3 اختیاری)        │
│ normalize · اعداد/تاریخ · جمله‌بند · prosody · PCM/WAV · ezafe   │
└──────────────────────────────────────────────────────────────────┘
```

`kira_voice_text` عمداً جدا از runtime است تا (الف) بدون انتظار برای Task 1/2 شروع شود، (ب) از پایتون هم مستقیم صدا زده شود و اولین بهبودها زود برسند، (ج) تست‌پذیری خالص داشته باشد.

## 3. تصمیم‌های معماری

| # | تصمیم | دلیل / پیامد |
|---|---|---|
| A1 | Rust صاحب دستگاه، زمان‌بندی، DSP، turn-taking، پخش؛ پایتون فقط کنترل | قوانین ۱۱–۱۲ تراکر |
| A2 | **ساعت نمونه‌ای واحد:** همه‌ی زمان‌ها (VAD، پخش، level، barge-in) بر اساس شمارنده‌ی نمونه‌ی همان stream؛ ساعت دیواری فقط برای telemetry | سنکرون دقیق لب‌زنی و barge-in بدون drift |
| A3 | **Turn epoch:** هر نوبت یک `u64`؛ بالا رفتن epoch = لغو synthesis، خالی‌کردن صف پخش و بی‌اعتبارشدن نتایج دیررس | حذف «صدای کهنه بعد از barge-in» |
| A4 | **Barge-in بدون AEC:** مرجع سطح خروجی از **tap داخل callback پخش** (نمونه‌های واقعاً تحویل‌شده به دستگاه، با جبران latency خروجی) می‌آید، نه تخمین پایتونی | قانون ۱۴؛ ابتدا همان منطق فعلی `Segmenter` (parity)، فقط با مرجع دقیق‌تر |
| A5 | **PCM هرگز بین مرحله‌ها WAV نمی‌شود.** بافر `f32`/`i16` با فرمت تایپ‌دار؛ WAV فقط مرز کش/فایل‌ورودی است؛ envelope در همان گذر محاسبه می‌شود | حذف ۳–۴ بار encode/decode فعلی |
| A6 | **pitch/gain داخل پروسه** (WSOLA/تغییر نرخ برای ±۰.۵۵ semitone)؛ `ffmpeg` از مسیر عادی حذف | حذف spawn پروسه برای هر جمله؛ پذیرش کیفیت با A/B شنیداری مالک |
| A7 | **منطق خالص ← parity-first:** هر تابع پایتونی منتقل‌شده با golden-vector تولیدشده از پیاده‌سازی فعلی پایتون | رفتار فارسی (ZWNJ، اعداد، «می‌خوام») بی‌سروصدا عوض نشود |
| A8 | **میزبانی موتورهای inference پشت trait** (`EngineHost`، `SentenceSynth`)؛ استراتژی (in-process / پروسه‌ی جدا) در **Spike 0B** تصمیم می‌شود | ریسک: چند `onnxruntime` در یک پروسه، crash بومی، لایسنس GPL Piper |
| A9 | **رویداد، نه فریم:** پایتون فقط `drain_events()` و `poll_levels()` | بدون GIL روی مسیر real-time |
| A10 | **Gemini Live مرحله‌ای:** 6A (دستگاه مشترک، ترنسپورت SDK پایتون می‌ماند) سپس 6B اختیاری (ترنسپورت Rust) | شبکه‌ایه؛ Rust سرعت اضافه نمی‌کند، ولی مالکیت دستگاه یکی می‌شود |
| A11 | **مرز خطا:** panic، timeout یا خطای موتور هرگز capture را نمی‌کشد و از مرز PyO3 رد نمی‌شود | بخش ۱۲ |

## 4. مدل thread و ایمنی real-time

| Thread | مجاز | ممنوع |
|---|---|---|
| Device callbacks (ورودی/خروجی) | کپی نمونه از/به ring از پیش‌تخصیص‌یافته، gain اتمی، شمارش نمونه، epoch اتمی، level tap | allocate، قفل blocking، I/O، log همزمان، Python |
| DSP worker | resample، VAD، segmenter، denoise اختیاری | blocking طولانی، شبکه |
| ASR worker | decode نهایی/preview (قابل لغو) | دست‌زدن به callback |
| TTS workers | synthesis، ezafe، prosody، کش | callback |
| Tokio (Live 6B) | WebSocket، pacing | callback |
| Notifier | بیدار کردن پایتون (خارج از RT) | — |

ابزار: SPSC ring (`rtrb` کاندید)، resampler (`rubato` کاندید)، backend (`cpal`/WASAPI کاندید)، **allocation guard** در تست‌ها (`assert_no_alloc` کاندید) تا قانون ۱۱ ماشینی چک شود؛ همه‌ی کاندیدها پیش از افزودن در تسک مربوطه ثبت و تأیید می‌شوند (قانون ۹).

## 5. جریان داده‌ها

**ضبط محلی:** `mic (device rate) → ring → [DSP] resample→16k mono f32 → blocks 512 نمونه (parity با 32ms فعلی) → Segmenter → segment → ASR worker → FinalTranscript`. بلوک سخت‌افزار، فریم DSP و بسته‌ی provider **سه مفهوم جدا** هستند (Local: 32ms، Live: 40ms).

**TTS محلی:** `متن → kira_voice_text (clean/normalize/اعداد/جمله) → صف جمله (prefetch=2) → [ezafe] → SentenceSynth (Piper/Kitten/cloud-WAV) → PCM + envelope → کش → صف پخش → mixer → خروجی`.

**Live:** `mic → ring → فریم ۴۰ms int16/16k → provider`؛ `provider → PCM 24k → ring → mixer → خروجی`. بدون ASR/Piper (قانون: duplex بومی).

## 6. `kira_voice_text`

| ماژول | مبدأ پایتون | نکته |
|---|---|---|
| `normalize` | `local_voice.normalize_persian_tts_text`، `speech_text.normalize_fa` | NFC، ZWNJ، نگاشت اصطلاحات فنی (`_PERSIAN_TTS_TERMS`) |
| `numbers` | `voice_prosody.expand_persian_numbers` | اعداد، ساعت، تاریخ جلالی/میلادی، حفظ شناسه‌های فنی |
| `split` | `speech_split.StreamSplitter/split_sentences/strip_think` | استریمی، مرز امن |
| `clean` | `voice.clean_for_speech` + `leak_guard` | ایموجی، لینک، مارک‌داون، بلوک‌های تحلیلی |
| `turn_text` | `speech_text` (`is_hallucination`، `grace_for`، `merge_text`، `clean_transcript`) | حروف ربط فارسی، سقف نگه‌داری ۴۰s |
| `prosody` | `voice_prosody.resolve_prosody` + جداول احساس→سبک | ۴۰ احساس، ترکیب ۰.۷۸/۰.۲۲، clamp |
| `pcm` | `join_wavs_with_pauses`، `prepend_wav_silence`، `_envelope` | سکوت **ابتدای** جمله‌ی بعدی (نه انتها) حفظ شود |
| `effects` | `apply_audio_effects` | gain + pitch داخل پروسه (A6) |
| `ezafe` (Task 1C) | `persian_ezafe` | ONNX + `tokenizers` (هسته‌ی Rust همان tokenizer HF ⇒ offsetها یکسان) |

**روش parity:** corpus متنی (جمله‌های واقعی کیرا، اعداد/تاریخ، ZWNJ، ایموجی، لینک) ← خروجی پایتون به‌صورت JSON در repo ← تست Rust همان را مقایسه می‌کند. تست‌ها را مالک اجرا می‌کند. برای pitch: مقایسه‌ی عددی (طول، RMS، طیف) + A/B شنیداری مالک.

## 7. Turn-taking و ASR

- `Segmenter` با همان پارامترهای فعلی (calibration ۱۲ بلوک، onset ۳، pre-roll ۱۲، tail ۶، حداقل ۳۰۰ms، سقف ۲۵s، باند ۱۰۰–۴۰۰۰Hz، hysteresis) منتقل می‌شود؛ بهبودها فقط با شواهد اندازه‌گیری.
- **Hold/merge** (نگه‌داشتن جمله تا مکث تمام شود، `grace_for`، اتصال قطعه‌ها) داخل `turn/` می‌آید و از `kira_voice_text::turn_text` استفاده می‌کند؛ پایتون فقط `FinalTranscript` نهایی را می‌گیرد.
- Shenava آفلاین CTC است. تناقض فعلی (`partial_transcripts` در capabilities ولی preview پیش‌فرض خاموش و حداکثر یکبار) باید صریح حل شود: یا preview روی ASR worker با لغو واقعی، یا ثبت ظرفیت به‌عنوان «غیرفعال». هرگز decode کامل روی thread ضبط.
- خطاهای مدل با همان کدهای `ASRError` (`runtime_missing`، `model_missing`، `runtime_incompatible`، `inference_failed`، …) برگردانده می‌شوند تا UI فعلی بی‌تغییر بماند.

## 8. خط لوله‌ی TTS و کش

- صف جمله با `PREFETCH=2`، retry و لغو بر اساس epoch (معادل `run_with_retry` + generation فعلی).
- **`ProfileSnapshot`** غیرقابل‌تغییر برای هر جمله: `character_id`، engine، voice، rate، prosody. تغییر تنظیمات وسط نوبت روی جمله‌ی در حال ساخت اثر نمی‌گذارد (جلوگیری از نشت بین kira/ren/mika).
- `SentenceSynth` یک trait: Piper، Kitten (فقط متن غیرعربی/فارسی)، و `cloud-wav` (جایگزین `speak_with_synthesizer` برای Gemini Cloud TTS).
- **کش:** content-addressed؛ کلید شامل نسخه‌ی کش، امضای مدل، rate، prosody، «سکوت ابتدایی»، متن. فرمت `wav + json(envelope, sha256, frames, sample_rate)` با اعتبارسنجی فعلی؛ در صورت تغییر فرمت، نسخه‌ی کش bump می‌شود (کش قدیمی نامعتبر، نه خراب).
- `play_file` (WAV کاربر) با همان صف و envelope تقریبی.

## 9. پخش، barge-in و level tap

- Mixer فقط منبع‌های فعال را جمع می‌کند؛ هر منبع resampler خودش را دارد (Piper = نرخ مدل، Live = 24k).
- **Flush:** callback در هر بلوک epoch اتمی را می‌خواند؛ epoch تغییر کرده ⇒ سکوت + رها کردن ring. هدف < ۱۰۰ms از تصمیم تا سکوت (هدف طراحی، قانون ۱۵).
- **Level tap:** RMS نمونه‌های تحویل‌شده، با جبران latency خروجی، در یک اتمی. دو مصرف‌کننده: (۱) مرجع barge-in، (۲) لب‌زنی آواتار (`poll_levels()` در ۴۰ms، همسان `HOP_MS`). برای TTS محلی envelope از قبل (A5) با ایندکس ساعت پخش خوانده می‌شود؛ برای Live: RMS زنده.
- زیرساخت آواتار آینده (Live2D و…) فقط همین `poll_levels()` و رویدادهای احساس/نوبت را می‌گیرد؛ رندر در پایتون می‌ماند (قانون ۱۰).
- گزینه‌ی کاربری `barge_in=false` (میکروفون **به‌انتخاب کاربر** هنگام صحبت کیرا mute) حفظ می‌شود؛ mute خودکار اضافه نمی‌شود.

## 10. Gemini Live

- **6A:** دستگاه مشترک Rust؛ SDK/WebSocket پایتون می‌ماند؛ پایتون فقط بسته‌های ۴۰ms را از/به ring می‌گیرد/می‌دهد (≈۲۵ بسته در ثانیه، بدون DSP). این یک **استثنای مستند** برای «پایتون PCM لمس نکند» است تا 6B.
- **6B (اختیاری، فقط با تأیید مالک و اندازه‌گیری):** ترنسپورت Rust/Tokio. SDK رسمی Rust نداریم ⇒ ابتدا spike پروتکل: setup، realtime audio/video (JPEG ≤۱fps، ≤۱۲۸KB)، interruption، transcription ورودی/خروجی، `go_away`، proactive audio، reconnect.
- صف‌ها: ورودی ≈۴۸۰ms، خروجی ≈۲.۴s؛ سیاست overflow = حذف قدیمی‌ترین (صدای تازه مهم‌تر).

## 11. قرارداد Python ↔ Rust

**Commands:** `start/stop`، `set_route`، `select_devices`، `update_settings(snapshot نسخه‌دار)`، `speak(text, character_id, emotion, voice)`، `stream_text(full_text, final)`، `play_file`، `interrupt`، `set_character_profile`.
**Events (`drain_events(max)`):** `UserSpeechStarted`، `PartialTranscript`، `FinalTranscript`، `NoiseRejected`، `BargeIn`، `TtsStarted/Finished/Cancelled`، `TtsSentenceFailed`، `RouteChanged`، `DeviceStatus`، `LiveState`، `LiveTranscript`، `Error{code, recoverable}`.
**Levels (اتمی):** `input_level()`، `output_level()`.
همه‌ی رویدادها `turn_epoch` و `character_id` (در جایی که معنی دارد) دارند. تنظیمات فعلی (`mic_device`، `output_device`، `mic_gain`، `voice_*`، `character_tts_profiles`، …) بی‌تغییر خوانده می‌شوند؛ هر schema جدید فقط با لایه‌ی ترجمه.

## 12. مرز خطا و بازیابی

- هر ورودی PyO3 با `catch_unwind`؛ panic ⇒ رویداد `Error`، نه crash.
- هر فراخوانی موتور روی worker با **deadline**؛ timeout ⇒ نتیجه دور ریخته، موتور `degraded`، capture ادامه.
- crash بومی (segfault در ONNX) قابل catch نیست ⇒ اگر Spike 0B خطر را بالا بداند، موتور در **پروسه‌ی جدا** میزبانی می‌شود.
- دستگاه: `AUDCLNT_E_DEVICE_INVALIDATED`/قطع ⇒ باز کردن مجدد روی default با backoff؛ **first-callback watchdog** (رفتار فعلی ۲ثانیه + یک تلاش روی default) حفظ می‌شود.
- Live ⇒ Local طبق `voice_local_fallback` (رفتار فعلی)، بدون باز کردن دستگاه دوم.

## 13. Telemetry

مدت callback، سن و عمق صف، افت ورودی/underrun خروجی، زمان resample/DSP، زمان `normalize/ezafe/pitch`، زمان ASR/TTS، first-audio، تأخیر barge-in، تأخیر level tap. ذخیره‌ی P50/P95/P99 + high-water در یک **diagnostic ring** قابل export (JSON) برای مالک؛ بدون log همزمان در callback.

## 14. شناسه‌ی دستگاه

ورودی فعلی host-API-aware و خروجی بر اساس نام Qt است. `EndpointId = {host_api, name, index?}` یکسان برای هر دو؛ تنظیمات قدیمی (`mic_device` اسم PortAudio، `output_device` توضیح Qt) خوانده و به نزدیک‌ترین endpoint نگاشت می‌شوند؛ ناموفق ⇒ default ویندوز (رفتار فعلی).

## 15. ثبت ریسک و دروازه‌ها

| ریسک | شدت | کاهش |
|---|---|---|
| چند `onnxruntime` (sherpa، Piper، ALBERT) در یک پروسه ویندوز | بالا | Spike 0B: نسخه‌ی مشترک یا میزبانی جدا |
| phonemizer فارسی (espeak-ng) و لایسنس Piper (به‌نظر GPL؛ تأیید شود) | بالا | Spike 0B قبل از Task 5 |
| API بومی sherpa-onnx از Rust (C API / crate موجود) | متوسط | Spike 0B |
| hot-plug در `cpal` (رویداد ندارد تا جایی که می‌دانم) | متوسط | `IMMNotificationClient` یا polling با debounce (Task 2) |
| کیفیت pitch داخل‌پروسه | کم/متوسط | A/B شنیداری مالک؛ fallback `ffmpeg` تا تأیید |
| پروتکل Live بدون SDK Rust | متوسط | 6A اول؛ 6B اختیاری |
| تغییر رفتار Persian text | متوسط | golden corpus (A7) |

## 16. گراف وابستگی تسک‌ها

```
T0 ✔ ─┬─ T0B (spike موتورها) ────────────────┐
      ├─ T1 ─ T2 ─┬─ T3 ─ T4 (نیازمند 0B) ───┤
      │           ├─ T5 (نیازمند 1B, 0B) ────┼─ T7 ─ T8
      │           └─ T6A ─ [T6B اختیاری] ────┤
      └─ T1B ─ T1C (ezafe، نیازمند 0B) ──────┘
```
T0B، T1 و T1B هم‌زمان قابل شروعند.

## 17. معیار پذیرش معماری

۱. یک صاحب دستگاه در هر حالت. ۲. callback بدون allocation/قفل (با allocation guard). ۳. barge-in بدون AEC/mute خودکار با مرجع دقیق. ۴. parity corpus برای متن/prosody/segmenter. ۵. `ffmpeg` و `transformers` از مسیر عادی صدا حذف. ۶. panic/timeout/قطع دستگاه ⇒ بدون توقف capture. ۷. rollback به مسیر پایتون تا تأیید مالک. ۸. تنظیمات و پروفایل‌های kira/ren/mika بی‌تغییر و بدون نشت. ۹. اعداد فقط از اندازه‌گیری مالک. ۱۰. هر ریسک بخش ۱۵ یا بسته شده یا با تصمیم ثبت‌شده.


---

# Source: `rust/VOICE_STACK_AUDIT.md`

# Kira Voice Stack Audit — Task 0

**Branch:** new-main  
**Audited head:** 54cb79d0b9ead84e725e4993a9842098c04ef8ba  
**Date:** 2026-12-02  
**Method:** GitHub source inspection. No local build, unit test, audio-device test or hardware benchmark was run. No production code changed.

## Executive finding

Kira currently has two separate audio-device stacks:

1. Local Voice: Python sounddevice microphone input → Python queue → NumPy VAD/segmentation → synchronous Sherpa-ONNX/Shenava inference → Python application. TTS is synthesized through Python Piper/Kitten wrappers and played by Qt QAudioSink.
2. Gemini Live: a separate Python QThread/asyncio worker opens its own sounddevice input and output streams, sends/receives audio through Google GenAI Live, and plays returned PCM in a PortAudio callback.

The UI stops the Local listener before opening Gemini Live, so the current design avoids intentionally running two microphone streams at once. It is a sequential hand-off between two independent stacks, not a shared device owner.

The Rust workspace currently contains kira-core, emotional_engine and memory_engine. There is no voice/audio crate and no audio-specific Rust dependency. Existing Rust extension crates already use PyO3 0.30.1 and maturin, providing a project precedent for the future bridge.

## 1. Ownership map

| Concern | Current source | Current execution owner |
|---|---|---|
| Input device discovery/identity | kira/audio_devices.py | Python + sounddevice/PortAudio |
| Local microphone capture | kira/listener.py::Listener.run | Python QThread + PortAudio callback |
| Local input buffering | Listener queue.Queue(maxsize=64) | Python |
| Input gain/clip | Listener callback | NumPy in Python callback |
| VAD/endpointing | kira/vad.py::Segmenter | Python + NumPy |
| Noise reduction | kira/noise_reduction.py::SpectralNoiseReducer | Python + NumPy FFT |
| ASR lifecycle/routing | kira/asr_manager.py::ASRManager | Python |
| Shenava inference | kira/local_voice.py::transcribe_shenava | Python wrapper + native sherpa-onnx |
| Local resampling | kira/local_voice.py::_resample_mono_float32 | NumPy linear interpolation |
| Transcript cleanup/grace | kira/speech_text.py and Listener | Python |
| Piper synthesis | kira/local_voice.py | Python Piper binding + native runtime |
| Kitten synthesis | kira/kitten_tts.py | Python Kitten + ONNX Runtime |
| Sentence streaming/prefetch/cancel | kira/voice.py::Speaker | Python threads/conditions |
| Local output playback | kira/voice.py::_PcmPlayer | Qt QAudioSink |
| Gemini Live capture/playback | kira/gemini_live.py::GeminiLiveWorker | Python QThread + sounddevice |
| Gemini audio queues | Gemini worker | Python queue / asyncio.Queue |
| Gemini transport | Gemini worker _run_session | Google GenAI SDK + Python asyncio |
| Gemini Cloud TTS | kira/gemini_tts.py | Python Google GenAI SDK, then Speaker |
| TTS profile/backend routing | kira/tts_bridge.py | Python |
| Application lifecycle | kira/app/voice_application.py | Python |
| UI lifecycle/device controls | kira/ui/main_window_runtime_voice.py and voice settings | Python/Qt |
| Rust/PyO3 baseline | rust/emotional_engine, rust/memory_engine | Rust; no audio functions found |

## 2. Local capture, VAD and ASR

- Listener is a Qt QThread. It initializes ASR before opening the microphone.
- Local input is mono float32 at 16,000 Hz with blocksize 512 samples = 32 ms.
- audio_devices.open_input_stream waits up to two seconds for the first callback. If the selected endpoint opens but produces no callback, it closes it and retries the Windows default once.
- The PortAudio callback copies channel 0, optionally applies NumPy gain/clipping, and puts the block into queue.Queue(maxsize=64). On overflow it removes the oldest block and retries the newest.
- The Listener worker consumes blocks and runs Segmenter. Final ASR inference is synchronous on this same Listener worker thread.
- Segmenter uses 16 kHz/512-sample blocks, 12 calibration blocks (~384 ms), 3 onset blocks (~96 ms), 12 pre-roll blocks (~384 ms), 6 tail blocks (~192 ms), 300 ms minimum voiced audio and 25 s maximum segment.
- VAD uses NumPy FFT energy in 100–4000 Hz, adaptive noise floor and hysteresis. Barge-in compares mic level with Kira's playback-level estimate.
- SpectralNoiseReducer calibrates from quiet frames and denoises a completed segment before ASR; it is not a continuous callback filter.
- Shenava is loaded through sherpa_onnx.OfflineRecognizer.from_nemo_ctc at 16 kHz, 80 feature dimensions, CPU provider and 1–8 threads (default 4). This is an offline CTC recognizer, not a genuine streaming recognizer.
- ASRManager's Shenava adapter advertises partial_transcripts, but Listener disables partial preview by default because preview re-decodes the entire active utterance and blocks its capture consumer. When explicitly enabled, the current code permits at most one preview per utterance. Resolve this capability mismatch in Task 4.
- Local resampling for non-16 kHz sources uses NumPy interpolation. Live mic capture is already requested at 16 kHz.

## 3. Local TTS and playback

- Speaker owns sentence splitting, bounded prefetch, retry, temporary/cache files, generation-based cancellation and Qt playback coordination.
- Synthesis runs in Python worker threads. Sentences are synthesized ahead of playback within a bounded prefetch window.
- Piper uses Python piper bindings and produces WAV. Python assembles clause/sentence pauses and optional emotion prosody.
- Kitten uses its ONNX CPU path and produces WAV; it is documented as English-only. Persian/Arabic text is routed to Piper.
- Local playback uses Qt QAudioSink and Qt QMediaDevices for output selection/fallback. Local capture and local playback therefore have different owners/APIs: PortAudio input and Qt output.
- Speaker's generation counter invalidates old synthesis and queued playback. Rust must preserve this cancellation behavior with a turn epoch and stale-output flush.
- Per-character TTS profiles live in character_tts_profiles. Preserve character_id, engine/model/voice, rate, volume and emotion isolation.

## 4. Gemini Live

- GeminiLiveWorker is a separate Qt QThread with its own asyncio loop and Google GenAI Live session.
- It opens mono int16 sounddevice input at 16 kHz and output at 24 kHz.
- Both provider packet sizes are 40 ms: 640 input frames and 960 output frames.
- Input queue capacity is 12 chunks (~480 ms); output queue capacity is 60 chunks (~2.4 s). Overflow drops the oldest chunk to favor fresh audio.
- Input callback may allocate/convert using NumPy, create bytes and call loop.call_soon_threadsafe per chunk.
- Output callback takes a Python threading.Lock, drains a Python queue, concatenates bytes, allocates NumPy arrays, scales/clips and emits Qt signals. This is not an allocation-free real-time callback.
- Gemini Live preserves native duplex semantics and does not use local ASR/Piper. Preserve that separation in the Rust provider.
- Input selection uses host-API-aware device identity. Live output selection currently uses device name and falls back to system default.
- UI explicitly stops the local Listener and waits for its worker to finish before launching Gemini Live. Failure/closure can trigger configured Local fallback.
- The target architecture should replace the two stream owners with one Rust device runtime and route changes that do not reopen competing streams.

## 5. Settings compatibility

Relevant current defaults in kira/settings_schema.py:

| Setting | Current value |
|---|---|
| voice_engine | gemini_live |
| gemini_live_provider | empty provider ID; credentials remain in provider manager |
| gemini_live_model | gemini-3.8-live |
| gemini_voice | Zephyr |
| gemini_tts_model | gemini-2.5-flash-preview-tts |
| voice_local_fallback | true |
| gemini_live_proactive_audio | true |
| local_asr_partial_preview | false |
| stream_speech | true |
| voice_rate / voice_volume | 0 / 0.9 |
| output_device / mic_device | empty = Windows default |
| mic_gain | 100 |
| local_voice_asr / realtime_asr_enabled | true / true |
| local_voice_asr_backend | shenava |
| tts_engine / default_tts_backend | piper / piper |
| kitten_model | mini |
| local_voice_tts | true |
| local_voice_asr_model | SajjadMajdi/shenava-koochik-fa-int8 |
| local_voice_tts_model | empty = bundled/default voice |
| stt_language / mic_sensitivity / barge_in | fa / 100 / true |
| character_tts_profiles | per-character engine/model/voice profiles |

Keep these settings readable during migration. Introduce versioned Rust settings only with a compatibility translation layer.

## 6. Dependencies and Rust workspace

Python audio-related dependencies:
- requirements-audio.txt: sounddevice 0.5.x, Windows PyAudioWPatch 0.2.x, miniaudio 1.63.x.
- requirements-voice-local.txt: persian-speech, piper-tts, sherpa-onnx 2.x, transformers, huggingface-hub, onnxruntime, hf_xet and Pillow constraints.
- Kitten uses separate requirement files and deliberately avoids installing the large PyTorch stack.
- Gemini uses the existing Google GenAI SDK and Python asyncio transport.

Rust workspace:
- rust/Cargo.toml members: kira-core, emotional_engine, memory_engine; resolver 2.
- Existing crates use edition 2021 and Rust 1.85.
- Existing PyO3 is 0.30.1; extension crates use maturin and cdylib + rlib.
- No CPAL, Rubato, rtrb, Tokio or audio-specific Rust crate/dependency currently exists.
- Do not make the voice runtime depend on emotional_engine. Add a new independent workspace member after reviewing dependency policy.

## 7. Migration risks / decisions

1. Two independent device stacks must become one device owner; route switching must be atomic and must not create duplicate streams.
2. Current formats differ: Local input float32/16 kHz; Live input int16/16 kHz; Live output int16/24 kHz; Piper/Kitten WAV sample rates are model-specific. Use typed sample-format/rate/channel metadata.
3. Do not force provider packet size to equal hardware callback quantum: Local currently consumes 32 ms blocks while Live sends 40 ms packets.
4. Shenava currently performs offline whole-segment decode. Task 4 must either keep final decode on a worker or verify a truly streaming model/API; never fake partials by decoding the whole utterance in the capture callback.
5. Gemini output callback currently locks, allocates, uses NumPy and emits Qt signals. Rust callback should only transfer samples to/from preallocated rings; worker tasks handle DSP, events and network.
6. Denoising currently occurs on complete segments. Making it continuous changes CPU cost and audio quality; keep optional and benchmark.
7. Separate synthesis engines from output playback. Preserve Piper/Kitten and Gemini Cloud TTS contracts while moving playback scheduling into Rust.
8. Gemini Cloud TTS is request/response WAV synthesis; Gemini Live is native duplex audio. Do not merge these provider semantics.
9. Character profile snapshots must travel with each synthesis request to avoid in-flight profile races or cross-character leakage.
10. Input endpoint identity is host-API-aware; output identity is less stable/name-based. Design a common endpoint identity while keeping old settings readable.
11. No hardware latency, dropped-frame, recovery or barge-in measurements can be inferred from source. Owner must run the baseline on Windows.

## 8. Baseline procedure (owner-run; no measurements claimed)

Use the same PC, Windows audio backend, microphone/headset, output device, model, language, network and settings before/after migration. Record monotonic timestamps and sample counters.

| Metric | Measurement | Report |
|---|---|---|
| Capture callback duration | callback entry to return | P50/P95/P99/max |
| Input queue age | sample capture to consumer dequeue | P50/P95/P99/max |
| Capture-to-final-ASR | first speech sample to final transcript | P50/P95/P99 |
| Endpoint delay | last voiced sample to segment event | P50/P95/P99 |
| First TTS audio | sentence available to first audible sample | cold/warm P50/P95/P99 |
| Live first audio | accepted input to first played output PCM | P50/P95/P99 |
| Barge-in | user onset/interrupt accepted to stale output silent | P50/P95/P99 |
| Input drops / output underruns | lost input frames / unfilled output frames | count and rate |
| Device recovery | disconnect to capture/playback restored | duration and success |
| Soak stability | 30 min per route | CPU, memory, queue high-water, errors |

Workload: 10 short, 10 normal and 5 long Persian Local utterances; 10 Local barge-in trials; 10 Live turns and 10 Live barge-in trials; 10 Local↔Live route-switch cycles; device reconnect where possible; 30-minute soak per route. Keep cold and warm model results separate.

## 9. File/symbol migration map

| Existing implementation | Planned Rust destination |
|---|---|
| audio_devices.py | devices/discovery.rs, devices/capture.rs |
| listener.py::Listener | devices/capture.rs, runtime/session.rs, event bridge |
| vad.py::Segmenter | vad/detector.rs, vad/endpointing.rs |
| noise_reduction.py | dsp/noise_reduction.rs |
| asr_manager.py | asr/engine.rs |
| local_voice.py Shenava functions | asr/sherpa.rs native FFI |
| local_voice.py resampling | dsp/resampler.rs |
| local_voice.py Piper functions | tts/piper.rs native adapter |
| kitten_tts.py | tts/kitten.rs if native API is viable |
| voice.py::Speaker | tts/streaming.rs, playback/scheduler.rs, playback/interruption.rs |
| voice_prosody.py | tts/prosody.rs / DSP helpers |
| gemini_live.py::GeminiLiveWorker | providers/gemini_live/* and shared device runtime |
| gemini_tts.py | distinct cloud TTS adapter |
| tts_bridge.py | routing/tts.rs and profile contract |
| app/voice_application.py | thin Python orchestration facade |
| ui/main_window_runtime_voice.py | remains Python UI; remove device lifecycle after cutover |

## 10. Existing regression tests to preserve

Not executed during this audit:
- tests/test_audio_devices.py
- tests/test_voice_input.py
- tests/test_asr_manager.py
- tests/test_noise_reduction.py
- tests/test_local_tts_synthesis.py
- tests/test_voice_tts.py
- tests/test_voice_stop.py
- tests/test_voice_application.py
- tests/test_voice_application_wiring.py
- tests/test_gemini_live.py
- tests/test_gemini_live_models.py
- tests/test_gemini_live_video_wiring.py
- tests/test_gemini_tts.py
- tests/test_kitten_tts_runtime.py
- tests/test_voice_prosody.py
- tests/test_voice_audio_cache.py

## 11. Task 0 result / Task 1 entry conditions

Task 0 source audit is complete. It confirmed:
- two separate audio-device stacks;
- Python-owned capture/output callbacks, queues and lifecycle;
- Python/NumPy VAD, denoising and resampling;
- offline Shenava CTC inference;
- Python Piper/Kitten synthesis and Qt playback;
- character-specific TTS profiles and settings that must remain compatible;
- existing Rust/PyO3 workspace but no voice crate or audio dependencies.

Task 1 may now begin with these constraints:
1. Add an independent workspace crate, candidate path rust/kira_voice_runtime; do not depend on emotional_engine.
2. Select/document the backend and queue dependencies before adding them; evaluate Windows WASAPI behavior and callback guarantees.
3. Define typed PCM/frame/clock/overflow/shutdown contracts first, covering Local float32, Live int16 and model-specific WAV rates.
4. Keep hardware callback quantum, internal DSP frame and provider packetization separate.
5. Keep Python Local and Gemini paths as rollback until Rust parity is owner-verified.
