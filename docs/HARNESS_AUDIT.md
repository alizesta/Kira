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