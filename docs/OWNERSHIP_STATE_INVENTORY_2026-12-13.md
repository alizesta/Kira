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

### OWN-001 — Active character selection: source-level split corrected (medium)

The follow-up implementation recorded under OPT-043 makes `CharacterProfileStore.active_id` the sole durable owner. Host `settings.get(active_character_id)` projects the profile registry value and fails closed if it cannot be read; `settings.set(active_character_id)` is rejected and directs callers to `character.set_active`. The legacy Settings value is retained only as a one-time bootstrap seed when the profile registry does not yet exist. ChatWorkspace and CompanionWindow may read the projected value, but do not own or persist it.

Regression evidence recorded in `PROJECT_TRACKER.md`: Host settings test `active_character_is_a_registry_projection_not_a_second_setting`, plus bootstrap/profile tests. These results are historical recorded test evidence; this session did not rerun them. Remaining: verify external cache invalidation and cross-character behavior on the current checkout.

### OWN-002 — Font scale: duplicate persistence removed (low)

The current `App.jsx` source no longer reads or writes `localStorage["kira.ui.fontScale"]`. `settings.ui_font_scale` is the only durable owner; the text-size control updates React presentation state and persists through `settings.set`. `kira.ui.activePage` remains a separate UI-navigation preference and is not a domain-state duplicate.

OPT-043 records UI build/typecheck results, but this session did not rerun them.

### OWN-003 — Attachments and transcripts have separate commit/retention boundaries (medium)

Transcript messages/turn metadata live in Chat SQLite; attachment payloads are separately kept in `turn_attachments.json` and the in-memory ChatService deque (64 turns / 8 MiB). The two stores cannot share one transaction. Edit/regenerate, delete, rewind and backup behavior needs explicit consistency tests under OPT-029/030.

### OWN-004 — Memory is an intentionally asynchronous projection (low)

Chat commits first; Memory observation is enqueued afterward. Queue pressure does not fail Chat; history backfill repairs the derived store. Keep Chat authoritative and test backfill idempotency/visibility.

### OWN-005 — Device selection and endpoint inventory are distinct (low)

Selected device IDs are durable Settings. Available endpoints are enumerated by one worker and cached in memory. Keep selection as configuration and inventory as an OS-derived read model.

### OWN-006 — Character Voice profile key: source-level mismatch corrected (medium)

The current schema v12 and `VoicePage.jsx` use the character-scoped `character_voice` key. The Voice runtime resolves the same bucket. OPT-043 records an additive v11→v12 migration that merges legacy `character_tts_profiles` into `character_voice`, with existing canonical fields taking precedence. The recorded migration test is `v11_voice_profiles_merge_into_character_voice_without_losing_fields`; it was not rerun in this session.

### OWN-007 / OWN-008 — Two boundaries are correctly separated

ProjectStore is the sole writer of `projects.json`; Kode checks registry membership but works with the actual filesystem path. Legacy Brain/Emotion/Settings JSON files are read-only import sources while Rust-owned active files/databases are separate. Do not delete old sources before migration and rollback acceptance.

## UI read models and caches

React state holds character lists, session/conversation selection, message arrays, stream buffers, active request IDs, pending attachments, Voice status/devices/events/levels, mood, activity and companion snapshots. These are reloaded from Core commands/events and must not become independent domain writers.

The explicit App-level localStorage key observed in the current source is `kira.ui.activePage` (UI navigation only). The former `kira.ui.fontScale` duplicate has been removed. No session, conversation, Memory, Emotion, Provider credential, project or device inventory persistence was found in the inspected UI paths.

## Verification limits

This is a source-level inventory at `387c6595e172960f48f58b1e37a26ea00e42ade4`. The live application data directory was not accessible. Rust tests, Cargo metadata, npm tests/typecheck/build, Windows DPAPI, WebView2, audio devices and persistence recovery drills were not executed.

**Disposition:** OPT-003 remains `[~]`. Source inspection confirms the three P0/P1 ownership corrections recorded under OPT-043 are present in current UI/Core sources. Remaining acceptance work is cache invalidation and cross-character isolation verification, broader owner/writer reconciliation, and rerunning migration/runtime tests on the current checkout. No tests were executed in this session.
