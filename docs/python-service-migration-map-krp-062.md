# Python Application Service Migration Map — KRP-062

**Baseline date:** 2026-12-10  
**Reconciled:** 2026-12-12 on `new-main`  
**Scope:** application services and composition/lifecycle adapters only. This document's original service inventory is historical; it must not be used as evidence that the removed Python/Qt host is still present.

## Current runtime boundary

The 2026-12-12 tracked tree no longer contains `kira/main.py`, `kira/ui`, `kira/app` or the legacy Python service graph. The production desktop composition is now the canonical Tauri crate at `ui/src-tauri/`, which invokes the Rust `kira_host` bootstrap/dispatcher and Rust application/domain owners. The previous `ui-spike/src-tauri` and Qt/Python host paths are no longer the canonical production entry point.

The remaining Python runtime boundary is the isolated Piper TTS adapter: Rust `kira_host` launches `kira/piper_tts_host.py`, which uses the narrow `kira.local_voice` synthesis implementation and its support modules. `scripts/setup_local_voice.py`, `install_deps.py` and archive/developer scripts are setup or maintenance tools, not the application service graph. Rust owns ASR/file transcription, application composition, IPC, settings, chat, memory, emotion, providers and other application state. Python is therefore not fully removed from the optional/local TTS production path; port or replace that adapter before declaring complete Python-runtime retirement.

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

## Current status after cutover reconciliation (2026-12-12)

The old Python application service graph and Qt composition root are absent from the tracked production tree. The remaining Python dependency is the explicitly isolated Piper TTS host and its import closure; this is a voice-runtime dependency, not a second application service graph. KRP-062 remains open only for removing or replacing that Python TTS runtime dependency and verifying voice parity/offline operation. This audit used the GitHub tracked tree and source inspection; no Windows process scan, package inspection, Cargo build or physical audio test was run.
