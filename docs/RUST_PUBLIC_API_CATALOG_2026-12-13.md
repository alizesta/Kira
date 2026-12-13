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
