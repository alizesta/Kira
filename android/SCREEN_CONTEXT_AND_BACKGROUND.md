# Android screen context and background lifecycle (AND-032)

## Implemented first slice

- The user starts a session from Settings and must accept Android's MediaProjection system consent dialog for every session.
- Android 13+ notification permission is requested before capture so the active session has a visible ongoing notification with an explicit Stop action.
- Capture runs only in a non-exported foreground service declared with the `mediaProjection` foreground-service type and its dedicated manifest permission.
- The projection callback, Settings Stop button, notification Stop action, and a 15-minute session timeout all release the virtual display, ImageReader, callback and capture thread.
- A one-shot WorkManager job is scheduled as a process-restart safety backstop for session expiry. It is unique work, not periodic work. A main-thread timeout independently enforces the same 15-minute cap while the service process is alive.
- Frames are downscaled to a maximum 1280-pixel dimension, bounded to 4 million source pixels and 512 KiB encoded JPEG, sampled no faster than every 1.5 seconds, and dropped if validation/encoding fails.
- The top and bottom 5.5% of each frame are blacked out as a conservative status/navigation chrome redaction. This does not claim OCR-based redaction of sensitive content inside the app being captured.
- Only the latest frame is retained in a single in-process state holder. It is cleared when the session stops. No screenshot file, URI, database row, log entry, analytics event or network upload is created.
- Settings can preview the latest frame while the session is active. The current Android ModelRequest and Core chat contracts are text-only, so this first slice deliberately does not attach or send the image to Kira, Core or a provider.

## Background and scheduling policy

- Screen capture is never started at boot, by WorkManager, by a notification, or from an autonomous loop.
- A foreground service is used only after explicit system consent and remains visible while the capture session is active.
- WorkManager is used only for one-shot deferred expiry cleanup; no periodic work or infinite retry loop is scheduled.
- The session ends on user stop, MediaProjection revocation, service teardown or the 15-minute hard limit.

## Remaining integration

The frame is available only to the local preview/state boundary. A future multimodal request contract must define provider capability checks, Connected/Core support, payload bounds, explicit per-turn user confirmation and image-retention semantics before any frame can be sent to a model. Do not silently turn screen capture into model upload.

## Verification boundary

Implementation and source review only. No Android Gradle/JUnit build, APK, MediaProjection system-consent run, foreground-service device test, WorkManager runtime test or physical-device lifecycle test has been executed. Phase 7 gate must cover permission denial/revocation, user stop, notification stop action, projection callback, process restart/expiry, frame stride handling, redaction boundaries, oversize frame drop, navigation/background behavior and memory release.
