# One-shot Desktop Screenshot Delivery

This document describes the production distinction between a user-requested desktop snapshot and the continuous Eye Vision / Gemini Live stream.

## Behavioral contract

- A direct request to take, send or show a screenshot authorizes exactly one snapshot for that request. It does not enable Eye Mode, start Gemini Live, or turn on the microphone.
- A general question about what is on screen is not, by itself, authorization to capture.
- A screenshot captures the current desktop state as-is. Kira must stay visible: do not minimize/hide Kira, scroll, navigate, change zoom, switch tabs, resize windows or change the foreground app just to prepare a screenshot unless the owner explicitly asks for those actions.
- Continuous Eye Vision is a separate opt-in session. Its enabled setting and Live readiness govern the stream, not one-shot snapshots.
- The screenshot tool is available to Kira. Existing foreground-window identity, capture allowlist/blocklist and sensitive-window privacy checks remain in force. A denied or unavailable capture must remain denied; explicit screenshot intent does not bypass privacy policy.
- The manual Chat snapshot action is also independent of Eye Mode. The IPC still requires `user_confirmed=true`.

## Capture and consent lifecycle

The Host screenshot source captures through the existing Capture worker. A one-shot capture receives a temporary `Purpose::Snapshot` consent grant for that operation and revokes it after the capture. This grant is distinct from the persistent setting that controls continuous Eye Vision.

The `vision.capture_attachment` path and the `desktop_screenshot` tool therefore must not call the continuous Eye-mode gate. Do not weaken the Capture worker's window and privacy policy to achieve this separation.

## Privacy-denial diagnostics

The Capture worker reports distinct safe reasons for monitor mismatch, a blocked foreground window, another protected window on the selected monitor, foreground focus changing during capture, and an unidentifiable foreground window. These diagnostics do not include window titles, executable paths or captured pixels.

A full-monitor snapshot conservatively checks the foreground window and other visible, non-minimized, titled top-level windows assigned to that monitor. This enumeration is not occlusion-aware: a protected app behind Kira may still be considered visible by Windows and deny a full-screen capture even when Kira visually covers much of it. When the Host reports another protected window on the monitor, Kira must relay that reason accurately; it must not claim that Windows itself denied screen-capture permission or that Gemini Live caused the failure. The privacy policy remains enabled.

## Image delivery to Chat

After a successful screenshot tool call:

1. The tool result carries the image payload separately from ordinary tool text.
2. `ToolObserver::call_finished_with_attachment` transports the optional attachment independently, so Base64 image data is not copied into progress text or ordinary tool telemetry.
3. The Host validates the payload and emits a `chat.screenshot_attachment` event scoped to the active Kira character, request and session.
   The event name must also be present in the canonical `x-kira-events` list in `kira/ui_bridge/ui-bridge-v1.schema.json`; `ui/src/bridge/contracts.ts` is generated from that list. A Host event name that is absent from the registry is not a valid Bridge event, even if the producer and UI listener use the same string.
4. The UI validates the active run, character, session, PNG MIME type, Base64 encoding and payload bound before appending a temporary assistant image message.
5. Chat renders the PNG inline. This delivery is ephemeral and is not written to the persistent transcript.

The accepted payload limit is 8 MiB of Base64 text, aligned between Host and UI. A Provider that does not support image input may be unable to analyze the screenshot, but the owner-facing Chat attachment can still be displayed. Kira must not claim visual analysis unless the active Provider route actually received image input.

## UI behavior

The Chat composer snapshot button reflects Capture-service availability, not the Eye setting. Eye Live controls continue to reflect the separate continuous-session state. A disabled Eye toggle must not disable a one-shot snapshot when Capture is available.

## Regression coverage and verification

The implementation includes regression coverage for:

- explicit screenshot intent versus general screen questions;
- one-shot Snapshot independence from continuous Eye mode;
- temporary consent and retained privacy/window checks;
- separate attachment delivery through the Chat tool loop without leaking Base64 into ordinary text;
- Host payload validation and event scoping;
- UI request/character/session validation, PNG validation and inline rendering;
- image delivery when the active Provider does not accept image input.

Recorded GitHub Actions evidence on 2026-12-22:

- Eye Vision Runtime Verification run `50991366867`: Windows and Ubuntu succeeded. Each platform compiled `kira-host` and passed 6 Vision runtime tests, 2 Host screenshot-delivery tests, 1 screenshot-guidance test and all 60 `kira-chat` tests.
- UI checks run `50991272460`: 208 tests, TypeScript/JavaScript typecheck and production build succeeded.
- Gemini Provider Reliability run `50990773726`: Windows and Ubuntu succeeded, including the `kira-chat` regression suite.

These CI results do not replace owner-machine acceptance. On the installed Windows build, verify that an explicit screenshot request with Eye off displays a PNG in Chat, does not enable Eye/Live or microphone, and still refuses capture when a sensitive foreground window is protected.


## Persistent screenshot Library

Every successful one-shot `desktop_screenshot` capture is written to the local
`library/screenshots` directory under the Host data directory. The previous
`last_screenshot.png` compatibility copy is retained. The Library IPC exposes
metadata listing and bounded PNG retrieval by opaque filename; the Gallery page
presents these captures alongside the existing character portraits. The archive
is local to this installation and is not uploaded to a cloud service.
