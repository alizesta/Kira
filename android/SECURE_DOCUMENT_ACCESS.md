# Android secure document access (AND-030)

## Supported first slice

The chat composer opens Android's Storage Access Framework picker through `ACTION_OPEN_DOCUMENT` / `ActivityResultContracts.OpenDocument`. The user explicitly selects each document. The first implementation accepts only:

- `text/plain`
- `text/markdown`
- `text/csv`
- `application/json`

PDF, Office documents, images, archives, executables and unknown/binary MIME types are rejected. This is an intentional safe subset; no parser for those formats is included.

## Security and resource boundaries

- Only `content://` URIs returned by the system picker are accepted; raw filesystem paths and `file://` URIs are rejected.
- The app does not request broad storage permissions and does not persist URI grants. It reads immediately under the picker-provided temporary read grant.
- MIME type is checked against a fixed allowlist. Display names are treated as untrusted metadata and sanitized before display.
- Advertised size and actual streamed bytes are both bounded to 48 KiB, and decoded text is capped at 10,000 characters to fit the chat context budget. Unknown provider-reported size is not trusted; the stream limit still applies. The combined user text plus document context is rejected above 12,000 characters rather than silently truncated.
- Text must decode as strict UTF-8. NUL and unsupported control characters are rejected.
- JSON must parse as one complete object or array with no trailing content. Plain text, Markdown and CSV remain inert text; they are not interpreted as HTML, scripts, shell commands or local file paths.
- No document bytes, URI, provider path or persistent file handle is written to SQLite or app files.
- The selected text is held only in the current chat UI state, shown in a preview, and sent only after the user presses Send. Changing character/account/execution mode clears the selected document state.
- The document is inserted into the user message as untrusted user-provided content. It does not modify system instructions, policy, permissions or tool authorization.
- In Connected mode, pressing Send transmits the selected text as part of the user's chat message to Core; in Device mode it goes through the explicitly selected local provider route. The file itself is not separately uploaded.

## Verification boundary

Implementation and source-level review only. No Android Gradle/JUnit build, SAF provider interaction, APK, emulator or physical-device test has been run. The Android phase gate must verify picker cancellation, revoked/expired grants, malicious provider metadata, unknown sizes, oversize streams, invalid UTF-8/JSON, account/mode changes, and explicit-send behavior.
