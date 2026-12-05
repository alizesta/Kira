# Android Capability Dispatcher

\`\`\`text
UI / Model adapter / Skill adapter
              |
              v
      AndroidCapabilityDispatcher
              |
              +-- active local account + device scope
              +-- versioned descriptor lookup
              +-- bounded strict JSON schema validation
              +-- Android runtime permission / picker grant
              +-- one-use confirmation and OS-consent grants
              +-- per-capability semaphore + timeout
              |
              v
       application-owned handlers
\`\`\`

## Execution boundary

\`AndroidCapabilityCatalog\` is metadata only. It does not authorize execution and cannot register handlers. Only the \`KiraContainer\` composition root registers the fixed handlers. Model and Skill adapters use \`dispatchFromModel\` / \`dispatchFromSkill\`; the caller cannot supply an origin through JSON. UI actions use \`dispatchFromUserInterface\` only from an actual user action or the completion callback of a user-approved Android system picker/permission flow.

Every dispatch verifies the installation's current local account/device identity and \`DeviceModeCapabilityBoundary\`. Input is strict JSON: unknown fields, wrong types, missing required fields, oversized UTF-8 input and out-of-range values fail closed. Handlers execute on \`Dispatchers.IO\`, under the descriptor's semaphore and timeout. Output JSON is capped at 1 MiB. Cancellation is propagated rather than converted into a successful result.

## Implemented handlers

| Capability | Permission / approval | Handler behavior |
|---|---|---|
| \`kira.android.voice.capture.start\` | RECORD_AUDIO + one-use user grant | Starts Shenava capture; succeeds only if controller enters \`Recording\` |
| \`kira.android.voice.capture.stop\` | One-use user grant | Stops the active capture request |
| \`kira.android.voice.speak\` | One-use user grant, or verified character-scoped autoplay preference | Speaks bounded text through the configured Android voice output |
| \`kira.android.voice.speak.stop\` | One-use user grant | Stops active speech output |
| \`kira.android.document.read\` | User-selected \`content://\` read grant | Reads only the selected supported text document with existing MIME/byte/character bounds |
| \`kira.android.screen.capture.start\` | Android MediaProjection result + notification permission where required + one-use user grant | Consumes an in-memory, account/device-bound consent token and starts the foreground capture service |
| \`kira.android.screen.capture.stop\` | One-use user grant | Stops the foreground capture service |\n| \`kira.android.camera.capture\` | UI-origin-only + one-use user grant; no Kira CAMERA runtime permission | Opens the system camera UI and retains only its bounded thumbnail in RAM for manual chat attachment |

\`kira.android.notifications.read\` remains explicitly \`UNSUPPORTED\`; no handler is registered. Camera capture is now a UI-only, system-camera thumbnail handoff; it is not continuous capture or a full-resolution camera pipeline. A catalog entry is never treated as proof that a feature is available.

## Confirmation and consent

Generic confirmation grants are in-memory, expire after 60 seconds, are capped at 128 pending entries, and are bound to capability ID, account, device, character and SHA-256 of the exact input JSON. A successful dispatch consumes the grant once. A mismatch cannot authorize execution; expired grants are removed. Persistent autoplay is a separate narrowly scoped origin: it is accepted only for \`voice.speak\`, only when the active character's stored \`voice.settings\` value is valid and has autoplay enabled.

MediaProjection result data is held only in an in-memory one-use ledger, scoped to account/device, capped at eight pending entries and expiring after 30 seconds. The generic confirmation grant is also required. The OS result data is consumed only by the registered screen-capture handler and is never serialized or persisted.

## Verification state

JUnit coverage is authored for strict input schemas, payload bounds, confirmation scope/character/input binding, one-use semantics, expiry and catalog contracts. Tests have not been run in this work session. Gradle compilation, Android permission flows, MediaProjection service behavior, real microphone/TTS/document providers, timeout/cancellation behavior and device/emulator execution remain phase-gate work. GitHub Actions were not run.
## Additional guarded capabilities

- `kira.android.chat.history`: bounded local transcript read, scoped to the invocation's active character and conversation.
- `kira.android.memory.read`: bounded active-memory read for the specified session and character.
- `kira.android.memory.write`: requires a one-use user grant; session memories require an existing session and have a 1-minute to 7-day TTL, while long-term memories cannot carry a session ID or expiry.
- `kira.android.provider.discover`: confirmed refresh using a credential already stored for this installation.
- `kira.android.provider.discover.setup` and `kira.android.provider.connect`: UI-origin-only setup operations. They accept the user's typed API key but reject MODEL and SKILL origins. Results contain only verified model/route metadata; the key is never returned.
- `kira.android.provider.route.enabled` and `kira.android.provider.route.move`: confirmed route configuration changes.

The UI's microphone, TTS, selected-document, screen-capture and provider-management actions now dispatch through this gate. Lifecycle teardown still stops active audio directly as a synchronous safety cleanup. Chat send remains on ChatInteractor plus the durable outbox; it is not duplicated as a capability while canonical Harness API work remains blocked under AND-029. Notification reads remain unsupported and fail closed. Camera capture is restricted to the UI-origin-only system-camera handoff described above.
