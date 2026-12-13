# Kira Ownership and State Inventory — 2026-12-13

**Task:** OPT-003 — Establish the ownership and state inventory  
**Status:** Source inventory captured; owner reconciliation and runtime verification pending  
**Branch:** `new-main`  
**Inspected HEAD:** `387c6595e172960f48f58b1e37a26ea00e42ade4`  
**Machine-readable inventory:** [OWNERSHIP_STATE_INVENTORY_2026-12-13.json](OWNERSHIP_STATE_INVENTORY_2026-12-13.json)

## Ownership map

The current Rust Runtime is composed once in `rust/kira_host/src/bootstrap.rs`. Handles are clones of shared Runtime-owned state; they are not independent authorities. React owns presentation state and drafts only.

| Domain | Authoritative owner | Durable store / state | Scope and read model |
|---|---|---|---|
| Character profiles | `CharacterProfileRuntimeService / CharacterProfileStore` | `characters/profiles.json` | Profile registry, traits/prompts and stored active_id. |
| Sessions | `SessionRuntimeService / SessionManager` | In-memory only | One live session per character; rebuilt at startup. |
| Conversations/messages | `SqliteChatStore` | `kira_memory.sqlite3` if present, otherwise `chat.db` | Character-scoped conversation and message rows; authoritative transcript. |
| Turns/attachments | `ChatService` | `turn_attachments.json` plus in-memory deque | Separate from transcript DB; capped at 64 turns / 8 MiB. |
| Requests/cancellation | `RequestRegistry / ChatService` | In-memory registry, jobs, queues and stream state | Request ownership tied to character/session/conversation. |
| Memory | `MemoryService / MemoryStore` | `memory_v3/<character_id>/memory.sqlite3` | Separate store per character; observations are a derived transcript projection. |
| Emotion | `EmotionService / SelfAwarenessRuntime` | `emotion_runtime/<character_id>.emotion.sqlite3` | Per-character checkpoint and journal; legacy JSON is import-only. |
| Brain | `BrainRuntimeService / BrainStateRepository` | `kira_brain_state.rust-v1.json` or `brain/<hash-prefix>/...` | Per-character state; legacy JSON read-only in Shadow mode. |
| Settings/secrets | `SettingsRuntimeService / SettingsService` | `settings.json` | Single schema-driven writer; Windows secrets are DPAPI-protected before storage. |
| Provider routes | `RouteRegistry` | `providers_user.json` | User routes/providers; credentials are resolved separately through Settings. |
| Voice/devices | `VoiceRuntimeService` and `DeviceInventoryService` | Active Voice/inventory are volatile; device selections are Settings | Voice owns active audio; inventory is an OS-derived cache. |
| Vision/Capture/Eye | `CaptureWorkerService / kira_vision::Orchestrator` and Host handles | Active streams/frames are volatile; policy is in Settings | Consent- and session-scoped; raw frames are not ordinary durable history. |
| Projects | `ProjectStore` | `projects.json` | Registry of canonical folder paths; files remain on disk. |
| Kode runs | `KodeService / kira_harness_core::RunStore` | `kode_runs.sqlite3` | Durable run/step/lease/idempotency/approval state; workers are volatile. |
| Skills | `SharedSkillService / SkillRegistry` | `skills/` and `skills_state.json` | Shared instruction library, character-scoped enablement. |
| MCP | `McpConfig / McpRuntime` | `kira_mcp.json`; live clients/status in memory | User-owned configuration; environment-variable references, not raw tokens. |
| News | `NewsService / NewsStore` | `news_feed/news.sqlite3` | Per-character rows; seven-day retention, 180-item cap. |

The [JSON inventory](OWNERSHIP_STATE_INVENTORY_2026-12-13.json) carries detailed writers, readers, scopes, invariants and caches per domain.

## Synchronization and read-model rules

**Profile/session/conversation identity:** profiles are durable; SessionManager is not. Sessions are recreated from the profile registry on startup. Conversation IDs and messages remain in the Chat SQLite store, but their active session binding is recreated. ChatWorkspace’s session ID, conversation selection and message arrays are presentation state.

**Chat/Memory consistency:** `ObservingStore` commits to the transcript first, then enqueues a Memory observation. Queue overload or Memory worker failure does not fail Chat; history backfill is the recovery path. Chat remains the transcript authority; Memory is an eventually consistent derived store.

**Voice/device state:** Settings persist selected device IDs and route preferences. VoiceRuntimeService owns one active audio session in process memory. DeviceInventoryService runs one CPAL worker and exposes snapshots with a generation counter; that inventory is a read cache of OS state.

**Vision:** Settings own opt-in and capture policy. EyeStream, captured frames and GameAudio loopback objects are process-local. Frames enter chat only through an explicit attachment action.

**Providers:** RouteRegistry owns custom provider/route metadata in `providers_user.json`; Settings owns protected credentials and policy. Provider ID is the join key. Route metadata and secrets are separate documents, so lifecycle/partial-failure consistency still needs checking.

**Kode vs Chat approval:** Kode/Harness RunStore persists run transitions and pending action tickets. Chat’s approval board is a separate in-memory session-scoped structure.

## Findings requiring reconciliation

### OWN-001 — Active character selection has two persisted sources (medium)

`CharacterProfileStore.active_id` is committed with `characters/profiles.json` and is changed by `character.set_active`. The Settings schema independently declares global `active_character_id` in `settings.json`. Bootstrap reads that setting as a requested initial profile, while ChatWorkspace and CompanionWindow read Settings to choose a displayed character; VoicePage uses the active flag from `character.list`. The ChatWorkspace character-switch path calls `character.set_active` but does not write `settings.active_character_id`.

This is a real source-level split. It can cause the profile registry’s active character and the character restored by Chat/Companion to differ after a restart.

**Correction direction:** make the profile registry the sole durable owner, migrate the legacy Settings value once and have all UI surfaces consume the Core active-profile projection. Avoid dual writes.

### OWN-002 — Font scale has two persisted writers (low)

`App.jsx` persists `localStorage["kira.ui.fontScale"]`, while `settings.ui_font_scale` is also durable and asynchronously hydrated. Stale browser data can seed the first render before Settings replaces it.

**Correction direction:** keep Settings canonical; remove the second durable writer or make localStorage an explicitly versioned cache.

### OWN-003 — Attachments and transcripts have separate commit/retention boundaries (medium)

Transcript messages/turn metadata live in Chat SQLite; attachment payloads are separately kept in `turn_attachments.json` and the in-memory ChatService deque (64 turns / 8 MiB). The two stores cannot share one transaction. Edit/regenerate, delete, rewind and backup behavior needs explicit consistency tests under OPT-029/030.

### OWN-004 — Memory is an intentionally asynchronous projection (low)

Chat commits first; Memory observation is enqueued afterward. Queue pressure does not fail Chat; history backfill repairs the derived store. Keep Chat authoritative and test backfill idempotency/visibility.

### OWN-005 — Device selection and endpoint inventory are distinct (low)

Selected device IDs are durable Settings. Available endpoints are enumerated by one worker and cached in memory. Keep selection as configuration and inventory as an OS-derived read model.

### OWN-006 — Character Voice profile setting key requires reconciliation (medium)

VoicePage requests `character_tts_profiles` through Settings, but the inspected v11 schema declares `character_voice` as the character-scoped voice bucket and does not list `character_tts_profiles`. Confirm the actual runtime contract and align UI, schema and Voice profile provider.

### OWN-007 / OWN-008 — Two boundaries are correctly separated

ProjectStore is the sole writer of `projects.json`; Kode checks registry membership but works with the actual filesystem path. Legacy Brain/Emotion/Settings JSON files are read-only import sources while Rust-owned active files/databases are separate. Do not delete old sources before migration and rollback acceptance.

## UI read models and caches

React state holds character lists, session/conversation selection, message arrays, stream buffers, active request IDs, pending attachments, Voice status/devices/events/levels, mood, activity and companion snapshots. These are reloaded from Core commands/events and must not become independent domain writers.

The explicit App-level localStorage keys observed are `kira.ui.activePage` (UI navigation) and `kira.ui.fontScale` (duplicate of Settings font scale). No session, conversation, Memory, Emotion, Provider credential, project or device inventory persistence was found in the inspected UI paths.

## Verification limits

This is a source-level inventory at `387c6595e172960f48f58b1e37a26ea00e42ade4`. The live application data directory was not accessible. Rust tests, Cargo metadata, npm tests/typecheck/build, Windows DPAPI, WebView2, audio devices and persistence recovery drills were not executed.

**Disposition:** OPT-003 remains `[~]`. The inventory is recorded, but OWN-001, OWN-002 and OWN-006 need source-of-truth reconciliation; runtime isolation and migration tests are also still required.
