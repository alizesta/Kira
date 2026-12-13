# Rust/Tauri state ownership map

**Scope:** source-backed inventory on `new-main` for OPT-026. Durable state, runtime authority and UI read models are distinguished. This is not a claim that every migration or restart path has been exercised.

## Ownership matrix

| State | Authoritative owner | Persistence / lifetime | Allowed consumers | Duplication rule / open issue |
|---|---|---|---|---|
| Global and character settings | `SettingsService` in `kira_app::settings` | Schema-v11 settings document; protected secrets persisted through the secret store | Host settings handlers, feature adapters, UI snapshots | React drafts are transient. Active character is a preference/focus value, not an authorization identity. |
| Character profiles | `CharacterProfileRepository` | Profile repository owned by Runtime; profile fields are cleaned through the repository boundary | `SessionManager`, Host profile commands, UI profile read models | Do not keep a second mutable profile authority in React or Emotion. |
| Character/session/conversation binding | `SessionManager` / `SessionHandle` | Runtime memory; one live session per character; conversation owner map; tracked request IDs | Chat, Voice, Kode, Vision and other scoped use cases | Request scope comes from explicit request identity, never focused UI state. Session request IDs are removed at terminal completion; worker panic recovery remains required. |
| Chat transcript and turn metadata | `SqliteChatStore` implementing `ChatStore` | SQLite; character + conversation + turn ID scoped | ChatService, History handlers, UI via IPC | Edit/regenerate uses one SQLite transaction. Existing adapter selects a database path and does not merge the legacy and current DBs. Migration/selection policy still needs representative upgrade tests. |
| Emotional state and relationship | `CharacterState` / `EmotionalEngine` | Per-character aggregate and snapshots; monotonic event ordering and processed-event IDs | Brain/application services, read-only UI snapshots | Emotion is not a Settings or React-owned mutable store. Restore clamps ≤1 ms future clock skew and rejects larger skew. |
| Long-term memory | `MemoryStore` in `kira-memory-engine` | Character-scoped SQLite, schema v3, idempotency receipts and bounded read pool | Memory service and Chat context builder | Memory ingestion/retrieval must remain independent of Chat availability; persistence failure and queue backpressure need stress verification. |
| Voice settings | `SettingsService`; Voice Host adapter restricts keys | Settings document | Voice runtime and UI settings panel | UI holds drafts only. Settings are not device state. |
| Live Voice transport | `LiveVoiceTransport` port in `kira_app::voice`; Host owns concrete adapter | Voice session lifetime; adapter/worker dropped with the active session | `VoiceRuntimeService` through Host composition | Application has no concrete Gemini bridge dependency. Host injects `HostGeminiLiveTransportFactory`; missing factory fails closed. |
| Research sessions and persistence | `ResearchStore` / `ResearchRepository` port in `kira_app::research`; Host composes `SqliteResearchRepository` | Optional Host-owned `research.sqlite3` | `Host::research_store()` accessor; future Research use cases | Research SQLite open failure disables only this optional store and does not block Chat startup. No Research IPC command is registered yet; App cannot import SQLite implementation. |
| Crash evidence persistence | `CrashEvidenceRuntimeService` / `CrashEvidenceSink` port in App | Bounded in-memory queue and sanitized metadata; durable JSONL file in Host | Host composition and crash diagnostics | App owns the bounded queue and panic metadata contract; Host owns file handles, JSONL validation, sync and size limits. |
| Startup health acknowledgement | Host `StartupHealthRuntimeService` | Optional nonce/revision handshake files and process identity | Tauri startup/shutdown lifecycle | Tauri always advances the in-process health phase. External file acknowledgement is active only when all `KIRA_STARTUP_*` values are supplied; the standard launcher supplies none and does not wait for a health file. |
| Audio device ownership and streams | `AudioDeviceRuntime` / `DeviceOwnerGuard` | Process lifetime and native stream lifetime; one owner, with a named Windows semaphore across extension DLLs | Voice runtime, ASR/TTS adapters | No page may open a second CPAL owner. Game Audio loopback remains disabled by the Game Mode owner policy; no system-audio stream is opened. |
| Vision preferences and capture | Settings owner for preferences; CaptureWorker for transient one-shot capture | Settings document plus bounded in-memory capture-worker state | Host capture adapter; Chat attachment pipeline; Settings/Chat read models | One-shot capture requires `desktop_vision_enabled`, explicit user action and Host privacy allow/block rules. Capture availability is not consent or permission. Continuous EyeStream was removed because no production consumer existed. Game Mode remains status-only and default-deny. |
| Custom provider metadata and routes | `RouteRegistry` in Host | `providers_user.json`; atomic replacement | Provider planner/ProviderSwitch and UI | Corrupt file is preserved and mutations fail closed. Built-in routes are read-only. |
| Custom provider credentials | `SettingsService` | Encrypted provider subtree in Settings | ProviderSwitch through provider-only secret closure | Removal coordinates Settings retirement before provider metadata deletion. Cross-file operation is fail-safe but not a single atomic transaction. |
| MCP configuration | App-owned `McpConfig` schema/parser; Host `mcp_config_store` owns file access | `kira_mcp.json` under Host app-data directory | Host MCP runtime bootstrap and list metadata | App parser has no filesystem access. Host rejects symlinks, non-files, oversized and invalid UTF-8 input; broken configuration enables nothing. |
| MCP process connections and tool list | App `McpClient` JSON-RPC protocol port + Host `McpRuntime` with stdio and HTTP transports | Host-owned child processes/pipes or DNS-pinned HTTP session | `mcp.list` metadata and ready allow-listed Chat tools | Stdio spawn uses a scrubbed environment; HTTP uses Research SSRF policy, pinned addresses, no redirects/proxies and bounded responses. Calls pass Authorizer/ExecutionBroker and shared ApprovalBoard/`coding.approve`. |
| Kode workspace and approvals | Capability authority + Kode bounded workspace | Per-run scoped state and filesystem workspace | Kode execution adapter | Approval proofs are not UI state; no second approval engine. |
| React pages, feature clients and panels | No durable authority; presentation/read-model layer | Component state, drafts, caches, event subscriptions | User interaction and Host IPC only | Feature clients centralize command mapping. UI state must be reconciled from Core results/events after reload/remount. |

## Invariants

1. **Identity is explicit.** Character, session and conversation ownership are supplied and validated at the Rust boundary. A selected/focused character in React is not an authorization source.
2. **One writer per domain.** Settings, profiles, Chat transcript, Memory, Emotion, provider metadata, credentials and MCP configuration each have one authoritative owner.
3. **Views are disposable.** React state may cache a Core snapshot, but reload/remount must reconstruct it from the owning service. UI drafts are not persisted until a Core mutation succeeds.
4. **No hidden cross-store reset.** A malformed authoritative file is preserved and mutations fail closed; an empty default must not silently overwrite it.
5. **No inferred capability.** Saved preferences and device availability do not imply consent, authorization or an active capture session.
6. **Cross-store operations fail safe.** Provider deletion retires encrypted credentials first. If metadata persistence then fails, the provider may remain visible but has no credential; no secret is retained for a deleted provider.
7. **No automatic database merge.** The current Chat adapter selects one existing database and does not merge two files. Any migration must be explicit, backed up, idempotent and tested on copies.

## Known duplication and gaps

- Settings `active_character_id` and SessionManager's live scope are different concepts: preference/focus vs runtime ownership. Keep them separate and never authorize from the former.
- Provider metadata and provider secrets live in separate owners. Removal is fail-safe but not atomically committed across both files; retry UX and recovery evidence should be documented.
- Chat transcript and Memory use separate SQLite owners. Their data must not be merged merely because both are character-scoped.
- UI feature clients now exist for News, Projects, Memory and Home; Settings has a package client. Chat, Voice, Vision and Companion still need consistent client boundaries and integrated build verification.
- Continuous EyeStream was removed because its one-slot mailbox had no production consumer. One-shot captures are delivered only as explicit Chat attachments; do not recreate a parallel frame mailbox without a typed consumer and privacy/freshness contract.
- `kse-supervisor` remains an isolated workspace prototype only. The product Host has no dependency or adapter for it, and the standard Tauri launcher does not invoke it.

## Verification

- Static source inspection: Settings, SessionManager, ChatStore/SQLite adapter, Emotion CharacterState/native restore, MemoryStore, Voice/DeviceOwnerGuard, Capture/Chat attachment, Game Mode policy, provider registry, MCP runtime, Kode/capability and Tauri main.
- Focused tests added in adjacent OPT tasks cover session ownership cleanup, transactional turn replacement, emotion restore clock skew, provider secret retirement and provider registry corruption preservation.
- Cargo tests, concurrency tests, migration tests and restart tests were not run in this session because the Rust toolchain and local repository checkout are unavailable.
