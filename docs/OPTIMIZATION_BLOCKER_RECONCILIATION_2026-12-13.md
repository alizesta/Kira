# Optimization — Archived Blocker Reconciliation

**Date:** 2026-12-13  
**Repository:** `alizesta/Kira`  
**Branch:** `new-main`  
**Scope:** Current-source re-audit of the nine legacy `[!]` tasks and their mapping into OPT-001–OPT-040.

## Executive outcome

The nine old `[!]` markers were a historical tracker status, not proof that the implementation was absent. Source inspection found real implementation slices in eight of the nine items. **KRP-061 is superseded** by the later KRP-066–069 production cutover and should not remain active migration work. None of the other eight should be treated as wholly empty; each has specific integration, parity, release or verification gaps.

The source branch was changing during this review. Concurrent changes were preserved and reviewed, including extraction of profile bootstrap, transcript path selection, Chat prompt, Settings events, Identity/Session, Provider registry/switch and Host composition wiring. The new dependency-direction checker was also inspected. The archive was not modified.

**This is a source-level audit.** No local Cargo/npm/Tauri/Windows/build/benchmark/recovery/security tests were executed in this review, and GitHub Actions were not run. Authored tests and test results recorded in existing commits/docs are distinguished from tests freshly executed here.

## Status classification

- **Implemented slice; acceptance open:** real code exists, but end-to-end or target-platform verification is missing.
- **Partial:** some named capabilities work, other required capabilities or contracts remain incomplete.
- **Release/infrastructure blocked:** implementation hardening exists but packaging, signing, endpoint or deployment infrastructure is missing.
- **Superseded:** later implementation/cutover removed the original blocker from active scope.
- None of these classifications automatically means the corresponding active OPT task is complete.

## Reconciliation of all nine historical blockers

| Archived task | Current classification | What code exists | What remains open | Active OPT mapping |
|---|---|---|---|---|
| **KRP-032 — Qt window and OS services** | Implemented slices; Windows acceptance open | Tauri 2 native host, window/tray controls, clipboard, dialogs/filesystem, notifications, shortcuts and per-window capability manifests. | Full Tauri/UI build and real Windows validation of tray, DPI, drag/drop, clipboard, notifications and window lifecycle. | OPT-012–015, OPT-039 |
| **KRP-035 — Tauri capabilities and release plumbing** | Partial; release infrastructure blocked | Capability hardening and restricted native surfaces exist. | `bundle.active` remains false; no verified signed updater endpoint/key/rollback flow. Normal install/start/update does not activate the documented KSE Supervisor path; documented startup guard script is absent. | OPT-013, OPT-020, OPT-031–035, OPT-039 |
| **KRP-047 — Eye Vision, Perception and Game Mode** | Partial; active capture path bounded | One-shot capture is the only Vision input and is delivered as an explicit Chat attachment; Host enforces Eye Mode and privacy rules. The unconsumed EyeStream worker/IPC/UI was removed. Game Mode is status-only/default-deny and Game Audio cannot start without an owner. | Full model/Brain vision semantics and Windows capture acceptance remain open; Game Mode needs a reviewed owner/policy before any capability is enabled. | OPT-012, OPT-014–015, OPT-023–024, OPT-033, OPT-039 |
| **KRP-048 — AIWU, News and Journal** | Backend implemented; AIWU UI parity incomplete | Guarded News collection, model-authored posts, scheduled refresh, `news.list` and `news.refresh`; refresh controls in Settings and Chat. | AIWU page only reloads stored items and still says live refresh is unavailable; Host list uses limit rather than cursor; article detail/body and full paging flow are not evidenced. | OPT-012, OPT-014–015, OPT-025, OPT-030, OPT-039 |
| **KRP-049 — Kode, tools, projects and diagnostics** | Project/Kode/Provider slices implemented; MCP execution integrated for stdio | Project CRUD/selection, Kode scoped execution and approval, diagnostics; Provider/route registry CRUD and switching for Ollama/Gemini plus custom OpenAI-compatible/Anthropic drivers. MCP stdio launch/handshake/tool discovery and allow/deny filtering; Chat ToolFactory tools/call now uses Capability Broker and shared owner approval. | HTTP MCP unsupported; full Rust/UI/Windows verification and malicious-server/replay/stale-grant tests remain open. Provider secret lifecycle and ID contract tests remain part of OPT-025/031–033. | OPT-012–013, OPT-015, OPT-025, OPT-031–033, OPT-039 |
| **KRP-050 — Memory, Gallery and routes** | Memory slice implemented; Gallery partial | Core-backed Memory list/add/update/delete/forget; static portrait lightbox. | Gallery is a fixed list of three bundled portraits, not a dynamic user-media Gallery/API. Memory “load more” is client-side slicing, not server pagination. | OPT-011–012, OPT-021–022, OPT-026, OPT-030, OPT-039 |
| **KRP-053 — Deterministic/offline Web UI** | Partial; Tauri reproducibility open | UI lockfile, pinned Node/npm metadata, relative Vite assets, local fonts and restrictive CSP. | Separate `ui/src-tauri/Cargo.lock` is absent; bundle is disabled; clean/offline install/build/launch acceptance not demonstrated. | OPT-001, OPT-009, OPT-013, OPT-027, OPT-039 |
| **KRP-061 — Remaining legacy UI slice** | **Superseded** | Later KRP-066–069 cutover removed the former Qt/PySide application UI/runtime from the current product tree. Remaining Python is the narrow optional Piper adapter/setup and tooling, not a second application Core. | Keep final installed-package proof that Qt/PySide is absent and Python is not a required application Core dependency. | OPT-002, OPT-007, OPT-039–040 |
| **KRP-065 — Startup, settings, installer and update paths** | Partial; data/release acceptance open | Rust/Tauri launcher and data-root resolver; fast-forward update script; SQLite chat DB path selection moved into adapter; legacy profile defaults/import moved into Application domain with a focused test; Host adapters extracted into focused modules. | If both `kira_memory.sqlite3` and `chat.db` exist with unique records, code selects one and does not merge them. Profile parity for avatar/image/gender and remaining resource/initiative metadata is not evidenced. Rollback uses detached HEAD and has not been drilled; signed bundle/update and KSE integration remain open. | OPT-006–007, OPT-020, OPT-027–028, OPT-035, OPT-039 |

## Concrete source findings

### Vision capture and Game Mode — superseding update 2026-12-13

- `rust/kira_host/src/capture.rs` remains the bounded one-shot foreground-window capture adapter.
- The unused `rust/kira_host/src/eye_stream.rs` worker and `eye_stream.*` / `vision.cancel_session` IPC/UI/schema surface were removed because no production consumer drained its latest-frame mailbox.
- `vision.capture_attachment` now requires `desktop_vision_enabled=true`, explicit user confirmation, and existing allow/block/freshness budget checks. ChatWorkspace refreshes Host state before capture and sends the result as a Chat attachment.
- `vision.get_state` now includes `eye_mode_enabled`; Settings derives the Vision capture permission from service availability plus the Eye Mode setting.
- Game Mode remains status-only/default-deny with `reason=no_game_mode_owner`; Host rejects `game_audio.start` and the Settings panel exposes no audio start control while denied.

Remaining gaps are full model/Brain vision semantics, supported-Windows capture validation and a future reviewed Game Mode owner/policy. The old EyeStream mailbox gap is closed by removal, not by introducing a second frame-delivery path.

The commit message for `e03ce913bbf362a74f1ef3e04784d9d61bfb5782` records 38 Host library tests passing, including six new tests. This is historical commit evidence, not a current rerun. No Windows capture/loopback test was executed here.

### News and AIWU

- `rust/kira_news/src/service.rs` contains guarded collection, model-backed post generation, asynchronous refresh and background scheduling.
- Host bootstrap starts the six-hour scheduler when online; `rust/kira_host/src/news.rs` registers `news.list` and `news.refresh`.
- Settings and Chat both expose refresh actions.
- `ui/src/pages/AIWUPage.jsx` still only reloads saved items and contains a stale “live refresh unavailable” message.
- Host list accepts a numeric limit, not a cursor. AIWU does not expose a complete article-detail/body or cursor-based paging flow.

### Providers, Kode and MCP

- 2026-12-13 superseding update: MCP stdio `tools/call` is now exposed through Chat's existing ToolFactory and routed through the Capability Authorizer/ExecutionBroker. Action/sensitive tools require the shared ApprovalBoard/`coding.approve` path; read tools remain read-only. Input schemas/arguments/results are bounded, invalid schemas fail closed, external results are tainted and requests support cancellation. HTTP transport remains unsupported.
- `rust/kira_host/src/providers.rs` now owns a persistent user route registry, Provider/route CRUD, planner routes and runtime switching for built-in Ollama/Gemini and custom OpenAI-compatible/Anthropic drivers.
- `RouteRegistry::open` falls back to an empty registry if JSON is malformed; a later save risks overwriting the old registry. This must become explicit recoverable corruption handling.
- `providers.remove_provider` removes the registry item and routes; deletion/retirement of that Provider's Settings secret must be verified as part of the same lifecycle.
- `rust/kira_host/src/kode.rs` already contains scoped `coding.start`/`coding.approve` and Capability Authorizer/ExecutionBroker integration. Do not duplicate Kode approval.
- `rust/kira_host/src/mcp_runtime.rs` launches stdio processes, handshakes and lists filtered tools; `rust/kira_host/src/mcp.rs` explicitly says Host tool calls and owner approval are unavailable. A call API in a separate Research/App module is not proof of an end-to-end Host capability.

### Gallery and Memory

- `ui/src/pages/MemoriesPage.jsx` calls Core-backed Memory operations.
- Its “load more” slices already-loaded data client-side.
- `ui/src/pages/GalleryPage.jsx` uses exactly three bundled portraits and a lightbox; no dynamic Gallery API/media store/upload contract exists.

### Build, install, migration and rollback

- Canonical UI dependency lock: `ui/package-lock.json`.
- Tauri crate is separate at `ui/src-tauri`; no `ui/src-tauri/Cargo.lock` exists in the inspected tree.
- `ui/src-tauri/tauri.conf.json` has `bundle.active: false`; build script uses `--no-bundle`.
- `start_kira.bat` starts the Rust/Tauri executable directly; `update_kira.bat` fetches and fast-forward merges `new-main`, then rebuilds. The KSE Supervisor/startup guard described by older docs is not in this normal path.
- `rollback.bat` uses `git checkout --detach` and rebuilds; no disposable-copy rollback drill has been recorded.
- `SqliteChatStore::preferred_path` centralizes path selection and has an authored regression test, but it does not merge two databases.
- `kira_app::character_profile_bootstrap` now owns legacy profile import/defaults and has a test using the real Mika default profile plus a custom profile. Import includes name, description, prompt, notes, traits and deleted IDs; remaining profile metadata parity still needs proof.

### Host composition and dependency direction

Concurrent commits have moved these responsibilities out of large bootstrap/Host modules:
- profile defaults and legacy profile import → `kira_app::character_profile_bootstrap`;
- transcript database path selection → `SqliteChatStore`;
- Chat prompt adapter → `rust/kira_host/src/chat.rs`;
- Settings change event sink/handler → `rust/kira_host/src/settings.rs`;
- Identity, Session and request cancellation handlers → `rust/kira_host/src/identity.rs`;
- Provider registry, CRUD and runtime switch → `rust/kira_host/src/providers.rs`;
- bootstrap now assembles those focused modules and was reduced from 1,101 to 674 lines.

This is meaningful OPT-006/007 progress, not proof of complete Core independence or all bounded-context criteria.

The new OPT-009 checker is in `scripts/check_dependency_direction.py`, with `scripts/dependency_rules.json`, fixture tests and `docs/DEPENDENCY_DIRECTION_CHECK.md`. The document reports zero current violations and 14 fixture tests passing. The same document lists remaining limits: bare package resolution, Tauri command graph coverage and release-gate wiring. This review did not rerun it; OPT-009 remains in progress.

## Required active-tracker updates

The active tracker is updated to reflect these evidence-backed facts:

1. OPT-006/007: preserve the Host extraction work and require ownership/tests for the remaining modules.
2. OPT-009: record the checker as implemented/in progress, but keep bare-package resolution, Tauri command graph and release-gate integration open.
3. OPT-012/014/015: verify Host/UI contract agreement for Vision/Eye/Game Audio and correct the stale AIWU refresh state/message.
4. OPT-013/031/035: include main/companion Host-dispatch identity, MCP owner approval, Provider secret lifecycle and signed update trust in the security matrix.
5. OPT-015/024: provide a production Eye frame consumer and bounded/cancellable frame-to-context path.
6. OPT-023/024: distinguish Game Audio metering from transcription/Game Mode and keep unsupported actions default-deny.
7. OPT-025: verify Provider CRUD/runtime/secret cleanup and corrupt-registry recovery; complete Host MCP tool invocation/approval without duplicating Kode approval; finish AIWU UI parity.
8. OPT-027/028/030: test profile import parity, the dual chat DB policy, safe migrations/restore, history and News pagination, and branch-safe rollback.
9. OPT-039/040: commit the separate Tauri lockfile, decide packaging/signing, test clean/offline Windows install/update/rollback, and retain the KRP-061 supersession proof.

## Verification ledger

| Evidence | Establishes | Does not establish |
|---|---|---|
| Current-source inspection | Presence/absence of the modules, handlers, UI controls and described code paths. | Runtime behavior, compiler correctness or platform acceptance. |
| Historical Host test commit message | 38 prior Host library tests were reported passing. | A fresh run at current HEAD or Windows Capture/Game Audio acceptance. |
| `docs/DEPENDENCY_DIRECTION_CHECK.md` | Documents zero violations and 14 fixture tests passing. | Rerun during this review, Tauri command graph coverage or compiler-resolved dependency proof. |
| Authored SQLite/profile tests | Focused path-selection and profile migration cases exist in source. | Test execution or complete real-data parity. |
| Historical UI/MCP test notes | Helper/MCP test cases were authored or previously run in narrow contexts. | Full UI/Tauri build or owner-approved MCP tool execution. |

**Tests executed during this review:** none.  
**Builds executed during this review:** none.  
**GitHub Actions:** not run.  
**Source code changed by this review:** none.  
**Historical archive changed:** no.

## Final disposition

Keep the historical `[!]` markers unchanged. KRP-061 is superseded for active planning; map the remaining eight to the specific OPT tasks above. Never mark a task `[x]` based only on source presence, an authored test or an old test record. Final completion still requires current local tests, real Windows acceptance and the evidence gate defined by the active tracker.
