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
