# Runtime Reference — Voice, Emotion, Vision and Tools

This is the maintained runtime guide for the Rust/Tauri production path. Source presence alone is not proof of runtime acceptance.

## 1. Runtime ownership

The single Rust Application Runtime owns lifecycle. Host owns concrete operating-system, device, filesystem, process and provider adapters. Domain crates own behavior and state. React uses the versioned UI/Core bridge.

Runtime domains:
- Voice and audio-device lifecycle.
- Kira-scoped internal Emotion.
- Vision, one-shot capture and continuous Eye.
- Capability-based Desktop tools and system access.
- Read-only self-inspection and diagnostics.

## 2. Voice pipeline

Conceptual local voice path:

Audio device → capture/buffering → VAD/turn detection → ASR → Chat/Runtime → TTS/text preparation → playback.

- Device ownership is exclusive. A second runtime must not silently open the same capture/playback path.
- Audio callbacks and real-time threads must not perform blocking network, filesystem or model work. Use bounded queues and explicit backpressure.
- Every stream/request has an identity and cancellation path. Stop, device change, page deactivation and shutdown must prevent late results from reviving a stopped session.
- Device loss, ASR/TTS failure and provider failure are typed states; do not report success merely because a worker started.
- Gemini Live may establish a session without an available microphone or speaker. Report unavailable audio input/output accurately; do not imply that missing hardware is working.
- Audio buffers and queues remain bounded.

## 3. Local speech and text preparation

Local speech components may include the supported ASR backend, Gemini Cloud TTS, Persian text/phonemization preparation and optional Ezafe processing. Availability depends on packaged runtime and installed model assets.

- Recognition language, configured synthesis voice and UI language are separate.
- Text normalization and Persian preparation must preserve meaning, names, numbers and punctuation.
- Sentence-level playback is not equivalent to provider audio-byte streaming.
- TTS cache keys include normalized text and all voice-affecting parameters; cache growth and concurrent generation are bounded.
- Model downloads and optional runtime dependencies require explicit consent and a disk-space check.

Do not infer that a local model is installed because its engine or configuration is present. Use actual runtime status and a playback/recognition probe.

## 4. Gemini Live

Gemini Live is a real-time voice/provider session, not a normal Chat route, local TTS engine or character animation system.

### Startup and fallback

- Current primary model: `gemini-4-live`.
- Startup fallback order: `gemini-live-1`, then `gemini-3.8-live`.
- An explicitly configured extra fallback may be appended when not already listed.
- The full startup chain shares a 75-second budget. Model fallback is startup-only; established WebSocket reconnects retain the same model.
- Legacy requested primary values `gemini-live-1` and `gemini-3.8-live` normalize to the current primary. Explicit non-legacy Live models remain explicit.
- The setup handshake accepts JSON server messages carried in Binary WebSocket frames. Input transcription language is configured separately from native audio voice configuration.

### Session health

- Transport retains a bounded, redacted failure reason for fatal/reconnecting/reset events.
- Host reaps a stopped Live transport so status cannot remain falsely Ready and the next start can create a fresh session.
- Voice status/UI exposes the last safe error detail; Runtime diagnostics records Live failure reasons.
- Startup cancellation must not leave the Voice service unusable.
- Absence of microphone/speaker must not by itself terminate Live setup; audio input/output availability remains separately observable.

A configured model name is not proof of current provider availability. Check actual handshake, status and diagnostics.

## 5. Internal Emotion

Emotion is internal cognitive state, not a visual character or UI animation. It can inform response continuity and behavior policy, but it is not a rendered character, animation, dance, emote or mood-card system.

- Keep mood, relationship, behavior disposition and conversational energy distinct where required.
- The owning engine validates state transitions and publishes typed internal state.
- UI must not invent missing fields or directly write emotional state.
- Restart and snapshot-restore behavior require regression coverage.

## 6. Vision and desktop context

Kira has two distinct capture paths. Neither implies that Eye is currently active.

### One-shot capture

- A user request may attach a single screenshot through the Host-owned capture service.
- Host preflight applies foreground/window privacy policy, permission, image-size and freshness bounds.
- A successful capture is evidence that one frame was acquired; it is not evidence of a continuous stream.
- The image is ephemeral and scoped to the active Conversation. Follow-up reuse must not trigger another capture.

### Continuous Eye / Gemini Live

- The continuous path is owned by the existing Host VisionLiveController and Application Voice session. It is dormant by default and starts only after explicit owner action/consent.
- Eye requires the setting to be enabled, Capture to be available and the active Voice route to be ready Gemini Live.
- Current default cadence is one frame every 2 seconds, capped at 30 frames per minute. These defaults do not prove that a frame was actually accepted.
- Frames flow through the existing VisionService/FrameGate to the active Gemini Live session. This is not a second capture runtime, persistent frame store or background recorder.
- The runtime reports active only when a recently accepted frame exists. Voice readiness alone is not proof of Vision activity.
- A read-only runtime snapshot distinguishes disabled, connecting, starting-without-frame, active-with-fresh-frame, stalled, capture-unavailable, error and unknown.
- A stopped Live transport is reaped; its safe failure reason is propagated to Voice/Diagnostics.
- Desktop tools exposed during Live use the same Chat ToolPort, Capability Authorizer, ApprovalBoard, InputLease and cancellation path.

### Chat image continuity

- Chat can read the newest accepted Eye frame through a read-only tool; it does not capture another image.
- A previous one-shot screenshot can be reused only within the same active Conversation and its bounded cache lifetime.
- Privacy denial invalidates cached frames.
- Gateway checks actual Vision capability; text-only routes never receive image bytes.
- For a full-screen answer about one particular point, the model may append an internal normalized marker `[[at:X,Y]]`. UI strips the marker from visible text and positions the reply island near that point. The marker is not a general screenshot annotation format and is not used for single-window captures.

### Current implementation limits

- Adaptive event-driven frame cadence and change-region optimization remain tracked work, not assumed capabilities.
- Coordinate actions need recent desktop observation. Exact binding to frame/window/monitor generation and complete mixed-DPI transforms must be verified against the active tracker.
- UIA element verification and robust before/after effect checks must be measured and tested before being described as complete.
- Long-session context compression/resumption, GoAway and reconnect acceptance must be checked against the actual Live transport and API limits.

## 7. Desktop tools and Computer Use

- Live can use permitted `desktop_*` observation/action tools directly. It should look at the screen before coordinate input and verify the result after a mutation.
- When direct tools cannot safely complete a task, Live/Chat may delegate the whole goal to `desktop_task`.
- `desktop_task` uses a Gemini Computer Use loop: inspect the full initial screen, choose the shortest safe route, perform one action, wait briefly, then inspect the result before continuing.
- The current loop is bounded to 60 steps and 10 minutes. Rate limits are handled with bounded waits/retries; cancellation and Kill Switch remain authoritative.
- Computer Use model order is Flash-Lite, Flash, Helium, then Argon. The next model is tried only when the previous model/key is unavailable or rejects the operation according to the provider failure policy.
- If the intended control is ambiguous or would spend something the owner did not request, the agent must stop and ask rather than guess.

### Standing Access

A single Owner grant is shared by desktop input tools and can persist in the app data directory across restarts. The Kill Switch revokes it and removes the persisted grant. It does not bypass separate approval for destructive or externally consequential actions such as deleting, closing or sending. A grant is not a general OS administrator permission.

## 8. Diagnostics and self-inspection

Kira may inspect its own source checkout through bounded read-only source search/read tools and inspect runtime logs through diagnostics tools. These paths cannot write files, access arbitrary user projects, execute Shell, compile or run tests.

Logs should carry request/session correlation and timing metadata without secrets or private payloads. Live failure reasons must be redacted and bounded. Diagnostics must distinguish measured events from inferred explanations.

## 9. Verification

Runtime acceptance includes:
- Device ownership, hot-plug, cancellation, interruption and clean shutdown.
- Gemini Live startup chain, Binary-frame handshake, startup cancellation, missing-device behavior, failure reporting and session reaping.
- ASR/TTS output and actual audio playback on supported Windows hardware.
- Consent, Capture freshness, Eye frame cadence and privacy-denial behavior.
- Tool authorization, persistent standing grant, Kill Switch, path/process/network containment and post-action verification.
- Conversation-scoped screenshot reuse and Vision-capability routing.
- Read-only self-inspection path traversal, size and cancellation boundaries.

A source audit, authored test or protocol spike is not a runtime pass. Record exact commands, environment and results in the root tracker.

## 10. خلاصهٔ فارسی

چرخهٔ عمر Runtime فقط یک مالک دارد: Application Runtime. Host مالک Adapterهای سیستم‌عامل، دستگاه، فایل، Process و Provider است. Gemini Live با `gemini-4-live` شروع می‌شود و در شکست Handshake، fallbackهای `gemini-live-1` و `gemini-3.8-live` را امتحان می‌کند؛ این fallback فقط هنگام Startup است. نبود میکروفون یا بلندگو نباید به‌تنهایی نشست Live را متوقف کند. خطای Transport با علت امن ثبت می‌شود و نشست مرده از Ready خارج و آزاد می‌شود. Eye فقط با Consent صریح فعال است؛ پیش‌فرض آن هر ۲ ثانیه یک فریم و حداکثر ۳۰ فریم در دقیقه است. Chat می‌تواند فریم تازهٔ Eye یا Screenshot قبلی همان Conversation را بخواند؛ تصویر فقط به Route دارای Vision می‌رسد. Live ابزارهای مجاز Desktop را مستقیم اجرا می‌کند و در صورت نیاز از `desktop_task` استفاده می‌کند. دسترسی مستمر با Kill Switch لغو می‌شود و عملیات حساس همچنان Approval جدا می‌خواهند.
