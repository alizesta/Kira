# Kira Platform IPC Contract — Version 1 (KRP-004)

**Status (2026-12-13):** The v1 schema remains canonical. The active production bridge is now Tauri 2 → `kira_host_dispatch` → Rust `Host` / `Dispatcher`; the Qt WebChannel references below are historical migration context, not the production transport. Current frontend bridge: [tauri-ipc.js](../ui/src/bridge/tauri-ipc.js). Current native adapter: [main.rs](../ui/src-tauri/src/main.rs). Current Rust validation/dispatch: [envelope.rs](../rust/kira_ipc/src/envelope.rs) and [dispatch.rs](../rust/kira_ipc/src/dispatch.rs).  
**Canonical machine-readable source:** [ui-bridge-v1.schema.json](../kira/ui_bridge/ui-bridge-v1.schema.json)  
**Current generator:** [generate-bridge-contracts.mjs](../ui/scripts/generate-bridge-contracts.mjs); the Python generator is retained as historical/legacy tooling.  
**Generated TypeScript:** [contracts.ts](../ui/src/bridge/contracts.ts)  
**Generated Python models:** [generated.py](../kira/ui_bridge/generated.py)  
**Runtime validation and redaction:** Rust [schema.rs](../rust/kira_ipc/src/schema.rs), [envelope.rs](../rust/kira_ipc/src/envelope.rs), [dispatch.rs](../rust/kira_ipc/src/dispatch.rs), and [redact.rs](../rust/kira_ipc/src/redact.rs). The Python files are legacy compatibility implementation, not the active desktop Host path.

## 1. Authority and generation

The JSON Schema is the canonical v1 source. Do not hand-edit generated files. Update the schema, regenerate both language outputs, and run the generator in check mode in the same change.

From the repository root, run the current UI contract generator:

```powershell
cd ui
npm run contracts:generate
npm run contracts:check
```

The check command must exit 0 and print no stale-file error. TypeScript payload definitions are generated from the shared command/event schema. The active Rust Host loads the same canonical schema through `kira_ipc::schema`; Rust must not become a separately authored command registry. Python-generated models remain legacy compatibility output and are not the production desktop transport.

Historical v1 inventory on 2026-12-08: **85 allowlisted commands** and **34 named event types**. Current inventory inspected on 2026-12-13: **103 allowlisted domain commands** and **34 event definitions**. The command registry and payload property constraints live under `x-kira-commands`; event names live under `x-kira-events`. The current counts are source inventory only until `npm run contracts:check` and Rust contract tests are executed on the current commit.

## 2. Wire envelopes

All messages are UTF-8 JSON objects. Unknown top-level fields are rejected. `protocol_version` is the integer `1`; booleans, strings, missing versions and unknown versions are not coerced.

### 2.1 Command request

Required fields: `protocol_version`, `request_id`, `command`, `payload`. Optional identity scope: `character_id`.

- `request_id` is a non-empty, stable correlation ID (maximum 256 characters). A retry of the same logical operation must reuse the ID only when the operation is idempotent; non-idempotent operations require explicit idempotency semantics at the use-case boundary.
- `command` must be one of the schema's allowlisted command names.
- `payload` is an object validated against the exact command-specific schema. Unknown payload properties are rejected.
- `character_id` is explicit scope, never inferred from the active tab. When the payload also contains a character ID, the transport/application boundary must reject disagreement; the use case must authorize ownership rather than trusting either value alone.
- Session-bound commands carry `session_id` in their command-specific payload today. Session identity must be validated against the supplied character and conversation before any read or mutation.

### 2.2 Command response

Required fields: `protocol_version`, `request_id`, `ok`, `payload`.

- The response `request_id` must exactly match the request.
- A successful response has `ok: true` and no `error`.
- A failed response has `ok: false` and a required typed `error`.
- `error.code` is stable machine-readable classification; `error.message` is safe user-facing text; `recoverable` indicates whether a retry or user correction may succeed; optional `details` contains only redacted diagnostic metadata.
- Internal exceptions, stack traces, filesystem paths, provider response bodies and credentials must never be copied into an error response.

### 2.3 Event envelope

Required fields: `protocol_version`, `event_id`, `event_type`, `timestamp`, `payload`. Optional scope: `character_id`, `session_id`, `request_id`.

- `event_id` is unique per published event. Consumers may deduplicate repeated delivery by this ID.
- `timestamp` is ISO-8601 with an explicit timezone; UTC is preferred.
- Events are observations, not commands. Receiving an event never grants authorization.
- Character/session/request scope is included whenever the source operation has that scope. A consumer must not attach an unscoped event to whichever character happens to be active.
- Event names must be registered in `x-kira-events`; unknown event types are rejected by typed consumers rather than silently interpreted as a known event.

### 2.4 Stream chunks

A stream is correlated by `stream_id` and, when request-triggered, `request_id`. Chunks are numbered from zero or one consistently by the producer (the current event hub starts at one); each stream has monotonically increasing sequence numbers. Exactly one terminal chunk is emitted with `done: true`; after it, no more chunks may be emitted for that stream. Empty terminal chunks are valid. A failed/interrupted stream must also publish its terminal lifecycle event so consumers can close their state.

The current event hub transports stream data in a delivery wrapper with `kind: "stream"`; event data uses `kind: "event"`. The inner event/stream objects are the typed envelopes. Tauri transport work must preserve these delivery semantics or version the transport explicitly; it must not silently flatten or rename them.

### 2.5 Cancellation

Cancellation is a command, not a local UI-only state change. `chat.cancel_request` targets the original `request_id`; it does not create a new logical request. Cancellation is best-effort and race-safe:

1. The caller retains the original request ID and sends the cancel command.
2. The owner checks that the target request exists and belongs to the caller's authorized character/session scope.
3. The owner signals the operation's cancellation token; it does not blindly terminate unrelated work.
4. The original request produces one terminal outcome: completed, failed, cancelled or interrupted. A completion that wins the race remains completed.
5. The UI stops waiting only after the terminal outcome or a bounded transport timeout; it must not fabricate a successful cancellation response.

Cancellation is cooperative for provider calls, streams, model work, audio/capture and tool execution. Non-idempotent side effects are not automatically replayed after cancellation.

## 3. Identity and authorization

Identity is a security boundary, not UI metadata.

- `character_id` scopes character-owned conversations, memory, emotion, voice profile, skills and settings.
- `session_id` identifies one live interaction session and must be bound to exactly one character.
- `conversation_id` must be owned by the same character/session policy before history access or mutation.
- `request_id` correlates one request lifecycle; `event_id` identifies one event; `stream_id` identifies one stream; `turn_id` identifies the turn being changed. These identifiers are not interchangeable.
- The active character, selected route, current page or renderer-provided label is never an authorization source.
- Missing identity on a command that requires it is rejected before the application service is called.
- The UI receives only the minimum identity metadata needed to render scoped state.

The Rust use case remains the authorization authority. Schema validation proves shape and bounds only; it does not prove that the caller owns a character, session, conversation, file or capability.

## 4. Errors and compatibility

Stable error codes include the current classes: `invalid_request`, `feature_unavailable`, `invalid_argument`, `internal_error` and `bridge_closed`. New codes may be added compatibly. A code's meaning must not be repurposed after release.

V1 compatibility rules:

1. Do not change the meaning, type, requiredness or bounds of an existing field in v1.
2. Do not remove or rename a command/event or narrow a previously valid enum in v1.
3. Additive optional fields are permitted only when all v1 consumers ignore unknown optional fields safely; the current strict top-level envelope schema rejects undeclared fields, so update the canonical schema and regenerate both clients atomically.
4. A breaking change requires a new protocol version and an explicit adapter/migration. Never silently reinterpret v1 data.
5. Unsupported versions fail closed with a safe protocol error; no implicit downgrade.
6. Contract fixtures must cover both valid and invalid examples for every envelope and every command payload.

The current protocol parser enforces exact version equality. There is no negotiated downgrade path. Until a future negotiated protocol is explicitly implemented, the desktop host and bundled UI must ship as a matched protocol version.

## 5. Secret and privacy boundary

Requests may legitimately contain a secret only for an explicitly secret-writing command (currently `settings.set_secret`). Such values are transient input to the trusted Core and must not be logged, echoed, placed in events, included in diagnostics, or retained in renderer state longer than required to submit the operation.

All response payloads, error details, events and diagnostics pass through recursive secret redaction. Credential-like keys include API keys, authorization, access/refresh tokens, passwords, secrets, credentials and private keys, including normalized suffix variants. Redaction must happen before serialization/fan-out, not only in the UI renderer.

Additional rules:

- Secret reads return presence/masked metadata or opaque references, never the secret value.
- Raw local paths are not returned; path values are represented by safe labels or `[LOCAL_PATH]`.
- Raw audio, screen frames, transcripts, attachment bytes and unrestricted tool output are not broadcast as diagnostics/events.
- Redaction is defense in depth, not permission to accept secrets in arbitrary payloads. Secret-bearing commands remain explicitly allowlisted.
- Logs record command name, correlation ID, outcome and safe metadata only.

## 6. Transport independence and Tauri mapping

The command dispatcher and event hub are transport-neutral application-boundary components. Qt WebChannel is only the current transport adapter. Tauri must call the same application use cases through a Rust-owned composition root and expose only a thin, allowlisted command/event adapter.

The Tauri implementation must not:
- duplicate the command registry or authorization policy in JavaScript;
- create a second application Runtime per window;
- let the frontend access databases, secrets, filesystem, shell, provider SDKs or device APIs directly;
- treat a successful IPC send as successful command completion;
- emit events after the owning Runtime has shut down;
- permit an event from one character/session to update another character/session's UI.

Rust DTOs should use explicit serde names matching the snake_case wire format, deny unknown fields for envelope types, validate IDs/version/bounds before dispatch, and map typed application errors to the v1 error envelope. Do not serialize internal Rust error/debug representations to the renderer.

## 7. Known implementation boundary and follow-up

The current repository already contains the canonical v1 JSON Schema, a Python runtime validator/dispatcher, event/stream hub, recursive redaction, and a generator for TypeScript and Python payload types. This task freezes their contract semantics; it does not claim that Tauri or the Rust production composition root is wired.

The current generated TS `CommandRequest` / `CommandResponse` types and Rust serde DTOs must remain aligned with the canonical schema as the Rust/Tauri host is implemented. Concrete Rust types and cross-language fixtures belong to KRP-011/012 and Tauri integration belongs to KRP-030. The legacy Qt transport remains until the Tauri cutover task proves parity; it is not the final host.

## 8. Verification

Source-level review on `new-main` inspected the canonical schema, generator, generated TypeScript/Python files, protocol parser, dispatcher, event hub and current Tauri scaffold. The generator provides the reproducible check:

`python -m kira.ui_bridge.codegen --check`

No test suite, generator command, frontend typecheck, Rust build, Tauri launch, WebView2 test or GitHub Actions workflow was run during this documentation task. Those remain explicit execution gates; this record does not claim they passed.
