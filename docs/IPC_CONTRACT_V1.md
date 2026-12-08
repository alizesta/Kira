# Kira Runtime IPC Contract v1

**Canonical schema:** [`ui/contracts/v1/ipc.schema.json`](../ui/contracts/v1/ipc.schema.json)  
**TypeScript projection:** [`ui/contracts/v1/ipc.ts`](../ui/contracts/v1/ipc.ts)  
**Rust DTOs and validators:** [`rust/kira-core/src/ipc.rs`](../rust/kira-core/src/ipc.rs)

This contract defines the transport envelope only. It does not grant capabilities, define command-specific payload semantics or replace Runtime authorization. The Runtime command catalogue remains the authority for which commands exist, which payload schema each command accepts, which identity fields are mandatory and which capability/approval policy applies.

## 1. Version and compatibility

- The wire field is `protocol_version`; v1 is the integer `1`.
- Every request, response, event, stream frame and cancellation message carries the version.
- An unsupported version is rejected with `unsupported_version`; no silent downgrade or best-effort reinterpretation is allowed.
- Objects reject unknown fields. Adding, removing or changing the meaning/type/requiredness of a wire field is a breaking change and requires a new protocol version or an explicitly negotiated compatibility adapter.
- Command and event names use lower-case dotted segments, for example `chat.submit_message` and `voice.level_changed`.
- IDs are opaque stable tokens. Retries of the same logical operation retain the same idempotency identity at the owning command layer; a new transport attempt gets a new `request_id`.

The old `kira/ui_bridge/ui-bridge-v1.schema.json` and generated Qt/QWebChannel bridge types describe the legacy Python bridge. They are migration evidence, not the canonical contract for the new Rust/Tauri host. Do not copy their command catalogue or loose `unknown` payloads into the final product.

## 2. Request and response

A command request contains `protocol_version`, `request_id`, `command`, and an object `payload`. Optional `scope` carries explicit identity, and optional `deadline_ms` is a relative upper bound from Runtime admission (1–300000 ms). The UI must not infer identity from the active tab or current character.

A response echoes the original `request_id` and is a discriminated union:

- `status: "ok"` contains `result`.
- `status: "error"` contains a typed `error`.

Exactly one outcome is present. A transport timeout does not imply that a side effect did not happen; callers must use command-level idempotency and query/reconcile operations before retrying uncertain mutations.

## 3. Identity scope

`scope` supports `character_id`, `session_id`, `conversation_id`, `run_id`, `turn_id` and `invocation_id`.

- Session, conversation and Run scope require `character_id`.
- Turn scope requires `conversation_id`.
- Invocation scope requires `run_id`.
- A command's catalogue entry determines the exact required scope. Missing required scope, foreign-character scope and mismatched parent/child IDs fail closed.
- The envelope permits an empty/partial scope for genuinely global operations; this is not permission to omit scope from character-owned operations.

## 4. Errors

The stable error codes are `invalid_input`, `unsupported_version`, `not_found`, `conflict`, `unauthorized`, `forbidden`, `approval_required`, `cancelled`, `deadline_exceeded`, `unavailable`, `rate_limited` and `internal`.

Errors carry a bounded human-readable message, a `retryable` hint and optional correlation ID. The hint is advisory, never authorization to retry a non-idempotent side effect. Optional `details` may contain safe scalar diagnostic metadata only. Never include API keys, tokens, passwords, raw credentials, transcript/message text, raw screen/audio data, unbounded tool output or unredacted provider responses.

Domain errors are translated to this transport taxonomy at the adapter edge. Domain-specific codes remain inside the owning domain unless deliberately added through a versioned contract change.

## 5. Events and streams

Events carry a stable `event_id`, dotted `event_name`, RFC 3339 `occurred_at`, explicit `scope`, and an object `payload`. Optional `request_id` and `correlation_id` link an event to its initiating operation. Optional `sequence` is monotonic within an ordered producer stream; it is not a global ordering guarantee across independent producers.

Stream frames carry `stream_id`, originating `request_id` and a zero-based monotonic `sequence`. The `kind` discriminant controls the legal fields:

| kind | Required | Forbidden |
|---|---|---|
| `chunk` | `payload` | `error` |
| `completed` | none | `payload`, `error` |
| `failed` | `error` | `payload` |
| `cancelled` | none | `payload`, `error` |

The Runtime guarantees one terminal frame per stream, contiguous sequence numbers, bounded buffering/backpressure and subscriber isolation. Terminal frames are never followed by more chunks. Slow/disconnected subscribers cannot block the Runtime or other subscribers.

## 6. Cancellation

Cancellation is an explicit `CancelRequest` with its own `request_id` and a `target_request_id`. `CancelResponse.accepted` means the Runtime accepted the cancellation signal, not that every downstream provider/tool has already stopped or that no side effect occurred. The original request still resolves to one terminal response/frame. Cancellation propagates through model calls, tools, workers and streams; owners that cannot safely interrupt must report their final/uncertain outcome and preserve recovery evidence.

A cancellation request is idempotent for a given target. Cancelling an unknown or already-terminal request is a safe negative acknowledgement, not a reason to mutate unrelated work.

## 7. Security and Tauri boundary

- Tauri commands are thin adapters over one Rust Runtime. They validate envelope/version/scope, call the named use case, translate typed errors and return bounded results.
- The frontend cannot invoke arbitrary shell, filesystem, database, network, provider, device or secret-store operations.
- The Runtime command catalogue performs payload validation, authorization, approval, provenance/taint checks, deadlines, idempotency, output limits and audit.
- Secret values never cross into React state or normal events. Secret writes use dedicated secret-store operations; ordinary settings DTOs expose only masked/presence metadata or opaque references.
- All payloads and event data are untrusted at the receiving boundary. Parsing is not authorization.

## 8. Rust and TypeScript ownership

The JSON Schema is the canonical wire-shape source. The TypeScript file is a generated projection and must stay structurally aligned. Rust DTOs in `kira-core::ipc` provide typed transport shapes and local validation; Tauri adapters will use these types rather than hand-built JSON maps.

Command-specific payload/result types are introduced with their owning Runtime use cases. This keeps the transport contract stable without prematurely freezing the full command catalogue before KRP-010/KRP-012 establish the final crate and domain boundaries.

## 9. Verification boundary

The initial implementation adds the schema, TS projection, Rust DTOs and Rust unit tests for identity ancestry, command/version/deadline validation, stream-frame shape and bounded errors. Repository source inspection confirms the legacy Qt bridge has a separate v1 schema and generated type file.

No Cargo test, TypeScript typecheck, JSON Schema validator or Windows/Tauri runtime test has been executed in this environment. KRP-004 must remain in progress until those commands are run in a local toolchain and the schema-to-TypeScript consistency check is executable. The existing Qt bridge remains transitional and is not changed by this task.
