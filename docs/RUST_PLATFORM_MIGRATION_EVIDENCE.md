# Rust, Settings and Platform Migration Evidence

> Consolidated records for Rust API/state ownership, emotion migration, settings/secrets boundaries, Tauri hardening and platform dependency lifecycle. Historical implementation notes do not supersede the current source tree.


---

# Source: `docs/EMOTIONAL_ENGINE_BACKWARD_TIME_TRIAGE_2026-12-09.md`

# Emotional-engine backward-time test failures: source-only triage

**Agent:** Claude 3 · **Branch:** new-main · **Date:** 2026-12-09 · **Scope:** analysis only, no source or test edited.
**Inputs:** `docs/REGRESSION_BASELINE_LINUX_SUPPLEMENT_2026-12-08.md` (11 failures: `aggregate_snapshot.rs` 3, `contracts.rs` 4, `self_awareness.rs` 4), `src/aggregate_snapshot.rs`, `src/runtime/character_state/{core,events,snapshot,introspection}.rs`, `tests/aggregate_snapshot.rs`, `tests/contracts.rs`.
**Not verified:** nothing was compiled or run (no Cargo on this runner). `tests/self_awareness.rs`, `src/snapshot.rs` and the engine's `validate_advance_time` were NOT read. Which exact 11 tests fail is not known from names; the list below is inferred.

## Root cause (confirmed by reading the code for `aggregate_snapshot.rs`)

The aggregate snapshot code no longer rejects a backward time; it clamps it forward and repairs future timestamps. The integration tests still assert the old rejecting contract. Two contracts disagree; this is not a random bug.

Source behaviour now:
- `AggregateSnapshot::capture` and `restore_into` compute `effective_now = now.max(progression_reference(...))`. A `now` earlier than the engine/learning progression reference is silently raised, so `InvalidTimestamp` is no longer returned for it. Only non-finite or negative `now` still errors.
- `decode` / `decode_v5` call `repair_future_timestamps(now)`, which clamps `captured_at` and nested timestamps to `now` instead of rejecting a skewed or future capture time.
- The in-crate unit tests (`future_snapshot_capture_and_engine_timestamps_are_repaired_on_decode`, `restore_preserves_only_bounded_sub_millisecond_clock_skew`) assert this repair behaviour, so it is deliberate.

Tests that still expect rejection (`tests/aggregate_snapshot.rs`), and why each fails under the current source:
1. `restore_rejects_a_time_earlier_than_the_progression_reference_before_mutating`: restore at `T0+50` after `advance` to `T0+100` now runs with `effective_now = T0+100` and returns `Ok`, test expects `Err(InvalidTimestamp)`.
2. `capture_rejects_a_time_earlier_than_recorded_learning_before_mutating`: capture at `T0+100` after feedback at `T0+500` now runs with `effective_now = T0+500` and returns `Ok`, test expects `Err(InvalidTimestamp)`. (The `f64::NAN` assertion in the same test still holds.)
3. `aggregate_decode_rejects_bad_schema_unknown_fields_and_wrong_scope`: most likely the `skewed_time` case (`captured_at = T0+11` decoded at `T0+20`), which `repair_future_timestamps` now accepts, while the test asserts `is_err()`. Not confirmed which assertion fails without a run.

## Refinement for `contracts.rs` (read, still unrun)

`CharacterState::advance` is still strict (finite, non-negative, then `validate_advance_time`), and in-crate tests still reject stale events (`occurred_at` earlier than the last). So these `contracts.rs` tests are probably NOT affected: `character_state_progression_rejects_wrong_scope_and_backwards_time`, `rejected_backwards_progression_does_not_expire_self_model_state`.

The likely conflict is in the character-snapshot path, where `restore_snapshot` / `from_snapshot` call `snapshot.repair_invalid_self_model(expected_id)` before `validate_for`:
- `character_snapshot_rejects_future_self_model_evidence_and_reflection` expects `from_json` to fail for future evidence / future hint; a repair step may now drop them instead.
- `character_snapshot_round_trips_full_state_and_keeps_registry_scopes_isolated` asserts `restore_snapshot_json` fails for `captured_at = 500.25` restored at `300.75`; fails if `validate_for` now repairs instead of rejecting.
- `character_snapshot_rejects_engine_state_older_than_capture_time` is a third candidate.
Confirm by reading `src/snapshot.rs` (`validate_for`, `repair_invalid_self_model`) and `tests/self_awareness.rs`.

## Decision needed (owner / emotional-engine task owner)

Choose the authoritative contract, then make source and tests agree:
- **A. Keep clamp/repair (current source).** Safer for restoring a user's saved state after a clock change. Then rewrite the failing tests to assert the repaired semantics (call returns `Ok`, timestamps are `>=` the reference, nothing regresses; non-finite/negative input and wrong scope still error).
- **B. Restore strict rejection.** Make `capture`/`restore_into` return `InvalidTimestamp` when `now < progression_reference`, stop repairing skewed/future data on decode and restore, and update the in-crate repair tests.
- Check `PARITY_MATRIX.md` / the Python behaviour; parity should break the tie.

My recommendation: **A**, but only after Python parity is confirmed.

## Next steps

1. Owner picks A or B (one writer on `rust/emotional_engine`, per tracker rule 1).
2. Run `cargo test -p kira-emotional-engine --tests 2>&1 | grep -E "FAILED|failed"` and record the 11 exact names here; then edit only those assertions.
3. Record the post-change counts in KRP-082.

## Resolution (2026-12-12)

Option A applied. All 11 failures were run and fixed: 10 stale test functions rewritten to the clamp/repair contract, plus two real source defects found along the way (`expires_at` clamped by `clamp_future_timestamp_fields`, resetting the self-model; restore decode regressing learning timestamps). Final: `cargo test -p kira-emotional-engine --tests` all green, `cargo test -p kse-supervisor` 66 passed. The KRP-082 tracker line in `rust/PROJECT_TRACKER.md` still needs this result recorded.


---

# Source: `docs/RUST_EMOTION_MIGRATION_AUDIT.md`

# Rust Emotion Migration — Integration Audit

**Audit date:** 2026-12-01  
**Branch:** new-main  
**Audit type:** Static source and documentation review. This is not a runtime acceptance report.

## Current production boundary

The native Rust per-character aggregate is the production source of truth after first-access migration. Kira, Ren and Mika have separate aggregate state and durable persistence namespaces. Python is the application and presentation adapter; it is not a second emotion engine.

| Area | Current owner | Integration point |
|---|---|---|
| Classification and validation of user/reply/feedback signals | Rust | SelfAwarenessRuntime classifier methods |
| Emotion, behavior, energy, relationship and initiative transitions | Rust | canonical event API and character aggregate |
| Emotional memory, learning, self-model and reflection policy | Rust | aggregate facade and native policy modules |
| Emotion metadata tag parsing and semantic normalization | Rust | native parse_reply_tags API; Python removes transport wrappers and extracts non-emotion body metadata |
| Emotion library/config schema validation and deterministic resolution | Rust | native emotion-library loader and resolver; Python supplies assets and renders visual reactions |
| Emotional prompt-state composition and delivery decisions | Rust | native prompt builder and behavior decision API |
| Emotional state serialization, persistence, recovery and rollback | Rust | native persistence module and PyO3 facade |
| LLM/provider/audio, raw tool-result collection and app lifecycle | Python | application integration |
| Qt/UI, prompt prose outside the emotional block and avatar animation/rendering | Python | presentation layer |

## Lifecycle and failure review

1. The application binds the active character context before a character operation.
2. On first access, the mood adapter checks the per-character interrupted-authority marker and performs native recovery before continuing.
3. Legacy emotion files are supplied as import paths; native Rust performs their parsing, validation and conversion.
4. Canonical events are validated and applied by Rust. The integration persists the accepted aggregate before returning the production projection.
5. Emotional-memory mutations use the native facade, which persists the aggregate at the mutation boundary.
6. Semantic snapshot reads may advance time and expire transient state; the integration persists that generation before returning it.
7. Native errors after authority activation propagate. No Python emotion-engine fallback or neutral substitute is used.
8. Startup recovery and all persistence/rollback operations are scoped by the same validated character ID.

## Startup and shutdown

Startup recovery is required and is part of the production access path. A character is not exposed after an interrupted authority transition until a valid acknowledged Rust generation is restored.

There is no shutdown-only durability dependency: accepted state-changing events, emotional-memory writes and Self-Model evidence updates are persisted as they occur, and semantic reads persist time-driven progression. Normal application shutdown still needs to release its ordinary resources. This is a source-level conclusion, not a Windows restart test result.

## Compatibility and isolation review

- The native restore path validates candidate schema, character identity, timestamps and aggregate payload before applying it.
- Rejected recovery candidates do not partially replace the active aggregate; recovery can consider another valid generation.
- Primary/recovery generations, active markers, rollback points and rollback-disable markers are character-scoped.
- Legacy JSON remains a migration source, not a live Python authority.
- Python prompt and avatar adapters consume Rust projections; they do not choose emotional state.
- Shared code, vocabulary and character configuration do not share Kira/Ren/Mika runtime state.

## Owner-run acceptance checklist

All items below remain **OWNER TEST PENDING**. Agents must not run tests, CI or GitHub Actions unless the repository owner explicitly requests it.

- [ ] Supported Windows Rust release build.
- [ ] PyO3 extension import and native API smoke test in the target virtual environment.
- [ ] Rust formatting, workspace check, Clippy and Rust tests.
- [ ] Relevant Python/native emotion integration and persistence tests.
- [ ] First-access migration and restart recovery for Kira, Ren and Mika.
- [ ] Concurrent character operations with no cross-character state or file leakage.
- [ ] Corrupt/invalid primary snapshot and recovery-generation fallback.
- [ ] Interrupted authority marker recovery.
- [ ] Per-character rollback with proof that the other two characters are unchanged.
- [ ] Full Kira launch/chat/emotion projection/normal shutdown/relaunch acceptance.

**Status:** Source integration and documentation review complete; runtime/build/test acceptance remains with the repository owner. No tests or builds are claimed as executed.


---

# Source: `docs/RUST_PUBLIC_API_CATALOG_2026-12-13.md`

# Rust public API and bounded-context catalog

**Scope:** static source inventory of the 22 members declared in `rust/Cargo.toml`, on `new-main`.
**Purpose:** OPT-010 contract stabilization. This is not a claim that every exposed item is stable or independently verified.
**Evidence boundary:** package manifests, crate roots, Host integration-test imports and the Tauri/headless entry points were inspected remotely. No compiler, rustdoc, tests or downstream-consumer build was run in this session.

## Public contract rules

1. A crate root documents the crate's single responsibility and the invariants callers may rely on.
2. Public modules are intentional API. Prefer private implementation modules plus explicit root re-exports for the supported surface; do not make a whole module public merely to simplify internal wiring.
3. Public structs/enums document identity scope, validation, lifecycle, persistence effects, error semantics and compatibility/version guarantees.
4. Platform, provider SDK, database, filesystem and process types must not leak into domain-neutral contracts unless the crate is explicitly an adapter.
5. Every public API change must identify in-repository callers, compatibility impact and focused tests. Avoid semver guarantees until an owner explicitly adopts them; current workspace crates are version 0.1.0.
6. Keep `kira-core` domain-neutral. Domain-specific policy and stores stay in their owning bounded context.
7. Host and Tauri are composition/transport adapters, not alternate owners of domain policy or Runtime lifecycle.

## Workspace inventory

| Cargo package | Responsibility and current public root | Contract / boundary notes |
|---|---|---|
| `kira-core` | Shared IDs, validation, time, kernel, telemetry and cross-domain contracts. Public: `boundary`, `contracts`, `kernel`, `telemetry`, optional `sqlite`; re-exports `CharacterId`, `CoreError`, cross-domain projections, `PolicyVersion` and timestamp validators. | Keep domain-neutral. `sqlite` is feature-gated; verify no domain policy migrates here. |
| `kira-emotional-engine` | Character-isolated emotional state, learning, relationship, events, snapshots, persistence and introspection. Root re-exports state/profile/event/memory/learning/snapshot types; many implementation modules are currently public. | Broad module visibility needs a caller audit. `python_bridge` is explicitly transitional and should not become a required Core API. SQLite/PyO3 dependency placement remains a known layering concern (OPT-002/007). |
| `kira-memory-engine` | Character-isolated long-term memory store, ingest/extract/retrieve/index/vector/lifecycle. Re-exports `MemoryStore`, record types, `FactId`, `MemoryError`, `CharacterId` and lifecycle types. | Storage schema version and character scope are contract-critical. Public `store` and `python` modules need caller/compatibility review. |
| `kira-voice-runtime` | Bounded audio runtime, device contracts, routing, DSP, VAD, turn buffering, ASR/TTS. Re-exports audio buffers/specs, queues, device/session types, route decisions, engines, metrics and errors. | Crate root now documents device/worker ownership and excludes consent, character/provider policy and UI state. Device ownership, thread/callback guarantees, queue bounds, cancellation and packet formats remain contract-critical. |
| `kira-voice-text` | Pure Persian speech text normalization, prosody, splitting and PCM/WAV helpers. Re-exports deterministic text and prosody helpers. | Intended dependency-light pure library; golden vectors define compatibility with existing Python behavior. |
| `kira-voice-ezafe-host` | Process-isolated native ezafe token classifier executable; no library root. | Binary protocol, model/runtime discovery, limits, timeout and shutdown are the public contract. |
| `kira-voice-asr-host` | Process-isolated Sherpa-ONNX Shenava CTC worker executable; no library root. | Must be described through the shared ASR protocol; model/runtime failures and bounded inference are explicit outcomes. |
| `kira-voice-asr-protocol` | JSONL protocol shared with the isolated ASR host. Public commands/responses/error codes and audio validation constants. | Protocol versioning, line/audio limits, sample rate, turn epoch and error compatibility are critical. |
| `kira-voice-live-bridge` | Gemini Live transport and shared-device bridge; optional PyO3 extension. Public `GeminiLiveTransport` and `LiveAudioRuntime`. | Crate root now documents shared capture/playback ownership, bounded packet/event buffers, epoch-based interruption and the boundary against consent/provider/UI policy. Runtime worker is joined on close/drop. |
| `kira-harness-core` | Sole Run state-transition authority, policy primitives, budgets, grants and optional durable store/engine. | State transitions and sequence semantics are security-sensitive. Feature `store` controls persistence dependencies; do not create a second Run authority. |
| `kira-app` | Application Runtime composition root and lifecycle services. Public modules include profile, session, settings, events, cancellation, diagnostics, memory/emotion, voice, brain, skills, research, startup health and crash evidence; exports `Service`, `RuntimeBuilder`, `Runtime`, `Phase`, `AppError`. | `CharacterProfile` now preserves bounded flattened legacy extension metadata through JSON serialization; profile import retains avatar/image/gender/resources/initiative as inert data. Current package description and root docs establish composition/lifecycle ownership. Public module surface remains broad and needs per-module API review. |
| `kira-chat` | Provider-neutral Chat context, route policy, gateway, retry/failover and per-session queue. Public modules: `context`, `gateway`, `queue`, `retry`, `route`, `state`, `tools`. | No UI, provider SDK or persistence by design. Model request/stream/error, queue fairness, cancellation and retry idempotency are contract-critical. |
| `kira-capability` | Capability catalogue, authorization pipeline, execution broker and path policy. Public modules: `authorize`, `broker`, `catalogue`, `paths`. | Deny-by-default; execution requires an authorization proof/token. Keep policy as the single authority and document scope binding/replay semantics. |
| `kira-kode` | Kode execution core: bounded workspace, command grammar, evidence/finish gates and process runner. Public modules: `agent`, `capabilities`, `command`, `gates`, `process`, `workspace`. | Authorization remains in `kira-capability`; this crate must not grow a second approval or policy engine. Document filesystem/process bounds and cleanup. |
| `kira-vision` | Consent, privacy, frame gate and bounded per-session Vision orchestration. Public modules: `consent`, `gate`, `orchestrator`, `privacy`, `service`. | Raw frames are bounded in-memory payloads and capture is opt-in. Consent/session/purpose and frame-retention guarantees are contractual. |
| `kira-ipc` | Transport-neutral v1 JSON IPC envelopes, schema validation, allowlisted dispatch and redaction. Public modules: `dispatch`, `envelope`, `redact`, `schema`. | Canonical schema, command/event compatibility, payload limits, scope validation and redaction are external contracts. Tauri shims should remain thin. |
| `kira-host` | Composition of application services and IPC handlers; desktop and headless host share `Host`/Runtime. `bootstrap` is the supported production facade used by `ui/src-tauri/src/main.rs` and `src/main.rs` (`kira-hostd`). `SqliteChatStore` transactionally migrates compatible legacy/v1 schemas and applies the explicit legacy-first dual-database policy. | Static caller audit found integration tests currently import `research_store`, `startup_health`, `crash_evidence_file`, `chat`, `identity`, `chat_tools`, `mic_test`, `kode`, `mcp_runtime`, `mcp_stdio`, `mcp_config_store`, `settings`, `skills`, `sqlite_store` and `history`. Do not privatize these modules without first moving test seams behind crate-internal fixtures or explicit test support. Production shells should depend on `bootstrap` only. The root now documents this distinction. |
| `kira-providers` | Ollama, Gemini, OpenAI-compatible and Anthropic wire adapters behind `kira-chat`'s provider port. Public modules: `anthropic`, `common`, `gemini`, `ollama`, `openai`. | No routing/retry/cooldown ownership; those stay in `kira-chat`. Provider credentials and raw wire payloads must not leak through public diagnostics. |
| `kira-news` | RSS/Atom collection, safe feed parsing, source-bound editorial posts and per-character News store/service. Public modules: `collect`, `feed`, `fetch`, `posts`, `service`, `sources`, `store`. | Added crate-root API documentation mapping each module and its invariants; module roots already document network safety, bounded parsing, source provenance and persistence ownership. |
| `kira-research` | Safe network policy, SSRF/DNS/peer validation, bounded fetch, privacy, URL provenance and MCP protocol/client rules. Public modules include `dates`, `error`, `extract`, `fetch`, `mcp`, `privacy`, `provenance`, `rank`, `resolver`, `session`, `url_policy`; optional adapters/features gate HTTP and capability integration. | Policy crate does not open sockets by default. Keep real network access in explicit adapters; provenance and privacy rules fail closed. |
| `kse-supervisor` | Independent authenticated recovery/activation supervisor prototype; not part of the product launcher by owner decision. Public modules include audit, deployment, IPC, path policy, recovery, supervisor and Windows-specific service/pipe/sandbox adapters. | Kept as a separately scoped workspace prototype only; do not integrate it into the Kira product startup path. Arbitrary execution, direct restore, network egress and secret leasing remain fail-closed. |
| `kira-dev-checks` | Build-time Rust dependency-direction checker and fixture runner. | Tooling-only crate; it is not a runtime API and must not become a dependency of product crates. The `build_kira.bat` gate invokes it before build.

**Scope clarification:** `kira-harness-core` remains in the Rust workspace but Harness work is tracked separately from the Core/UI delivery queue. `kse-supervisor` remains a standalone prototype only; the product launcher does not use it.

## API-surface findings to resolve

- **Broad `pub mod` exposure:** emotional engine, memory engine, voice runtime, application, Host, capability, Kode, News and provider crates expose many implementation modules. For each, classify as supported API, internal implementation or temporary compatibility surface before narrowing visibility.
- **Composition vs domain:** `kira-app` is the composition/lifecycle owner. Its direct dependencies include SQLite and concrete voice/live bridges; review these against OPT-007 before calling its API a pure application/domain boundary.
- **Host facade:** `kira-host` exposes feature adapter modules publicly even though the intended shell seam is `Host::start`, `handle`, `drain_events`, health/diagnostics and shutdown. Confirm no external crate relies on these modules before privatizing.
- **Transitional bridges:** PyO3 bridges and process-isolated workers must be identified as adapters, with an explicit retirement/ownership statement. Do not remove them until real callers and parity are proven.
- **Versioning:** all current workspace packages are `0.1.0`; no repository-wide compatibility policy was found in the inspected roots. Document current internal-workspace expectations without inventing a public semver promise.

## Per-crate contract template

Each production crate README or module-level contract should include:

1. **Purpose / non-goals** — one sentence and explicit excluded responsibilities.
2. **Supported API** — root re-exports and supported public modules; internal modules are private.
3. **Invariants** — identity/scope, validation, ordering, concurrency, resource bounds and persistence semantics.
4. **Lifecycle** — construction, readiness, cancellation, shutdown and ownership/threading expectations.
5. **Errors** — typed variants/codes, retryability and safe diagnostic behavior.
6. **Compatibility** — schema/protocol versions, migration and breaking-change policy.
7. **Dependencies** — allowed inward ports and forbidden outward implementations.
8. **Verification** — focused unit/integration/contract tests and exact command.
9. **Callers** — in-repository dependents and migration notes for API changes.

## Verification status

- Static crate-root and manifest inspection: completed for the workspace member list and the major application/domain/adapter roots noted above.
- Host production-consumer audit: Tauri and `kira-hostd` use `kira_host::bootstrap`; integration tests still import multiple adapter modules, so broad visibility reduction would break the test surface without a migration.
- `kira-news`: crate-root module map and API scope documentation added; all seven module roots already carry responsibility/security comments.
- `kira-voice-runtime` and `kira-voice-live-bridge`: crate-root ownership, lifecycle and adapter-boundary documentation added.
- Workspace member count corrected to 22; build-time `kira-dev-checks` is recorded as tooling-only.
- Compiler-resolved public API, rustdoc warnings, downstream consumer build and API tests: not run.
- No visibility was narrowed because repository-wide call-site and feature-gate validation cannot be established from crate roots alone.
- OPT-010 remains in progress. This catalog is the starting inventory, not acceptance completion.


---

# Source: `docs/RUST_STATE_OWNERSHIP_2026-12-13.md`

# Rust/Tauri state ownership map

**Scope:** source-backed inventory on `new-main` for OPT-026. Durable state, runtime authority and UI read models are distinguished. This is not a claim that every migration or restart path has been exercised.

## Ownership matrix

| State | Authoritative owner | Persistence / lifetime | Allowed consumers | Duplication rule / open issue |
|---|---|---|---|---|
| Global and character settings | `SettingsService` in `kira_app::settings` | Schema-v11 settings document; protected secrets persisted through the secret store | Host settings handlers, feature adapters, UI snapshots | React drafts are transient. Active character is a preference/focus value, not an authorization identity. |
| Character profiles | `CharacterProfileStore` / `CharacterProfileRepository` | Host-owned `profiles.json`; bounded flattened extension metadata | Host profile commands and UI read models | Legacy avatar/image/gender/resources/initiative keys are preserved as inert metadata (max 64 keys/64 KiB); paths are not dereferenced. Per-character asset bytes remain under `characters/<id>`; explicit profile deletion removes only that directory. |
| Character/session/conversation binding | `SessionManager` / `SessionHandle` | Runtime memory; one live session per character; conversation owner map; tracked request IDs | Chat, Voice, Kode, Vision and other scoped use cases | Request scope comes from explicit request identity, never focused UI state. Session request IDs are removed at terminal completion; worker panic recovery remains required. |
| Chat transcript and turn metadata | `SqliteChatStore` implementing `ChatStore` | SQLite; character + conversation + turn ID scoped | ChatService, History handlers, UI via IPC | Edit/regenerate uses one SQLite transaction. `kira_memory.sqlite3` wins when present; `chat.db` is fallback. If both exist, legacy wins and `chat.db` is preserved untouched; no automatic merge/delete. Compatible v0 legacy and v1 schemas migrate transactionally; unknown layouts fail closed. |
| Emotional state and relationship | `CharacterState` / `EmotionalEngine` | Per-character aggregate and snapshots; monotonic event ordering and processed-event IDs | Brain/application services, read-only UI snapshots | Emotion is not a Settings or React-owned mutable store. Restore clamps ≤1 ms future clock skew and rejects larger skew. |
| Long-term memory | `MemoryStore` in `kira-memory-engine` | Character-scoped SQLite, schema v3, idempotency receipts and bounded read pool; Runtime-owned bounded observation queue | Memory service and Chat context builder | Observation queue/persistence failures are non-critical to Chat and surface as bounded diagnostics. A Memory worker panic closes queue admission and abandons only queued RAM work; durable Chat history remains the recovery source. |
| Voice settings | `SettingsService`; Voice Host adapter restricts keys | Settings document | Voice runtime and UI settings panel | UI holds drafts only. Settings are not device state. |
| Live Voice transport | `LiveVoiceTransport` port in `kira_app::voice`; Host owns concrete adapter | Voice session lifetime; adapter/worker dropped with the active session | `VoiceRuntimeService` through Host composition | Application has no concrete Gemini bridge dependency. Host injects `HostGeminiLiveTransportFactory`; missing factory fails closed. |
| Research sessions and persistence | `ResearchStore` / `ResearchRepository` port in `kira_app::research`; Host composes `SqliteResearchRepository` | Optional Host-owned `research.sqlite3` | `Host::research_store()` accessor; future Research use cases | Research SQLite open failure disables only this optional store and does not block Chat startup. No Research IPC command is registered yet; App cannot import SQLite implementation. |
| Crash evidence persistence | `CrashEvidenceRuntimeService` / `CrashEvidenceSink` port in App | Bounded in-memory queue and sanitized metadata; durable JSONL file in Host | Host composition and crash diagnostics | App owns the bounded queue and panic metadata contract; Host owns file handles, JSONL validation, sync and size limits. |
| Startup health acknowledgement | Host `StartupHealthRuntimeService` | Optional nonce/revision handshake files and process identity | Tauri startup/shutdown lifecycle | Tauri always advances the in-process health phase. External file acknowledgement is active only when all `KIRA_STARTUP_*` values are supplied; the standard launcher supplies none and does not wait for a health file. |
| Audio device ownership and streams | `AudioDeviceRuntime` / `DeviceOwnerGuard` | Process lifetime and native stream lifetime; one owner, with a named Windows semaphore across extension DLLs | Voice runtime, ASR/TTS adapters | No page may open a second CPAL owner. Game Audio loopback remains disabled by the Game Mode owner policy; no system-audio stream is opened. |
| Vision preferences and capture | Settings owner for preferences; CaptureWorker for transient one-shot capture | Settings document plus bounded in-memory capture-worker state | Host capture adapter; Chat attachment pipeline; Settings/Chat read models | One-shot capture requires `desktop_vision_enabled`, explicit user action and Host privacy allow/block rules. Capture availability is not consent or permission. Continuous EyeStream was removed because no production consumer existed. Game Mode remains status-only and default-deny. |
| Custom provider metadata and routes | `RouteRegistry` in Host | `providers_user.json`; atomic replacement | Provider planner/ProviderSwitch and UI | Corrupt file is preserved and mutations fail closed. Built-in routes are read-only. |
| Custom provider credentials | `SettingsService` | Encrypted provider subtree in Settings; atomic re-protection under the active OS vault context | ProviderSwitch through provider-only secret closure | IPC exposes presence only; exports redact credentials; Kode child processes inherit only the fixed 8-variable environment allowlist. Re-protection stages every configured secret and commits once; unreadable ciphertext or authorization failure aborts without partial mutation. Removal coordinates Settings retirement before provider metadata deletion. |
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
- Focused tests added in adjacent OPT tasks cover session ownership cleanup, transactional turn replacement, emotion restore clock skew, provider secret retirement and provider registry corruption preservation. OPT-032 adds settings secret-canary checks across reads/exports/events/errors, atomic secret re-protection/fail-closed behavior, and a pure child-environment allowlist test proving ambient API keys are excluded.
- Cargo tests, concurrency tests, migration tests and restart tests were not run in this session because the Rust toolchain and local repository checkout are unavailable.

## Secret key lifecycle (OPT-032)

- Owner: `SettingsService` in `kira_app::settings` is the only writer of secret values; ciphertext lives in the encrypted settings subtree and never in provider metadata, logs, events, exports or error strings (canary tests: `settings::tests::*canary*`, Diagnostics reason-code tests).
- Rotation / OS-context change: `SettingsService::reprotect_secrets` decrypts every configured secret, re-protects with the active `SecretStore` context and commits once. Any unreadable ciphertext or authorization failure aborts with no partial write (`reprotect_secrets_fails_closed_on_unreadable_ciphertext_without_partial_commit`). It is a library API; no IPC command or UI exposes it yet, so rotation is currently an owner/Host-internal operation.
- Recreate recovery: a secret that cannot be decrypted is reported as not configured (presence flag only); the owner re-enters it through `settings.set`. Nothing is silently defaulted and no plaintext is retained.
- Child processes (Kode, MCP stdio) receive only an explicit environment allowlist; ambient provider/cloud credentials are not inherited.


---

# Source: `docs/SETTINGS_SECRETS_ARCHITECTURE.md`

# Settings and Secrets Architecture

Status: target architecture and implementation contract, 2026-12-14.
Implementation tracker: `PROJECT_TRACKER.md`, SEC-001–SEC-024.
Scope: Rust-native Settings and Secrets inside Kira's existing modular monolith. This document refines ADR-002. It is a target specification, not a claim that the current implementation already satisfies it.

## 1. Architecture decision

Settings and Secrets are **Rust-owned domains**. The production product has one Rust Core, one Runtime authority and one replaceable React Web Shell. There is no Python implementation, second Settings service, parallel secret vault, extra process or new crate unless an independently measured boundary proves one is necessary.

The architecture is deliberately small:

- `kira_app::settings` owns the domain model, schema, validation, authorization ports, typed operations, revision rules, migration policy and domain errors.
- `kira_host` owns concrete filesystem and Windows Credential Manager adapters, Windows-only legacy DPAPI compatibility, path selection and production composition.
- The Runtime composition root constructs exactly one Settings owner and injects its repository, vault, authorizer and event sink.
- Application consumers such as Voice depend only on a narrow `SettingsReader` port defined in Application (for example typed `get_many` of non-secret settings). Host implements/injects that port. They never receive a mutable `SettingsService`, a Host concrete type or a generic callback that exposes the writer lock.
- Host IPC handlers use a separate typed Settings command facade for authorized mutations and provider-scoped secret access. The facade points to the same Runtime owner/snapshot; it is not a second store or service.
- Tauri is a thin native command adapter. React uses the typed Settings client and generated IPC contract. Neither layer owns persistence, provider routing, credential policy or direct filesystem access.
- `RouteRegistry` remains the single owner of provider endpoints, labels and routes. Settings/Secrets must not become a second source of truth for provider metadata; the vault entry is keyed by stable provider identity.

No domain code depends on React, Tauri, Win32 APIs, concrete filesystem paths or provider SDKs. Host adapters implement ports defined inward by the Application/Core.

## 2. Source audit: verified current state and concrete gaps

The following findings were checked against `new-main` source on 2026-12-14:

1. `SettingsService`, `SettingsRepository` and `SecretStore` exist, but `JsonFileSettingsRepository`, `DpapiSecretStore`/DPAPI FFI and the concrete `SettingsRuntimeService` are still colocated in `kira_app::settings`. This is a dependency-direction violation. SEC-016 moves those concrete adapters/composition to Host while retaining domain ports in Application. App Voice currently consumes the broad `SettingsHandle`; SEC-016/021 must replace that dependency with a narrow read port before the concrete handle moves.
2. `SettingsHandle::with` takes one exclusive `Mutex<Option<SettingsService<...>>>` for the whole callback. Host uses it for settings reads, Provider credential reads and other Runtime consumers. The Provider key lookup performs credential status/decryption while this global lock is held. Mutations can perform backup creation, full-file writes and flushes while holding the same lock. Consequently, independent readers can wait behind storage I/O and each other.
3. The current `SecretStore` API (`protect(plaintext) -> String`, `is_configured(protected)` and `with_secret(protected, closure)`) is ciphertext-oriented, cannot select a stable provider target, and has no credential-delete operation. SEC-003 replaces this with the typed target-aware vault contract; do not disguise a target ID as ciphertext.
4. `SecretLookup` returns `String`; Host copies decrypted key bytes into a new `String`; Provider key adapters trim and allocate another `String`; the Gemini driver holds that string while the request/stream runs. `SecretMaterial` clears one intermediate buffer, but it does not clear these later copies.
5. Provider key lookup and `unavailable()` are separate calls. When a key is absent/unreadable, the Provider may perform the same Settings/vault lookup twice to determine the failure state.
6. `GoogleKey` silently falls back to `GEMINI_API_KEY` after the Settings lookup. This is a second credential source that bypasses the common Settings/Secrets lifecycle and can make UI status disagree with the key actually used.
7. Local store availability and remote provider validation are represented together by `CredentialState`. "Unreadable for this Windows user" is a local vault condition; "rejected by provider" and "provider unreachable" are network outcomes. They must be distinct types and displayed as separate facts.
8. `SettingsService::get` reports a sensitive value as configured using `SecretStore::is_configured`. For DPAPI this checks the stored encoding shape, not whether the current Windows user can actually decrypt it. Status must represent the real vault outcome.
9. The current Settings repository creates and verifies a full backup on every ordinary commit, naming it from the previous revision. This creates unbounded backup growth and extra file reads/writes. In addition, `SettingsService::set` persists even when the value is identical; `set_many` already avoids a no-op commit.
10. The current `revision_of` is an FNV-1a 64-bit content fingerprint used as an optimistic concurrency token. It is not monotonic. `SettingsWriteResult.revision` and `SettingsChanged.revision` currently carry this token; a cache must not treat a larger numeric value as newer. SEC-018 must separate an opaque content/compare token (ETag) from a persisted monotonic commit generation for event ordering and stale-read rejection.
11. The SEC-002 connection-test primitive creates its own `ureq` client from a caller-supplied URL. The normal Gemini path uses the guarded provider transport/network policy. The probe must not become a second route around endpoint validation, DNS pinning, proxy policy, timeouts or redirect rules.
12. The current schema/IPC secret input allows up to 4096 characters/bytes, while the Windows Credential Manager generic credential blob limit is 2560 bytes. The vault adapter, Settings constant, IPC schema and UI validation must agree on a byte limit. Microsoft documents `CredentialBlobSize` as at most `CRED_MAX_CREDENTIAL_BLOB_SIZE = 5 * 512` bytes: [CREDENTIALW](https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw).
13. `kira_app::voice::SettingsVoiceProfileProvider` currently consumes the generic `SettingsHandle<A>` and calls its unrestricted `.with` closure. Moving the concrete Runtime/repository/vault adapter into Host must not make Application depend on Host. Application needs a narrow, object-safe Settings read port; Host implements that port using the same immutable committed snapshot.

These are implementation gaps, not reasons to introduce another runtime or a service layer.

## 3. Ownership and storage map

| Data | Single durable owner | Consumers |
|---|---|---|
| Global and per-character preferences | Settings JSON repository through SettingsService | Core services and UI read models |
| Settings schema/defaults/apply modes | Rust SettingsSchema | SettingsService and Settings UI catalog |
| Provider endpoints, labels and routes | Host RouteRegistry / provider registry | Planner and ModelGateway |
| Provider API key | Windows Credential Manager target `kira:provider:<provider-id>` | The matching provider driver, per request |
| Tavily API key | Windows Credential Manager target `kira:tavily` | Research/News adapter that needs it |
| Active character identity | Character profile registry, not Settings | Settings projection and character-scoped operations |
| Credential availability | Derived from the active vault entry; never a persisted duplicate | Settings UI and provider access |
| Last provider validation result | Bounded, non-secret connection-status read model | Settings UI/Diagnostics |

After migration, Settings JSON contains no plaintext key and no DPAPI ciphertext. It must not persist a second copy of provider metadata or a manually-maintained `configured` flag that can diverge from the vault. A stable credential target is derived from the validated provider ID; if a reference is persisted for compatibility, it is metadata only and must be verified against that ID.

The DPAPI blob in the current Settings file is a legacy migration source only. The Application domain does not know DPAPI or Credential Manager.

## 4. Runtime structure and dependency direction

```text
React Settings UI
  └─ typed Settings client / generated IPC
       └─ thin Tauri command adapter
            └─ kira_host composition and authorization
                 ├─ kira_app::settings::SettingsService
                 │    ├─ SettingsSchema / validation / migrations
                 │    ├─ SettingsReader port (used by App Voice)
                 │    ├─ SettingsRepository port
                 │    ├─ SecretStore / SecretLease ports
                 │    ├─ SettingsAuthorizer port
                 │    └─ revisioned change notifications
                 ├─ Host typed Settings command facade
                 ├─ Host JSON SettingsRepository adapter
                 ├─ Host Windows Credential Manager adapter
                 └─ Host legacy DPAPI migration adapter
```

All adapters are injected into one Runtime-owned Settings service. No feature creates a second writer or opens `settings.json` directly. Application consumers such as Voice receive only the Application-defined read port, implemented by Host over the same committed snapshot; Host IPC receives typed commands, not arbitrary mutable closures. Tests inject in-memory repository/vault fakes through the same contracts used by production.

Keep this as a modular monolith. Do not create a separate Settings process, Settings microservice, vault process, or additional Cargo crate solely to create a visual layer boundary.

## 5. Concurrency and performance contract

The current global Settings mutex is not the target design. Preserve single-writer correctness without serializing every read behind disk I/O.

### Read path

- Publish an immutable Settings snapshot after each successful commit. Keep two independent version values: (1) a SHA-256 content ETag used only for compare-and-swap against unexpected external file changes; (2) a persisted monotonic `settings_generation` stored in a reserved top-level metadata field in the same JSON document, incremented exactly once per successful logical commit and used for event ordering and stale-read rejection. Legacy files without the field start at generation 0. The generation is never user-editable and is stripped from ordinary exports/imports. Never compare the ETag numerically. Expose a narrow object-safe `SettingsReader` port in Application (at minimum typed `get_many` and read-only catalog access); Host implements it over the committed snapshot so App Voice does not depend on Host or a concrete mutable `SettingsHandle`.
- Readers clone an `Arc` to the current snapshot under a very short standard-library read lock, then release the lock before validation, formatting, provider calls or other work.
- Read-only operations (`get`, `get_many`, catalog/search, active-character projection) use the immutable snapshot and never take the writer lock.
- No filesystem access, Credential Manager calls, DPAPI calls, network calls, event callbacks or user-supplied closures execute while a snapshot lock is held.
- Secret lookup reads the credential reference/identity from a snapshot, releases the snapshot lock, then accesses the vault. It never keeps the Settings lock while decrypting or using a key.
- Do not add a cache with an independent source of truth. The published snapshot is a read model of the committed Settings document and is replaced atomically by revision.

### Write path

- Exactly one serialized writer owns Settings mutations and the repository commit sequence. Keep it behind a typed Host command facade; remove the unrestricted public `SettingsHandle::with(&mut SettingsService, callback)` escape hatch after all call sites are migrated.
- Each mutation validates and authorizes the complete operation, stages a new document, checks the expected ETag, writes `settings_generation + 1` into the staged document, persists atomically, publishes the new immutable snapshot and only then emits change events carrying the monotonic generation.
- Failed validation, authorization, backup, serialization or disk commit changes neither the published snapshot nor the event stream.
- A no-op preference update returns the current revision without file I/O or a change event.
- Batch operations use one repository commit and one revision. Do not write once per field for a single logical form submission.
- No arbitrary callback is accepted while a writer lock is held. Event publication and external consumers run after the commit and after releasing internal locks.
- Lock order is explicit and one-way: Settings writer → repository/vault operation. No adapter or callback may call back into Settings while an internal Settings lock is held.

A dedicated writer thread/queue is not the default. Add one only if target-machine measurements prove synchronous Host persistence violates the agreed interaction budget. If introduced, it must be a single bounded writer queue with backpressure, cancellation semantics and exactly one durable writer—not an unbounded async task per setting.

### Required measurements

Use OPT-036 plus SEC-021 to record read/write p50/p95/p99, lock wait, vault lookup duration, file serialization/flush duration and event-to-UI refresh lag on the owner Windows machine. Include concurrent reads while writes and migrations are active. Do not invent latency budgets before measuring the target machine; once agreed, enforce them in the acceptance record. A fast average must not hide a high p95 or stalled reader.

## 6. Settings domain contract

1. One schema authority defines version, defaults, type, scope (global/character), bounds, choices, dependencies, sensitivity and apply mode.
2. Migrations are deterministic, ordered, idempotent and forward-only. A future schema fails closed; it is never overwritten by an older build.
3. One Runtime-owned writer is responsible for validation, authorization, revision checks, persistence and change events.
4. Kira, Ren and Mika settings are character-scoped and isolated. Active-character identity remains owned by the profile registry; Settings exposes a projection only.
5. Events contain metadata only (key, character, apply mode and monotonic generation). They are emitted after commit. Consumers reject stale generations and refresh read models without losing newer local input. The content ETag is only for compare-and-swap and is never used as an ordering sequence. `settings_generation` is internal metadata: it is excluded from the Settings catalog, `settings.get`, ordinary exports and untrusted imports.
6. Import/export of ordinary Settings never imports, exports or replaces credential material. Import preserves the currently installed credentials by stable ID and rejects malformed/ambiguous secret-bearing structures.
7. The React Settings page renders the schema catalog and calls typed clients. It does not own domain validation, provider policy or persistence.
8. The JSON Settings document remains the canonical ordinary-preference store. Do not replace it with SQLite merely for architectural fashion.

## 7. Secret model and lifecycle

### Distinct state types

Do not use one enum for unrelated local and remote facts:

- `CredentialAvailability`: `not_configured`, `available`, `unreadable_for_this_user`, `vault_unavailable`.
- `ProviderValidation`: `unknown`, `accepted`, `rejected_by_provider`, `rate_limited`, `unreachable`.

A provider's 401/403 response is a validation result, not proof that the vault cannot read the key. A timeout or 5xx is not an invalid credential. UI may show both availability and last validation result, with a timestamp, without persisting stale network state as vault truth.

### Storage

- Production Windows storage is Credential Manager generic credentials, using stable targets `kira:provider:<validated-id>` and `kira:tavily`. The target is a typed `CredentialTarget` derived from a validated provider ID or a fixed built-in credential kind; callers cannot pass arbitrary target strings.
- The final `SecretStore` port is target-aware and has only three operations: `store(target, SecretBytes)`, `read(target) -> SecretLease`, and idempotent `remove(target)`. `read` returns one non-Clone lease or one typed local-availability error; the UI status path reads and immediately drops the lease rather than having a weaker `exists` check. Both `SecretBytes` and `SecretLease` are redacted-Debug, non-Clone wrappers backed by zeroizing memory. No method returns ciphertext or plaintext as a `String`.
- The Credential Manager adapter exists only in Host and is compiled only on Windows. The same contract suite runs against an in-memory fake and the real Windows adapter.
- Settings JSON does not store a duplicate credential target or manually-maintained `configured` flag; the target is derived from the validated credential owner. Only a temporary migration journal may record a target and migration stage, never key material.
- Unsupported production platforms fail closed; there is no plaintext Settings-file fallback.
- Credential Manager is scoped to the Windows user/logon context. Moving data to a different Windows account can require key re-entry; explain this explicitly instead of reporting a false "missing" or generic auth error.
- The adapter enforces the Windows blob limit in **bytes**, not Unicode characters. The Settings constant, JSON schema, IPC schema and UI all use the same validated UTF-8 byte limit. No chunked credentials.

### Secret bytes and lifetime

- Define a non-Clone, non-Serialize, redacted-Debug `SecretLease` backed by `zeroize::Zeroizing<Vec<u8>>` (or an equivalent reviewed primitive). It is created only after vault retrieval and is dropped/zeroized immediately after the provider request/stream finishes or fails.
- Provider lookup is one operation that returns either a `SecretLease` or one typed local availability error. It must not call the vault once for the key and again to discover the error state.
- Provider drivers do not retain credentials on the driver, cache them across requests, convert them into long-lived `String` values or clone them into application state. Validate UTF-8 once only where an HTTP header requires it; keep the lease alive until the request/stream has completed.
- The HTTP library may internally copy a header while a request is active; the application must not create additional uncontrolled copies, and the request object must be dropped before the lease is zeroized.
- The Settings input field necessarily contains the user-entered value transiently. It is sent one-way to Rust, cleared immediately after submit whether success or failure, and cleared again on component unmount, dialog close or provider-target change. Provider create/edit drafts follow the same rule; clearing only on successful save is insufficient. The value is never re-read from Rust, never stored in localStorage, and never echoed in IPC responses, events, error text or diagnostics. On Rust receipt, use a typed secret request path, minimize copies and clear mutable buffers where ownership permits. Do not claim the initial WebView input itself never exists.
- Remove implicit `GEMINI_API_KEY`/ambient environment fallback from production credential resolution. All production provider keys use the same SecretStore lifecycle. Any developer-only override must be explicit, visibly enabled, non-persistent and unavailable in packaged production builds.
- Never put a secret in Debug output, telemetry, event payloads, panic messages, support bundles or URL query parameters.

### Provider lifecycle

Create, replace, test and remove operations use the same validated provider identity. Provider metadata/routes are owned by RouteRegistry; key material is owned only by SecretStore. Cross-store operations are an idempotent saga because Credential Manager and `providers_user.json` cannot share one transaction.

For removal: mark the provider as pending retirement, retire the credential, finalize registry deletion, then clear the operation marker. On startup, reconcile interrupted operations deterministically. If any step fails, preserve enough metadata to retry or restore; never leave an invisible orphan credential or silently delete a provider definition whose key retirement failed.

## 8. Provider connection test

The existing SEC-002 `ureq` probe is only a primitive and must not ship as an independent network path.

- UI supplies only the provider ID. It cannot supply an arbitrary URL, header name, redirect target or credential value.
- Host resolves the configured provider through the same validated provider registry used by ModelGateway.
- Connection validation reuses the provider's guarded HTTP transport and the same network egress policy, DNS pinning, proxy policy, endpoint allowlist, TLS rules, timeout and redirect behavior as normal inference.
- The probe performs the lightest authenticated operation supported by that provider. It does not request or return model content unless the provider's protocol requires a minimal metadata response.
- Response is bounded and status-only: provider ID/label, validation state, HTTP status, safe provider reason code and checked-at timestamp. Never return response body, request URL, authorization header or API key.
- Cancellation and timeout are bounded. Tests cover success, 401/403, 429, 5xx, connection failure, DNS rebinding/blocked destination, redirect, timeout, malformed response and secret canaries.

Do not create a second generic HTTP stack for one button.

## 9. Persistence, backups and recovery

- Normal preference writes use validated JSON, revision checks, unique temporary files, flush, atomic replacement and the platform's required directory durability semantics.
- Do not create an unbounded full-file backup for every slider or preference update. Maintain a bounded last-known-good recovery set plus an immutable pre-migration backup for each schema migration. Define and test retention by count/size/age. Corrupt source bytes are preserved before recovery.
- Migration backup must be verified before a destructive schema transition. Recovery never silently resets the document. The UI/Diagnostics receives a safe notice when defaults or a backup were restored.
- No-op updates do not write. Batch updates commit once. Large imports are validated and staged completely before mutation.
- File I/O is Host-owned. Repository tests inject write/flush/rename failures and process interruption; tests prove the original file or a verified recoverable copy remains.
- Do not prune the only backup needed to reverse an incomplete migration. Retention cleanup runs only after a newer verified recovery point exists.

## 10. DPAPI-to-Credential Manager migration

Credential Manager and Settings JSON do not share an atomic transaction. Migration is an explicit recoverable saga:

1. Inventory every sensitive key and its exact legacy format/owner.
2. Read the original DPAPI value without modifying it.
3. Decrypt only under the current Windows user through a Host-owned `LegacySecretReader`. An unreadable value is preserved and marked `unreadable_for_this_user`; never replace it with empty text.
4. Write plaintext into the new Credential Manager target through `SecretStore::store` using a bounded, zeroized `SecretBytes` value.
5. Read the new credential back through `SecretStore::read` and compare the bytes in constant time, then immediately drop the verification lease.
6. Commit versioned migration metadata with an atomic revision-checked Settings write.
7. Only after the verified metadata commit may the old DPAPI field be retired.
8. Startup resumes any interrupted stage idempotently. A retry never overwrites a newer credential or loses the only recoverable copy.
9. Keep the legacy DPAPI reader until owner-machine migration, backup and restore are explicitly accepted. Remove it only in SEC-014.

Fault-inject every boundary: decrypt failure, vault write failure, read-back mismatch, Settings commit failure, process termination before/after each marker, duplicate retry, rollback and two credentials with different outcomes.

## 11. Backup and restore of credentials

Secret export is separate from ordinary Settings export and requires explicit user action:

- Versioned authenticated file format.
- Argon2id-derived key with documented, versioned parameters and AES-256-GCM authentication.
- Strict file/entry/size limits, stable provider IDs and all-or-nothing import.
- Import stages the complete set, validates identities, re-protects into the active vault, reads back/verifies each item and commits metadata only after every item succeeds.
- Plaintext, passphrase and derived-key buffers are zeroized. No passphrase is persisted or logged. A wrong passphrase or corrupt file changes nothing.

## 12. Security boundary and threat model

Protected: accidental disclosure through Settings reads, IPC responses, events, logs, traces, error messages, support bundles, export/import, diagnostics, child-process environments and WebView readback; unauthorized secret mutation; malformed IDs/values; partial migrations; corrupt persistence; cross-character leakage; network redirect/egress bypass.

Not protected: malware or a debugger already executing with the same Windows user's privileges can generally access that user's Credential Manager entries or process memory. Physical access to an unlocked session is also out of scope. Do not claim the OS vault prevents same-user malware.

Least privilege is enforced at the Core boundary. The WebView never receives a read-secret operation. The Settings editor may submit a new secret, but can only receive state/presence and safe errors back.

## 13. Required verification

### Contract and unit tests
- Settings schema validity, every supported migration, future-version rejection, no-op writes, batch atomicity, ETag compare-and-swap, monotonic generation across restart, and typed error mapping.
- Same SecretStore contract suite against memory fake and real Windows Credential Manager.
- SecretLease zeroization/lifetime, non-Clone behavior, redacted Debug, no double lookup and no ambient environment fallback.
- Provider validation state distinct from local vault availability.
- Credential Manager size/encoding boundary tests in bytes across Rust, IPC and UI.

### Concurrency and performance
- Parallel read benchmark while a writer performs persistence; reads must continue from the last committed immutable snapshot.
- Concurrent writes prove serialized generation order, no lost update, one generation per logical commit, no duplicate event, restart continuity, no generation regression on import and fail-closed stale ETag.
- Benchmark Settings reads, provider vault lookup, set, set_many, file commit/flush, backup/recovery and end-to-end UI update with p50/p95/p99.
- Verify no-op updates produce zero writes/events; backups remain inside the configured retention limit after a large mutation campaign.
- Measure on the target Windows machine before claiming latency budgets or absence of bottlenecks.

### Security and integration
- Canary scans across Settings, IPC, logs, events, diagnostics, crash records, provider request errors, exports and support bundles.
- Provider connection test uses the same guarded network transport; blocked destinations and redirects cannot bypass normal provider policy.
- Migration fault injection and restart/recovery against a disposable copy of real-format Settings data.
- Kira/Ren/Mika scope tests; no data deletion or destructive migration without a tested backup/restore path.
- Rust fmt/check/test/clippy, Host integration, UI typecheck/contracts/build, and Windows-only real vault migration smoke. No GitHub Actions unless the owner explicitly requests them.

## 14. Explicit non-goals

- No Python Settings/Secrets, PyO3 bridge or parallel implementation.
- No second Settings service, Settings database rewrite, microservice or independent event bus.
- No additional cache with its own truth, unbounded worker queue or per-setting background task.
- No Tauri Stronghold adoption without a concrete requirement and comparative review.
- No automatic cloud sync or credential replication across Windows accounts/devices.
- No DPAPI/legacy deletion before verified migration and owner acceptance.
- No performance optimization without measurement.

## 15. Ordered implementation dependencies

The canonical queue is in `PROJECT_TRACKER.md`. The current dependency intent is:

1. Inventory all settings/secret fields and ownership (SEC-015).
2. Move concrete repository/vault/runtime composition into Host and inject ports (SEC-016).
3. Establish bounded, read-optimized concurrency and typed secret lifetime (SEC-021/022).
4. Harden validation and recovery policy (SEC-005/009/024).
5. Implement the Windows Credential Manager adapter behind SecretStore (SEC-003).
6. Implement crash-safe DPAPI migration and provider lifecycle reconciliation (SEC-017/004/012/020).
7. Wire authorized settings maintenance and passphrase backup/import (SEC-010/008).
8. Integrate safe connection testing through the normal guarded provider transport (SEC-023/002).
9. Complete WebView isolation, provider status UI, revision/cache consistency and cross-character/concurrency tests (SEC-007/011/018/019).
10. Complete canaries/Diagnostics redaction and retire DPAPI only after owner-machine acceptance (SEC-013/006/014).

A later task cannot bypass a coding prerequisite. Independent tests may be authored early but cannot be used to mark implementation complete.

## 16. Settings/Secrets 10/10 exit gate

This subsystem can be scored 10/10 only when every SEC task is verified; concrete adapters respect inward dependencies; readers are not serialized behind storage writes; no unbounded backup growth or avoidable no-op write remains; credential bytes have a bounded, zeroized lifetime; there is one credential source and one provider metadata owner; connection checks cannot bypass network policy; migrations and restore survive fault injection; Kira/Ren/Mika remain isolated; canary scans find no leakage; target-Windows vault evidence and performance distributions are recorded; no unresolved critical/high issue remains; and an independent reviewer signs off.

A source-only audit, documentation change, compile pass or average benchmark is not sufficient. No architecture is honestly "bug-free" by declaration: the 10/10 result is earned by invariants, adversarial tests, measured performance and review evidence.


---

# Source: `docs/SETTINGS_SECRETS_INVENTORY_2026-12-14.md`

# SEC-015 — Settings/Secrets inventory (source-backed, updated 2026-12-14)

Scope: `rust/kira_app/settings_schema_v12.json`, `rust/kira_app/src/settings.rs`, Host provider/voice/MCP adapters, `ui/packages/settings/src/index.tsx`, `ui/packages/settings/src/domain-panels.tsx`, and the MCP configuration/runtime modules. This is a static source review; Windows DPAPI, Rust tests, UI tests and production provider calls have not been executed in this pass.

## 1. Secret-bearing settings

| Key | Scope | Durable owner / format | Writers | Production readers / status |
|---|---|---|---|---|
| `tavily_api_key` | global | `settings.json`, DPAPI-protected | Settings secret operation remains available for compatibility | No production consumer is connected. The Settings UI now marks this field unsupported and does not render an input until a Tavily adapter exists. |
| `providers.groq.api_key`, `providers.cloudflare.api_key`, `providers.mistral.api_key`, `providers.openrouter.api_key` | global | DPAPI-protected Settings secret | `settings.set_secret` with `provider_api_key` and provider id | Host `SecretLookup` resolves on demand; `ProviderKey` returns a redacted, zeroizing `SecretString` to OpenAI-compatible/Anthropic provider adapters. |
| `providers.<custom-id>.api_key` | global | DPAPI-protected Settings secret; provider metadata/routes are separate | Same provider secret operation | Same Host lookup path. Removing a custom provider retires its credential and routes. |
| `providers.google.api_key` | global | DPAPI-protected Settings secret | Same provider secret operation | `GoogleKey` reads the protected secret first and retains the documented `GEMINI_API_KEY` environment fallback. Both paths resolve through the same key/status function. |
| Gemini Live key | derived, ephemeral | Resolved from `providers.<gemini_live_provider>.api_key` | No separate writer | Host constructs a temporary String inside `GeminiLiveConfig`; its Drop clears the owned buffer. The Host transfers it into the Live bridge, whose worker and endpoint/error-redaction buffers use zeroizing owners. Third-party networking internals may still create transient copies. |

The Settings service never exposes a secret through generic `get`, export, metadata or events. Provider-only reads remain behind `with_secret_for_provider`. Decrypted Settings bytes are held by `SecretMaterial`, which overwrites its buffer on drop.

## 2. Secret-adjacent configuration

- MCP `env` maps a child-process environment key to the **name** of a variable in Kira's process environment. `headers_env` and `token_env` also accept names only. The parser validates these names and rejects literal values; Host resolves them at runtime and fails closed if a required source variable is absent.
- MCP status is surfaced as `no_servers`, `starting`, `connected`, `degraded` or `failed`; `available` remains a compatibility Boolean. UI text no longer describes an unconnected server as a missing Host implementation.
- `ollama_url`, provider base URLs and account identifiers are not credentials. `providers_user.json` stores route/provider metadata only; API keys remain in Settings.

## 3. Ownership and persistence

- Write path: `settings.set_secret` -> Host Settings adapter -> `SettingsService::set_secret` -> normalization -> DPAPI protection -> atomic Settings repository commit.
- Read path: Host `SecretLookup` and Gemini Live configuration use provider-only access. The generic `SettingsHandle::with` still holds its Mutex while the supplied operation runs; disk and DPAPI work can therefore block other Settings operations. This remains an open contention/latency item (BUG-009).
- Credential presence: `DpapiSecretStore::is_configured` now attempts actual decryption and checks for non-empty plaintext. `secret_state` continues to distinguish NotConfigured, Readable and Unreadable.
- Settings backups are verified before atomic replacement and the repository now retains at most 10 generations, pruning older files best-effort after a successful commit. Corrupt-document snapshots remain a separate recovery path.
- Legacy secret migration/re-protection remains in Settings recovery. No plaintext fallback is introduced by the DPAPI adapter.

## 4. UI and retry behavior

- Generic sensitive Settings fields are rendered by `SettingEditor` in `ui/packages/settings/src/index.tsx`. The secret draft is cleared immediately before the save attempt, on both success and failure; a separate Clear input action is available. The parent reports failures without logging the secret.
- Provider cards in `ui/packages/settings/src/domain-panels.tsx` save metadata and credentials in separate IPC calls. If metadata succeeds but credential storage fails, the UI reloads the provider metadata, explicitly reports partial success and retains the typed key in that Provider form for an intentional retry.
- Tavily's generic secret field is intentionally disabled in the current UI because there is no production consumer. The underlying legacy storage path is retained for compatibility; it should not be mistaken for an active Tavily integration.

## 5. Remaining review items

1. `tavily_api_key` has no production reader; keep the UI disabled until a real adapter and privacy policy are implemented.
2. `GEMINI_API_KEY` remains a backwards-compatible environment fallback. Decide separately whether to remove it; the current behavior and credential status are now consistent.
3. `SettingsHandle::with` still holds the global Settings mutex through disk and DPAPI work (BUG-009). A safe serialized worker/optimistic-commit design is still needed before changing this ownership model.
4. Zeroizing wrappers clear Kira-owned credential buffers. Transient copies inside HTTP/WebSocket libraries are outside the current wrapper's control and need separate investigation if stronger guarantees are required.
5. The backup retention policy and DPAPI decryptability changes require Windows runtime/fault-injection verification.

**Validation status:** Source and documentation were updated on `new-main`. No `cargo test`, `cargo check`, TypeScript build, UI test, DPAPI test or Windows runtime test was run in this pass. This inventory is therefore source-backed, not runtime-certified.


---

# Source: `docs/TAURI_HARDENING_KRP-035_HANDOFF_2026-12-10.md`

# KRP-035 slice 1: Tauri capability and CSP least privilege (Claude 3)

**Branch:** new-main · **Date:** 2026-12-10 · **Status:** [~] source authored, NOT built, NOT run.

## Changed files
- `ui-spike/src-tauri/build.rs`: app manifest declares `kira_host_dispatch` as the only app command, so a window needs the `allow-kira-host-dispatch` permission to call it (default Tauri behaviour lets any window call any app command).
- `ui-spike/src-tauri/capabilities/main-window.json` (new): window `main` gets only `allow-kira-host-dispatch`, `core:event:allow-listen`, `core:event:allow-unlisten`. No fs/shell/opener/dialog/clipboard/window permissions.
- `ui-spike/src-tauri/tauri.conf.json`: window label pinned to `main`; production CSP no longer contains the Vite dev-server origins, `asset:` image source or any remote origin (`connect-src` is `ipc:` and `http://ipc.localhost` only); added `object-src 'none'`, `base-uri 'none'`, `form-action 'none'`, `frame-src 'none'`, `frame-ancestors 'none'`, `font-src 'self' data:`; dev-server origins moved to a separate `devCsp`.

## Contracts and compatibility
- `main.rs` and the `kira_host_dispatch` / `kira-ipc-event` contract are unchanged. `withGlobalTauri` stays true because `ui-spike/src/bridge/tauri-compat.js` still uses `window.__TAURI__`; remove it when the typed Tauri API client replaces the facade (KRP-031).
- No data or schema impact. Rollback: revert this commit.

## Not verified (no Cargo/Node on this runner; no Actions run)
- `tauri_build::AppManifest::commands` + permission name `allow-kira-host-dispatch` follow the documented Tauri 2 pattern but were not compiled. If `cargo tauri build` rejects the permission, check `ui-spike/src-tauri/gen/schemas` for the generated name.
- `style-src 'unsafe-inline'` is kept for React inline styles; removing it needs a runtime check (KRP-053).
- `devCsp` uses `'unsafe-inline'` scripts for the Vite/React dev preamble; verify HMR on first dev run.
- Version note: `Cargo.toml` pins `tauri = =2.8.0` but `tauri-build = =2.13.0`. These look mismatched; confirm both exist and are compatible on the first build.

## Remaining for KRP-035
Navigation allowlist (`on_navigation`), `freezePrototype` (needs a runtime check), signed asset paths, verified update metadata, updater/rollback, secret isolation review, release plumbing.


---

# Source: `docs/PLATFORM_RUNTIME_DEPENDENCY_LIFECYCLE_MAP_2026-12-08.md`

# Kira Platform Rebuild — Runtime Dependency and Lifecycle Map

**Snapshot date:** 2026-12-08  
**Branch:** `new-main`  
**Source snapshot:** `b19760f7dc49fe1e2b73965adc3535c2c597105e` (application sources; subsequent commits during this task only changed the tracker)  
**Task:** KRP-002 — Map every production runtime dependency and lifecycle  
**Evidence type:** Static source inspection of launchers, bootstrap/composition code, module graph, controllers, bridge, persistence adapters, Rust manifests and existing architecture tests. No Windows process trace, device trace, runtime profiler or test suite was executed for this source-only task.

## 1. Executive result

The production application is currently a **Python process hosted by PySide6/Qt**. It has a reasonably explicit Python composition root and dependency-aware service modules, but the root itself lives under `kira/ui/bootstrap.py`, creates the Qt application, owns service assembly and injects those services into a Qt MainWindow. The React/WebShell is an optional presentation path hosted inside Qt WebEngine, not a separate production host. Its QWebChannel bridge is constructed from the already-composed Python service graph.

The repository already has several substantial Rust owners (Harness state transitions/RunStore, Memory, Emotion, Voice device/audio runtime, and KSE Supervisor). They are exposed to the Python product through PyO3 or native process IPC. They are **not yet one Rust application runtime**: no root Rust crate composes the product's Chat, Session, Provider, Settings, Character, Voice, Vision, Skills, MCP, News, Kode and UI capabilities. The Tauri scaffold is independent of the Rust workspace and does not link to any Kira application crate.

This map identifies the current owners and the target replacement boundaries. It is not a migration or proof of runtime behavior. The most important migration constraint is to preserve one owner per resource: do not accidentally create a second microphone, database writer, scheduler, RunStore, settings writer or service graph while replacing the host.

## 2. Production launch and startup call chain

```text
Windows shortcut / start_kira.vbs
  └─ start_kira.bat
      ├─ resolve persistent KIRA_DATA_DIR
      ├─ require .venv/Scripts/pythonw.exe
      └─ scripts/startup_guard.ps1
          ├─ launch guarded Python process
          ├─ wait for first Qt event-loop health acknowledgement
          └─ recover previous source revision on failed startup
              └─ kira.main.main()
                  └─ kira.ui.bootstrap.run_application()
                      ├─ install Python/thread/native crash hooks
                      ├─ create QApplication + splash + log capture
                      ├─ load settings and create DI/EventBus/ModuleManager
                      ├─ register and start application feature modules
                      ├─ create SessionManager + LazyToolAgent
                      ├─ create Qt MainWindow and optional NewsFeedService
                      ├─ inject services into initialize_main_window()
                      ├─ create UIBridgeRuntime from presentation context
                      ├─ install optional Qt WebEngine WebShell/QWebChannel
                      ├─ register health probes and shutdown hooks
                      └─ show window → Qt event loop → startup health signal
```

### 2.1 Launcher and install/update ownership

| Entry | Observed responsibility | Runtime consequence / target owner |
|---|---|---|
| `install.bat` | Selects a persistent data directory, requires Python 3.11/3.12, creates/reuses `.venv`, installs Python dependencies and generates dependency locks; Rust extension setup is part of the install flow | Current install is Python/venv-centric. Final Tauri installer must own runtime prerequisites and data migration; Python must not be required by installed product |
| `start_kira.bat` | Reads `%LOCALAPPDATA%\\ProjectKira\\install_path.txt`, sets model/cache paths, requires `.venv\\Scripts\\pythonw.exe`, invokes `scripts/startup_guard.ps1` | Python interpreter and repository worktree are mandatory for current launch |
| `scripts/startup_guard.ps1` | Starts the guarded process, waits for `KIRA_STARTUP_HEALTH_FILE`, observes crash/timeout and coordinates recovery through KSE/rollback helper | Guard is an external lifecycle owner; its handshake and recovery semantics must be reimplemented/retained for Tauri releases |
| `kira/main.py` | Thin entry point that imports `kira.ui.bootstrap.run_application` | The application entry point currently points directly to UI/Qt composition |
| `update_kira.bat` | Fetches `origin/new-main`, makes a verified pre-update backup, preserves local tracked edits, performs fast-forward update, and flags dependency/Rust rebuild work from changed paths | Update is coupled to Git worktree, Python installer and Rust extension rebuild paths |
| `rollback.bat` / `scripts/rollback_update.ps1` | Verify snapshot manifest/hashes and restore the pre-update source and selected state | Preserve data-safe, verifiable rollback; final updater must roll back a prior Tauri release, not the Qt app |

### 2.2 Bootstrap phases (source order)

1. Install Python/thread/native crash diagnostics before Qt/provider threads are started.
2. Construct/reuse `QApplication`, set app icon/font, create splash, install `ConsoleLogCapture`.
3. Import Chat event/session types, configuration, MainWindow, DI container, EventBus, feature registrations and ModuleManager.
4. Resolve data paths and the default `LocalChatTransferFileAdapter`; load settings from `config.load_settings()`.
5. Construct exactly one Python `DependencyContainer`, `EventBus`, `ChatEventPublisher` and `ModuleManager`; register feature modules and call `start_all()`.
6. Fail startup if a module in `REQUIRED_APPLICATION_MODULES` failed; optional failures are logged and startup continues.
7. Construct `SessionManager(ChatSession)`, `LazyToolAgent`, and `MainWindow`.
8. Start `NewsFeedService` separately (optional); create a lazy `VisionRuntimeProvider` that constructs Qt frame codec and Perception worker on first vision runtime request.
9. Call `initialize_main_window()` with the service graph and ports; the UI composition builds widgets/adapters and application factories, not the service graph itself.
10. Create `UIBridgeRuntime.from_application_context(window.presentation_context)`; install WebShell if selected and available.
11. Build health probes for ModuleManager, data directory, bridge, Voice and sessions; attach Supervisor health integration.
12. Store runtime objects on the window; connect `QApplication.aboutToQuit` handlers; show the window and finish splash.
13. On first Qt event-loop tick, write startup metrics, asynchronously collect health snapshot and signal the startup guard healthy.
14. Exit through `app.exec()`; clean shutdown nonce is signalled only on zero exit code when startup guard is active.

The startup timing logger records phase elapsed time and process memory samples. The source defines labels including Qt ready, application imports, settings loaded, modules registered/started, Harness ready, window composed, window shown and first event-loop tick.

## 3. Python composition root and service dependency graph

### 3.1 Composition boundaries

| Component | Current responsibility | Lifetime / notes |
|---|---|---|
| `kira.ui.bootstrap.run_application` | Actual desktop composition root: creates platform app, DI, EventBus, modules, MainWindow, bridge, health and shutdown wiring | One per desktop process; currently Qt-dependent |
| `DependencyContainer` | Singleton instances and lazy factories keyed by string | Process-local DI; no type-safe compile-time graph |
| `ModuleManager` | Module dependency ordering, start/activate/deactivate/stop/dispose, reverse-creation shutdown and lifecycle telemetry | One manager per bootstrap |
| `ServiceModule` / `_LazyServiceProxy` | Wrap each feature service and register it in DI; can defer actual service creation until first method call | Lazy proxy is a second layer beyond module registration; a module can be STARTED while its real service is not materialized |
| `MainWindow` | Qt host, event dispatch and lazy feature-controller registry | Presentation/native host, not intended to construct application services |
| `initialize_main_window` | Compose Qt widgets and callback adapters around injected application services | UI adapter boundary; architecture tests prohibit constructing application services here |
| `WindowPresentationContext` | Typed views/adapters/services/runtime state for controllers | Window-lifetime presentation graph; state is process-local |
| `UIBridgeRuntime` | One bridge dispatcher + event hub built from existing presentation services | WebShell transport lifetime; does not create another application service graph |
| `SelfHealthService` | Runtime health probes and health snapshots | Closed during application shutdown |

The architecture test `tests/test_composition_root_contract.py` enforces the separation between bootstrap and MainWindow composition, the injection of application dependencies, and the absence of service construction inside the UI composition module. This is a useful existing boundary to preserve while moving the root to Rust.

### 3.2 Registered application modules and declared dependencies

The exact declared graph in `kira/app/feature_modules.py` is:

| Module ID | Declared dependencies | Module classification |
|---|---|---|
| `memory` | — | Required, eager service module |
| `mood` | — | Required, eager service module |
| `characters` | — | Required, eager service module |
| `chat_history` | — | Required, eager service module |
| `conversation_lifecycle` | `chat_history` | Required, eager service module |
| `conversation_organization` | `chat_history` | Optional + lazy |
| `chat_search` | `chat_history` | Optional + lazy |
| `chat_transfer` | `chat_history` | Optional + lazy |
| `web_search` | — | Optional + lazy |
| `shared_skills` | — | Optional + lazy |
| `game_mode` | — | Required, eager service module |
| `desktop_capture` | — | Required + lazy |
| `desktop_context` | — | Required + lazy |
| `provider` | — | Required, eager service module |
| `coding_agent` | — | Optional + lazy |
| `runtime_settings` | `memory` | Required, eager service module |
| `vision` | `game_mode`, `desktop_capture` | Required + lazy |
| `chat_application` | `chat_history`, `conversation_lifecycle` | Required, eager service module |
| `session_application` | `chat_application` | Required, eager service module |
| `initiative_application` | `memory`, `mood` | Required, eager service module |
| `brain_application` | — | Optional + lazy |
| `reflection_application` | `brain_application` | Optional + lazy |
| `voice_application` | — | Required, eager factory module |
| `harness_runtime` | `provider`, `memory` | Required, eager lifecycle module |

There are 24 registered modules. Eight are optional (`conversation_organization`, `chat_search`, `chat_transfer`, `web_search`, `shared_skills`, `coding_agent`, `brain_application`, `reflection_application`). The three required but deferred modules are `desktop_capture`, `desktop_context` and `vision`. The remaining 13 are not marked lazy.

**Important lifecycle nuance:** `start_all()` starts every registered module. For a lazy `ServiceModule`, startup publishes a `_LazyServiceProxy` without constructing the concrete service. The manager can therefore report the module as STARTED while the implementation has not been constructed or exercised. `REQUIRED_APPLICATION_MODULES` is computed by excluding only the optional set, so the three deferred required services are required at registration/start state but their actual factory/device dependencies are not validated until use. Future readiness checks must distinguish *registered*, *module started*, *service materialized*, *resource acquired* and *capability ready*.

The dependency graph is incomplete by design: it captures declared feature-service edges, not every dynamic import, callback reference, Qt object parent, worker/process edge, database writer, model route or operating-system handle. Those are mapped in the following sections.

## 4. UI host, controller and bridge graph

### 4.1 Qt production host

`kira/ui/main_window.py` creates a `QMainWindow` and registers lazy controller factories for:

- `runtime`
- `chat`
- `attachments_vision`
- `game_audio`
- `attachments`
- `lifecycle`
- `provider_settings`
- `character_settings`
- `voice_settings`
- `session`

The `FeatureControllerRegistry` materializes each controller on first access and routes Qt events to designated owners: show/hide/change → lifecycle; resize → session; close → runtime; drag-enter/drop → attachments/vision. These controllers are a second lazy graph distinct from the application `ModuleManager`. The MainWindow also owns a 25-second `QTimer` for rotating the input placeholder when the composer is empty.

The actual widget composition is in `kira/ui/main_window_composition.py`; it creates tabs/pages, tray/companion, shortcut installation, motion manager, lazy speaker/game monitor, Qt timers and callback adapters. The application services are injected from bootstrap. This remains a broad Qt composition module and is a key migration boundary for KRP-061 slices and KRP-032/034 host responsibilities.

### 4.2 WebShell bridge

```text
React/Vite bundle (ui-spike)
  └─ Qt WebEngine local-file view (kira.ui.web_shell.WebShell)
      ├─ QWebChannel: window.kiraBridge.dispatch(JSON)
      │   └─ UIBridgeRuntime
      │       ├─ BridgeDispatcher + service handlers
      │       └─ BridgeEventHub ← ChatEventPublisher / Settings / Vision / Kode signals
      └─ KiraShellApi: navigation, page lifecycle, tray/window/companion,
         clipboard and notifications via Qt objects
```

- `UIBridgeRuntime.from_application_context` maps already-composed Chat, Session, Character, Mood, Memory, Provider, Voice, Vision, Game Mode, Skills, News, MCP, Settings, Kode, ToolAgent, diagnostics and session-manager objects into bridge handlers.
- It reuses the already-composed RuntimeController and VoiceApplicationService; the bridge does not intentionally open a second microphone or speaker.
- `WebShell` registers the QWebChannel bridge and shell API in the Qt WebEngine page; local bundle navigation is constrained to its bundle directory and remote content access is disabled.
- `kira/ui_bridge/transports.py` also contains an authenticated loopback WebSocket transport, but bootstrap explicitly does **not** start a socket/listener. This is a dormant/optional transport, not evidence that Tauri already communicates with Core.
- WebShell installation is selected by `ui_engine` setting or `KIRA_UI_ENGINE`; unknown values fall back to legacy. The legacy Qt UI remains the production fallback.
- `ui-spike/src-tauri/src/main.rs` only runs `tauri::Builder::default()`; it registers no Kira commands, state, events or composition root. Its Cargo package is separate from the `rust/` workspace and does not depend on any Kira crate.

### 4.3 UI and service lifecycle are not interchangeable

There are at least three separate registries/lifecycles in the current process:

1. Application modules and lazy service proxies (`ModuleManager`).
2. Qt feature controllers (`FeatureControllerRegistry`).
3. Web page route/lifecycle registry (`PageRegistry` in the WebShell).

They manage different objects. A page being active does not prove its service is materialized; a service module being STARTED does not prove an audio/capture resource is acquired; a Qt controller being materialized does not imply the corresponding Web route is active. The target should expose one Rust-owned capability/lifecycle state model and keep React route visibility as presentation state only.

## 5. Runtime workers, timers and device/resource owners

| Resource / activity | Current owner / construction path | Stop / lifecycle path | Migration constraint |
|---|---|---|---|
| Qt GUI event loop, splash, UI timers, tray and windows | `QApplication`, `MainWindow`, `main_window_composition.py`, feature controllers | Qt close/aboutToQuit, lifecycle controller and window teardown | Tauri owns native window/event-loop resources; Rust owns application shutdown policy |
| Placeholder timer | `MainWindow._init_input_hint_rotation`, 25-second `QTimer` | Qt object/window lifetime | Replace with React presentation state/effect; no Rust domain timer needed |
| UI animation/motion and music watcher timers | MotionManager and timers created during Qt composition | Controller/window shutdown paths | React owns visual animation; native timers only if OS/device lifecycle needs them |
| Voice local microphone / ASR | `VoiceApplicationService` + listener factory; Rust `kira-voice-runtime`/CPAL path selected through `RustVoiceBackend` and NativeLocalVoiceListener | Voice service/controller stop and device release; Rust runtime owns actual CPAL handles on native path | Exactly one mic/device owner. Do not let Tauri and Rust independently open the same device |
| TTS / speaker playback | Voice service + lazy speaker adapter; Rust TTS bridge/runtime and CPAL playback on native path | Voice stop/speaker stop, wait for playback completion before route/backend switch | One playback queue/device owner, explicit drain and cancellation |
| Gemini Live voice | RuntimeController + Gemini worker/WebSocket adapter, reusing Voice service/backend | Controller stop, worker completion and device-release checks | Rust owns session/device policy; network transport is an adapter; typed cancellation and close acknowledgement required |
| Vision frame/capture worker | Lazy `VisionRuntimeProvider` constructs `QtVisionFrameCodec`, `GeminiLiveTransportAdapter`, `PerceptionWorkerController` on demand | Controller closes capture/worker; parented to MainWindow; close-state and Game Mode predicates | Tauri capture APIs are adapters only; Rust owns consent, foreground identity, frame freshness, queue bounds and policy |
| Game Mode/audio listener | GameMode service plus Qt lazy monitor/controller | Explicit monitor/feature stop and Qt lifecycle | One capture/audio owner shared with Vision; no duplicate game listener |
| Harness foreground Run | ToolAgent / Harness adapters construct per-turn `HarnessRuntime`; Rust `kira_harness_core` owns Run transitions and optional durable RunStore | Cancel/approval/resume; ToolAgent/RunStore shutdown path | Consolidate into one Rust application runtime; no second loop, scheduler or store |
| Harness background jobs | `BackgroundApplicationService` → `BackgroundQueue` → lazy runtime factory; ticked by initiative/timer owner | `stop_all`, queue cancel, active Run cancellation | One shared Rust Run admission/execution/cancellation authority |
| Harness worker process | `worker_main.py` is a protocol worker entry; broker starts it; it does not spawn children | Broker/process supervisor | Replace production Python worker with Rust/native isolated worker where required; preserve authenticated bounded protocol |
| Memory background workers | Rust Memory engine is wrapped by `MemoryServiceAdapter`; Python adapter tracks vector/backfill/warmup/query-embedding worker sets and queues | `stop()` waits up to 15 seconds for workers, drains native observation, checkpoints/backups each opened character DB | Rust becomes sole owner of scheduling, worker lifecycle and durable store; migration must preserve per-character stores |
| Emotion runtime | `RustEmotionRuntime` / `RustEmotionDirector` invoke PyO3 `kira_emotional_engine`; runtime opens/closes each character | Per-character Rust close/flush and UI lifecycle | Keep Rust as domain/persistence owner; remove Python facade only after Rust app contract replaces it |
| News feed | `NewsFeedService` constructed and started outside ModuleManager | Separate `aboutToQuit.connect(news_feed_service.stop)` | Move lifecycle into Rust application composition; include it in startup-failure cleanup |
| Health snapshot | Separate daemon thread `KiraInitialHealthCheck` after first event-loop tick | Best-effort; service closed on aboutToQuit | Rust health task needs cancellation/join/deadline and no untracked daemon lifetime |
| Initial startup guard acknowledgement | `QTimer.singleShot(0, record_interactive_startup)` after window show | Guard timeout/recovery if no acknowledgement | Tauri should acknowledge only after Rust recovery + WebView load + first interactive frame, not merely process creation |

The exact thread inventory is not exhaustive at source level: many worker classes are created dynamically from controllers or service adapters. Before any worker migration, use the task's listed owner paths to identify every constructor, parent, callback, queue and join/stop call in the concrete slice.

## 6. Persistence, configuration and external dependency owners

| Data / dependency | Current source of truth / path | Current writer or authority | Target |
|---|---|---|---|
| Persistent data root | `storage.default_data_dir(ROOT)`, override `KIRA_DATA_DIR`; Windows install path stored separately under LocalAppData | `kira/storage.py`, `kira/config.py` | Rust path policy + Tauri platform path adapter; preserve selected existing directory |
| Settings | `DATA_DIR/settings.json` | `config.load_settings/save_settings`, RuntimeSettingsApplicationService, settings UI adapters; secret protection via `secret_store` | Rust Settings domain/repository, typed versioned schema and secure secret port; React never writes file |
| Chat/conversations | `DATA_DIR/kira_memory.sqlite3` | `SqliteChatRepository`, schema/connection/recovery/snapshot/pending-queue collaborators | Rust Chat/Conversation repository; transactional migration and one writer |
| Long-term Memory | Native `kira_memory_engine`, per-character configuration/engine map; adapter is `MemoryServiceAdapter` | Rust Memory engine owns policy and durable memory; Python adapter currently owns worker scheduling and settings facade | Rust application owns complete lifecycle + store; preserve per-character identity and backup |
| Emotion / relationship state | Native `kira_emotional_engine`; Rust runtime opens each character using runtime-state and legacy mood paths | Rust owns transitions, learning and durable aggregate; Python adapter/director supplies platform facade and some lifecycle inputs | Rust application contract directly owns lifecycle; no Python runtime facade in final product |
| Harness Run state | `DATA_DIR/kira_harness_runs.db` through Rust `RunStore`; JSON `kira_harness_pending.json` fallback exists | Rust `kira_harness_core` owns transitions/RunStore when extension available; Python adapters still orchestrate runtime/model/tool loop | Rust one RunStore + one scheduler/admission/loop; remove JSON fallback only after verified migration |
| Skills | `DATA_DIR/skills` | SharedSkillsApplicationService + settings persistence | Rust shared capability catalogue/installer/authorization |
| Logs / crash evidence | `DATA_DIR/logs`, startup metrics, launcher log, native crash log | Python RuntimeLogWriter, ConsoleLogCapture and Rust telemetry sinks | Rust tracing/diagnostics with redaction and one ordered shutdown flush |
| Provider/model/network | Settings + ProviderApplicationService/route policy, provider runtime state and client adapters | Mostly Python application services and client adapters; secret store for credentials | Rust application policy/orchestration with isolated provider/network adapters |
| Voice models and binaries | Data/cache directories plus installed native host/extension artifacts | Install scripts, ASR manager, local voice setup and Rust host processes | Versioned Tauri installer/updater + Rust capability checks; no runtime Python |
| KSE Supervisor | Rust `kse-supervisor`, Windows service/pipe/sandbox/deployment modules; install/uninstall scripts | Independent trusted Supervisor boundary and external startup guard integration | Retain as the sole trusted recovery/activation authority; define typed Rust Core client contract |

**Do not conflate stores:** Chat history, Memory, Emotion, Harness Run state, Settings and logs have distinct schemas, retention, recovery and owners. KRP-015 must not merge them into one generic database. Rust Core may share validated IDs/clock/error contracts, but each bounded context retains its own repository and migration.

## 7. Rust workspace dependency and runtime inventory

The `rust/Cargo.toml` workspace currently has 13 members. The graph below reflects direct path dependencies visible in the manifests; it is not a complete crate-level API/import graph.

| Crate | Role observed in source/manifest | Direct internal dependency / bridge |
|---|---|---|
| `kira-core` | Shared IDs/validation/persistence primitives; optional SQLite feature | No internal dependency |
| `kira-harness-core` | Run state transition authority and durable RunStore; PyO3 feature optional | Standalone; no direct `kira-core` dependency in manifest |
| `kira-memory-engine` | Character-isolated durable Memory engine; PyO3 extension | `kira-core` with SQLite |
| `kira-emotional-engine` | Deterministic Emotion runtime, learning and persistence; PyO3 extension | `kira-core` with SQLite |
| `kira-voice-runtime` | Real-time audio/device contracts and bounded runtime (CPAL) | `kira-voice-text`, `kira-voice-asr-protocol` |
| `kira-voice-text` | Persian speech text/prosody/PCM helpers | Standalone |
| `kira-voice-asr-protocol` | Bounded JSON-line protocol for isolated ASR host | Standalone |
| `kira-voice-asr-host` | Process-isolated Sherpa-ONNX ASR executable | `kira-voice-asr-protocol` |
| `kira-voice-ezafe-host` | Process-isolated Persian ezafe classifier | Standalone executable dependency set |
| `kira-voice-asr-bridge` | Optional PyO3 bridge to native ASR runtime | `kira-voice-runtime` |
| `kira-voice-tts-bridge` | Optional PyO3 bridge to TTS scheduler/CPAL playback | `kira-voice-runtime` |
| `kira-voice-live-bridge` | Optional PyO3 bridge for Gemini Live PCM/WebSocket packets | `kira-voice-runtime` |
| `kse-supervisor` | Independent trusted supervisor, IPC, deployment, recovery, Windows service/sandbox | Standalone |

Findings:
- Most existing Rust crates use Rust 1.85; the separate Tauri scaffold declares Rust 1.77. This toolchain mismatch must be resolved before workspace/host consolidation.
- Memory, Emotion and Harness currently expose PyO3 extension surfaces; Voice has both native host/bridge processes and a Python-facing adapter path. These are integration seams, not a Rust app composition root.
- `kira-harness-core` does not yet depend on `kira-core` in its manifest, despite the intended shared Kernel direction. Audit before changing dependencies.
- Tauri's package is `kira-ui-platform-spike`, is outside `rust/`, has no Kira crate dependencies and registers no commands/events/state. Its bundle is inactive in the inspected config.
- Supervisor is intentionally a separate trust boundary; do not fold its privileged activation/recovery code into the ordinary UI command surface.

## 8. Network, provider and external-process boundaries

| Boundary | Current owner | Observed coupling |
|---|---|---|
| Model routing / failover | `ProviderApplicationService`, route policy, provider runtime state and client adapters | Chat and Harness obtain model calls through Python factories/callbacks |
| Ollama/local model | Python Ollama client/setup and provider adapter | Local process/network and model catalogue are not yet Rust application ports |
| Cloud model providers | Python provider adapters and secret/config access | Credential reads and retry/quota state are Python-owned |
| Web/research search | WebSearchApplicationService and ChatSearch | Called by Chat command/application handlers; optional lazy module |
| News/AIWU | NewsFeedService + NewsPostGenerator + provider router | Started outside ModuleManager; character profile used to create post prompts |
| MCP | Python MCP client/hub/registry/config | Integration lifecycle and dispatch are not yet consolidated into Rust authorization broker |
| Gemini Live | Python WebSocket/client adapter + Qt RuntimeController and Voice service; Rust bridge handles PCM packet support | One audio owner must be retained while moving session policy and lifecycle |
| Native ASR | Sherpa host executable + bounded JSON-line protocol | Separate process boundary; supervisor/process broker and cancellation must be explicit |
| Kode / tools | LazyToolAgent → ToolAgent, Harness broker/dispatcher/registry, optional worker processes | Python still coordinates model/action loop and OS tool access while Rust owns part of Run state and Supervisor trust |
| KSE | Rust Supervisor executable/service and authenticated local IPC | External trusted process; startup guard invokes rollback/recovery path |

Network calls, provider adapters and native worker processes must be treated as ports/adapters under the final Rust application owner. UI code must never own provider retry policy, secrets, process execution or device handles.

## 9. Lifecycle and ownership risks found

These are source-derived risks or migration constraints, not claims that a production failure was reproduced.

### R1 — Composition root is in the UI/platform layer

`kira.main` delegates directly to `kira.ui.bootstrap`, and the bootstrap imports Qt before building application services. This reverses the intended target architecture. KRP-013 should establish a Rust composition root independent of any UI; Tauri should attach to it rather than become a second service constructor.

### R2 — "Started" does not necessarily mean ready

Lazy ServiceModule registration can publish a proxy and mark it started without creating the service. In addition, VisionRuntimeProvider and Qt feature controllers defer their own construction. Health/readiness must expose distinct lifecycle states and actual resource readiness.

### R3 — Multiple independent lazy registries complicate teardown

Application ModuleManager, Qt FeatureControllerRegistry and Web PageRegistry have separate membership, activation and lifecycle. During migration, replace these with Rust capability/service lifecycle contracts; do not port all three registries as separate runtime managers.

### R4 — Harness shutdown callback ordering appears unsafe

Bootstrap connects `module_manager.shutdown` to `aboutToQuit` before connecting the later `_shutdown_harness` callback. ModuleManager shutdown disposes/unregisters the `harness_runtime_module` service. The later callback then attempts `container.resolve("harness_runtime_module")` and catches every exception silently. Given Qt's ordered direct signal delivery, the explicit `HarnessRuntimeModule.shutdown()` path appears unreachable in this connection order. Verify with a focused lifecycle test before changing it; ensure active Runs are drained/cancelled before RunStore closes.

### R5 — Mood service appears to have a second instance

The module graph creates/injects `mood_service` from the container, while after composition bootstrap separately constructs another `MoodStateService()` and only that second instance is connected to `aboutToQuit` for shutdown. Confirm whether the module instance has its own lifecycle/dispose behavior; avoid two independent mood owners or shutdown of the wrong instance.

### R6 — Startup exception cleanup omits separately started News service

NewsFeedService is started before the later Vision/UI/bridge/health composition steps. The enclosing startup exception path shuts down ModuleManager, closes EventBus, restores log capture and closes splash, but does not stop `news_feed_service` if a later step fails. Add failure-injection coverage and a single rollback stack in the future composition root.

### R7 — Some workers are daemon/best-effort rather than joined under one shutdown deadline

The initial health snapshot uses a daemon thread. Memory has an explicit 15-second drain and checkpoint contract; voice and vision have device-release checks; Qt timers/workers have controller/window lifetimes. The final Rust lifecycle needs a single deadline/cancellation tree, ordered drain, error aggregation and bounded shutdown—not scattered best-effort callbacks.

### R8 — Python and Rust both appear in critical domain paths

Memory/Emotion/Harness/Voice have Rust cores, but Python adapters still schedule workers, compose model/action turns, supply callbacks, choose runtime routes or manage platform lifecycle. The target must migrate the whole use case and its lifecycle, not merely call the existing extension from a new UI.

### R9 — Tauri toolchain and crate graph are not aligned

The Tauri scaffold uses Rust 1.77 and is a separate Cargo package, while the application Rust workspace declares 1.85. It cannot yet serve as a host for the existing Kira Rust domains without deliberate workspace/toolchain integration.

### R10 — Persistent state has multiple owners and backup semantics

Chat uses SQLite with schema migration/recovery/snapshots/pending queue; Memory and Emotion have native per-character persistence and backup behavior; Harness has a Rust RunStore plus a JSON fallback; Settings uses versioned JSON and protected secrets. Migrations must be context-specific, idempotent and rollback-tested. Do not replace them with a generic store or two active writers.

## 10. Migration dependency order and task implications

1. **KRP-003:** Freeze bounded contexts and ownership based on this graph; resolve the lifecycle risks above as architecture decisions or explicit follow-up tests.
2. **KRP-004:** Define versioned Rust↔Tauri↔TypeScript commands/events/streams/errors/cancellation and character/session scope. The current QWebChannel JSON dispatcher is only a legacy transport reference.
3. **KRP-005:** Capture real local test baselines and owner-only Windows/device gates before implementation.
4. **KRP-010–013:** Audit crate dependency edges, introduce the small Kernel, define ports and implement one Rust composition root/lifecycle.
5. **KRP-014–029:** Move domain/service owners and their workers/stores into Rust in dependency order. Do not let Tauri or React create services.
6. **KRP-030–035:** Attach Tauri to the existing Rust root; move native OS/device operations to narrow Tauri/platform adapters; retire QWebChannel per migrated slice.
7. **KRP-040–053:** Consolidate React and make it a client of typed IPC only.
8. **KRP-060–069:** Remove residual shared Qt/Python host/runtime only after each feature slice has deleted its old implementation in the same migration commit.
9. **KRP-080–085:** Validate all data migrations, authorization, crash recovery, clean install/update and Windows/WebView2 behavior.

## 11. Verification performed and remaining gates

**Inspected (source):**
- Launch/install/update/rollback: `start_kira.bat`, `install.bat`, `update_kira.bat`, `rollback.bat`, `scripts/startup_guard.ps1`, `scripts/rollback_update.ps1`.
- Composition/lifecycle: `kira/main.py`, `kira/ui/bootstrap.py`, `kira/app/{dependency_container,feature_modules,module_manager,service_module,event_bus,runtime_state}.py`, `kira/ui/{main_window,main_window_composition,feature_controller_registry,window_presentation_context,web_shell}.py`.
- Services/resource owners: `kira/app/{chat_composition,session_composition,voice_composition,vision_runtime}.py`, `kira/ui_bridge/{runtime,transports}.py`, `kira/harness/{runtime,harness_runtime_module,store,worker_main}.py`, `kira/services/memory_service.py`, `kira/voice_backend/rust.py`, `kira/chat/sqlite_repository.py`, Emotion adapters and config/storage.
- Rust manifests: all 13 workspace member manifests, plus `ui-spike/src-tauri/Cargo.toml`, entry point and Tauri config.
- Existing architecture/regression tests: `tests/test_composition_root_contract.py`, `tests/test_harness_runtime.py`, `tests/test_runtime_state.py`, `tests/test_runtime_settings_application.py`.

**Not run:** Python unit tests, Rust cargo tests/check/clippy, frontend install/build/typecheck, Windows launch, Qt/WebView2/Tauri runtime, microphone/speaker, screen capture, tray/overlay, clean install/update/rollback, process/thread inspection or performance measurements. No source code or runtime dependency was modified in this task.

**Source verification limitation:** GitHub source inspection can establish declarations, wiring and call sites; it cannot prove actual process/thread ordering, hardware exclusivity, runtime readiness, shutdown timing or installed-package contents. Those remain explicit test/acceptance gates.

## 12. KRP-002 completion boundary

This document provides the source-backed runtime dependency/lifecycle map and identifies the composition roots, declared dependency graph, transport boundaries, key resource owners, stores, launch/update paths and source-level lifecycle risks. It does not claim that runtime traces or behavior-level tests have passed.

Next task after KRP-002: **KRP-003 — Freeze the target architecture and ADR**, using the ownership/risk findings here and the target architecture document. KRP-005 must separately establish executable test baselines before implementation work.
