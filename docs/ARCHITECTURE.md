# Kira — As-Built Architecture

**Source of truth:** `new-main` source tree, reviewed 2026-12-15.  
**Active plan:** [PROJECT_TRACKER.md](../PROJECT_TRACKER.md)  
**Approved target:** [Platform rebuild](PLATFORM_REBUILD_ARCHITECTURE.md) · [Unified Harness](KIRA_HARNESS_ARCHITECTURE.md)

This document describes the production composition visible in the current Rust/Tauri/React source. It is not a claim that every architecture target is complete or that the latest Windows build has passed.

## 1. Product composition

| Layer | Current implementation | Primary responsibility |
|---|---|---|
| Web UI | `ui/` | React/TypeScript presentation, navigation, interaction state, localization and feature clients. |
| Desktop host | `ui/src-tauri/` | Tauri 2 window lifecycle, WebView2, native plugins, OS integration and installer packaging. |
| Application Host | `rust/kira_host/` | Production composition root, IPC dispatcher, OS/persistence adapters, provider/device services and event delivery. |
| Application runtime | `rust/kira_app/` | Application use cases, lifecycle coordination, typed ports, settings and Memory/Emotion orchestration. |
| Shared Rust contracts | `rust/kira-core/` | Cross-crate IDs, clock/kernel primitives, credentials and shared contracts. The crate still contains concrete SQLite/telemetry utilities; their extraction is recorded as architectural debt, not treated as already complete. |
| UI/Core contract | `kira/ui_bridge/ui-bridge-v1.schema.json` | Canonical versioned command/event schema; generated TypeScript lives in `ui/src/bridge/contracts.ts`. |

The production desktop package is `ui/src-tauri/Cargo.toml` (`kira-desktop`). It depends on `kira-host`, `kira-app` and `kira-ipc`; the UI is built from the single `ui/` workspace. The former Qt/WebShell and Python application runtime are not the production entry point.

## 2. Runtime composition and request path

At startup, the Tauri entry point in `ui/src-tauri/src/main.rs` creates the data root, starts `kira_host::bootstrap::Host`, and keeps the non-thread-safe Application `Runtime` on the startup thread for its lifetime. The thread-safe `Arc<Host>` is registered as Tauri managed state. Host composition builds and starts the single Application Runtime, registers the service handlers and adapters, and retains the dispatcher and event hub.

The normal request path is:

`React feature client → typed bridge call → Tauri command → Host dispatcher → application use case / domain port → owning adapter or store → typed response`.

The canonical command schema is `kira/ui_bridge/ui-bridge-v1.schema.json`. Run `npm run contracts:generate` from `ui/` after intentional schema changes; `npm run contracts:check` verifies generated TypeScript parity.

The current Tauri command `kira_host_dispatch` calls `Host::handle` synchronously. This is a known main-thread responsiveness issue tracked as BUG-030; it must not be described as already asynchronous. Event forwarding is also a known follow-up: the current Tauri forwarder polls the Host event queue at a fixed interval, tracked as BUG-031.

## 3. Rust workspace and ownership

The Rust workspace is declared in `rust/Cargo.toml`. Its major product areas include:

- `kira_host`: production composition and outer adapters.
- `kira_app`: use cases, lifecycle and injected application services.
- `kira-ipc`: command/event envelopes, validation and dispatcher contracts.
- `kira_chat`: Chat request coordination, streaming and queue contracts.
- `kira_providers`: provider definitions, guarded transport and credential-facing interfaces.
- `kira_voice_runtime`, `kira_voice_live_bridge`, `kira_voice_text`, ASR host/protocol crates: local and live voice runtime boundaries.
- `memory_engine` and `emotional_engine`: separate long-term Memory and character Emotion domains.
- `kira_news`: guarded News feed processing.
- `kira_kode`: workspace file operations and code/tool capabilities.
- `kira_harness_core` and `kira_capability`: execution authority, capability and approval primitives.
- `kira_research`: a workspace/default-member crate whose product registration and ownership remain under review (BUG-028).
- `kse-supervisor`: independent prototype workspace member, excluded from Rust `default-members`; it is not a second production runtime.

The Application Runtime is the lifecycle owner. Domain crates must not create a second application runtime, duplicate store or parallel scheduler. Host owns concrete platform and storage adapters; UI talks through the versioned bridge rather than reaching into Rust internals.

## 4. Persistence and data ownership

Chat transcript persistence is owned by `SqliteChatStore` in `rust/kira_host/src/sqlite_store.rs`; it owns the legacy-compatible schema, transactional turn operations and bounded history paging/export. Memory owns its per-character stores and backfill watermark; Chat remains the transcript source of truth. Emotion owns its separate per-character journal/checkpoint store. Settings persistence and the OS credential adapter are composed by Host around Application ports. These stores are intentionally not collapsed into one database or one mutable state owner.

The current code includes recovery, backup and retention policies, but OS-specific durability, Credential Manager migration and owner-machine data acceptance still have separate gates in the tracker. Never infer user-data migration success from unit tests alone.

## 5. Approved target versus current limitations

The approved target is one React UI, one Tauri desktop host, one Rust application core and one Harness run authority. These are architectural constraints, not permission to claim all extraction work is complete.

Known gaps explicitly retained in the current tracker include:

- Synchronous Host dispatch and polled event forwarding (BUG-030/031).
- Research product registration and the ownership of safe fetch/network policy (BUG-028).
- Concrete SQLite/telemetry infrastructure still present in the shared core crate (BUG-029/042).
- Large cohesive modules with extraction work recorded under BUG-032–043.
- Windows Credential Manager migration and full end-to-end regression evidence (SEC tasks and OPT-040).

Historical Python/PySide6 architecture records remain available for migration context. They are not authoritative for current paths, crate names or ownership. See [Architecture Master](ARCHITECTURE_MASTER.md), [Module Ownership](MODULE_OWNERSHIP.md) and [Architecture Roadmap](ARCHITECTURE_ROADMAP.md) for dated historical snapshots.

## 6. Verification boundary

Source presence, a commit, and a test definition are not test results. Record separately whether Rust tests ran, UI contracts/typecheck/tests ran, the Windows NSIS installer built, and the owner-machine desktop/audio/credential/data migration checklist passed. The active tracker is the sole status record.
