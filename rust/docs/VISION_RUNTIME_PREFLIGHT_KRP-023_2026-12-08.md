# Vision, Eye and Game Capture Preflight — KRP-023

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-023 implementation is not started. KRP-005 and KRP-011–018 Runtime/identity/provider foundations remain prerequisites.
**Execution:** Source inspection only; no screen/camera capture, image, settings, model, code, dependency or lockfile was changed; no OCR/provider inference, tests, Cargo commands or Actions were run.

## 1. Current architecture

The repository has a substantial Qt-free Vision application/service layer, but no dedicated Rust Vision domain crate or Rust-owned product Vision Runtime was identified in the current 13-crate workspace. Capture, privacy, frame scheduling, OCR and provider orchestration remain Python-owned.

### Application and frame lifecycle
- VisionRuntimeServices composes VisionCaptureService, VisionSnapshotService, VisionAnalysisCoordinator, Live transport and Live session manager. VisionRuntimeProvider lazily owns one graph per desktop window.
- VisionApplicationService owns capture eligibility, source-aware policy, FrameGate instances, per-session frame gates, frame freshness, frame orchestration, session generation, frame budget and cancellation.
- VisionFrameOrchestrator assigns one route per frame, keeps only the newest pending job, uses a capacity-one pending queue, rate-limits per session and invalidates queued/in-flight work when a session generation is cancelled.
- FrameContext includes frame_id, session_id, captured_at (monotonic), window identity and generation. A stale generation cannot be admitted after a session is cancelled/restarted.
- FrameGate suppresses unchanged frames, enforces cadence and tracks bounded counters/latency; policy profiles include economic, smart and fast capture sizes/rates.

### Capture and privacy
- DesktopCaptureApplicationService owns per-session opt-in, selected monitor, default blocklist, explicit allowlist and fail-closed window identity checks.
- Default blocklist covers incognito/private browsing and sensitive Windows settings/control surfaces. Unknown/incomplete foreground identity is denied; an allowlist exception must be explicit.
- DesktopCaptureService uses Win32 foreground HWND/PID/rect validation, monitor selection, DXcam where available and QScreen/QImage/QPixmap fallback. It can capture a foreground-window crop or selected monitor, but the caller must apply privacy policy before using the frame.
- GameModeMonitor is advisory foreground-game detection. It is not the authority to capture; VisionApplicationService and privacy policy decide whether capture is allowed.
- VisionSnapshotService separates explicit user-requested snapshots/attachments from continuous Desktop/Game capture and Live frame streaming.
- harness/vision_policy.py states raw frames are never persisted; raw capture remains in RAM only.

### Analysis, OCR and providers
- VisionProviderExecutor is a Qt-free provider adapter. It selects a route through HybridRouter, escalates to a heavy OCR/vision route when the question or OCR text requires detail, and propagates cancellation.
- Vision OCR is a replaceable OcrService/engine registry with TesseractOcrEngine and TesseractRuntime discovery/validation. Setup is explicit and consent-based; Windows Tesseract and language data are separate from normal capture.
- VisionAnalysisCoordinator and Live session services coordinate analysis workers, frame encoding, Gemini Live frame selection and transport.
- QtVisionFrameCodec converts QImage to bounded JPEG/thumbnail payloads; PerceptionWorkerController delegates OCR and cancellable analysis through Qt worker adapters.

## 2. Target ownership

Rust Runtime owns the one Vision application service: consent/enablement state, frame contexts/generations, freshness, privacy decisions, per-session budgets, routing eligibility, bounded queue admission, cancellation, OCR job lifecycle and event/telemetry policy. Tauri owns the Windows native capture adapter and OS foreground-window/monitor enumeration. Provider inference uses KRP-018 ModelGateway. React displays previews/status only after Runtime policy permits it.

No raw frame or audio/video capture is persisted by default. Frames remain bounded in-memory payloads and are destroyed after the owning request/stream ends. Any future persistence requires a separate explicit product/security decision, not an incidental cache.

## 3. Security and privacy invariants

- Desktop Vision is opt-in and disabled by default; continuous capture must never begin solely because a page was opened.
- Explicit snapshot/attachment consent is distinct from continuous Eye/Game capture consent and Live streaming consent.
- Evaluate privacy before capture and revalidate HWND/PID/foreground identity immediately before native capture; fail closed on missing identity, stale window or race.
- Block incognito/private browsing, password managers, credential/payment surfaces and OS settings/control panels unless a narrow explicit allowlist exception is recorded.
- Selected monitor is a capture target, not proof that the foreground application is permitted.
- No screenshot, raw frame, OCR text, title/path, or sensitive window identity enters persistent logs, RunStore, Chat transcript or analytics by default. Diagnostics use bounded/redacted metadata only.
- A frame is evidence only if opt-in remains active, source identity is current, capture timestamp is fresh, session generation matches and the frame passes policy.
- Cross-session cancellation invalidates only that session's frames/jobs; Kira/Ren/Mika work cannot receive each other's frame or OCR result.
- Provider upload is an explicit route decision after privacy checks; local OCR is not automatically equivalent to user consent for cloud Vision.
- Frame queues and image byte/dimension limits are hard-bounded; stale frames are discarded rather than accumulated.

## 4. Target Rust/Tauri boundaries

- Rust Vision domain: typed FrameContext, CaptureConsent, WindowIdentity, FrameGeneration, Freshness, FrameBudget, FrameRoute, OCR job/result and policy decisions.
- Tauri Windows adapter: enumerate monitors, query foreground HWND/PID/path/title/rect, capture selected window/monitor using a single native implementation and validate the window before/after capture.
- Runtime queue: one bounded latest-frame queue and per-session quotas; no separate Qt timer, Vision orchestrator and Tauri queue with conflicting authority.
- ModelGateway: Vision route and heavy-OCR selection from KRP-018; provider driver never gets access to the raw capture before Runtime authorization.
- OCR adapter: local Tesseract or approved native engine with explicit installation/data consent, typed language/runtime status and cancellation.
- Event/stream adapter: KRP-016 event/stream contract for frame progress and result; never send raw frame data in ordinary event payloads.
- React: explicit consent controls, selected monitor and safe status; no capture timer or direct device/screen API.

## 5. Migration sequence

1. KRP-011–018 establish typed time/deadline/cancellation/events, character/session identity, one Runtime and ModelGateway.
2. Port privacy/consent/window identity and source-specific policies first; block capture until the Rust policy is active.
3. Implement a Tauri Windows capture adapter with foreground/window revalidation, monitor mapping, DPI-aware crop and bounded encoding. Remove QScreen/QPixmap dependency only after parity.
4. Port FrameContext/generation, FrameGate, unchanged-frame suppression, capacity-one latest-frame queue and per-session budgets to Rust.
5. Port VisionSnapshotService and continuous Game/Eye capture as separate use cases with separate consent requirements.
6. Integrate OCR service lifecycle and consent-based Tesseract setup; keep OCR output provenance and frame_id linkage.
7. Integrate VisionProviderExecutor with the one Rust ModelGateway and KRP-016 cancellation/stream authority.
8. Integrate Gemini Live frame selection/transport with the existing Voice/Live session owner; do not create a second capture/device owner.
9. Move UI controls/status to React and delete QThread workers, Qt image codec, timers and Python capture/policy owners per migrated slice.

## 6. Required correctness tests

- opt-in default off; explicit snapshot vs continuous vs Live consent are independent;
- blocklist/allowlist cases for incognito/private windows, password/credential surfaces, OS settings, unknown identity and custom explicit exceptions;
- HWND/PID/rect validation before and after capture, foreground switch race, destroyed window, stale process ID and monitor unplug;
- selected monitor mapping, multi-monitor/DPI scaling, window crop and screen boundary clipping;
- raw frames never written to disk/logs/RunStore/Chat history; telemetry contains only redacted metadata;
- freshness threshold, stale frame, duplicate frame, changed frame, frame ID idempotency and stale generation invalidation;
- capacity-one queue keeps newest pending frame; budget release/commit/discard does not leak quota;
- per-session cadence/frame budget isolation and cancellation of only the owning session;
- OCR missing runtime/language, setup consent, malformed/oversized image, cancellation and engine crash;
- provider route unavailable, heavy OCR escalation, partial result, timeout and cancellation with no stale frame reuse;
- Live transport queue saturation, frame selector sampling, no frame after terminal session and clean stop;
- Kira/Ren/Mika cross-session tests prove no frame, OCR text, preview or provider result crosses scope.

## 7. Verification boundary

Reviewed: VisionRuntimeServices, VisionApplicationService, DesktopCaptureApplicationService, VisionFrameOrchestrator, VisionPipeline/FrameGate, DesktopCaptureService, GameModeMonitor, VisionProviderExecutor, Vision OCR/Tesseract, Vision privacy policy, Qt frame codec and MainWindow Vision controller.

No real screen/window was captured, no OCR or Vision provider was called and no Windows privacy/device test was run. This preflight does not certify the owner's actual blocklist/allowlist, DXcam/QScreen behavior, monitor mapping or capture race resistance. KRP-023 implementation remains ordered after KRP-011–018 and gated by KRP-005.

**No source code or private screen data was modified.**