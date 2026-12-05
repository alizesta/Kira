# Android floating assistant and camera handoff

## Floating assistant

The overlay is opt-in and off by default. The user must grant Android's special display-over-other-apps access and, on Android 13+, notification permission before starting the service. The app starts the service only from the visible Settings interaction.

The service declares the Android specialUse foreground-service type with a specific subtype. While active, it shows a small accessible Kira launch control and an adjacent stop control, plus an ongoing notification with its own Stop action. It returns START_NOT_STICKY, has no boot receiver, and does not restore itself after process death. Stopping it removes the overlay, stops the service and updates process-local UI state.

This is a launcher shortcut only. It does not read screen contents, record audio, access the camera, inspect other apps, poll, or execute tools. Permission denial or revocation prevents activation; service/view creation failures are surfaced to Settings. The foreground notification remains visible while the overlay is active.

## Camera handoff

kira.android.camera.capture is an explicit UI-origin-only capability requiring its normal one-use confirmation grant. Its fixed handler launches a non-exported Kira Activity, which delegates capture to Android's system TakePicturePreview contract. Kira does not declare or request CAMERA; permission and camera lifecycle remain with the external system camera app.

The result is only a preview thumbnail. Kira rejects invalid or over-4-megapixel source bitmaps, scales the result to a maximum 1280px dimension and attempts JPEG encoding under the shared 512 KiB frame limit. The byte array exists only in process memory as a selected frame. It is not written to files, SQLite, the outbox, logs or analytics. Cancellation and missing camera apps produce a visible status and do not overwrite an already selected frame.

The existing chat UI remains the only send path: the user must explicitly attach the selected image and press Send. The existing Device-mode provider/image policy remains in force; Connected/Core continues to reject image attachments. The feature does not imply full-resolution capture, continuous camera access or camera parity with desktop.

## Compatibility and verification

No database/schema migration or Gradle dependency change was introduced. Android manifest declarations add the user-granted overlay permission, the special-use foreground service permission/type, one non-exported service and one non-exported camera trampoline Activity. Focused catalog/origin-policy assertions were added. Tests, Gradle compilation, manifest merge, APK build, permission dialogs, system-camera handoff, emulator and physical-device verification have not been run in this work session.
