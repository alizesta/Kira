# Android screen context and background lifecycle (AND-032)

## Implemented first slice

- The user starts a session from Settings and must accept Android's MediaProjection system consent dialog for every session.
- Android 13+ notification permission is requested before capture so the active session has a visible ongoing notification with an explicit Stop action.
- Capture runs only in a non-exported foreground service declared with the `mediaProjection` foreground-service type and its dedicated manifest permission.
- The projection callback, Settings Stop button, notification Stop action, and a 15-minute session timeout all release the virtual display, ImageReader, callback and capture thread.
- A one-shot WorkManager job is scheduled as a process-restart safety backstop for session expiry. It is unique work, not periodic work. A main-thread timeout independently enforces the same 15-minute cap while the service process is alive.
- Frames are downscaled to a maximum 1280-pixel dimension, bounded to 4 million source pixels and 512 KiB encoded JPEG, sampled no faster than every 1.5 seconds, and dropped if validation/encoding fails.
- The top and bottom 5.5% of each frame are blacked out as a conservative status/navigation chrome redaction. This does not claim OCR-based redaction of sensitive content inside the app being captured.
- At most one live frame and one user-pinned frame are retained in process memory. The live frame is cleared on stop; the pinned frame remains only until explicit removal, a new session, successful send or process death. No screenshot file, URI, database row, log entry or analytics event is created. A network upload occurs only after the user explicitly attaches the pinned frame to a Device chat turn and presses Send.
- Settings can preview the live or pinned frame. After stopping the session, the last frame is pinned in RAM. In chat the user must explicitly choose **Attach to next message** and then press Send; the image is attached only to that Device-mode turn and only to a verified free Gemini vision route. No image is sent automatically.
- The Android request contract accepts at most one JPEG attachment up to 512 KiB and adds it as Gemini `inline_data` on the current user turn. Other provider transports reject image requests; routing does not silently fall back to a text-only provider. Connected/Core remains text-only and the UI blocks image sends in that mode.
- The image bytes are not written to the conversation transcript or durable outbox. Only the user-authored text is persisted; a successful turn clears the pinned image. If the request fails, the image remains selected for an explicit retry or removal.

## Background and scheduling policy

- Screen capture is never started at boot, by WorkManager, by a notification, or from an autonomous loop.
- A foreground service is used only after explicit system consent and remains visible while the capture session is active.
- WorkManager is used only for one-shot deferred expiry cleanup; no periodic work or infinite retry loop is scheduled.
- The session ends on user stop, MediaProjection revocation, service teardown or the 15-minute hard limit.

## Remaining integration

Connected/Core multimodal support remains open. Any future provider integration must retain explicit per-turn confirmation, provider capability checks, bounded payloads and no binary persistence. Do not silently enable image sharing in Connected mode.

## Verification boundary

Implementation and source review only. No Android Gradle/JUnit build, APK, MediaProjection system-consent run, foreground-service device test, WorkManager runtime test or physical-device lifecycle test has been executed. Phase 7 gate must cover permission denial/revocation, user stop, notification stop action, projection callback, process restart/expiry, frame stride handling, redaction boundaries, oversize frame drop, navigation/background behavior and memory release.
