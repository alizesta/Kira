# Runtime Reference — Voice, Emotion, Vision and Tools

This is the maintained runtime guide for the Rust/Tauri production path. It combines the former English/Persian runtime guides and the Rust voice architecture archive. Historical spikes are not current implementation guarantees.

## 1. Runtime ownership

The application lifecycle belongs to the single Rust Application Runtime. Host owns concrete operating-system, device, filesystem, process and provider adapters. Domain crates own their behavior and state. React uses the versioned UI/Core bridge; it does not call domain internals.

Runtime domains covered here:
- Voice and audio device lifecycle.
- Emotion state and character-aware behavior.
- Vision and desktop capture.
- Capability-based tools and system access.

## 2. Voice pipeline

The conceptual local voice path is:

Audio device → capture/buffering → VAD/turn detection → ASR → Chat/Runtime → TTS/text preparation → playback.

- Device ownership is exclusive. A second runtime must not silently open the same capture/playback path.
- Audio callbacks and real-time threads must not perform blocking network, filesystem or model work. Use bounded queues and explicit backpressure.
- Every stream/request has an identity and cancellation path. Stop, device change, page deactivation and shutdown must prevent late results from reviving a stopped session.
- Device loss, ASR/TTS failure and provider failure are typed states; do not report success merely because a worker started.
- Keep audio buffers and queues bounded. Do not create an unbounded task per audio chunk or sentence.

## 3. Local speech and text preparation

Local speech components may include the supported ASR backend, Piper TTS, Persian text/phonemization preparation and optional Ezafe processing. Availability depends on the packaged runtime and installed model assets.

- Separate recognition language, synthesis voice, character voice profile and UI language.
- Text normalization and Persian preparation must preserve meaning, names, numbers and punctuation.
- Sentence-level playback may reduce perceived latency, but it is not equivalent to true provider audio-byte streaming.
- TTS cache keys must include the normalized text and all voice-affecting parameters; cache growth and concurrent generation are bounded.
- Model downloads and optional runtime dependencies require explicit user consent and a disk-space check.

Do not infer that a local model is installed because its engine or configuration is present. Use the actual runtime status and a playback/recognition probe.

## 4. Gemini Live

Gemini Live is a separate real-time provider session, not a normal chat route or a local TTS engine.

The adapter must preserve:
- Session identity, setup/configuration and supported modalities.
- Bounded audio input/output, transcription and turn-completion semantics.
- Interruption/barge-in, cancellation, GoAway handling and bounded reconnect/session resumption.
- Secret isolation, endpoint validation, timeouts and typed provider errors.

A protocol spike or opt-in transport is not proof of production enablement. Check the current Host registration, provider settings and active tracker before claiming a model or transport is available.

## 5. Emotion and character continuity

Emotion is domain state, not a UI animation. The owning engine validates state transitions and publishes typed snapshots. Keep Kira, Ren and Mika isolated by character identity.

- Preserve monotonic timestamps and reject or repair backward time before persistence.
- Keep mood, relationship, behavior disposition and conversational energy as distinct concepts.
- Chat/Brain may consume a read-only projection; UI must not invent missing fields or write emotional state directly.
- Restart, snapshot restore and cross-character isolation require regression coverage.

## 6. Vision and desktop context

Desktop capture is permission-gated and bounded. The current documented product direction uses one-shot capture attached to an explicit Chat request, with a fresh Host preflight, foreground/window policy and frame-size/freshness limits.

- Capture is not continuous screen recording.
- No background frame mailbox or continuous Eye stream should be assumed to exist; the unused stream path was removed in the recorded source review.
- Missing permission is unknown/denied, not implicit consent.
- OCR/model analysis is separate from capture ownership. Provider calls must be bounded and cancellable.
- Game Mode/audio loopback remains denied unless a dedicated owner and policy explicitly enable it.

## 7. Tools and system access

Tools are registered capabilities, not free-form model instructions.

- Each tool has a typed input/output contract, scope, side-effect class, timeout and output bound.
- Read-only actions are distinct from actions that change files, applications, devices or settings.
- Elevated/protected actions require explicit owner approval bound to the exact operation and resource.
- External tool output is untrusted and must be bounded, sanitized and treated as tainted context.
- Host owns process, window, audio, Bluetooth and filesystem adapters. Use argument arrays, allowlisted child environments, bounded output and cancellation; never build a shell command from model text.
- A successful request submission is not proof that the OS action occurred. Verify the resulting process/window/device state before reporting success.

See [Desktop Interaction](DESKTOP.md), [File Agent](FILE_AGENT.md), [MCP Agents](MCP_AGENTS.md) and [KSE Operations](KSE_OPERATIONS_REFERENCE.md) for capability-specific procedures.

## 8. Verification

Runtime acceptance must include:
- Device ownership, hot-plug, cancellation, interruption and clean shutdown.
- ASR/TTS output and actual audio playback on supported Windows hardware.
- Kira/Ren/Mika isolation for voice profiles, emotion, settings and sessions.
- Provider timeout, reconnect and secret-redaction tests.
- Capture permission, freshness, bounds and denial paths.
- Tool authorization, path/process/network containment and post-action verification.

A source audit, authored test or protocol spike is not a runtime pass. Record exact commands, environment and results in the root tracker.

## 9. خلاصهٔ فارسی

چرخهٔ عمر Runtime فقط یک مالک دارد: Application Runtime. Host مالک Adapterهای سیستم‌عامل، دستگاه، فایل، Process و Provider است. مسیر صوت شامل Capture، VAD، ASR، Chat، آماده‌سازی متن، TTS و Playback است؛ صف‌ها باید محدود باشند و Callback صوتی نباید کار مسدودکننده انجام دهد. Gemini Live یک Session مستقل و بلادرنگ است، نه Route معمول Chat. وضعیت Emotion متعلق به Engine است و باید برای Kira، Ren و Mika جدا بماند. Vision باید با مجوز و محدودیت اجرا شود و مسیر مستند فعلی Capture یک‌باره است، نه ضبط پیوسته. ابزارها فقط از Capabilityهای تایپ‌شده، محدود و مجوزدار اجرا می‌شوند. تست واقعی صدا، دستگاه، Capture و رفتار Windows باید روی سخت‌افزار پشتیبانی‌شده انجام شود.