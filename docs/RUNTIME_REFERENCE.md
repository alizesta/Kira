# Runtime Reference — Voice, Emotion, Vision and Tools

This is the maintained runtime guide for the Rust/Tauri production path. Historical spikes are not current implementation guarantees.

## 1. Runtime ownership

The single Rust Application Runtime owns lifecycle. Host owns concrete operating-system, device, filesystem, process and provider adapters. Domain crates own behavior and state. React uses the versioned UI/Core bridge; it does not call domain internals.

Runtime domains:
- Voice and audio device lifecycle.
- Kira-scoped internal Emotion state.
- Vision and desktop capture.
- Capability-based tools and system access.
- Read-only self-inspection and diagnostics.

## 2. Voice pipeline

Conceptual local voice path:

Audio device → capture/buffering → VAD/turn detection → ASR → Chat/Runtime → TTS/text preparation → playback.

- Device ownership is exclusive. A second runtime must not silently open the same capture/playback path.
- Audio callbacks and real-time threads must not perform blocking network, filesystem or model work. Use bounded queues and explicit backpressure.
- Every stream/request has an identity and cancellation path. Stop, device change, page deactivation and shutdown must prevent late results from reviving a stopped session.
- Device loss, ASR/TTS failure and provider failure are typed states; do not report success merely because a worker started.
- Keep audio buffers and queues bounded.

## 3. Local speech and text preparation

Local speech components may include the supported ASR backend, Piper TTS, Persian text/phonemization preparation and optional Ezafe processing. Availability depends on the packaged runtime and installed model assets.

- Separate recognition language, Kira's configured synthesis voice and UI language.
- Text normalization and Persian preparation must preserve meaning, names, numbers and punctuation.
- Sentence-level playback is not equivalent to true provider audio-byte streaming.
- TTS cache keys include normalized text and all voice-affecting parameters; cache growth and concurrent generation are bounded.
- Model downloads and optional runtime dependencies require explicit user consent and a disk-space check.

Do not infer that a local model is installed because its engine or configuration is present. Use actual runtime status and a playback/recognition probe.

## 4. Gemini Live

Gemini Live is a real-time voice/provider session, not a normal Chat route, local TTS engine or Live2D character system.

The adapter must preserve:
- Session identity, setup/configuration and supported modalities.
- Bounded audio input/output, transcription and turn-completion semantics.
- Interruption/barge-in, cancellation, GoAway handling and bounded reconnect/session resumption.
- Secret isolation, endpoint validation, timeouts and typed provider errors.

A protocol spike or opt-in transport is not proof of production enablement. Check current Host registration, provider settings and active tracker before claiming a model or transport is available.

## 5. Internal Emotion

Emotion is internal cognitive state, not a visual character or UI animation. The owning engine validates Kira-scoped state transitions and publishes typed snapshots.

- Preserve monotonic timestamps and reject/repair backward time before persistence.
- Keep mood, relationship, behavior disposition and conversational energy as distinct internal concepts where the domain requires them.
- Chat may consume a read-only projection; UI must not invent missing fields or write emotional state directly.
- No character model, dance, motion, emote, mood card or visual Emotion controller is part of the product.
- Restart and snapshot-restore behavior require regression coverage.

## 6. Vision and desktop context

Kira has two distinct capture paths. Neither implies that Eye is currently active.

### One-shot capture

- A user request may attach a single screenshot through the Host-owned capture service.
- Host preflight applies foreground/window privacy policy, permission, image-size and freshness bounds.
- A successful capture is evidence that one frame was acquired; it is not evidence of a continuous stream.
- The image is ephemeral and scoped to the active Conversation.

### Continuous Eye / Gemini Live

- The continuous path is owned by the existing Host VisionLiveController and Application Voice session. It is dormant by default and starts only after explicit owner action/consent.
- Eye requires the setting to be enabled, Capture to be available and the active Voice route to be ready Gemini Live.
- Frames flow through the existing VisionService/FrameGate to the active Gemini Live session. This is not a second capture runtime, persistent frame store or background recorder.
- Desktop tools exposed during Live use the same Chat ToolPort, Capability Authorizer, ApprovalBoard and cancellation path. Mutating actions require per-action owner approval; Kill Switch and cancellation remain authoritative.
- A read-only runtime snapshot distinguishes disabled, connecting, starting-without-frame, active-with-fresh-frame, stalled, capture-unavailable, error and unknown. Active requires a recently accepted frame; Voice readiness alone is not proof of Vision activity.
- A lit UI control is not proof that a frame reached Gemini; use accepted-frame count and last-frame freshness.

### Current implementation limits

- FrameGate retains compact sample/signature and heartbeat data. Adaptive event-driven frame cadence and change-region optimization remain tracked work, not assumed capabilities.
- Coordinate actions need recent desktop observation. Full binding to exact frame/window/monitor generation and complete mixed-DPI transforms must be verified against the active tracker.
- UIA element verification and robust before/after effect checks must be measured and tested before being described as complete.
- Long-session context compression/resumption, GoAway and reconnect acceptance must be checked against the actual Live transport and API limits.

## 7. Tools and system access

Tools are registered capabilities, not free-form model instructions.

- Each tool has a typed input/output contract, scope, side-effect class, timeout and output bound.
- Read-only actions are distinct from actions that change files, applications, devices or settings.
- Elevated/protected actions require explicit owner approval bound to the exact operation and resource.
- External tool output is untrusted and must be bounded, sanitized and treated as tainted context.
- Host owns process, window, audio, Bluetooth and filesystem adapters. Use argument arrays, allowlisted child environments, bounded output and cancellation; never build a shell command from model text.
- A successful request submission is not proof that the OS action occurred. Verify resulting process/window/device state before reporting success.

## 8. Self-inspection and diagnostics

Kira may inspect its own source checkout through bounded read-only source search/read tools and inspect runtime logs through diagnostics tools. These paths cannot write files, access arbitrary user projects, execute Shell, compile or run tests. Unavailable source/log data must be reported as unavailable, not guessed.

Logs should carry request/session correlation and timing metadata without secrets or private payloads. Diagnostics must distinguish measured events from inferred explanations.

## 9. Verification

Runtime acceptance includes:
- Device ownership, hot-plug, cancellation, interruption and clean shutdown.
- ASR/TTS output and actual audio playback on supported Windows hardware.
- Kira-only identity and internal Emotion/Memory continuity.
- Provider timeout, reconnect and secret-redaction tests.
- Capture permission, freshness, bounds and denial paths.
- Tool authorization, path/process/network containment and post-action verification.
- Read-only self-inspection path traversal, size and cancellation boundaries.

A source audit, authored test or protocol spike is not a runtime pass. Record exact commands, environment and results in the root tracker.

## 10. خلاصهٔ فارسی

چرخهٔ عمر Runtime فقط یک مالک دارد: Application Runtime. Host مالک Adapterهای سیستم‌عامل، دستگاه، فایل، Process و Provider است. مسیر صوت شامل Capture، VAD، ASR، Chat، آماده‌سازی متن، TTS و Playback است. Gemini Live یک نشست صوتی بلادرنگ است و ارتباطی با Live2D ندارد. Emotion فقط شناخت داخلی Kira است و خروجی بصری شخصیت ندارد. Vision دو مسیر مستقل دارد: Screenshot یک‌باره و Eye پیوسته که فقط با consent شروع می‌شود. تصویر به Conversation جاری محدود است و فقط به Route دارای Vision می‌رسد. Self-Inspection فقط‌خواندنی است و ابزارها از Capabilityهای تایپ‌شده، محدود و مجوزدار اجرا می‌شوند.
