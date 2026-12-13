# Critical execution traces — current Rust/Tauri source

**Branch:** `new-main`  
**Purpose:** OPT-004 source-backed execution map. These traces describe the current code path and known failure transitions; they are not runtime verification.

## 1. Chat submit → provider → durable turn → UI

1. `ui/src/chat/ChatWorkspace.jsx` builds the scoped request and calls `ui/src/bridge/call.js`.
2. Tauri `kira_host_dispatch` applies the invoking-window policy in `ui/src-tauri/src/main.rs`; the main window proceeds to Host, while companion is read-only and cannot submit Chat.
3. `rust/kira_host/src/chat.rs` validates character/session/conversation ownership, attachment count/size, image data URI and extracted text limits; it admits the request into `RequestRegistry` and the per-session `ChatQueues`.
4. The worker emits one terminal result through `ResponseTracker`, calls the provider gateway, and persists the assistant turn through `SqliteChatStore`. Edit/regenerate uses the store's transaction-backed `replace_turn` operation.
5. Host events are forwarded through the Tauri bridge; ChatWorkspace updates the transcript. Initial history is bounded to 2,000 messages; older pages use `before_id` and `SqliteChatStore::messages_before`.

Failure transitions:
- Invalid scope/payload → canonical IPC error before use-case execution.
- Queue rejection/expired request/cancel → terminal failure/cancel path and session request untracking.
- Provider error/panic → failed terminal outcome; worker continues to next queued request.
- Persistence error during replacement → SQLite transaction rolls back; old turn remains.
- Event overflow → EventHub emits a lag marker; ChatWorkspace recognizes `evt-lagged` before scope/request filters and reloads all active read models. End-to-end overflow/resync stress test remains pending.
- Attachment support is intentionally text/code + image only. PDF/DOCX/ZIP are rejected until a real extractor exists.

## 2. Voice → device owner → ASR/Chat → TTS

1. Voice UI uses the bridge command client and event subscription; page/device polling is guarded against late results after deactivation.
2. Host composition injects `HostGeminiLiveTransportFactory` through the application-owned `LiveVoiceTransport` port. The concrete `kira_voice_live_bridge` dependency is Host-only; a missing factory fails closed.
3. Host Voice adapter delegates device ownership to `AudioDeviceRuntime` / `DeviceOwnerGuard`; one process-wide owner is enforced, including the named Windows semaphore across extension DLLs.
4. Capture/ASR callbacks feed bounded audio frames into the voice runtime; transcript delivery is scoped to the owning character/session before Chat submission.
5. TTS uses the selected local/provider adapter and bounded playback queue; Voice runtime exposes local, TTS, device and queue metrics.

Failure transitions:
- Device unavailable/disconnect → unavailable state; reconnect and hardware latency still need Windows fault-injection tests.
- Worker panic → Capture/Audio workers mark failure and stop; MCP and Kode reader workers are separately supervised.
- Echo/underrun/overrun and long-call behavior are not certified on target hardware in this session.

## 3. Vision capture / Game Mode

1. ChatWorkspace refreshes `vision.get_state` immediately before capture and requires both Host capture availability and `eye_mode_enabled`.
2. `rust/kira_host/src/device.rs` independently enforces `desktop_vision_enabled`; `capture.rs` performs bounded one-shot capture through CaptureWorker, applying the existing explicit-confirmation, allow/block and frame-budget rules.
3. The resulting image is returned to ChatWorkspace as a normal Chat attachment. Drag/drop and paste remain separate attachment paths. No continuous frame mailbox or background Eye stream remains.
4. Settings reads `game_mode.permissions`. Game Mode is status-only with `reason=no_game_mode_owner`; capture/OCR/commentary/audio-loopback permissions are denied. `game_audio.start` is rejected by Host while that policy remains false.

Failure transitions:
- Eye Mode disabled → typed `vision.eye_disabled` rejection before capture.
- Capture unavailable/denied → typed unavailable/denied state.
- Capture worker panic → worker marks unavailable/stopped and unblocks waiters.
- Game Audio start → `game_mode_unavailable`; no system-audio loopback is opened while Game Mode has no owner.

## 4. Research session → repository port → SQLite adapter

1. Application use cases own `ResearchStore`, `ResearchSession` and the `ResearchRepository` port in `kira_app::research`; the in-memory repository remains available for application tests.
2. Host owns `SqliteResearchRepository` in `kira_host::research_store`, including rusqlite, schema migration, persisted-state validation, size bounds and cache policy.
3. The Host integration test suite owns the SQLite adapter tests. The Application crate has no rusqlite dependency and cannot import the concrete SQLite adapter.
4. Persisted sessions are validated through narrow `ResearchSession` accessors; Host does not reach into the application's private monotonic process clock.

Failure transitions:
- Corrupt/unsupported database schema or invalid persisted session → typed repository error; no fallback to an in-memory production store.
- SQLite busy/IO/serialization failure → repository error returned to the application boundary.
- Process restart clears monotonic run clocks; persisted active sessions are recovered as non-running state.

## 5. News refresh → retained store → AIWU feed

1. AIWU uses `ui/src/news/news-client.js` and the canonical `news.refresh` / `news.list` commands.
2. `rust/kira_host/src/news.rs` delegates refresh to `NewsService::refresh_async`; per-character refresh ownership prevents duplicate jobs.
3. `rust/kira_news/src/service.rs` collects/fetches and generates posts, then `NewsStore` persists bounded retained items.
4. `news.list` sorts the complete retained set (maximum 180) by publication time before slicing; response includes `next_offset` and `has_more`. AIWU appends older pages on demand.
5. Refresh worker panic records a fixed failure outcome and always clears the per-character refreshing marker.

Failure transitions:
- Duplicate refresh → existing in-progress state, no second worker.
- Store/fetch/generation error → returned error/status; no silent success.
- Pagination is offset-based over the bounded retained set; insertion during paging may shift offsets, so refresh/reload resets pagination.

## 6. MCP discovery and tool execution boundary

1. Host `mcp_config_store` reads `kira_mcp.json`, rejecting symlinks, non-files, oversized and invalid UTF-8 input. The Application `mcp_config` module only parses and validates the resulting text into typed configuration.
2. Host `StdioTransport` implements the Application `Transport` port. It spawns child processes without a shell, clears inherited environment, adds only the explicit system allow-list and per-server values, and owns/joins stdout/stderr reader workers.
3. Application `McpClient` owns JSON-RPC handshake, paginated tool listing and bounded tool-call protocol logic without importing process or filesystem APIs.
4. Initialize/list-tools results appear in `mcp.list`; only ready allow-listed tools with supported bounded object schemas are exposed through the existing Chat ToolFactory.
5. Calls pass the Capability Authorizer and ExecutionBroker. Read-level tools remain read-only; action/sensitive tools require the shared ApprovalBoard and `coding.approve` flow. Arguments/results are bounded, external results are tainted, and stdio calls support cancellation.
6. HTTP MCP transport remains unsupported. Tool metadata is never treated as execution authority.

Failure transitions:
- Invalid config/unsupported HTTP → explicit failure state.
- Server bootstrap panic → fixed failure status and partially inserted client cleanup.
- Reader-thread spawn failure → child is killed; already-started readers are joined.
- Malicious-server and process-tree/pipe-hold-open tests remain pending.

## 7. Kode request → approval → workspace/process → result

1. Host Kode adapter validates the invocation and asks the existing Capability Broker for scope-bound approval.
2. `Workspace::resolve` canonicalizes the deepest existing ancestor, rejects traversal/absolute/drive paths and sensitive names, and verifies the resolved target remains under the workspace root.
3. Process execution uses argument arrays (no shell), a cleared/allowlisted child environment, bounded stdout/stderr capture, cancellation/deadline and process-tree termination.
4. Pipe-reader thread creation is fallible; on failure the process tree is killed and already-started readers are joined.

Failure transitions:
- Missing/stale/forged approval → denied before process execution.
- Path escape/symlink outside root → rejected.
- Timeout/cancel → child tree termination and bounded result.
- Windows reparse-point/TOCTOU and network egress/SSRF adversarial coverage remain pending.

## 8. Startup / update / rollback

1. Standard launcher is `start_kira.vbs` → `start_kira.bat` → `rust/target/release/kira-desktop.exe`; it does not start the historical Python/Qt path or invoke KSE.
2. `start_kira.bat` sets the data/cache/log paths and starts the executable asynchronously. It does not wait for a startup-health file or external process acknowledgement.
3. Tauri creates the single Host/Runtime, forwards events, checks Diagnostics health on `RunEvent::Ready`, then calls `StartupHealthHandle::mark_healthy`. On exit it stops event forwarding, closes Host, shuts down Runtime and calls `mark_clean_shutdown`.
4. The Host startup-health service is an optional nonce/revision handshake. It becomes externally active only when all `KIRA_STARTUP_*` environment values are supplied. The standard launcher supplies none, so Tauri advances its internal lifecycle but writes no external health file and does not participate in a launcher timeout/rollback gate.
5. `update_kira.bat` requires a clean `new-main` worktree, fast-forwards only that branch and invokes `build_kira.bat`. The build runs dependency-direction checks and fixtures before UI install/Tauri compilation.
6. `rollback.bat` validates the recorded ancestor revision and creates a revert commit on `new-main`; it does not detach HEAD or reset the branch.
7. Host owns the bounded CrashEvidence queue/port and the JSONL file adapter; crash evidence is diagnostic metadata, not a startup gate.

Failure transitions:
- Dirty worktree/wrong branch/invalid prior revision → update/rollback refuses to proceed.
- Dependency gate failure → build stops before install/compile.
- Failed Tauri Diagnostics health or failed optional configured acknowledgement → the app exits non-zero.
- No external startup timeout, automatic rollback or persistent block marker is claimed for the standard launcher.

## Verification boundary

- Source inspection and GitHub branch updates only.
- No local Cargo, npm/Vite, Windows Tauri, audio/capture hardware, backup/restore or multi-hour stress tests were executed in this session.
- Do not interpret the traces as proof that all paths pass. Remaining gaps are linked to OPT-008, 013, 015, 017, 019, 020, 024, 025, 031, 033–040.
