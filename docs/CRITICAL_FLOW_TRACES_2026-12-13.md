# Kira Critical End-to-End Flow Traces — 2026-12-13

**Task:** OPT-004 — Trace critical end-to-end execution paths  
**Status:** Source-level traces captured; defect reconciliation and runtime verification pending  
**Branch:** `new-main`  
**Inspected source HEAD:** `967d3aa15041cb20088737d2b3fc08d83cd37866`  
**Machine-readable traces:** [CRITICAL_FLOW_TRACES_2026-12-13.json](CRITICAL_FLOW_TRACES_2026-12-13.json)  
**Method:** Read-only code inspection of the pinned Git commit. No Windows runtime, device, provider, process integration or test execution was available.

## Common transport and lifecycle

The Web Shell calls `ui/src/bridge/call.js`, which re-exports `tauri-ipc.js`. The bridge constructs a v1 envelope with a unique request ID and optional character scope, then invokes the single native command `kira_host_dispatch`. The native command forwards raw JSON to `Host.handle`; the Rust Dispatcher parses the envelope, validates the canonical schema, enforces size and scope constraints, finds the registered handler, catches panics that occur **inside that handler invocation**, redacts the response and returns a correlated envelope.

Domain commands do not call individual Tauri commands. They all share one Host/Dispatcher. The only other native commands are the companion-window toggle, self-hide and main-window focus operations. The canonical contract is `kira/ui_bridge/ui-bridge-v1.schema.json`; Rust validation is `rust/kira_ipc/src/envelope.rs` and `dispatch.rs`; the frontend bridge is `ui/src/bridge/tauri-ipc.js`.

Startup constructs one Host and one Runtime. The Tauri path keeps Runtime ownership on the main thread and shares only the thread-safe Host with the WebView. A dedicated event-forwarder drains the Host EventHub every 20 ms and emits `kira-ipc-event`. On exit it stops the event worker, closes the Dispatcher and shuts down Runtime. The separate `kira-hostd` entrypoint uses the same Host bootstrap over JSON-lines stdin/stdout; EOF follows the same close/shutdown pattern.

## Critical flow traces

### FLOW-01 — Startup, event transport and shutdown

1. `ui/src-tauri/src/main.rs::run` builds Tauri, installs the approved plugins/window policy and resolves the application data directory.
2. Native startup opens bounded redacted crash/telemetry files and calls `Host::start_with_file_sinks`.
3. Host bootstrap constructs Runtime services, opens persistent stores, creates one Dispatcher from the canonical IPC registry and registers the domain handlers.
4. After startup-health/crash hooks are installed, Tauri manages the `Arc<Host>`; Runtime remains owned by the main-thread stack frame.
5. `start_event_forwarder` polls `Host::drain_events` every 20 ms and emits versioned event envelopes over `kira-ipc-event`.
6. Application exit stops the forwarder with a 250 ms grace, calls `Host.close`, then `Runtime.shutdown`. The headless host follows equivalent teardown when stdin ends.

Failure/recovery: a diagnostics/Host startup failure prevents the app from reaching normal operation. Dispatcher closure rejects subsequent commands with `bridge_closed`. Worker panic is recorded through CrashEvidence. A stuck event sink is not allowed to hold shutdown indefinitely; the worker is detached after the bounded grace and the clean-shutdown acknowledgement reports failure.

### FLOW-02 — Chat submit, provider execution and streamed reply

1. ChatWorkspace loads Characters, Sessions, Conversations and Messages via `character.list`, `session.list/create/activate`, `chat.list_conversations` and `chat.get_messages`.
2. On submit, it creates a conversation if needed and binds it to the active session with `session.activate`.
3. It sends `chat.submit_message` with character/session/conversation IDs, text and attachments.
4. Dispatcher validates the v1 command; ChatService validates the CharacterId/SessionId, authorizes the session and conversation ownership, parses edit metadata/attachments and opens a RequestRegistry token.
5. ChatService tracks the request in the session and submits it to a bounded per-session FIFO. The active job is run by a worker; queued jobs are retained until the lane is freed.
6. The Chat store is an `ObservingStore` decorator over `SqliteChatStore`. User transcript commit occurs before Memory observation enqueue.
7. Chat builds a provider-neutral Context from recent transcript, attached text/image data, character prompt and optional Brain decision. Brain may reorder only routes already admitted by the canonical Planner.
8. ModelGateway selects a provider route and owns cancellation, timeout, same-route retry/cooldown and alternate-route failover. The driver streams through the Host event hub.
9. The assistant turn is committed to the transcript store. A terminal `request_completed`, `request_failed` or `request_cancelled` event is emitted and the RequestRegistry records one terminal outcome.
10. ChatWorkspace normalizes stream events, filters by active character/session/request, rejects older sequence IDs, batches visual updates and reloads transcript history on terminal events.

Failure/recovery: envelope/schema/scope errors fail before Chat execution. Unknown session, wrong conversation owner or queue saturation fails the request. Provider failure records a safe code, retryability and partial output; cancellation emits a terminal cancellation and preserves non-empty partial assistant text. Memory enqueue is best-effort after commit; history backfill repairs missed observations. EventHub lag is surfaced as a lag event.

**Unresolved worker panic transition:** the detached Chat worker calls `run(&job)` and only then frees the queue lane and removes the next job. The worker-exit guard only records that the worker exited. A panic during `run` bypasses the request finish closure and queue-finish path; Dispatcher `catch_unwind` cannot catch a panic occurring later on the detached thread. No Drop guard was found here that marks the request terminal or releases the active session lane. This must be closed under OPT-018 before reliability acceptance.

### FLOW-03 — Attachments and screen capture

1. ChatWorkspace accepts up to five file selections, reads each via FileReader to a Base64 data URL and tracks its own extension/size limits.
2. Eye Vision capture calls `vision.capture_attachment` with `user_confirmed=true`. The UI hides the main WebView while the native capture occurs and restores/focuses it in a `finally` path.
3. Host reads capture policy/allowlist/blocklist/profile/monitor settings and calls the single CaptureWorkerService. The worker applies the foreground privacy gate, monitor restriction, request timeout, pixel bounds and per-minute rate/budget policy. Eye streaming uses a one-slot latest-frame mailbox and stops on privacy denial/repeated faults.
4. Captured bytes or selected files are added to the same Chat attachment list and submitted inside `chat.submit_message`.
5. ChatService MIME-sniffs image bytes and turns them into provider image data URIs. For non-image entries the current handler constructs `AttachedFile` from `attachment.text`; the visible UI path sends Base64 `b64` for file entries and does not extract text before submission. The ContextBuilder inserts `AttachedFile.text` into the user message, so model-visible non-image file content is not established by this route.

**Verified source-level boundary mismatches:**
- UI ordinary attachments advertise a 50 MiB aggregate, but the canonical ordinary IPC envelope cap is 8 MiB; only `voice.transcribe_file` is exempted to the 16 MiB absolute limit. Base64 further increases payload size. Large user-selected files can therefore be rejected before ChatService sees them.
- Core `chat.get_turn_attachments` returns an object shaped as `{attachments:[...]}`; ChatWorkspace tests the return value as a bare array and maps it directly. Edit/regenerate restoration therefore fails its payload-shape check.
- Core `chat.delete_turn_messages` returns `{deleted:n}`; ChatWorkspace applies `Number(response) < 1`. An object converts to NaN, so the UI does not correctly detect a zero-deletion result.
- Regeneration deletes only the assistant role, then sends a new `chat.submit_message` with metadata `{replace_user:true, turn_id}`. ChatService accepts only `{action:"regenerate", replaces_turn_id}` (or the equivalent edit action). The submitted metadata is not recognized, so the normal append path is used and the user turn is duplicated instead of rewinding/replacing the previous turn.

These are source-level contract/flow findings, not a claim of a reproduced Windows user-visible failure. Track payload-envelope corrections in OPT-012, attachment extraction/limits and lifecycle in OPT-029, and edit/regenerate semantics in OPT-021.

### FLOW-04 — Voice start, device ownership, live events and stop

1. VoicePage loads `voice.status`, `voice.settings_snapshot`, `voice.devices`, `voice.model_catalog` and `character.list`.
2. A route switch saves the requested `voice_engine` through `voice.update_settings`, then sends `voice.command(operation:"start", route)`.
3. Host builds either a LocalVoiceConfig (settings flags, Python interpreter, ASR host executable/model/tokens, microphone/output IDs) or GeminiLiveConfig (active profile prompt, configured provider ID and protected API key callback).
4. The command spawns an asynchronous route-open worker and returns an accepted/opening response. VoiceRuntimeService resolves the requested route and only starts device capture when explicitly opened; one active Voice session is owned by VoiceState.
5. Local Voice launches the Rust Sherpa ASR worker and Python Piper TTS child; Gemini Live uses the configured live transport. The service handles panic during session open and publishes started/error/cancelled events.
6. VoicePage polls status/device snapshots and drains `voice.events`; it sends stop/interrupt/mute/device-selection and speak operations through the same Host dispatcher. `voice.command(stop_primary)` closes the active session.

Failure/recovery: configuration/path/model/key/device errors become stable Voice error states/events. Local fallback occurs only when the Settings fallback flag is enabled. Device inventory is a distinct OS-derived cache, not a device lease; one active session owns actual audio I/O. Voice start is asynchronous, so the first status read can legitimately report `opening=true`.

### FLOW-05 — Memory and Brain

1. Chat retrieves the selected character's Memory and asks Brain to decide using the current user text/context and character Settings.
2. The Brain state repository reads/writes the per-character Rust state document with optimistic revision protection; the previous canonical JSON remains a read-only migration source during Shadow mode.
3. Brain's preferred route only reorders the Planner's already allowed routes; it cannot authorize a provider or bypass network policy.
4. After each Chat transcript write commits, ObservingStore enqueues a character-scoped Memory observation to the bounded Memory worker.
5. Memory persists facts/embeddings in a character-specific `memory_v3/<character_id>/memory.sqlite3` store; vector indexes are derived caches. `memory.*` commands validate character scope.
6. `memory.forget_all` first reads the maximum Chat message ID and uses it as a watermark so older transcript history is not re-imported after forget.

Failure/recovery: Memory queue overflow/worker failure does not fail the user-facing Chat transaction; history backfill is the repair path. Invalid or cross-character Memory scope fails closed. Brain errors degrade to the baseline prompt/skip optional reflection and do not intentionally fail Chat.

### FLOW-06 — Provider selection, protected credentials and failover

1. Settings owns protected provider secrets; custom provider/route metadata is stored separately in `providers_user.json`.
2. Host bootstrap builds RouteRegistry, the registered provider driver set and one Planner/Gateway. Built-in routes are read-only; user routes are usable only when a matching driver is installed.
3. Chat and Kode ask the Planner for routes by character. Manual/default route and network/failover settings shape that plan.
4. ModelGateway executes the route, applies its timeout/cancellation and bounded retry/cooldown/failover rules, then reports the route that actually completed.

Failure/recovery: a missing credential or unsupported driver does not become a fabricated success; the route is omitted/rejected. Brain preference cannot add a route beyond the Planner's approved set. Provider metadata and credentials have separate persistence owners; partial update/delete consistency remains to be proven.

### FLOW-07 — MCP discovery and execution boundary

1. User maintains `kira_mcp.json`; the parser bounds it to 1 MiB, validates exactly one stdio/http transport, validates tool levels/allow/deny and stores environment-variable names rather than raw secret material.
2. Host installs a safe `mcp.list` config handler and wraps it with the MCP runtime handler.
3. McpRuntime starts enabled stdio executables on separate threads without a shell, uses a scrubbed environment, performs MCP initialize and list-tools under per-server timeouts, and applies allow/deny/risk-level/max-tool filters.
4. `mcp.list` combines safe config metadata and starting/ready/failed/unsupported status plus discovered tool descriptions.

**Known unimplemented transition:** the Host MCP source explicitly says that tool execution and owner approval are unavailable; the current MCP runtime discovers tools but has no path that calls the MCP server's `tools/call` method through CapabilityBroker/Approval. HTTP transport is also unsupported and reported as such. Do not represent MCP discovery as tool-execution support.

Failure/recovery: missing configuration is normal; broken configuration fails closed. Process start/handshake/list failure becomes a fixed redacted status. Runtime clients are held in memory and their child process lifetime follows connection drop/shutdown.

### FLOW-08 — Kode run, capability broker and approval

1. ChatWorkspace recognizes the explicit `/kode <workspace> | <task>` form only for Kira and calls `coding.start`.
2. Host authorizes the character/session pair and canonicalizes the workspace; it must exist and match the user's registered projects in `projects.json`.
3. Kode opens the durable `kode_runs.sqlite3` RunStore and records run transitions/steps/checkpoints/approval tickets. Worker/control maps and live process handles remain in memory.
4. Kode asks the same Planner/ModelGateway for model text and runs the Harness Engine under finite turn/time limits.
5. Tool actions pass through a per-run Authorizer and ExecutionBroker with a workspace-bound adapter and scoped AuthContext. Process execution uses approved capabilities/commands, bounded output, explicit environment policy, cancellation/deadline and process-tree cleanup.
6. A paused action emits `chat.code_output(kind:"approval")`. UI displays a confirmation; `coding.approve` authorizes the matching run/session or, when no Kode run matches, forwards to Chat's distinct ApprovalBoard.
7. The terminal run outcome is emitted as done/declined/cancelled/failed, then the in-memory control entry is removed.

Failure/recovery: unknown session, non-canonical/unregistered workspace, unsupported capability, failed execution or expired approval fails closed. RunStore recovery can distinguish completed/paused/interrupted durable runs; it does not by itself guarantee cleanup of a live process that panics mid-run.

**Unresolved control cleanup:** `coding.start` inserts the run's in-memory Control before spawning the worker. If spawn fails, the IPC handler returns an error but the map insertion is not rolled back. If the worker panics before its final `runs.remove`, the exit guard records evidence but leaves a stale Control and no terminal run event. This needs a worker-exit/finalization guard and spawn-failure rollback under OPT-018.

## Unhandled transitions and issue ownership

| ID | Severity | Unhandled/mismatched transition | Relevant future task |
|---|---|---|---|
| FLOW-01 | High | Chat detached-worker panic can skip request terminal outcome and queue-lane release. | OPT-018 |
| FLOW-02 | High | UI attachment size envelope (50 MiB) exceeds ordinary IPC envelope cap (8 MiB). | OPT-012 / OPT-029 |
| FLOW-03 | High | UI file attachments send Base64, but Chat non-image parser only consumes text; model-visible file content is not delivered. | OPT-029 |
| FLOW-04 | High | Attachment restoration expects an array while Core returns `{attachments:[]}`. | OPT-012 / OPT-029 |
| FLOW-05 | Medium | Delete-turn result is an object while UI treats it as a numeric result. | OPT-012 / OPT-021 |
| FLOW-06 | High | Regenerate metadata does not match Core's `action/replaces_turn_id` contract, so old user turn is not rewound and can be duplicated. | OPT-012 / OPT-021 |
| FLOW-07 | High | MCP tools are discovered but there is no MCP tool-call/approval execution path. | OPT-025 / OPT-031 |
| FLOW-08 | Medium | Kode thread-spawn failure/panic can leave a stale Control and no terminal event. | OPT-018 / OPT-020 |
| FLOW-09 | Medium | Active-character and Voice-profile source-of-truth discrepancies from OPT-003 affect initial selection/profile loading. | OPT-003 / OPT-021 / OPT-023 |
| FLOW-10 | Medium | Route metadata and protected secrets are separate stores; atomic update/delete recovery is not established. | OPT-027 / OPT-028 / OPT-032 |
| FLOW-11 | Low | EventHub lag is surfaced, but the UI's recovery depends on a subsequent history/activity refresh; explicit replay from an event cursor is not part of the inspected bridge. | OPT-015 / OPT-019 |

## Evidence and limits

The traces are pinned to `967d3aa15041cb20088737d2b3fc08d83cd37866` and source paths are linked in the JSON record. Tests visible in the repo are evidence of intended coverage only; none were executed during this inspection. The following runtime checks remain mandatory: normal Chat/provider streaming and provider failover; interruption/cancel during provider I/O and tool approval; non-image attachment extraction/size boundaries; local/Gemini Voice startup/stop and hotplug; real Windows foreground privacy/capture; Memory queue saturation/backfill; MCP handshake and eventual tool execution; Kode approval/timeout/panic cleanup; Tauri startup/shutdown and updater/restart recovery.

**Disposition:** OPT-004 remains `[~]`. Source traces and unhandled transitions are recorded, but the defects above require correction under their owning tasks and end-to-end tests on the target environment before acceptance.
