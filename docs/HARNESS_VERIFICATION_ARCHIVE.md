# Harness Verification and Runtime Audit Archive

> Consolidated harness acceptance criteria, audit findings, prompt paths, task-state rules, critical-flow traces and host-composition evidence. Dated traces are historical snapshots, not current verification.


---

# Source: `docs/CRITICAL_FLOW_TRACES_2026-12-13.md`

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


---

# Source: `docs/HARNESS_ACCEPTANCE.md`

# Harness acceptance and freeze (HNS-171)

Gates that define "done"; each is enforced by a test, not by this text.

| Gate | Enforced by |
|---|---|
| One execution authority (`registry.execute` only from known call sites) | tests/test_harness_architecture_guards.py |
| One process owner (`subprocess` only in the broker) | tests/test_harness_architecture_guards.py |
| One dispatch, one store, one model gateway | tests/test_harness_freeze.py, tests/test_harness_chat_bridge.py |
| Retired paths stay gone (WorkflowLifecycle, MaintenanceCoordinator, worker_host) | tests/test_harness_freeze.py |
| Approvals bound to run, args, tool contract, policy version | tests/test_harness_fault_matrix.py, tests/test_harness_taint_policy.py |
| KSE: ten phases, patch binding, cleanup, supervisor-only activation | tests/test_harness_kse_service.py, tests/test_harness_kse_cleanup.py |
| Characters isolated (runs, memory paths, voice, workspaces, context) | tests/test_harness_character_isolation.py |
| Retirements reversible | every change is a git commit; rollback is `git revert` |

Live checks that need the owner's machine: run `python -m tests.harness_eval.run_eval out.json`, judge the null `ok` rows,
and score with `score.py` (HNS-172). Re-run it after every major change; `self_tuning.decide` compares two such files.


---

# Source: `docs/HARNESS_AUDIT.md`

# Harness source audit (HNS-001, complete) — 2026-12-05

> Status note 2026-12-08: this audit is the 2026-12-05 baseline. Rows that call the Harness "partial" or the legacy loops "active" are historical; the current state is in docs/HARNESS_ACCEPTANCE.md.

Targeted grep/read, not a full-line review. Every item below is traceable to a file path.

---

## 1. Capability inventory (ToolRegistry as sole catalogue)

| Tool / capability | Owner module | Access level | Categories | Notes |
|---|---|---|---|---|
| `get_datetime` / `get_system_info` / `get_resource_usage` / `get_disks` / `get_network_info` | `tools/builtin.py` | READ | time, system | |
| `list_running_apps` / `get_active_window` / `find_app` | `tools/builtin.py` | READ | apps | |
| `list_allowed_folders` / `search_files` / `list_folder` / `file_info` / `read_file` | `tools/builtin.py` | READ | files | PathPolicy enforced |
| `open_app` / `open_path` / `open_url` | `tools/builtin.py` | ACTION | apps, files | |
| `bluetooth_status` / `bluetooth_on` / `bluetooth_off` | `tools/builtin.py` | ACTION | system | |
| `windows_control_info` | `tools/builtin.py` | READ | meta | always_visible |
| `make_folder` / `create_file` / `append_text` / `copy_item` / `rename_item` | `tools/builtin.py` | ACTION/SENSITIVE | files | SENSITIVE when mutating |
| `write_file` / `delete_file` / `move_file` / `delete_folder` / `batch_files` / `organise_folder` / `undo_file_operation` | `tools/builtin.py` | SENSITIVE | files | explicit confirmation required |
| `agent_ask` / `agent_status` / `agent_answer` | `tools/autonomy.py` | ACTION/SENSITIVE | agents | |
| `window_list` / `window_active` / `window_focus` / `window_close` / `window_terminate` / `window_set_state` | `tools/builtin.py` | ACTION/SENSITIVE | apps | |
| `screen_look` | `tools/builtin.py` | READ | desktop | privacy-filtered |
| `type_text` / `press_keys` / `clipboard_set` / `clipboard_get` | `tools/builtin.py` | SENSITIVE | desktop | |
| `ui_list_controls` / `ui_click` / `ui_click_confirmed` / `ui_set_text` / `mouse_click` | `tools/builtin.py` | SENSITIVE | desktop | |
| `agent_stop` / `agent_health` / `mcp_info` | `tools/builtin.py` | ACTION | agents, mcp | |
| `web_search` / `web_read` / `web_research` / `web_research_status` | `tools/webintel.py` | READ/ACTION | web | WebIntel session-serialised |
| `get_weather` | `tools/builtin.py` | READ | web | |
| **MCP tools** (dynamic) | `mcp/registry.py` → `registry.register()` | varies | mcp | registered as ToolRegistry descriptors; no independent dispatch |
| **Plugin tools** (dynamic) | `tools/plugin_loader.py` | varies | plugins | read-only external descriptors; plugin-specific dispatch forbidden |
| **Kira GitHub tools** (`kira_github_*`) | `tools/selfgithub.py` | SENSITIVE | github | require approval; commit only to repo |
| **Kira self-diagnostic tools** (`kira_read_logs`, `kira_self`) | `tools/selfdiag.py` / `tools/selfgithub.py` | READ | selfdiag | fast-path, direct result |

**Key invariant**: Every executable capability (built-in, native, MCP, plugin, UI command, self-maintenance) is registered in `ToolRegistry` exactly once. `ToolAgent` and `Dispatcher` are the only execution paths. No parallel registry or executor exists.

---

## 2. Execution-loop traces (current & target)

| Loop | Entry point | Model turn | Tool dispatch | Policy gate | Persistence | Stop / cancel | Status |
|---|---|---|---|---|---|---|---|
| **Chat (legacy)** | `ChatApplicationService.submit_message()` → `ChatCoordinator.submit()` → `ToolAgent.run()` | `HybridRouter.chat_stream()` | `ToolAgent._run_calls()` → `ToolRegistry.execute()` | `AccessManager` (confirm/grant/intent/taint) + `execution_guard` | `ChatPersistence` (SQLite) via `ChatApplicationService._persist_response()` | `ToolAgent.request_cancel()` + global `drop_all_pending()` | **Active** — to be retired after Harness cutover |
| **Kode / coding** | `chat_code_ui.py` → `KodeAutonomousEngine.run()` | `router.chat_stream()` (internal) | Own tools: `tool_read`, `tool_write`, `tool_replace`, `tool_run`, `tool_shell`, `tool_review`, `tool_plan`, `tool_lint`, `tool_diff`, `tool_git`, `tool_delete`, `tool_memory` | `execution_guard` checked per tool (`_guard_denied`) | Checkpoint JSON in `.ai1code_sessions/`; final ZIP delivery | `should_stop` callback + `request_cancel()` | **Active** — HNS-114 will convert to Harness profile |
| **KSE maintenance** | `SelfMaintenanceOrchestrator` / `WorkflowLifecycle` | None (deterministic) | `StagedPatchService`, `StagedPatchArtifact` | `MaintenanceApprovalVerifier` + `AuditJournal` hash chain | `AuditJournal` (JSONL) + staged patches | `cancel()` / `emergency_stop()` + `acknowledge_safe_stop()` | **Active** — HNS-118–123 will convert to Harness capabilities |
| **Harness (target)** | `HarnessRuntime.submit(RunInput)` | `ModelGateway` → `HybridRouter` | `Dispatcher.execute()` → `ToolRegistry.execute()` | `AccessManager` + Rust `kira_harness_core` (transition, repeat guard, grants, budget, path policy) | `RunStore` (SQLite, Rust-backed) | `HarnessRuntime.cancel()` + global `stop_all()` | **Active (2026-12-08)** — the only chat, Kode-model, KSE and background path; legacy loops retired |

**Legacy loop convergence**: All three legacy loops already funnel through `ToolRegistry.execute()`. The Harness adds a single state machine, budget, durable RunStore, and verifier hooks around that same choke point.

---

## 3. Duplicate-ownership matrix

| Responsibility | Current owner(s) | Target owner (Harness) | Migration note |
|---|---|---|---|
| **Top-level lifecycle** | `ChatCoordinator` (per session) + `KodeAutonomousEngine` + `SelfMaintenanceOrchestrator` | `HarnessRuntime` (one per Run) | HNS-027/028: single loop, no nested agents |
| **Model gateway** | `HybridRouter` (direct in Chat, internal in Kode) | `ModelGateway` (thin wrapper over `HybridRouter`) | HNS-052: text streaming done; native function calling open |
| **Capability catalogue** | `ToolRegistry` (shared) | `ToolRegistry` (unchanged) | HNS-064: DONE — sole catalogue confirmed |
| **Policy / confirmation** | `AccessManager` (taint, grants, intent, path) + `ToolAgent` pending slot | `CapabilityPolicyEngine` (Rust) + `AccessManager` as constraints | HNS-077: repeat/confirm moved to Rust; taint/intent open |
| **Execution dispatch** | `ToolAgent._run_calls()` / `Kode tool_*` / `WorkflowLifecycle` tools | `Dispatcher` (one per Run) | HNS-070/175: verifier hooks, repeat guard added |
| **Run state persistence** | `ChatPersistence` (messages) + `Kode` checkpoints (JSON) + `KSE` audit (JSONL) | `RunStore` (Rust SQLite) for Run/Plan/Step/checkpoint/approval/lease/budget/idempotency | HNS-092–094: Rust store implemented; TaskStore/KSE import open |
| **Process execution** | `auto_agent_process.run_bounded_process()` + `tools/winrunner.py` | `ExecutionBroker` (reuse same primitives) | HNS-105/106: not started |
| **Workspace lifecycle** | `auto_agent_workspace.py` (Kode) | `ExecutionBroker` binds workspace to Run | HNS-107: not started |
| **Context composition** | `ContextBuilder` (Chat) + `Kode` inline prompt + `KSE` none | `ContextBuilder` sole composer (HNS-040) | Chat & Gemini Live use it; Kode/utility prompts open |
| **Stop / cancel** | `ToolAgent.request_cancel()` + `Kode should_stop` + `KSE cancel/emergency_stop` | `HarnessRuntime.cancel()` + `RunStore.stop_all()` | HNS-031: in progress; Kode/KSE stop not yet unified |
| **Approval tickets** | `ToolAgent` pending slot (memory) + `KSE` approval verifier | Immutable approval tickets in `RunStore` (HNS-084) | Rust `Grants` + `save_pending/take_pending` implemented |
| **Self-maintenance** | `selfgithub.py`, `selffix.py`, `selfdiag.py` | Harness capabilities (`kira_self`, `kira_github_*`) | HNS-179/180: in progress |

---

## 4. Data stores

| Store | Backend | Scope | Contents | Owner / authority |
|---|---|---|---|---|
| **Chat transcript** | SQLite (`chat/sqlite_repository.py`) | Per character | Messages, conversations, metadata, snapshots | `ChatPersistence` / `ChatHistoryFacade` |
| **Semantic memory** | Rust `memory_engine` (SQLite + vector) | Per character | Embeddings, entities, relationships | `MemoryServiceAdapter` → Rust |
| **Emotional / relationship / learning state** | Rust `emotional_engine` (SQLite) | Per character | Mood, traits, interaction history | `MoodStateService` → Rust |
| **Settings / preferences** | JSON (`config.py` → `settings.json`) | Global + per character | Tools mode, provider keys, allowed paths, UI | `RuntimeSettingsApplicationService` |
| **Voice / audio** | Rust voice runtime + bridges | Per session | Device handles, streaming state, TTS cache | Voice Runtime (Rust) — never in Harness |
| **Kode checkpoints** | JSON (`.ai1code_sessions/<hash>/checkpoint.json`) | Per mission | Workspace snapshot, baseline texts, plan, logs, runs | `KodeAutonomousEngine` — migrated to `RunStore` at cutover |
| **KSE audit journal** | JSONL (`kse/workflow_lifecycle.py` → `AuditJournal`) | Per workflow | Hash-chained events, tool calls, patch digests | `SelfMaintenanceOrchestrator` / `WorkflowLifecycle` — migrated to `RunStore` at cutover |
| **Staged patches** | File system (`.kse/staged-patches/<patch_id>/`) | Per workflow | Diff, manifest, integrity hashes | `StagedPatchService` — Harness requests deployment; Supervisor verifies |
| **Harness RunStore** | SQLite (Rust `kira_harness_core::store::RunStore`) | Per Run | Run, Plan, Step, checkpoint, approval, lease, budget, idempotency, worker, artifact metadata | `HarnessRuntime` — **single writer**, Python calls Rust `apply()` |
| **Pending approvals** | JSON file (`kira_harness_pending.json`) or Rust `RunStore.pending` | Per owner (character) | One pending tool call with digest, summary, TTL | `PendingStore` / `RunStorePending` — restored on restart |
| **Request trace** | JSONL (`gemini_trace.jsonl` + `request_trace.py`) | Per request | Model/provider/tool timings, streaming chunks | `request_trace.trace()` — shared run_id with Harness (HNS-173) |
| **Startup / runtime logs** | JSONL (`logs/startup-performance.jsonl`, `runtime_logging.py`) | Process | Phase timings, memory samples, diagnostics | `get_runtime_log_writer()` |

**No second database, broker, vector DB, microservice, daemon, scheduler, or native runtime beside the owner** (Architecture Rule 12).

---

## 5. Dependencies (external & internal)

| Dependency | Purpose | Version pin / policy | Harness impact |
|---|---|---|---|
| **Python** | Core runtime | 3.11+ (Windows) | `HarnessRuntime` runs in Python |
| **Rust** | `kira_harness_core`, `memory_engine`, `emotional_engine`, `kse-supervisor`, voice | Stable toolchain; `Cargo.lock` committed | Native core built by `install.bat`; Python calls via PyO3 (`python-extension` feature) |
| **PySide6 (Qt)** | Desktop UI | System / bundled | UI never executes policy or owns resumable state (Rule 10) |
| **HybridRouter** | Provider abstraction, routing, failover | Internal — `kira/providers/router.py` | `ModelGateway` wraps it; no second router (Rule 4) |
| **MCP (Model Context Protocol)** | External tool servers | Optional; loaded on demand | Tools register as `ToolRegistry` descriptors only (HNS-067) |
| **Plugins** | User-installed capabilities | `tools/plugin_loader.py` | Read-only descriptors; no independent dispatch (HNS-068) |
| **Web search providers** | `kira/webintel` (Google, Bing, etc.) | Internal | Serialised per session; `web_research_lock` |
| **Windows APIs** | `ctypes` (SHGetKnownFolderPath, Job Objects, process tree) | Native | PathPolicy, process execution, isolation tiers |
| **SQLite (rusqlite)** | RunStore, ChatPersistence, Memory, Emotion | Bundled / system | Single file per store; `RunStore` schema version 1 (HNS-093) |
| **OpenAI-compatible providers** | Gemini, Ollama, local models | Via `HybridRouter` | `ModelGateway` normalises contracts (HNS-053) |

**No LangGraph, Agents SDK, PydanticAI, second database, broker, vector DB, microservice, daemon, scheduler, or native runtime added** (Rule 12).

---

## 6. Threat / policy surface

| Threat vector | Current mitigation | Harness hardening (in progress / planned) |
|---|---|---|
| **Untrusted model output** | `AccessManager` taint tracking; `execution_guard` fail-closed | Rule 13: model output cannot modify policies, approvals, grants, trust roots, recovery config; `ContextBuilder` trust labels (HNS-050) |
| **Tool catalogue spoofing** | `ToolRegistry` single catalogue; `execution_guard` validates categories | HNS-089: adversarial tests for tool spoofing, catalogue injection |
| **Path traversal / symlink / junction escape** | `PathPolicy` resolves realpath; blocks sensitive dirs/names; Rust `path_blocked` | HNS-108: Kode writes covered; Windows junction cases & other writers open |
| **Secret leakage** | `redact_secrets()` in tool results, logs, trace; `SECRET_ENV` allowlist in worker env | HNS-111: Kode/PowerShell children don't inherit secret-named vars; argv/log audit open |
| **Approval replay / substitution** | Pending slot per session; TTL 5 min; grant consumed once | HNS-084/087: immutable tickets bound to run+invocation digest, capability/policy version, expiry, nonce; reject stale/replayed |
| **Confused deputy / scope escalation** | `AccessManager` grants + path rules + explicit-request guard | HNS-079: scope evaluation (character, session, workspace, repo rev, fs, process, network, resource); central deny precedence (HNS-078) |
| **Injection (prompt / tool args / web content)** | `clean_args` rejects unknown keys, validates schema/enums; `redact_secrets`; taint propagation | HNS-050: trust labels separate policy/owner-input/model-output/external; context cannot mutate policy |
| **Unbounded host execution** | `run_bounded_process`: deadline, kill tree, output cap, env sanitize | HNS-109/110: single `ExecutionBroker` enforces process-tree lifecycle + CPU/RAM/disk/output budgets |
| **Windows isolation bypass** | Job Objects for Kode runner; `winrunner` | HNS-113: capability-specific restricted worker profiles; block high-risk if isolation absent |
| **Cross-character leakage** | `ToolAgent` per-session `AccessManager`; `release_session()` revokes grants | HNS-137: prove isolation across Run, context, transcript, memory, emotion, approvals, tools, voice, workspaces |
| **Supervisor trust root tampering** | `rust/kse-supervisor` separate process; verifies/activates/rolls back only | Rule 16: Harness must not modify Supervisor trust roots or recovery assets |
| **Destructive actions without approval** | Level 3 (SENSITIVE) tools require explicit confirmation; `AccessManager` grants | HNS-083: classify side-effect levels; HNS-085: Qt approval pause UI adapter; Rule 14: owner approval mandatory |

---

## Open gaps for HNS-001 completion (from tracker)

- [ ] **Full data-store map** — ✅ Done above (Section 4)
- [ ] **Threat map** — ✅ Done above (Section 6)
- [ ] **Duplicate-ownership matrix** — ✅ Done above (Section 3)
- [ ] **Execution-loop traces** — ✅ Done above (Section 2)
- [ ] **Capability inventory** — ✅ Done above (Section 1)
- [ ] **Dependencies** — ✅ Done above (Section 5)

All six audit pillars now documented. This audit is evidence-based and traceable to the source files read during this session.


---

# Source: `docs/HARNESS_PROMPT_PATHS.md`

# Prompt/context assembly paths (HNS-039) — 2026-12-05

Found by searching `kira/` for model calls and prompt builders. Connection tests excluded.

| Path | Prompt source | Model call | Migration (HNS-040+) |
|---|---|---|---|
| Chat | `chat/context_builder.py` (built in `chat/application_service.py`), `personality.build_system_prompt` | `ui/workers.py` | Canonical composer |
| Tool loop | Chat prompt + `ToolAgent.tools_block` | `tools/agent.py` (`chat_stream`, `chat_with_tools`) | Source of tool segment |
| Autonomy | Own prompt | `tools/autonomy.py` | Same Run, adapter |
| Harness | Chat prompt + tools block (`harness/adapters_chat.py`) | `harness/gateway.py` | Consumes composer |
| Gemini Live | `build_system_prompt` in `gemini_live.py` | Live session | Typed source; keep latency |
| Memory/brain | `brain.py` (`_ask`, news context via `news_feed.build_prompt_context`) | `router.chat` | News becomes external segment |
| Kode | `auto_agent.py`, `code_agent.py`, `chat_code.py`, `chat_code_ui.py` | `chat_stream` | Coding profile |
| Vision | `vision_provider.py` | `chat_stream` | Perception profile |
| Search helpers | `app/web_search.py` | `client.chat` | Utility calls, no Run context |
| News posts | `news_post_generator.py` | `router.chat` | Utility |
| Style probe | `style_probe.py` | `router.chat` | Diagnostic only |


---

# Source: `docs/HARNESS_TASK_STATE.md`

# Task state inventory (HNS-095)

Owner today: `TaskStore` (`kira/tools/tasks.py`) writing `kira_tasks.json`, version 1. Users: `lazy_tool_agent.py`, `tools/autonomy.py`.
Harness `RunStore` (`kira_harness_runs.db`) holds only Run status and pending approvals.

Rules an import into RunStore must keep:
- Records carry `session_id` (missing means `kira`); never merge across sessions.
- RUNNING/PLANNING/WAIT_CONFIRM plans load as paused and interrupted; confirmations never survive restart.
- REVIEW steps become unmet/uncertain; actions are not repeated blindly.
- `done_sigs` / `fail_sigs` are the replay guard and must move with the plan.
- Step args and raw results are memory-only and must stay off disk; text is redacted.
- A damaged file or record blocks overwriting; the original is preserved.
- History: all active plans plus a few finished ones per session.

Import is deferred to cutover: copying earlier would create a second writer. The JSON file must remain untouched for rollback.


---

# Source: `docs/HOST_COMPOSITION_AUDIT_2026-12-13.md`

# Kira Host Composition and Lifecycle Audit — 2026-12-13

**Task:** OPT-006 — Reduce Host to a composition root and lifecycle boundary  
**Status:** Source refactor committed; Rust/Windows verification pending  
**Branch:** `new-main`  
**Inspected HEAD:** `d0df8449299ab3ee02561e96cd5411d66318e34f`  
**Machine-readable report:** [HOST_COMPOSITION_AUDIT_2026-12-13.json](HOST_COMPOSITION_AUDIT_2026-12-13.json)

## Result

The current architecture already had the correct lifecycle owner: `kira_app::RuntimeBuilder`. It validates duplicate/missing/cyclic service dependencies, recovers services, starts them in dependency order and shuts them down in reverse order. The Host refactor preserves that single authority and does not introduce a second service registry, Runtime, Dispatcher or EventHub.

The source-level implementation slice reduced `rust/kira_host/src/bootstrap.rs` from **1,101 lines to 674 lines** (427 lines removed, approximately 38.8%). The extracted code now lives with the application profile domain or the Host adapter responsible for it.

## Responsibility moved to the correct module

| Responsibility | New owner | Change |
|---|---|---|
| Legacy chat DB path selection | `SqliteChatStore::preferred_path` in `sqlite_store.rs` | Storage compatibility policy now sits beside the SQLite adapter. Existing `kira_memory.sqlite3` preference and `chat.db` fallback are preserved. |
| Built-in Kira/Ren/Mika profiles and legacy profile import | `kira_app::character_profile_bootstrap` | Canonical trait defaults, stock profiles, active-character import, deleted-profile handling, legacy prompt/note/trait merge and seed generation move into the character-profile application domain. |
| Provider routing driver switch | `ProviderSwitch` in `providers.rs` | Ollama/Gemini/user-provider driver selection and Settings-backed secret lookup now live beside `RouteRegistry`. |
| Character-profile prompt adapter | `ProfilePrompt` in `chat.rs` | The adapter that implements Chat's `PromptPort` from `CharacterProfileHandle` lives with Chat. |
| Session cancellation adapter | `RequestRegistryCanceller` in `identity.rs` | The bridge from session close to RequestRegistry cancellation lives beside identity/session handlers. |
| Settings change event adapter | `HostSettingsChangeSink` in `settings.rs` | Settings revision/apply-mode events are mapped to the shared Host event stream by the Settings adapter module. |

The chat path selection logic was moved without changing its existing precedence: use `kira_memory.sqlite3` when present; otherwise reuse an existing `chat.db`; for a fresh data directory, select the legacy-compatible path without creating the file during resolution.

The character migration test now lives alongside the application migration logic and uses the real default Mika profile. It verifies that a hidden built-in is not reintroduced and that custom profile prompt, notes, traits and Mika's built-in specialty prompt survive import.

## What remains in Host bootstrap

`rust/kira_host/src/bootstrap.rs` now concentrates on:
- `HostConfig` and the Host shell-facing state;
- constructing the concrete application services and storage/provider/device adapters;
- registering those services once with the existing RuntimeBuilder;
- wiring the canonical IPC registry and the domain handler modules into one Dispatcher;
- exposing `handle`, `drain_events`, shutdown and diagnostic/health handles.

This is the correct role for the Host composition root. It should not become a domain service or a service locator. The remaining service construction can be factored into small pure factory functions later where that improves test injection; another registry or parallel Runtime is explicitly out of scope.

## Lifecycle and ownership

There are two process entrypoints, but they share the same Host implementation and one Runtime instance per process:

1. The Tauri adapter starts `Host`, keeps the returned Runtime on its main-thread stack, forwards EventHub events, then calls `Host.close()` followed by `Runtime.shutdown()`.
2. The headless `kira-hostd` adapter starts the same Host, handles JSON-lines requests and drains events, then closes the Host and shuts down Runtime on EOF.

The pair `(Host, Runtime)` is deliberately returned to the entrypoint. Tauri main-thread ownership is important; this refactor does not move Runtime to a background worker or change event-drain deadlines. A future lifecycle wrapper is not justified until tests prove it preserves these constraints.

## Existing test coverage found in source

The Host bootstrap test module contains 18 integration-test functions, including a complete Chat turn through the composition root, Settings reads/writes through Runtime-owned services, StartupHealth lifecycle, headless daemon behavior, canonical IPC command registration, and project scoping.

The reliability test module contains three integration-test functions, including provider-failure queue release, bounded per-session queue admission and a 50-turn streaming/long-session soak.

Two focused regressions were added or relocated:
- SQLite database precedence for a fresh directory, an existing Tauri-only database and the legacy database when both exist.
- Legacy profile migration using the real default Mika profile, preserving built-in specialty text and user-customized fields while respecting deleted built-ins.

**Important:** these are authored/located tests, not test results. No Cargo formatter, workspace test, clippy or Windows runtime test was executed in this session.

## Remaining OPT-006 issues

- The main composition method is still substantial. Its remaining contents are now primarily concrete wiring/registration, but the next review must ensure any further split remains a pure factory boundary and continues to use the one RuntimeBuilder.
- The HostConfig allows some test overrides (network policy, offline News and microphone test factory), but substitution of every concrete provider, database, device and Windows boundary has not yet been demonstrated.
- The separate Tauri and headless entrypoints both own Runtime shutdown. This is an explicit current lifecycle contract; do not collapse it or send Runtime to a worker without preserving Tauri thread affinity.
- `kira_app` still declares direct `rusqlite` and `kira_voice_live_bridge` dependencies. Their ownership belongs to OPT-007, not this Host refactor.
- The default stderr Crash Evidence sink remains in bootstrap as a process-level fallback; the production file sink is injected through `start_with_file_sinks`.

## Verification required before completion

Run from `rust/` on the repository checkout:

```powershell
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Then run the actual Tauri/Windows startup, normal close, tray close, companion close, headless EOF, interrupted start and restart acceptance cases. Record exact tool versions, test counts and exit codes.

**Disposition:** OPT-006 remains `[~]`. The main Host responsibility extraction is committed, but the required current-HEAD compile/test and target-Windows lifecycle evidence are still outstanding.
