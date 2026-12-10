# Python Application Service Migration Map — KRP-062

**Date:** 2026-12-10  
**Branch:** `new-main`  
**Scope:** application services and composition/lifecycle adapters only. This is not authorization to delete the active Python/Qt host.

## Runtime boundary

The legacy application still launches through `kira/main.py` → `kira/ui/bootstrap.py` → Python `kira/app/feature_modules.py` / `ServiceModule` → Qt `MainWindow`. Those Python services remain live dependencies of the legacy host.

The Tauri path is separate: `ui-spike/src-tauri/src/main.rs` → Rust `kira_host` bootstrap/dispatcher → `kira_app`, `kira_chat`, `kira_providers`, `kira_vision`, `kira_news`, `memory_engine` and `emotional_engine`. It does not import the Python service graph. The Tauri bundle is still inactive and the old launcher has not been cut over.

## Service ownership and parity boundary

| Legacy Python service / composition | Rust target already present | Verified boundary / remaining work |
|---|---|---|
| `kira/services/character_service.py` — profile CRUD, active character, avatar/portrait/background paths, notes, resources, traits and per-character preferences | `rust/kira_host/src/identity.rs`, `kira_host/src/bootstrap.rs`, `kira_app` | Host exposes list/get/create/update/delete/set-active. Do not delete Python adapter until avatar/resource/trait/personality parity and every Qt caller are switched. |
| `kira/services/chat_history_service.py` — SQLite persistence, conversation lifecycle, import/export, atomic metadata changes and recovery | `rust/kira_chat`, `rust/kira_host/src/chat.rs` | Host exposes core message/conversation operations. Reconcile import/export, bulk mutations, pending-write recovery and schema/data migration before removing Python persistence. |
| `kira/services/memory_service.py` — Python orchestration around the PyO3 `kira_memory_engine`, worker scheduling, warmup, vector/backfill queues and checkpoint/backup | `rust/memory_engine`, `rust/kira_host/src/memory.rs`, `rust/kira_host/src/bootstrap.rs` | Tauri Host uses Rust engine directly. Python still owns a live legacy adapter and background lifecycle; prove parity for worker drain, vector backfill, backup/recovery and per-character isolation before retirement. |
| `kira/services/mood_service.py` — Python adapter to emotional state/initiative behavior | `rust/emotional_engine`, `rust/kira_host/src/emotion.rs` | Rust Host owns current Tauri emotion commands. Compare every legacy trait/initiative/mood operation and remove only after Qt callers are gone. |
| `kira/app/chat_composition.py`, `session_composition.py`, `conversation_lifecycle.py` | `rust/kira_chat`, `rust/kira_app`, Host session/chat handlers | Tauri path has Rust session/chat composition. Legacy Python Qt still constructs its own graph; no safe deletion until UI cutover and persistence parity. |
| `kira/app/provider_application.py` | `rust/kira_providers`, Host provider handlers | Rust provider routes are present. Audit secret migration, route/failover semantics and provider-specific error parity before retiring Python. |
| `kira/app/voice_composition.py` and Voice adapters | `rust/kira_voice_runtime`, voice bridge crates, Host `device.rs` | Rust owns the Tauri voice path, but Host model catalogue, install, file transcription, mic loopback and backend-switch workflows are not complete. |
| `kira/app/vision_application.py`, `desktop_capture_application.py`, `desktop_context.py` | `rust/kira_vision`, Host Vision commands, Tauri OS plugins | Current Host explicitly reports `capture_available:false`; Game Mode and native capture parity are missing. Python capture remains required by the legacy host. |
| `kira/app/shared_skills_application.py` | Host `skills.rs` | List/enable/uninstall commands exist; install ZIP/folder and full MCP integration are absent. |
| `kira/app/coding_agent_application.py`, Harness runtime | `rust/kira_kode`, `rust/kira_harness_core`, Host bootstrap | Rust crates exist, but the current Host has no complete project/workspace/tool approval execution surface. |
| News/search adapters | `rust/kira_news`, Host `news.rs` | Cached per-character list exists; upstream search/generation/refresh is not wired. |
| `kira/app/dependency_container.py`, `feature_modules.py`, `service_module.py` | Rust Host bootstrap and Rust application module composition | The Python DI/lifecycle graph remains necessary for the Qt host. Delete only after every required feature has migrated and the old launcher is retired. |

## Safe migration order

1. Close the owning feature parity gaps first: Voice, Vision/Game Mode, News refresh, Skills install/MCP, Kode projects/tools and Character profile resources.
2. Migrate data and verify character-scoped state, pending writes, cancellation, worker shutdown, backup/restore and failure behavior.
3. Switch every production caller from Python services to the Rust Host/API.
4. Remove each Python service adapter and its Python-only tests in the same vertical-slice change once no caller remains.
5. Retire Python DI/module lifecycle only after the final service is no longer registered by the legacy Qt composition root.
6. Remove Python interpreter/venv and packaging only after Tauri is the accepted sole product entry point.

## Current status

No Python application service was deleted by this audit. The Rust counterparts are active on the Tauri path, but the Python services remain active on the legacy Qt production path. Removing them now would break the only existing Python launcher. KRP-062 therefore remains blocked on feature parity and KRP-065/066 production cutover prerequisites. No tests or runtime imports were executed.
