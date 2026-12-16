# Rust Migration Archive — Core, Boundaries and Runtime Foundations

> Consolidated KRP-010 through KRP-016 preflight and implementation records. These are dated design/implementation handoffs, not proof of current runtime acceptance.


---

# Source: `rust/docs/RUST_WORKSPACE_AUDIT_KRP-010_2026-12-08.md`

# Rust Workspace Audit — KRP-010

**Date:** 2026-12-08  
**Branch:** `new-main`  
**Inspected source HEAD:** `6cf77f1f675a7b3d09f1d93ae1f121c45e584465`  
**Scope:** source-only audit of all 13 Cargo workspace members, their manifests, exposed crate surfaces, and direct path-dependency edges.  
**Execution:** no Cargo command, build, test, Clippy, Python import, or GitHub Actions run. KRP-005 executable regression baseline remains blocked. No dependency or Rust source changes are authorized by this audit.

## Executive findings

1. The workspace contains 13 members and uses Cargo resolver 2. The inspected path-dependency graph is acyclic.
2. There is no top-level application/runtime composition crate in the workspace. `kira-core` is a shared domain-neutral foundation, not the application Kernel or composition root.
3. Emotion and Memory are separate domains and both depend on `kira-core`; neither imports the other's domain crate.
4. The voice stack is layered: pure text and ASR protocol contracts feed the voice runtime; Python bridges depend on the runtime; the isolated ASR worker depends on its protocol crate.
5. `kira_harness_core` and `kse-supervisor` are intentionally independent of the domain and voice crates. The supervisor must remain an independent trusted recovery boundary.
6. No safe crate merge or primitive extraction was proven by manifest/public-surface inspection alone. No crates or dependencies were consolidated. This is a deliberate no-op, not an assertion that all duplication has been eliminated.

## Workspace inventory

All 13 members declared in `rust/Cargo.toml` were inspected.

| Workspace member | Package | Primary public responsibility | Direct internal path dependencies |
|---|---|---|---|
| `kira-core` | `kira-core` | Character identity, shared errors/time/policy, cross-domain DTOs, optional SQLite primitives, telemetry | — |
| `emotional_engine` | `kira-emotional-engine` | Character-scoped emotional state, event processing, learning, introspection, persistence, PyO3 API | `kira-core` |
| `memory_engine` | `kira-memory-engine` | Character-scoped long-term memory, ingestion, retrieval, lifecycle, persistence, Python API | `kira-core` |
| `kira_harness_core` | `kira-harness-core` | Harness Run state transitions, path policy, optional durable store, optional PyO3 | — |
| `kira_voice_text` | `kira-voice-text` | Deterministic Persian text, prosody, sentence splitting and PCM helpers | — |
| `kira_voice_asr_protocol` | `kira-voice-asr-protocol` | Typed JSON-lines contract for isolated ASR host | — |
| `kira_voice_runtime` | `kira-voice-runtime` | Audio contracts, bounded buffers, device/runtime lifecycle, routing, VAD, TTS scheduling | `kira_voice_text`, `kira_voice_asr_protocol` |
| `kira_voice_asr_host` | `kira-voice-asr-host` | Process-isolated Sherpa ONNX ASR worker | `kira_voice_asr_protocol` |
| `kira_voice_ezafe_host` | `kira-voice-ezafe-host` | Process-isolated Persian ezafe classifier worker | — |
| `kira_voice_asr_bridge` | `kira-voice-asr-bridge` | Optional PyO3 ASR adapter | `kira_voice_runtime` |
| `kira_voice_tts_bridge` | `kira-voice-tts-bridge` | Optional PyO3 TTS/runtime adapter | `kira_voice_runtime` |
| `kira_voice_live_bridge` | `kira-voice-live-bridge` | Optional PyO3 Gemini Live audio transport adapter | `kira_voice_runtime` |
| `kse-supervisor` | `kse-supervisor` | Independent recovery, authenticated IPC, deployment and Windows service boundary | — |

The workspace has no `[package]` root or application binary target. The workspace root only declares members and resolver version.

## Direct path-dependency graph

The inspected internal graph is:

```text
kira-core
  ├── kira-emotional-engine
  └── kira-memory-engine

kira-voice-text ───────────────┐
                              ├── kira-voice-runtime
kira-voice-asr-protocol ──────┘       ├── kira-voice-asr-bridge
                                      ├── kira-voice-tts-bridge
                                      └── kira-voice-live-bridge

kira-voice-asr-protocol ─────────────── kira-voice-asr-host

kira-harness-core       (independent)
kira-voice-ezafe-host   (independent)
kse-supervisor          (independent)
```

No reverse edge from a shared crate into a domain, bridge, host, UI, or supervisor crate was found in the inspected manifests. This supports an acyclic crate graph at the direct path-dependency level. It does not replace Cargo's resolved dependency graph or a compiler check.

## Dependency and boundary observations

### Shared core and persistence

- Both domain crates enable `kira-core/sqlite` and also declare `rusqlite` directly.
- The lockfile resolves `rusqlite` to 0.32.1 and `serde` to 1.0.229 in this snapshot.
- The direct SQLite dependencies are not removed: the manifest evidence does not establish that domain-owned SQL queries, migrations, transaction boundaries, or connection ownership can be moved into `kira-core` without changing domain ownership.
- `kira-core` exposes shared identity, policy version, timestamp validation, cross-domain DTOs, telemetry and feature-gated SQLite APIs. Its own architecture notes explicitly say it is not yet the complete application Kernel.

### Voice stack

- `kira-voice-runtime` is the shared audio runtime and depends on the text and ASR protocol crates, not on the Python bridges or isolated ASR host.
- The three Python bridge crates depend on the voice runtime; PyO3 is feature-gated for the bridge crates except the existing domain extension crates where it is directly declared.
- The ASR host depends on the protocol crate, keeping its process boundary independent from the device runtime.
- The ezafe host is a separate binary with its own inference dependencies and no internal path dependency.
- The manifest graph supports the intended layering. Device ownership, thread behavior, FFI safety and actual process isolation still require executable verification.

### Harness and supervisor

- `kira_harness_core` has optional SQLite and PyO3 features but no path dependency on `kira-core`. Its current public API is standalone and owns Run status transitions and policy primitives.
- `kse-supervisor` has no internal path dependency. Its Windows-specific APIs are target-gated. Preserve this isolation; do not make recovery depend on the application runtime it must recover.
- Neither crate is merged into `kira-core`: their lifecycle/security responsibilities differ from domain-neutral shared primitives.

### Resolved external versions

The checked-in `Cargo.lock` resolves the following relevant packages in the inspected snapshot:

| Package | Locked version(s) |
|---|---|
| PyO3 | 0.30.1 |
| rusqlite | 0.32.1 |
| serde | 1.0.229 |
| Tokio | 1.54.1 |
| CPAL | 0.16.0 |
| sherpa-onnx | 2.0.3 |
| ort | 2.0.0-rc.10 |
| tokenizers | 0.21.4 |
| windows-sys | 0.45.0, 0.52.0, 0.61.2 |

Multiple locked `windows-sys` versions are present transitively. The workspace manifests do not establish that these can be unified safely; identify the dependency paths and MSRV/API constraints before attempting an upgrade or override. The lockfile is retained unchanged.

## Dependency rules for subsequent tasks

1. `kira-core` may contain only domain-neutral primitives and versioned cross-domain contracts. It must not import Emotion, Memory, Harness, Voice, Tauri, UI, provider, or supervisor implementations.
2. Emotion and Memory may depend on `kira-core`; they must not depend on one another. Cross-domain communication remains DTO/event based.
3. Voice text and protocol crates remain leaf-level contracts/helpers. The voice runtime may depend on those contracts but must not depend on Python bridge crates or process hosts.
4. Python bridge crates adapt stable runtime APIs; they must not become owners of device scheduling or duplicate runtime state.
5. Isolated worker binaries depend on their narrow protocol contracts, not on the application composition root.
6. `kse-supervisor` remains independent and fail-closed. Do not introduce a dependency on the main application/runtime.
7. Harness Run ownership remains in `kira_harness_core` during migration. Do not create a second scheduler or transition authority.
8. Add a path dependency only when the dependency direction follows ownership and does not create a reverse edge. Prefer a DTO/port at a boundary over importing another domain.
9. Do not unify external dependency versions or move SQL/FFI primitives based only on matching crate names. Require call-site, feature, platform, MSRV and ownership evidence.
10. The eventual application composition root should depend inward on domain/application ports and outward adapters; domain crates must not depend on Tauri or concrete UI/runtime adapters.

## Decisions and follow-up

| Finding | Decision |
|---|---|
| Direct path graph is acyclic | Retain current direction; verify with `cargo metadata` after baseline gates are available |
| No application composition root in workspace | Track as KRP-013; do not create it as part of this audit |
| `kira-core` is not the complete Kernel | Define the minimal shared Kernel contract separately in KRP-011 |
| Emotion and Memory both use shared core plus direct SQLite | Retain until SQL call-site and transaction ownership audit proves safe extraction |
| Multiple transitive `windows-sys` versions | Investigate only if build/size/MSRV evidence justifies it |
| No safe crate merge proven | No crate consolidation performed |

## Verification status

- [x] All 13 workspace member manifests inspected.
- [x] Workspace membership and resolver declaration inspected.
- [x] Public crate entry-point surfaces inspected.
- [x] Direct internal path-dependency edges recorded.
- [x] Relevant locked dependency versions recorded.
- [x] Dependency-direction rules and follow-up ownership recorded.
- [ ] `cargo metadata --locked --format-version 1` — not run.
- [ ] `cargo tree --workspace` — not run.
- [ ] `cargo check --workspace --locked` — not run.
- [ ] `cargo test --workspace --locked` — not run.
- [ ] `cargo clippy --workspace --all-targets --locked` — not run.

**KRP-010 source-audit deliverable is complete.** Runtime/build verification and any source/dependency consolidation remain gated by KRP-005's owner-run executable baseline. No code, manifest, lockfile, generated artifact, or runtime behavior was changed.


---

# Source: `rust/docs/KERNEL_CONTRACT_GAP_ANALYSIS_KRP-011_2026-12-08.md`

# Kernel Contract Gap Analysis — KRP-011

**Date:** 2026-12-08  
**Branch:** `new-main`  
**Scope:** source-only review of the existing `kira-core` public contract against KRP-011.  
**Execution:** no build, tests, Cargo metadata, Clippy, Python import or GitHub Actions run. KRP-005 remains blocked; this document does not authorize implementation changes before the owner-run baseline.

## Current implementation

| KRP-011 concern | Existing implementation | Gap against the requested Kernel contract |
|---|---|---|
| Validated IDs | `CharacterId` validates 1–80 safe ASCII characters and validates on Serde deserialization | No shared generic `EntityId`, `RequestId`, `SessionId`, `RunId` or `CorrelationId` types. Keep domain-specific IDs distinct where their validation rules differ. |
| Clock/deadline | `validate_unix_timestamp(i64)` and `validate_finite_timestamp(f64)` reject negative/non-finite seconds | No injected `Clock` port, monotonic deadline abstraction, timeout budget, or cancellation/deadline propagation contract. Wall-clock timestamps and monotonic elapsed time are not interchangeable. |
| Typed errors | `CoreError` covers invalid character IDs, timestamps, contracts and feature-gated SQLite/recovery errors | It mixes neutral validation errors with storage-specific variants and does not provide stable error codes, retryability, safe public messages, or domain/adapter translation policy. Avoid moving domain errors into the Kernel. |
| Contract versions | `PolicyVersion` and `CROSS_DOMAIN_CONTRACT_VERSION = 1` | No general protocol/contract version wrapper or compatibility negotiation. Do not replace domain schema versions with one global version. |
| Essential events | `telemetry::RuntimeEvent` provides string-valued diagnostic events through a bounded best-effort queue | This is telemetry, not a typed application/domain event contract. There is no minimal event envelope with stable event ID, event type/version, timestamp, correlation and optional character scope. |
| Safe primitives | Character ID validation, timestamp validation, bounded telemetry and shared DTO validation exist | No shared cancellation token, deadline helper, redaction-safe error representation or general bounded-value helpers are exposed as a coherent Kernel contract. Add only primitives required by multiple domains. |

## Existing public surface

`kira-core/src/lib.rs` currently exports:

- `CharacterId` and `CoreError`
- `PolicyVersion`
- `validate_finite_timestamp` and `validate_unix_timestamp`
- cross-domain DTOs: `MessageAffect`, `EmotionProjection`, `MemoryCandidate`, `InitiativeContext`
- feature-gated SQLite module and telemetry module

The existing cross-domain DTOs validate their own schema version, identity scope, timestamps and bounded fields. Their ownership is appropriate for the Emotion/Memory/Initiative boundary; they should not be turned into general application event types.

## Recommended minimal Kernel contract

Implementation should remain small and domain-neutral. The following is the proposed boundary, not yet committed code:

1. **Identity:** retain `CharacterId` as a domain scope. Add narrowly scoped opaque IDs only when a concrete application boundary requires them; do not introduce a generic stringly typed ID that permits mixing request/session/run identifiers.
2. **Time:** define an injectable wall-clock interface for persisted UTC/Unix timestamps and a separate monotonic deadline/budget abstraction for in-process timeout measurement. Provide deterministic test clocks. Never serialize monotonic instants.
3. **Errors:** define a stable, serializable error envelope with a bounded code, safe message, retryability and optional correlation ID. Keep source errors private and translate them at adapter boundaries. SQLite, PyO3, Tauri and provider errors remain adapter/domain-owned.
4. **Versions:** keep independent version numbers for bridge protocol, persisted schemas, cross-domain DTOs and domain policy. A small version type may validate non-zero values, but must not collapse compatibility domains.
5. **Events:** define only an immutable envelope (event ID, event type, contract version, occurred-at timestamp, optional character/correlation scope, payload). Domain-specific event payloads remain in their owning crate. Telemetry remains separate and best-effort.
6. **Safe primitives:** add bounded string/collection validation or cancellation/deadline helpers only where at least two consumers need identical semantics. Avoid service locators, global mutable registries, business rules and storage orchestration in `kira-core`.

## Dependency constraints

- The Kernel must remain below Emotion, Memory, Harness, Voice, Tauri and UI.
- It must not depend on network clients, OS APIs, UI frameworks, Python/PyO3, concrete database drivers, or domain implementations.
- Adapter-specific errors must not leak into neutral contracts.
- Existing serialized DTOs and persisted schemas must remain byte/field compatible unless a separately approved migration changes them.
- No second clock, event bus, cancellation authority or service container may be introduced beside an existing application owner without a migration plan.

## Required implementation/acceptance after KRP-005

- Confirm the exact Rust MSRV and run the existing baseline before editing.
- Add contract-level unit and serialization tests for each new primitive.
- Verify deterministic time behavior without sleeps.
- Verify ID type separation at compile time and invalid deserialization at runtime.
- Verify event version rejection and bounded payload validation.
- Run `cargo fmt --check`, `cargo check --workspace --locked`, `cargo test --workspace --locked`, and `cargo clippy --workspace --all-targets --locked`.
- Inspect all consumers before changing public exports or serialized forms.

## Status

**KRP-011 is not complete.** This is a source gap analysis and proposed minimal boundary only. No code, manifest, dependency, lockfile, generated artifact, or runtime behavior was changed. Implementation is intentionally held until KRP-005's executable regression baseline is captured.


## Concrete implementation shape and cross-contract alignment

This section narrows the post-baseline implementation so KRP-011 does not create competing versions of contracts already frozen by KRP-004. These are implementation decisions to apply only after the executable KRP-005 baseline is captured; they are not source changes.

### Typed identity

Use distinct opaque newtypes rather than one interchangeable generic ID:

- `RequestId` — one request lifecycle; maps to IPC v1 `request_id`.
- `SessionId` — one live interaction session; maps to IPC v1 `session_id`.
- `RunId` — one durable Harness execution; owned by the Runtime/Harness boundary.
- `CorrelationId` — joins diagnostics/events across a broader operation when a request ID alone is insufficient.
- `EventId` — identifies one emitted event and supports deduplication.

Retain `CharacterId` unchanged. Do not silently narrow existing accepted values or serialized forms. Each constructor must apply the bounds of its owning contract (IPC session IDs currently allow up to 128 characters; the top-level request/event ID schema allows up to 256). IDs must remain non-interchangeable at compile time. Do not add a generic `EntityId` as a public escape hatch.

### Time and deadlines

Expose a small injected `Clock` port with two deliberately separate readings:

- wall-clock UTC/Unix time for persisted timestamps and event serialization;
- monotonic time for elapsed-time budgets and deadlines.

A monotonic instant/deadline is process-local and must never be serialized or persisted. Provide a deterministic test clock that advances explicitly; tests must not sleep. The real clock adapter belongs outside the Kernel. The existing Harness `Budget` currently consumes `std::time::Instant`; migrate it to the shared abstraction only after its consumers and pause/resume behavior are covered, rather than adding a second competing budget implementation.

### Stable safe errors

Add a serializable application-facing envelope separate from `CoreError`. Keep source/storage errors private to their owner and translate them at the application/adapter boundary. Match the frozen IPC v1 vocabulary exactly at serialization: `code`, safe `message`, `recoverable`, and optional redacted `details`. The Kernel representation may carry an optional typed `CorrelationId`, but that internal field must not leak onto the v1 wire envelope unless the canonical schema is explicitly versioned.

The mapping must preserve KRP-004's existing stable codes (`invalid_request`, `feature_unavailable`, `invalid_argument`, `internal_error`, `bridge_closed`); additional codes are additive and must have fixed semantics. Never serialize `CoreError::Sqlite`, filesystem errors, provider bodies, stack traces or Debug output. Existing `CoreError` may remain for local validation/SQLite compatibility during migration; do not make it the universal application error type.

### Typed event envelope

Define an immutable generic data envelope (typed payload, not arbitrary business logic) carrying:

- typed `event_id` and stable `event_type`;
- the payload's own non-zero contract version;
- wall-clock occurrence timestamp;
- optional character, session, request and correlation scope;
- the typed domain payload.

Map this to the existing IPC v1 envelope (`event_id`, `event_type`, ISO-8601 `timestamp`, optional `character_id`, `session_id`, `request_id`, `payload`) in the outer adapter. The shared envelope is not an event bus, queue, registry or subscription runtime. Keep `telemetry::RuntimeEvent` as best-effort diagnostics; do not conflate it with application/domain events.

### Files and compatibility boundaries

Expected first implementation surface, subject to the baseline and a fresh consumer audit:

- `rust/kira-core/src/identity.rs` or focused sibling modules for distinct ID newtypes;
- a new clock/deadline module alongside `time.rs`;
- a separate safe application error-envelope module (do not serialize `CoreError`);
- a typed event-envelope module that leaves event payload ownership in each domain;
- `lib.rs` exports plus focused serialization, invalid-input, deterministic-clock and type-separation tests.

Do not modify `kira/ui_bridge/ui-bridge-v1.schema.json`, generated Python/TypeScript files, persisted Emotion/Memory schemas, or domain DTO fields as part of this task unless a separate compatibility decision proves it necessary. The current IPC v1 `recoverable` field is authoritative for the wire mapping; do not introduce a parallel `retryable` spelling.

### Current dependency/gate status

The latest inspected `new-main` source confirms `kira-core` has only Serde as a required dependency (SQLite is optional), while `kira_harness_core` currently owns its own `Instant`-based `Budget` and no typed shared IDs. No additional dependency is justified by this contract. The KRP-005 baseline remains **BLOCKED**: this design addendum does not authorize implementation, and KRP-011 must not be marked complete until code, focused tests and the required Rust gates have actually run.


## Additional source finding — non-zero policy version invariant

A follow-up read of `rust/kira-core/src/policy.rs` found an invariant violation that must be included in the KRP-011 implementation:

- `PolicyVersion::new(0)` returns `None`, so the public constructor rejects zero.
- The type also derives `Deserialize` with `#[serde(transparent)]`. The derived deserializer constructs the tuple field directly and does not call `PolicyVersion::new`; consequently, serialized input containing `0` can create an invalid `PolicyVersion`.
- This contradicts the documented non-zero version invariant and can bypass validation at any deserialization boundary.

Required post-baseline correction:

1. Preserve the existing transparent numeric wire representation.
2. Replace the derived deserialization path with a validating implementation (or an equivalent representation that makes zero unrepresentable) and route deserialization through the same non-zero invariant as `new`.
3. Add a regression test proving that `0` is rejected while `1` and higher values deserialize and round-trip unchanged.
4. Audit deserialization consumers before changing the implementation; do not alter existing serialized values.

This is source-confirmed, not runtime-confirmed: no Rust compiler or Cargo executable is available in this session, so no test was run. It does not change the KRP-005 gate or authorize implementation before that baseline is captured.


## Follow-up compatibility review — 2026-12-08

The current `new-main` sources and frozen IPC v1 contract were re-read to validate the proposed implementation boundary:

- `CharacterId` already has a custom Serde `Deserialize` implementation that routes incoming strings through `CharacterId::new`. Preserve that validating pattern for any new scoped-ID types; do not replace it with a derived transparent deserializer.
- `PolicyVersion` remains the exception: `policy.rs` still derives `Deserialize` directly for its transparent `u32` field, so the zero-value bypass described above is still present in the current branch.
- The frozen IPC v1 schema's bridge error uses `code`, safe `message`, `recoverable` and optional `details`. The stable codes are documented in `docs/PLATFORM_IPC_CONTRACT_V1.md`: `invalid_request`, `feature_unavailable`, `invalid_argument`, `internal_error` and `bridge_closed`. Do not add a competing `retryable` field or expose internal correlation metadata on the v1 wire.
- The existing `kira_harness_core::Budget` uses monotonic `Instant` values supplied by its caller. `pause` subtracts only elapsed active time; `resume` starts a new active interval; while paused, `expired` measures no additional time. A shared clock/deadline abstraction must preserve this active-time pause/resume behavior and must not introduce a second budget implementation. Migration of this consumer remains a separate, post-baseline compatibility step.
- `kira-core` currently requires only Serde; SQLite is optional. The shared Kernel contract does not justify adding a time, UUID or error-handling dependency before proving a concrete requirement. Prefer caller-supplied IDs/clock sources and dependency-neutral value types at this layer.

These findings are source-reviewed only. No Cargo command, focused test, Python bridge test, schema generator or UI build was executed. KRP-005 remains the mandatory implementation gate.


### Serialization-test dependency note

The current workspace `Cargo.lock` already resolves `serde_json 1.0.154` transitively, but `rust/kira-core/Cargo.toml` does not declare it as a direct or dev dependency. The post-baseline serialization regression tests will need an explicit test dependency if they use JSON fixtures. Confirm the lockfile remains compatible before adding it; do not rely on a transitive dependency as a crate-level test API. No manifest or lockfile change was made during this source-only review.



## Follow-up wire-identity compatibility audit — 2026-12-08

The current canonical IPC v1 JSON Schema was re-read alongside the existing Kernel and Harness types. This narrows the identity implementation requirements:

- The shared envelope-level `$defs.id` permits 1–256 characters. The command payload schemas impose narrower bounds for several identifiers: `session_id` is commonly 1–128, while `conversation_id` and `turn_id` commonly allow 1–256. The Kernel should model these as distinct types with contract-specific constructors; a single generic ID validator using the broadest bound would accept values rejected by the owning IPC command.
- IPC `character_id` fields commonly allow 1–128 characters, but the existing Rust `CharacterId::new` contract allows only 1–80 safe ASCII characters. Preserve the Rust domain invariant. Do not widen CharacterId merely to match the transport's syntactic maximum; the adapter must reject values that do not satisfy the domain contract before dispatch.
- Existing cross-domain DTOs in `kira-core/src/contracts.rs` use `contract_version: u32` and plain string identifiers such as `message_id` and `candidate_id`. Their validation currently requires `CROSS_DOMAIN_CONTRACT_VERSION == 1`. These fields are already serialized contracts: KRP-011 should not silently replace their wire types or collapse their domain contract version into `PolicyVersion` or the IPC `protocol_version`.
- The generic Kernel event envelope may carry typed event/request/session/correlation identifiers internally, but its IPC adapter must preserve the exact v1 envelope fields and bounds. Domain payloads and existing cross-domain DTOs remain owned by their current domains.

### Implementation guardrails added by this audit

1. Keep the existing `CharacterId` representation and 1–80 validation unchanged.
2. Give each new opaque ID a specific maximum consistent with its owning contract; do not assume all IDs share the envelope-level 256-character bound.
3. Keep `CROSS_DOMAIN_CONTRACT_VERSION`, `PolicyVersion`, and IPC `protocol_version` semantically independent.
4. Avoid changing existing DTO fields in this task. Introduce typed IDs at new application boundaries first, then migrate legacy string fields only under a separately reviewed compatibility plan.
5. Add boundary tests for both accepted and rejected maximum lengths, plus tests proving distinct ID types cannot be interchanged at compile time.

This is source review only. No schema generator, Rust compiler, Cargo command, or test suite was executed. KRP-005 remains the mandatory implementation gate.


---

# Source: `rust/docs/DOMAIN_BOUNDARY_PREFLIGHT_KRP-012_2026-12-08.md`

# Application / Domain Boundary Preflight — KRP-012

**Date:** 2026-12-08  
**Branch:** `new-main`  
**Scope:** read-only source audit to prepare KRP-012's bounded-context, port, DTO, repository and error-translation design.  
**Status:** PREPARATORY ONLY — KRP-011 and the KRP-005 executable baseline are not complete. This report does not authorize implementation or claim KRP-012 is complete.  
**Execution:** no build, test, Cargo metadata, Clippy, Python import or GitHub Actions run.

## Executive findings

1. The repository has useful domain implementations, but their public APIs still expose concrete stores and transitional PyO3 adapters rather than a complete ports-and-adapters application boundary.
2. `kira-core` already contains a small, dependency-inward set of shared contracts: `CharacterId`, timestamp validation, `PolicyVersion`, and the four DTOs in `contracts.rs`. It must not become a universal repository or service container.
3. Emotion and Memory are correctly separate domains and communicate through immutable DTOs. Their data stores, event ledgers, policies and migrations remain independently owned.
4. Emotion's aggregate state is cohesive, but persistence is currently reached through concrete SQLite/sidecar functions and its public surface includes PyO3 integration. Memory exposes a concrete SQLite-backed `MemoryStore` and storage-heavy `MemoryError`.
5. Harness owns Run state transitions and a SQLite `RunStore`, but its public identifiers/statuses are strings and storage/business transition logic are in the same crate. It must remain the only Run authority.
6. No Rust application composition root is present in the workspace. The current production composition root remains Python's bootstrap / dependency container / module manager, as recorded in KRP-003.
7. Error translation is fragmented: `CoreError`, Emotion errors, `MemoryError`, Harness `StoreError`, and string-valued persistence failures have distinct policies. Some PyO3 adapters serialize their `Display` text directly into Python exceptions. A common safe application error mapping is not yet implemented.

## Source evidence reviewed

- `rust/Cargo.toml` and the workspace audit: 13 members, with `kira-core`, `emotional_engine`, `memory_engine`, `kira_harness_core`, voice crates and independent `kse-supervisor`.
- `rust/kira-core/src/lib.rs`, `identity.rs`, `policy.rs`, `time.rs`, `contracts.rs`, `telemetry.rs`.
- `rust/emotional_engine/src/lib.rs`, `identity.rs`, `events.rs`, `runtime.rs`, `runtime/character_state.rs`, `registry.rs`, `self_awareness.rs`, `journaled_store.rs`, `persistence.rs`, `python_bridge.rs`, `snapshot.rs`.
- `rust/memory_engine/src/lib.rs`, `error.rs`, `ids.rs`, `store.rs`, `store/types.rs`, `store/lifecycle.rs`, `ingest.rs`, `python.rs`, `python/helpers.rs`.
- `rust/kira_harness_core/src/lib.rs`, `store.rs`, `path_policy.rs`.
- `rust/CROSS_DOMAIN_CONTRACT.md`, `rust/ARCHITECTURE.md`, KRP-003 ADR, KRP-004 IPC contract and the active tracker.

This is source evidence only; it does not prove that the current APIs compile or run.

## Ownership map and present boundary

| Context | Authoritative domain data / invariants | Present implementation surface | Boundary gap / rule |
|---|---|---|---|
| Shared Kernel | Validated neutral IDs, time/deadline values, safe error metadata, cross-domain envelope metadata | `kira-core` | Keep domain behavior and storage contracts out. KRP-011 must land before dependent public types are introduced. |
| Emotion / Relationship | Character emotional state, relationship, learning, self-model, emotional-memory records, event ledger and aggregate snapshots | `kira-emotional-engine`; `CharacterState`, `CharacterRegistry`, `EmotionEvent`, checkpoint/journal persistence | Keep its aggregate and schema private to Emotion. Define an Emotion-owned persistence port; do not make Memory or Chat own its DB. |
| Long-term Memory | Facts, evidence, summaries, habits, voice samples, vector/search indexes, ingestion watermarks, retention and recovery | `kira-memory-engine`; concrete `MemoryStore` and `FactRecord`/draft types | Define Memory-owned application/repository ports around semantic operations, not a generic SQL/CRUD abstraction. Keep its DB and migrations private. |
| Harness / Run | Run admission/transitions, sequence checks, approval tickets, steps, leases, idempotency and interruption recovery | `kira-harness-core`; `Status`, `transition`, concrete SQLite `RunStore` | Keep one Run state/transition authority. Separate the Run repository contract from the SQLite adapter without duplicating transition policy or RunStore. |
| Chat / Conversation | Transcript messages, conversation metadata, history and stream lifecycle | Current application/Python integration; target Rust Chat context is not yet present | Chat owns transcript persistence. Do not move transcript rows into Memory or RunStore. Define Chat history ports in the Chat slice (KRP-018), not as generic Core storage. |
| Character / Session | Character profile and explicit session-to-character association | Emotion has `CharacterProfile`; IPC v1 carries character/session IDs; production session composition remains outside Rust | Character/session authority must become a dedicated application boundary; active tab is never authority. KRP-017 owns the production cutover. |
| Providers / capabilities | Provider route, quota, authorization, approval and side-effect execution policy | Current Python services; Harness has partial path and approval primitives | Domain use cases depend on typed capability/provider ports; concrete SDKs, network and OS stay in outer adapters. Later KRP-018/019 own behavior migration. |
| Trusted recovery | Independent activation/recovery and authenticated control-plane boundary | `kse-supervisor` | Preserve independence; no dependency from Supervisor to the application runtime or domain stores. |

## Existing contracts worth preserving

### Shared Core and cross-domain DTOs

`kira-core::contracts` defines `MessageAffect`, `EmotionProjection`, `MemoryCandidate` and `InitiativeContext`. They validate version, character scope, timestamps and bounded fields; the module imports no Emotion or Memory implementation. `CROSS_DOMAIN_CONTRACT.md` further specifies immutable ownership, idempotency keys and non-atomic cross-database delivery.

These DTOs are the correct pattern for cross-domain communication. Preserve their serialized fields and current schema version. Do not move complete Emotion or Memory records into `kira-core` and do not add domain-to-domain crate dependencies.

### Emotion

- `CharacterState` is the cohesive aggregate: it stages its private state changes and validates event scope/idempotency before commit.
- `EmotionEvent` is a typed domain event with typed payload variants, provenance, confidence and explicit occurrence time. Its envelope currently carries string IDs and floating-point time; adapt at the boundary after KRP-011 rather than breaking persisted snapshots.
- `CharacterRegistry` holds independent per-character state. The PyO3 facade also owns per-character runtime locks.
- `journaled_store.rs` implements checkpoint/journal persistence directly with SQLite and the shared SQLite helpers. `persistence.rs` retains sidecar compatibility behavior and returns string errors. Neither is currently expressed as an application-facing repository trait.
- Emotion's short-lived `EmotionalMemory` is internal to the Emotion aggregate; it is not the long-term Memory domain.

### Long-term Memory

- `MemoryStore` owns its writer connection, read connections, vector index and character/directory scope. SQL transactions, indexes, backups and recovery are implemented inside its store modules.
- Public exports expose the concrete store and storage record types. No repository trait is present in the reviewed public API.
- `MemoryError` combines domain validation/not-found conditions with SQLite, filesystem, JSON, regex, schema and recovery failures. `From<CoreError>` also translates storage-oriented Core variants into Memory variants.
- The PyO3 helper maps validation errors to `PyValueError` and other Memory errors to `MemoryEngineError`, using formatted error text. This is a transitional adapter, not the final Tauri-safe error envelope.

### Harness

- `Status` and `transition` own a meaningful Run state machine; illegal/stale transitions are rejected.
- `RunStore` owns SQLite tables for runs, steps, pending approvals, leases, idempotency and named documents. It recovers interrupted work without blindly replaying it.
- `RunRecord` stores `run_id`, character and status as strings. `StoreError` embeds formatted strings and SQLite errors are converted to a string.
- The Python extension is compiled into the same crate and translates store errors to `PyValueError`. The current budget uses `std::time::Instant`.
- Do not move Run-owned tables to Memory/Chat or create an additional scheduler/store during boundary work.

## Port and repository contract direction

The implementation should define ports at the boundary of the domain/application context that owns the behavior. `kira-core` must not contain a universal `Repository`, `Database`, `ProviderRegistry` or service-locator trait.

| Port / contract | Owner | Required semantic operations | Adapter direction |
|---|---|---|---|
| Emotion aggregate persistence | Emotion | Load a validated snapshot for one `CharacterId`; atomically save a versioned checkpoint and its journal/backup generation; expose typed recovery failure without leaking SQL | Existing SQLite/journal implementation becomes an adapter behind the Emotion-owned port; sidecar reader remains migration-only. |
| Long-term Memory storage | Memory | Character-scoped fact/evidence write, idempotent message ingestion, bounded retrieval, lifecycle/archive/forget, summary and index recovery | Existing `MemoryStore` supplies the first SQLite adapter. Keep transaction boundaries and vector-index invalidation inside the adapter/owner. |
| Run persistence | Harness | Create/read Run, compare-and-advance by expected sequence, save/consume approval tickets, steps, leases, idempotency results, list recoverable Runs and mark interrupted work | Existing `RunStore` becomes the first adapter. Transition authorization/state invariants remain in the Harness owner. |
| Chat history | Chat (KRP-018) | Load bounded history, append/update messages, mutate conversation metadata, archive/trash/restore, idempotent turn updates | Concrete chat database adapter; not Memory/RunStore. |
| Provider and capability execution | Application Runtime | Typed request/response, quotas, deadlines, cancellation, provenance, approval and idempotency | External SDK/process/OS adapters. These are service ports, not repositories. |

The first three are the immediate existing Rust domain persistence contracts. Chat and external service ports belong to their corresponding migration slices; do not pre-build a broad interface with unused methods.

### DTO rules

1. A DTO crossing domain boundaries belongs to `kira-core` only when it is small, stable, domain-neutral and consumed by at least two owners.
2. Domain commands, query results, aggregate snapshots, repository records and policy types remain in their owning crate.
3. Application use cases map domain-owned types to IPC v1 DTOs. Never serialize a SQLite row/model or pass an entire domain store object to Tauri.
4. Preserve current JSON/SQLite schemas and compatibility readers. Typed Rust IDs may be introduced at boundaries while adapters preserve their current string representation.
5. Every cross-domain request carries explicit `CharacterId` and any required `SessionId`/request/run scope. Validate agreement before calling a use case; never infer scope from UI selection.

## Error translation direction

Use a one-way translation chain:

`infrastructure error → owner repository error → domain/use-case error → Kernel safe application error → IPC v1 bridge error`

- SQLite, filesystem and serialization details stay inside the adapter. The repository error may retain a private source for diagnostics but must expose a stable semantic classification.
- Domain errors represent domain outcomes such as invalid state, scope mismatch, stale version, duplicate or not found. They must not be built from formatted SQL strings.
- The Kernel error envelope uses the KRP-004 v1 vocabulary (`code`, safe `message`, `recoverable`, optional redacted `details`). Keep any internal correlation field internal unless the canonical protocol schema is separately versioned.
- The Tauri adapter maps the safe Kernel error to the exact IPC v1 shape. It must never forward Rust `Display`/Debug output, stack traces, SQL, paths, provider bodies or credentials.
- Transitional PyO3 adapters may map typed errors to stable Python exception classes, but must not be treated as the final application API or a reason to keep Python in the shipped runtime.

## Implementation sequence after KRP-005 and KRP-011

1. Confirm baseline and add the KRP-011 typed ID/clock/error/event primitives first.
2. Define ports within Emotion, Memory and Harness owners; do not move SQL ownership into `kira-core`.
3. Place SQLite implementations behind those ports while preserving existing transaction, journal, backup, idempotency, interruption-recovery and character-isolation semantics.
4. Introduce application services/composition only in KRP-013 and later domain migration slices. Do not let adapters construct services or create a competing runtime.
5. Add contract tests for success, duplicate, scope mismatch, missing data, stale sequence, interrupted transaction, backup/recovery and error redaction.
6. Only after parity and owner-run tests, migrate callers and retire their old transports as required by the same-slice deletion rule.

## Verification and limitations

- [x] Reviewed existing Core, Emotion, Memory and Harness public surfaces and representative persistence/error implementations.
- [x] Reconciled cross-domain DTO and ownership rules with the current KRP-003 ADR and KRP-004 IPC contract.
- [x] Recorded candidate owner-specific repository ports and the error translation chain.
- [ ] No traits, source files, manifests, schemas, lockfiles, generated artifacts or runtime behavior were changed.
- [ ] No Cargo metadata/build/test/Clippy or Python import was run.
- [ ] No GitHub Actions were run.
- [ ] No Windows or owner acceptance was performed.

**KRP-012 remains NOT STARTED / preflight only.** Its implementation is ordered after KRP-011. KRP-011 implementation in turn is held by KRP-005's owner-run executable regression baseline. This report is preparation, not acceptance evidence.


---

# Source: `rust/docs/COMPOSITION_ROOT_PREFLIGHT_KRP-013_2026-12-08.md`

# Composition Root and Lifecycle Preflight — KRP-013

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-013 implementation is not started. KRP-005 executable baseline, KRP-011 Kernel and KRP-012 domain boundaries remain prerequisites.
**Execution:** Source inspection only; no code, manifest, dependency or lockfile changes; no tests, Cargo commands, Python imports or GitHub Actions.

## 1. Current ownership

The production entry point is kira/main.py, which imports and calls kira.ui.bootstrap.run_application. The bootstrap creates QApplication, crash hooks, settings, DependencyContainer, EventBus, ModuleManager, feature registrations, service instances, MainWindow, QWebChannel bridge, health probes and shutdown hooks. The composition root is therefore coupled to Qt and UI startup.

The current Python infrastructure has useful behavior to preserve, but it is not the final architecture:
- DependencyContainer stores factories/instances behind string keys. It has no compile-time dependency graph or typed application root.
- register_application_modules declares a dependency map and lazy feature factories. Its current map includes 24 feature services and marks some required capabilities as deferred.
- ModuleManager owns registration, dependency-aware start/activation, reverse-creation-order shutdown and disposal.
- ServiceModule and _LazyServiceProxy provide one-instance lazy lifecycle behavior. For lazy modules, registration/start can publish a proxy and mark the module started before the wrapped service is constructed or actually active.
- EventBus is a bounded in-process queue (256 pending publications) with typed and legacy publication paths. It is not the new Runtime composition root and must not be duplicated by another event bus.
- The Rust workspace has no product application binary/composition crate. kira-core is a shared domain-neutral contract crate, not the Runtime.

Source anchors: kira/main.py, kira/ui/bootstrap.py, kira/app/dependency_container.py, feature_modules.py, module_manager.py, service_module.py, event_bus.py, runtime_state.py, rust/Cargo.toml, rust/kira-core/src/lib.rs.

## 2. Target ownership

Implement exactly one Rust-owned application Runtime and composition root. The root is constructed by the Tauri host once per process and owns the application service graph, state recovery, module lifecycle, authorization, event/stream/cancellation coordination and graceful shutdown. Tauri is an outer host/adapter; React attaches to the Runtime through the versioned KRP-004 IPC contract.

The root must not be placed in kira-core if that would turn the Kernel into a service container or pull domain implementations inward. The exact crate placement follows KRP-010/011/012 dependency boundaries; do not introduce a speculative second workspace root or duplicate scheduler.

### Composition boundary
- A typed builder accepts explicit ports/adapters (configuration, stores, clock, secret vault, provider clients, OS/device adapters, Supervisor client and telemetry sink).
- Construction validates required dependencies and fails before advertising readiness if a required adapter or invariant is missing.
- Each stateful owner is instantiated once and injected into all use cases that need it. No UI, Tauri command handler, page, bridge or feature module creates another instance.
- Domain crates expose their own application-facing ports; concrete SQLite, network, OS, Python/PyO3 and Tauri adapters remain outside domain implementations.
- Tauri managed state holds a cloneable handle/reference to the one Runtime; it does not call domain constructors from individual commands.
- Character/session/conversation identity is explicit at command admission and validated by the owning use case.

## 3. Startup state machine

The following sequence is the proposed lifecycle contract, not yet implemented:
1. ProcessCreated — establish process identity/single-instance policy and minimal crash-safe diagnostics; do not expose commands yet.
2. ConfigurationLoaded — load typed configuration, validate schema and secrets references, apply versioned migrations without leaking secret values to React.
3. StoresOpened — open each store through its owning domain adapter; no generic shared database writer.
4. RecoveryRunning — recover durable Harness Runs, approvals/leases/checkpoints, Memory/Emotion journals and any required migration/reconciliation state. Preserve each domain's store ownership.
5. CoreConstructed — construct the typed Runtime graph once; validate dependency graph and required capabilities.
6. RequiredModulesReady — start only required startup services. Optional and deferred features report Registered/Deferred separately from Ready/Active. A lazy proxy must never be presented as a materialized service.
7. HostAttached — register allowlisted Tauri commands, events and streams over KRP-004; attach the WebView without constructing another service graph.
8. FrontendReady — wait for a bounded frontend-ready handshake after initial React hydration and IPC subscription registration.
9. Ready — publish health/readiness only after recovery, required services and host attachment have succeeded.

Any startup failure unwinds the successfully constructed resources in reverse dependency order using a single rollback stack. Rollback errors are aggregated and retained as diagnostics; they must not be swallowed or mask the primary failure. The app must not enter Ready after a best-effort failure of a required capability.

## 4. Shutdown state machine

1. Quiescing — reject new command/run admissions and mark readiness false.
2. Cancelling — signal cancellation to active requests, streams, Harness runs and background work; wait only within a bounded monotonic deadline.
3. StoppingModules — stop active optional/background modules in reverse dependency order; no dependent service may outlive its dependency.
4. ReleasingResources — stop and join workers, close Vision capture, release the single Voice microphone/speaker owner, close native host processes and unsubscribe event consumers.
5. Persisting — checkpoint/flush each domain store through its owner; preserve idempotent recovery state for work that did not stop cleanly.
6. ClosingAdapters — close database/network/OS/Supervisor adapters after their dependents have drained.
7. Stopped — emit final redacted diagnostics and release process locks.

Shutdown must be idempotent. Every stage has a shared deadline/cancellation context; a timeout or cleanup error is surfaced in a structured shutdown report. No catch-all empty handler may convert a failed required cleanup into success.

## 5. Existing lifecycle risks to carry into implementation

- Qt owns composition: current root cannot survive Qt retirement as-is. Move composition before the Tauri host is promoted.
- Lazy readiness ambiguity: ServiceModule can report a lazy proxy started before the service factory has run. The new Runtime needs distinct Registered, Constructed, Starting, Ready, Active, Failed, Stopping and Stopped semantics (or a smaller justified state model) with explicit readiness predicates.
- Three lifecycle registries: Python ModuleManager, Qt FeatureControllerRegistry and Web PageRegistry have different responsibilities. Do not port all three as competing Runtime managers; Rust owns capability/service lifecycle, React owns route visibility, and Tauri owns native window lifetime.
- Harness shutdown callback ordering: KRP-002 identified that ModuleManager shutdown is connected before the later explicit Harness shutdown callback. ModuleManager may dispose/unregister the Harness service before that callback resolves it, while the callback silently catches exceptions. Add a focused lifecycle regression before changing shutdown order.
- Duplicate service construction risk: KRP-002 identified a possible duplicate MoodStateService instance between container registration and shutdown wiring. The new builder must prove single-instance ownership by construction.
- Partial startup rollback: NewsFeedService is started separately from ModuleManager; the current startup exception path does not visibly stop it if a later bootstrap stage fails. Use one rollback stack for every started resource.
- Workers/devices: existing Qt and Python workers have mixed join/drain semantics. Voice, Vision and Game Audio must keep one device/capture owner and bounded stop/cancel behavior.
- Supervisor boundary: keep kse-supervisor independent as the trusted recovery/activation boundary. The application Runtime may use its port but must not absorb or bypass Supervisor authority.

## 6. Implementation acceptance gates

After KRP-005, KRP-011 and KRP-012 are complete:
- Implement one typed Rust composition root in the crate selected by the approved dependency graph.
- Add deterministic builder tests for missing dependencies, invalid graph, duplicate registration, construction failure and reverse-order rollback.
- Add startup failure-injection tests at every phase and assert all previously acquired resources are released exactly once.
- Add shutdown tests for active Runs, pending approvals, model/provider requests, streams, Voice devices, Vision capture, worker panics and store flush failures.
- Verify required/deferred/optional readiness semantics and ensure Tauri cannot publish Ready before Runtime recovery and frontend handshake.
- Prove each stateful resource has exactly one owner; assert no second EventBus, RunStore, scheduler, Voice device owner, settings writer or service graph.
- Run cargo fmt --check, cargo check --workspace --locked, cargo test --workspace --locked and cargo clippy --workspace --all-targets --locked after the owner-run baseline is available.
- Keep the existing Python/Qt host active until the replacement reaches parity; then retire each migrated slice in its own task/commit. This preflight authorizes no premature Qt deletion.

## 7. Verification boundary

This document is a source-derived implementation preflight only. It does not claim that the current Python lifecycle passes or fails runtime tests, that the proposed Rust Runtime exists, or that Tauri starts the product. KRP-005 remains blocked because the owner's Windows toolchain/worktree is unavailable in this session and Actions were not authorized. No source code was changed.


---

# Source: `rust/docs/HARNESS_CONSOLIDATION_PREFLIGHT_KRP-014_2026-12-08.md`

# Harness Consolidation Preflight — KRP-014

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-014 implementation is not started. KRP-005, KRP-011, KRP-012 and the single Runtime/composition boundary in KRP-013 are prerequisites.
**Execution:** Source inspection only; no code, manifest, dependency or lockfile changes; no tests, Cargo commands, Python imports or GitHub Actions.

## 1. Current execution ownership

The Harness is not yet a single Rust-owned application runtime. The production chat path constructs a Python HarnessRuntime per turn through kira/harness/adapters_chat.py. The Python HarnessRuntime owns admission, model/action turns, dispatcher orchestration, approval pause/resume, handoff, cancellation, active-time timers, checkpoint creation/restoration, status events and finalization. It calls Rust primitives and the Rust RunStore, but does not delegate the complete Run loop to Rust.

Current Python ownership includes:
- kira/harness/runtime.py: RunState and HarnessRuntime; submit, restore, handoff, resume, cancel, transition guards, active-time budget/timer, model/action loop, tool execution, checkpoint and pending approval persistence.
- kira/harness/adapters_chat.py: ChatHarnessTurn constructs ModelGateway, capability adapter and a new HarnessRuntime for each chat turn; background_runtime constructs another HarnessRuntime using the same Rust RunStore.
- kira/harness/dispatcher.py: one Dispatcher per Run; delegates to Python ToolRegistry/AccessManager for permission and execution, while using Rust RepeatGuard for repeat prevention.
- kira/harness/gateway.py: provider-neutral ModelGateway wrapper around the existing HybridRouter; all model inference still enters Python router.chat_stream.
- kira/harness/plan_loop.py and kira/harness/plan_profile.py: planned task orchestration remains in Python ToolAgent/TaskPlan. plan_profile records a Run around the Python turn but does not move the full plan loop into Rust.
- kira/harness/kode_loop.py: Kode mission model/action/finish-gate loop remains Python, with a mission adapter recording the Run.
- kira/harness/background.py: BackgroundQueue schedules unattended Runs in Python.
- kira/harness/broker.py and worker modules: process admission/bounded execution and worker protocol are still coordinated by Python.
- kira/harness/store.py: RunStorePending adapts durable approvals through the Rust RunStore; a JSON PendingStore fallback also exists.

These are current owners, not a proposal to preserve separate runtimes. Chat, background, planned tasks and Kode must converge on one Rust Run admission/state/loop/lifecycle authority, with profile-specific strategy and adapters rather than separate schedulers or Run engines.

## 2. Existing Rust Harness capabilities

Workspace member: rust/kira_harness_core (package kira-harness-core, Rust 1.85, crate types cdylib + rlib). Default feature enables SQLite RunStore; python-extension is optional and exposes PyO3 compatibility functions/classes.

Current Rust public capabilities in rust/kira_harness_core/src/lib.rs:
- Status enum and legal transition table; transition checks expected sequence and rejects stale/illegal state changes.
- Permission confirmation_reason helper.
- RepeatGuard for repeated/failed action prevention.
- One-shot expiring Grants bound to a digest.
- Budget for turn count and active-time accounting; approval wait can pause active-time consumption.
- Path-policy module for sensitive names, roots and blocked paths.
- Optional Python extension wrappers for transition, RepeatGuard, Grants, Budget, path policy and RunStore.

Current Rust durable store in rust/kira_harness_core/src/store.rs:
- SQLite RunStore is already the durable Run-state writer; preserve it rather than creating a second RunStore.
- Schema version 3 contains runs, pending approvals, steps, resource leases, idempotency records and named documents.
- APIs include create/get/apply/stop_all, put_doc/get_doc, set_step/steps, acquire_lease/release_lease, claim_idempotent/record_idempotent/idempotent_result, save_pending/pending_all/take_pending.
- Startup recovery marks interrupted live Runs as recovery_required; a paused Run with a persisted pending approval is preserved for an explicit owner decision. Nothing executes automatically on load.
- Store errors and record identity/status are currently string-oriented; SQLite errors are formatted into StoreError::Db.

The current Rust crate is a strong Run-state/persistence foundation, not the complete Harness execution engine.

## 3. Durable data and compatibility boundaries

Existing durable Run database: kira_harness_runs.db. Preserve its schema history, transactional behavior, recovery semantics and owner-scoped pending approvals. Do not copy Run rows into Chat history, Memory, Emotion or a second task database.

Important existing semantics to preserve:
- Every Run has explicit character, session, conversation and profile identity; the Python contract has distinct CharacterId, SessionId, ConversationId, ProfileId and RunId wrappers.
- Run transitions use a monotonic sequence; stale concurrent updates fail.
- Approval tickets bind Run ID, exact tool/arguments, policy version, expiry, nonce and capability contract digest. Tickets are one-shot and revalidated on resume.
- Restored paused Runs do not execute during load. They require a new explicit owner decision and must not regain already-consumed turn/time budget.
- Active-time budget pauses while waiting for owner approval.
- Repeated actions, side-effect replay, taint/provenance, capability scope, verification, process budgets, output bounds and isolation tiers are part of existing behavior, not optional enhancements.
- Checkpoints are bounded (256 KB) and fail closed when oversized or invalid.
- RunStore recovery must preserve unknown outcomes; do not blindly resume or replay a live action after a crash.
- Background execution is more restrictive than interactive execution: only allowed free/read-only capabilities may be admitted unattended; side effects must wait for owner approval.

TaskPlan/Kode project state and task artifacts have their own persistence semantics. KRP-015 owns their safe migration into RunStore documents/checkpoints or a separately justified domain store. Do not merge unrelated Chat transcript, Memory, Emotion or Settings state into RunStore.

## 4. Target single-runtime boundary

One Rust Runtime owns the complete Run lifecycle and one execution loop. It should accept a typed RunRequest, validate character/session/conversation/profile scope, reserve idempotency, create or recover durable Run state, execute bounded model/action turns through explicit ports, pause for approvals, resume only after revalidation, propagate cancellation, checkpoint progress and finalize exactly once.

Proposed ports/adapters (placement and traits are finalized by KRP-011/012):
- ModelGateway port: provider-neutral request/stream/cancel; existing HybridRouter becomes a temporary adapter until KRP-018 migrates routing.
- CapabilityRegistry/Execution port: typed capability metadata and invocation; existing ToolRegistry/AccessManager is a temporary adapter until KRP-019 owns the canonical catalogue and authorization.
- ProcessExecution port: bounded isolated worker/process adapter; no second shell runner and no arbitrary shell access from Tauri.
- RunRepository port: current Rust SQLite RunStore is the first adapter and remains the only Run writer.
- ProfilePolicy port/catalogue: preserve profile budgets, categories, verifiers and approval policy; no duplicated profile defaults in Chat, Kode and background loops.
- Event/stream/cancellation ports: use the KRP-004 IPC semantics and shared Kernel clock/deadline/correlation contracts.
- Approval port: explicit user decision, one-shot ticket consumption, expiry/capability/policy revalidation and audit.

Chat, background, planned task and Kode are entry modes/profile strategies into this one Runtime. They may supply distinct prompt/context builders, capability scopes, budgets and finish criteria, but they must not instantiate a second HarnessRuntime, loop, scheduler, approval store or dispatcher authority.

## 5. Migration sequence after prerequisites

1. Freeze the shared IDs, clock/deadline, error and event envelope in KRP-011; finalize domain/application ports and safe error mapping in KRP-012.
2. Establish the one Runtime composition root and startup/shutdown ownership in KRP-013.
3. Extend the existing kira_harness_core crate in place. Keep current RunStore schema and transition authority; add typed request/profile/action/result/checkpoint/approval contracts without breaking current database rows or Python extension callers.
4. Move Run admission and state transitions into Rust, then model-turn streaming and action dispatch, then approval pauses/resume/handoff, then cancellation/deadlines/checkpoint/recovery/finalization.
5. Adapt ChatHarnessTurn, background_runtime, PlanLoop/plan_profile and kode_loop to submit work to the same Runtime. Remove their Python-owned model/action loops only after behavior parity is proven.
6. Move capability authorization/dispatch to KRP-019's single catalogue and broker. Do not duplicate permission policy during the Harness loop migration.
7. Move BackgroundQueue scheduling into the one Runtime lifecycle only when its schedule/persistence semantics are covered; no second scheduler.
8. Remove Python HarnessRuntime, legacy PendingStore fallback, PyO3 runtime bridge and old loop call sites in the same migration slices after parity and recovery tests pass. Retain Rust native crate APIs.

## 6. Required parity and failure matrix

The repository contains a broad Harness test suite (80 paths under tests/ when including evaluation/golden files). Preserve and map the existing focused tests before changing behavior. Minimum acceptance includes:
- admission: empty/invalid input, policy version, character/session/conversation mismatch, invalid profile, budget validation and idempotent retry;
- model: streamed chunks, provider failure, timeout, interruption, oversized output, malformed tool call and route failover;
- actions: capability allow/deny, scope/taint/provenance, sensitive/excluded operations, bounded process execution, verifier failure, repeated action/cycle, partial side effect and no blind replay;
- approvals: exact ticket digest, expiry, policy/capability change, one-shot consumption, concurrent resume, reject/approve, approval wait excluded from active budget;
- lifecycle: cancellation during model/action/worker, deadline, shutdown while active, exactly one terminal result and no post-terminal events;
- recovery: interrupted active Run becomes recovery_required; paused Run with valid pending ticket remains paused; corrupt/oversized/mismatched checkpoint fails closed; restart does not auto-execute or restore consumed budget;
- persistence: schema v1/v2/v3 compatibility, transaction rollback, steps/leases/idempotency/doc consistency, backup/restore and migration interruption;
- identity: cross-character/session isolation for Kira, Ren and Mika; background restrictions; plan/Kode resume scope;
- single-owner assertions: one RunStore, one scheduler, one execution loop, one capability/authorization authority and one cancellation tree.

Run focused Rust and Python parity suites plus workspace gates only after KRP-005's executable baseline is captured. Record exact test commands/counts; do not claim a green baseline from source inspection.

## 7. Verification boundary and open risks

No implementation or test was run for this preflight. The source inspection does not prove all current Harness paths are exercised in production. The old JSON pending store, plan task persistence, Kode workspace/checkpoint files, background scheduling and KSE integration need caller-level tracing before migration.

Specific risks: current Python runtime creates per-turn HarnessRuntime objects; the legacy dispatcher still executes through Python ToolRegistry; plan/Kode loops remain Python-owned; the Rust StoreError exposes formatted backend details; RunStore identity/status fields are strings; and the current startup Harness shutdown callback may run after ModuleManager has disposed the registered module. These must be resolved without a second Run owner or silent loss of active work.

**No source code, database schema, dependencies, lockfile or test files were changed.**


---

# Source: `rust/docs/KRP-014_CUSTOM_LOOP_MIGRATION_AUDIT_2026-12-09.md`

# KRP-014 Custom Loop Migration Audit — 2026-12-09

**Branch:** new-main  
**Status:** Source audit only; Plan and Kode still use Python-owned loop logic.  
**Scope:** KRP-014 remaining callers. This audit does not modify Plan, Kode, Hana-owned work, user data or runtime dependencies.

## Executive finding

The common Chat and Background path can select RustHarnessRuntimeAdapter when the PyO3 extension exports HarnessEngine. That is a real adapter path in source, but it does not mean every Harness caller has migrated.

Two custom flows still run their own Python loops. Their existing profile modules only record Run transitions around those loops; neither delegates its model/action loop to the Rust Engine. The current Rust PyO3 API is generic enough for a later strategy adapter, but migrating them requires preserving their domain-specific safety invariants. Wrapping a whole Python loop inside one ActionPort call would merely hide a second loop and would not satisfy the single-loop architecture.

## 1. Planned task / PlanLoop

### Current call path

- kira/tools/agent.py selects run_planned_turn(self, lambda: self.run_planned(...), runs) for complex planned turns.
- kira/harness/plan_profile.py::run_planned_turn creates a Run row directly in the Rust RunStore, writes a short sequence of states around the Python callable, binds a Dispatcher in a ContextVar, and associates the resulting TaskPlan with that Run ID.
- kira/harness/plan_loop.py::PlanLoop.run_planned owns the actual plan/review/replan loop. It calls router.chat_stream via _call, parses and validates plan drafts, loads/resumes TaskPlan, tracks taint, executes steps, handles dependencies, verifies results, settles step/plan states, retries and replans.
- TaskPlan and its step state are persisted by the existing Python TaskStore in kira/tools/tasks.py; that state is not currently a Rust Engine checkpoint.
- Step dispatch is routed through step_executor and the per-Run Dispatcher, but the loop itself remains in Python.

### Why the profile wrapper is not a Rust migration

The Run profile only records coarse transitions before/after turn(). All intermediate model rounds, plan validation, step retries, per-step state, replan decisions, cancellation/pause polling and postcondition/review rules execute inside the Python PlanLoop. A Rust Run row is therefore present, but Rust is not the transition/loop authority for the plan's internal turns and actions.

### Required migration boundary

A correct adapter must make each plan model request and each single step action visible to the one Rust Engine while keeping the canonical TaskPlan owner explicit until its data migration is approved. It must preserve:

- validated plan drafts, explicit missing-information/ask path and no execution after invalid plan;
- step dependency ordering, bounded attempts, repeat/failure signatures and safe replan limits;
- per-character/session TaskPlan scope and resume identity;
- taint carried across plan resume and every external-content read;
- dispatcher/ACI authorization and exact approval binding for side effects;
- step postcondition checks, evidence quoting and final goal verification;
- pause, cancellation, timeout, RunStore failure and restart semantics.

Do not move this state into a second scheduler or create a separate plan Run engine. TaskPlan's data-owner migration belongs with the related task/persistence work; the Harness Engine must remain the sole Run lifecycle.

## 2. Kode / autonomous coding mission

### Current call path

- kira/auto_agent.py::KodeAutonomousEngine owns workspace-copy preparation, baseline snapshots, sensitive-file exclusion, bounded file operations, command validation, subprocess policy, checkpoints, action history, fingerprints, plan/check/review gates and final deliverable packaging.
- kira/harness/kode_loop.py::run_loop owns the actual model/action loop. Each iteration calls engine._ask_model, parses one action, applies invalid-response and repeated-cycle guards, executes one selected tool_* method, feeds the result back to the model, persists a checkpoint and evaluates finish gates.
- kira/harness/kode_profile.py::run_mission creates a durable Run and installs the Python _Mission recorder on the agent. The recorder observes turn, begin, end, _exec and approve; the mission loop itself remains in kode_loop.py.
- KodeAutonomousEngine.mission defaults to NullMission; the profile replaces it with a Python RunRecorder decorator. This does not call the PyO3 HarnessEngine.

### Why the mission recorder is not a Rust migration

The recorder observes state changes while the Python loop decides what to do. It does not own model/action sequencing, tool allowlists, retry limits, repeated action/cycle detection, finish gates, checkpoint/recovery or cancellation. The current source therefore still has a separate Python loop.

### Required migration boundary

The Kode strategy must be integrated with the common Rust Run Engine, while the domain capability migration is staged under KRP-025 and the single broker/ACI work under KRP-019. Preserve:

- isolated mission workspace and workspace revision identity; original project must remain untouched;
- path policy, sensitive-file exclusions, read-before-write evidence, bounded file input/output and safe ZIP generation;
- restricted run command grammar, shell/destructive approval, scrubbed environment, timeout, process-tree termination and output caps;
- action allowlist and readonly mode; every tool must pass the single authorization/execution broker;
- action-cycle and consecutive-error guards, model invalid-response budget and maximum step budget;
- plan/check/review fingerprints and gate invalidation after every mutation or external workspace drift;
- durable mission checkpoints, restart restore, stop behavior and no fabricated deliverable when the finish gate fails.

Do not wrap the full run_loop() in one opaque action and claim the Run loop moved to Rust. The model/action turns and their exact results must be visible to the Rust Engine; Kode's safety-specific state should be explicit typed strategy/ports and retain one persistent owner.

## 3. KRP-014 acceptance boundary

| Caller | Current source owner | Rust path status |
|---|---|---|
| Interactive Chat | RustHarnessRuntimeAdapter selected when extension exists; explicit legacy fallback otherwise | Adapter implemented in source; build/import and runtime verification pending |
| Background | Same factory/adapter with explicit free-capability allowlist | Adapter implemented in source; build/import and runtime verification pending |
| Planned task | Python PlanLoop; plan_profile records coarse Run states | Not migrated |
| Kode mission | Python kode_loop; kode_profile records mission transitions | Not migrated |

The legacy kira/harness/runtime.py must not be deleted while Plan/Kode and extension acceptance remain open. The temporary fallback is not the target architecture and must be removed after the migrated paths have passed parity gates.

## 4. Validation status

This is a source-only ownership audit. No Cargo/Rust build, PyO3 import, Python test, Plan/Kode runtime test, Windows test or GitHub Actions run was performed. The current runner lacks Cargo/rustc and has no local Kira checkout.

**Conclusion:** KRP-014 remains IN PROGRESS. The Chat/Background adapter is implemented in source, but custom Plan and Kode loop migration and all executable acceptance gates remain open.


---

# Source: `rust/docs/KRP-014_RUST_ENGINE_PYO3_ADAPTER_HANDOFF_2026-12-09.md`

# KRP-014 — Rust Harness Engine / PyO3 adapter handoff (2026-12-09)

## Status

**In progress; not accepted as complete.** The Rust Engine now has a source-level PyO3 bridge and a Python compatibility facade, and the Chat/background plus restored-approval entry points have been switched to that facade. The extension has not been compiled or imported in this environment, and the production Plan/Kode loops are not migrated. The legacy `kira/harness/runtime.py` is intentionally retained.

## Implementation added in this slice

### Rust boundary

- `rust/kira_harness_core/src/python_engine.rs` adds `HarnessEngine`, wrapping a shared `Arc<RunStore>` and the existing Rust `Engine`.
- Exposed operations: `submit`, `resume`, `restore`, `handoff`, `cancel`, `subscribe`, and `snapshot_current`.
- Provider and capability calls cross two narrow Python ports. Rust remains the Run transition, budget, approval-ticket, checkpoint, idempotency and persistence authority.
- Long-running calls use PyO3 `Python::detach`; callbacks reacquire the interpreter using `Python::attach`.
- `PyRunStore` now shares its `Arc<RunStore>` with `HarnessEngine`, so both views address the same SQLite connection/state.
- Cancellation is polled during model/action work and can also synchronously cancel a paused Run. The PyO3 cancel method releases the GIL while waiting for the active Run to relinquish its lock, then removes the pending approval through the normal Rust transition.
- A separate `ActionPort::final_result_output` hook keeps the user-facing result format when a persisted approval is resumed without another model turn.

### Python adapter and callers

- `kira/harness/native_runtime.py` implements `RustHarnessRuntime` and the Python `ModelPort`/`ActionPort` implementations. It converts the returned Rust snapshot into the existing chat-facing Run view.
- The Action port continues through the existing `Dispatcher`, `ToolAgent` capability facade, authorization/approval checks and verifiers. It does not execute tools directly.
- `kira/harness/adapters_chat.py` now imports the Rust facade for Chat and background Runs.
- `kira/tools/agent.py` now uses the Rust facade for restored approval handling.
- `kira/harness/store.py` preserves the exact JSON argument string bound into a Rust approval ticket when the UI saves its decoded dictionary view. A mismatch or malformed payload drops the pending approval fail-closed.
- The established capability digest helper is reused so ticket verification is stable across processes using this adapter.

## Regression coverage authored

- `tests/test_harness_native_runtime.py`: Python model/action ports, native/text call decoding, cancellation propagation, direct-result formatting, snapshot conversion, and Python-view synchronization after a paused Run is cancelled.
- `tests/test_harness_native_pending_store.py`: decoding for UI reads while preserving signed JSON args, and fail-closed behavior on changed args/tool names.
- `tests/test_harness_native_engine.py`: PyO3 extension integration for a plain Run, approval/resume exactly once, and immediate cancellation of a paused approval. These tests skip when the extension is not built.
- `rust/kira_harness_core/tests/engine_loop.rs`: a Rust regression covering removal of the durable approval when a paused Run is cancelled.

**None of these newly authored tests have been run in this environment.** They are source artifacts, not passing test evidence.

## Remaining work before KRP-014 can be accepted

1. Build/import the extension with `maturin develop --manifest-path rust/kira_harness_core/Cargo.toml --features python-extension` (or the repository's release packaging command); fix every compiler/import error.
2. Run `cargo test --locked -p kira-harness-core`, `cargo test --locked -p kira-harness-core --features python-extension` where supported, and the focused Python tests for the adapter/pending store. Record real results; do not infer them from authored tests.
3. Exercise the Chat stream, background queue, cancellation, approval, process restart/restore and character/session isolation against the built extension.
4. Migrate the Plan loop (`kira/harness/plan_profile.py` and `plan_loop.py`) and Kode mission loop (`kira/harness/kode_loop.py` and `kira/auto_agent.py`) without bypassing the single Rust execution/policy owner. Their current custom loops are still Python.
5. Prove parity and zero production callers of the legacy loop, then delete `kira/harness/runtime.py` and its runtime-only tests in the same cutover. Do not retain it as a production fallback.

## Compatibility and security boundaries

- Existing persisted Python approval tickets may not have the same Rust checkpoint shape/ticket digest. Restore must remain fail-closed for unsupported legacy tickets; do not rewrite a signed payload just to make it load.
- The production Dispatcher and Python ToolAgent capability facade remain temporary ports until the Rust capability/ACI/broker task (KRP-019) owns them. This slice does not claim that Python policy ownership has been retired.
- The Tauri command/event host is not wired by this adapter; that belongs to the Tauri/IPC tasks.
- No user settings, character profile data, model credentials or user database contents were accessed or migrated by this source change.

## Validation environment and owner gates

- Python 3.13.5 is available.
- `cargo` and `rustc` are not installed in the current runner; no local Kira checkout is mounted.
- GitHub Actions were not run.
- Therefore no Rust compile, Rust test, PyO3 import, Python project test, Windows test or runtime acceptance is claimed.
- Rollback: revert the new PyO3 module/registration and Python adapter/caller imports as a coordinated change; keep the existing legacy Runtime until the new path has passed the owner acceptance gates.


## Addendum — 2026-12-09: cancellation, approval integrity and bridge hardening

The source bridge and caller wiring have continued beyond the initial handoff:

- The PyO3 verifier adapter now distinguishes a missing verifier (`None`) from a verifier that raises or returns an invalid type (`Some(false)`). A verifier failure can no longer be silently treated as a successful unverified action.
- A subsequent source review removed an accidentally duplicated `ActionPort::verify` method definition in `python_engine.rs`; the crate previously had two implementations of the same trait method and could not compile. The retained implementation preserves the missing-verifier/failed-verifier distinction above. This source correction has not yet been compile-verified.
- PyO3 `cancel()` sets the atomic signal before attempting a nonblocking lock. It returns immediately when an active Engine owns the lock, allowing a Python callback to cancel its own Run without deadlocking. A paused Run is transitioned to Cancelled immediately and its durable pending row is consumed.
- Cancellation is not reset on `submit` or `resume`; the per-Run Engine is one-shot. A cancel signal set before admission is honoured and prevents the model provider from running.
- Restoring into an Engine that already owns a Run is rejected. This prevents a second checkpoint from replacing a live or paused in-memory Run.
- The Chat/Background adapter feeds the original Background request to ModelGateway even when history is empty. Stop, global stop, expiry, user decline and replacement by a new request cancel paused in-memory Runs rather than leaving an approval executable.
- The Agent no longer deletes an in-memory RunStore pending row before Rust `resume()`. Rust consumes the old approval ticket; the UI mapping is cleared after completion, or retained only if the same Run paused again for a new approval.
- `RunStorePending` protects the entire signed approval metadata set (tool, args, summary, ticket, nonce, expiry and checkpoint). Missing/malformed records and modified fields fail closed. For a secret-bearing or oversized checkpoint, the durable payload contains only `checkpoint_unavailable`; no raw args/ticket/nonce are written. The marker remains available for an in-memory approval in the current process, but cannot be restored after restart and the UI save path cannot replace it with raw fields.
- Capability-ticket hashing is factored into `kira/harness/capability_digest.py`, shared by old and new adapters without importing the legacy execution loop.
- The explicit legacy fallback remains in `adapters_chat.create_runtime()` only when the installed extension does not expose `HarnessEngine`. The legacy `kira/harness/runtime.py` has not been deleted.

### Current source/test inventory

Changed source paths in this increment include:
- `rust/kira_harness_core/src/python_engine.rs`, `src/engine.rs`, `src/lib.rs`, `Cargo.toml`, `Cargo.lock`
- `kira/harness/adapters_chat.py`, `native_runtime.py`, `capability_digest.py`, `store.py`
- `kira/tools/agent.py`
- `tests/test_harness_native_runtime.py`, `test_harness_native_pending_store.py`, `test_harness_native_engine.py`
- `rust/kira_harness_core/tests/engine_loop.rs`

Current authored Python test inventory: 30 adapter/Agent methods, 11 pending-store methods and 7 extension integration methods. Rust test source inventory: 22 `engine_loop.rs` cases and 7 `verify_native_handoff.rs` cases. These counts describe source test cases, not passing test results.

### Remaining acceptance gates

1. Build/import the extension using the repository's supported maturin packaging workflow and fix every compiler/import issue.
2. Execute the focused Rust and Python tests, including the PyO3 integration tests; then run the wider supported suites and record exact counts/failures.
3. Exercise real Chat streaming, Background requests, Stop during model/tool calls, paused approval, restored approval, secret-bearing approvals and restart recovery.
4. Migrate Plan and Kode's custom loops without wrapping their existing Python loops as opaque tools or bypassing the single Rust transition/policy owner.
5. Prove parity, character/session isolation and zero production callers before deleting the legacy runtime.

No Cargo/rustc toolchain or local repository checkout is available in this execution environment. None of the newly authored tests, extension builds/imports, Windows checks or GitHub Actions were run. KRP-014 remains in progress; no acceptance claim is made.


## Addendum — approval ticket integrity and recovery semantics

A further review found that the previous Rust `resume()` took the in-memory pending value before checking the durable row. If the row had already been consumed or removed, the method returned `ApprovalConsumed` while leaving the Run in a paused state with no pending ticket. That could permanently occupy the single-Run `HarnessEngine`.

The implementation now clones the live pending value first, calls `RunStore::take_pending`, and only then clears the in-memory pending value. If the storage operation itself fails, the in-memory ticket remains intact so the caller can retry. If the row is missing, malformed, or its signed fields do not match the live pending value, Rust clears the pending field, records a safe error/output, and transitions the Run to terminal `recovery_required`; the capability is never called.

For the deliberately non-restorable `checkpoint_unavailable` path, the durable row is accepted only when it is exactly the one-field boolean marker. This permits the current process to consume the already-held in-memory approval without writing the secret-bearing arguments/ticket/nonce to disk. The marker contains no material from which an approval can be reconstructed after restart.

Additional caller/lifecycle hardening:
- The Chat Run compatibility view now exposes the durable Run sequence in `state.run.sequence`.
- Direct-result formatting imports and calls the standard outcome classifier; a dedicated test covers that Chat hook.
- Approval normalization uses the correct whitespace regex.
- When a transient bridge error leaves a Run paused, the Agent restores the same approval/session mappings instead of orphaning the still-persisted ticket.
- Session/global Stop handles restored approvals without a live paused tuple. If scoped cancellation cannot commit, the pending mapping remains available for retry; global Stop uses `RunStore.stop_all` before clearing remaining UI/store mappings.
- A restored or copied approval whose durable row has already been consumed now ends in `recovery_required`, rather than retaining a dead paused Engine.

Current Python test source counts after these additions: 30 adapter/Agent tests, 11 pending-store tests and 7 extension integration tests. Rust test source counts: 22 `engine_loop` cases and 7 `verify_native_handoff` cases. No execution result is implied by these counts.


## Addendum — Plan/Kode caller audit and adapter context

Source audit: [KRP-014 Custom Loop Migration Audit](KRP-014_CUSTOM_LOOP_MIGRATION_AUDIT_2026-12-09.md).

The Chat/Background adapter also propagates the active cancellation event through the existing cancellation_scope for ModelGateway and capability handlers. During submit/resume it installs the Run ID in request_trace only when no outer request ID exists, then resets the context on exit.

Plan and Kode are not migrated to HarnessEngine:
- plan_profile.run_planned_turn still records coarse states around a Python PlanLoop callable. The Python PlanLoop owns plan validation, step dependencies, retry/replan, per-step verification and final review.
- kode_profile.run_mission still instruments the Python AutoAgent/kode_loop with a Python RunRecorder. The Python loop owns action parsing, cycle/error guards, finish gates and mission checkpoints.
- These profile wrappers do not move the model/action loop to Rust. Wrapping either whole loop inside a single ActionPort would retain the second loop and fail the single-runtime objective.

Current source test inventory after the latest fetch: tests/test_harness_native_runtime.py — 30 methods; tests/test_harness_native_pending_store.py — 11; tests/test_harness_native_engine.py — 7; rust/kira_harness_core/tests/engine_loop.rs — 22 cases; rust/kira_harness_core/tests/verify_native_handoff.rs — 7 cases. All counts are source inventory, not pass results.

## Addendum — planned Run character binding

A source review of the real ToolAgent caller found that run_planned_turn was called without its optional character_id, while the helper defaulted every such Run to `kira`. The active `_turn_session_id` is explicitly the character scope used by ToolAgent, TaskPlan and system-access policy. This caused planned Run records for Ren/Mika to be attributed to Kira.

The helper now infers the Run's character from the active session when no override is supplied, with the existing Kira fallback retained for ownerless turns. An explicit `character_id` remains authoritative. Added parameterized Ren/Mika regression cases and an explicit-override case in `tests/test_harness_plan_profile.py`.

Source commits:
- `8466e32175ced18a1a06aa1bec930ce1d5aa74d7` — fix planned Run character binding.
- `537a16fbb5fa39062bbff8af66226a64e97ddfa9` — add character-scope regressions.

These tests are authored but not executed in this environment; no Rust/PyO3 build or runtime acceptance is claimed. KRP-014 remains in progress, and the Plan/Kode model/action loops are still Python-owned. Also added `test_terminal_store_failure_does_not_mask_original_plan_error`: when a Plan raises and persisting its terminal FAILED state also fails, the original Plan exception remains the exception observed by the caller. Source/test commit: `8a4e90e5642b83acb6f63cddcea7e6dca5b87de9`. Kode's `run_mission` received the same fail-closed exception treatment: a failure while writing terminal `FAILED` is traced by exception type without masking the original Kode agent exception. Regression: `test_terminal_store_failure_does_not_mask_original_kode_error` in `tests/test_harness_kode_profile.py`. Source/test commits: `6529cf5edbb76f0d0f672e4a2f6c357891b87c54`, `185d4cb90b780cfe76173b77962be0b33f96990c`. Also added `test_run_store_admission_failure_blocks_kode_execution`, proving the Kode agent is not entered when the initial durable Run transition fails. Test commit: `067c8b2ebe94aaf52118c97bed47d5ab050ff98e`. Both tracked wrappers now validate loop output type before applying the terminal success/stop decision: non-dictionary Plan/Kode results are converted into typed `TypeError` failures and their Run is moved to `FAILED`. Tests: `test_invalid_turn_result_is_recorded_as_failed` (`71775104368d19d302142bd6a2dfb3bdf061d7c2`) and `test_invalid_kode_result_is_recorded_as_failed` (`4673a2e04ce1ccfd65d0d6191b9ecba1cd37a2e0`); source commits: `e85468f873adee45ea3168ddcd2eec21e0665b12`, `2d58d174b1365aea821db0520f760c10226eeff3`. A further source review confirmed that `TaskStore.save()` reports persistence failure by returning `False`, not necessarily by raising. `run_planned_turn` now checks that result, fails the Run before reporting completion, and preserves the original exception if the FAILED transition itself cannot be committed. Regression: `test_task_plan_binding_save_failure_marks_run_failed` (`374c631abe45a1a0772a67675a9cdd0a4b93cd9c`); source commit: `da6df7a1cec459d7e4f3d0f5e1b132671f008ab7`. This closes the TaskStore `False` return path as well as exception-based failures; the test injects a `False` result explicitly. On either `False` or an exception, the in-memory `TaskPlan.run_id` is restored to its previous value before the Run is failed; regression assertion is in `test_task_plan_binding_save_failure_marks_run_failed` (follow-up commits `6efa16e1cb0e53718beb1e85e6544d97463a2c7d`, `4ffbde08e0f05eebc27bd331bd83278fc15d9728`). Both the Plan transition helper and shared `RunRecorder.to()` now reject an explicit `False` from a RunStore adapter as failed persistence (production PyO3 RunStore raises on store errors and returns a sequence on success). Added tests proving that false-return during initial admission prevents the Plan callable and Kode agent from starting: `test_false_run_store_transition_blocks_the_planned_turn` (`bb9e339d54679ef63af5085022ab127273118f64`) and `test_false_run_store_transition_blocks_kode_execution` (`b259d1a9c22ff917f067351c146c781646e35257`). Source commits: `f64862b533e2b4d6fa811c4b82cfce0d0ca4fcdd` (Plan), `b490c218acbffb3530d1cdfd045335eeccb628c3` (shared RunRecorder).


A partial Kode admission failure was also covered. `run_mission` now includes the initial `ADMITTED`/`CONTEXT_READY` transitions and the coarse `MODEL_TURN` transition inside the same failure boundary as `agent.run()`. If a later admission write fails after an earlier state was committed, the wrapper attempts to persist `FAILED`, then re-raises the original persistence error; the Kode agent is never entered. Added `test_partial_run_admission_failure_records_failed_before_reraising`. Source commit: `1ad17a10f728a0ad02fb1b6413e661d74ecbc371`; test commit: `dcf702df64ff0b893d7a3d335202643896f1e901`. This focused regression is authored, not executed.

Kode terminal-state persistence now shares the same fail-safe handling as startup and execution. If the final `CANCELLED`/`FAILED`/`FINALIZING`/`COMPLETED` write fails, `run_mission` attempts to persist `FAILED`, records any secondary failure by exception type, and re-raises the original terminal-write error. Added `test_failed_terminal_transition_marks_run_failed_before_reraising`, which simulates a rejected `COMPLETED` transition after `FINALIZING` and verifies the fallback `FAILED` transition. Source commit: `b60efbd3fd7f94330a4b6a77e21ed4707b3a4da9`; test commit: `eb5144234b25675f13ee032d171883c5cb00a140`. Authored, not executed.

Added `test_terminal_fallback_failure_does_not_mask_completed_write_error`: when persisting `COMPLETED` and the compensating `FAILED` transition both fail, `run_mission` preserves the original `COMPLETED` write error and records the secondary attempt only through the safe trace path. Test commit: `54f2b9f331eba429a232f84a350f74a1342af4ed`. Authored, not run.

Plan terminal-state persistence now follows the same failure boundary as Kode. If persisting `CANCELLED`, `SAFE_STOP`, `FINALIZING` or `COMPLETED` fails after the turn and TaskPlan binding succeeded, `run_planned_turn` attempts `FAILED`, traces any secondary storage failure by exception type, and re-raises the original terminal-write error. Added `test_failed_terminal_transition_marks_plan_run_failed_before_reraising` and `test_terminal_fallback_failure_does_not_mask_completed_plan_write_error` in `tests/test_harness_plan_profile.py`. Source commit: `02870ea05877f2eed98875bc2e16614e95629c0c`; test commit: `a8882f3ce0a7eb3bc871b8cd9414aca525dc9238`. Authored, not run.

Kode instrumentation is now scoped to exactly one Run. `_instrument` snapshots the Agent's original `mission`, `_exec` and `approve` instance attributes and returns a restoration callback; `run_mission` invokes it in `finally`, including when execution or terminal persistence fails. This prevents process/approval hooks that close over an earlier `_Mission` from being stacked onto a later Run using the same Agent instance. Added `test_kode_instrumentation_is_restored_before_agent_reuse`, which leaves the first Run in `POLICY_CHECK` when `FAILED` persistence is rejected, then reuses the same Agent and proves no transition is written to the old Run and the original methods are restored. Source commit: `e8a1e7dc647b3a3ed01eb092d83a5b4eb251b667`; test commit: `67c74a5abf652d35d69393f6b1b7eb989c359291`. Authored, not run.

## TaskPlan ↔ Harness Run crash-window and character-isolation hardening — 2026-12-09

The previous Plan wrapper bound `TaskPlan.run_id` only after `turn()` returned. A process crash after TaskStore had already saved a newly created plan, but before the wrapper's final binding write, could leave the durable plan attached to no Run or an older Run. The adapter also relied on `_turn_plan_ids`, although the session-scoped TaskStore must remain the source of truth when that mapping is absent.

Changes:
- Added `harness_run_scope(run_id, session_id)` in `kira/tools/tasks.py`, backed by a `ContextVar`. `TaskStore.new()` stamps the active Run ID only when the new plan's session matches the current scope. This keeps concurrent Kira/Ren/Mika turns isolated and avoids patching shared TaskStore methods.
- `ToolAgent` now passes the actual `plan.resume` flag into `run_planned_turn()`. Only an explicit resume binds and saves an existing active TaskPlan before entering `MODEL_TURN`; a fresh request cannot steal the Run binding of an older paused plan.
- Newly created plans inherit the Run ID during their owning turn, so any successful TaskStore save inside the turn already carries the correct binding.
- `ToolAgent.begin_turn()` clears `_turn_plan_ids` before each request; PlanLoop repopulates the map only for the plan participating in that turn. When that map is absent, final binding falls back to `TaskStore.latest(session)` **only when its `run_id` exactly matches this Run**. Wall-clock timestamps are not used as identity.
- Final binding is persisted even if TaskStore.new already set `run_id`; a failed save restores the previous in-memory Run ID and fails the Run closed.

Added seven Plan regressions in `tests/test_harness_plan_profile.py`:
- `test_new_task_plan_run_id_is_saved_during_the_turn`
- `test_task_plan_is_bound_before_a_resumed_turn_starts`
- `test_task_plan_run_binding_survives_a_mid_turn_failure`
- `test_task_run_scope_only_binds_the_matching_character`
- `test_task_run_scope_is_restored_after_an_exception`
- `test_latest_plan_fallback_uses_run_id_not_plan_timestamp`
- `test_fresh_turn_does_not_rebind_an_existing_paused_plan`

The Plan test inventory is now **20 methods authored, 0 run here**; Kode remains **14 methods authored, 0 run here**. Source commits: `72239b893fdcbd5cb32e6e26d2f7cb9d25fb174b` (context-local TaskStore binding), `e6fdb32b1204b43509770bd5213f06ee56951dd9` (Plan wrapper integration), `f3686fcbc3e36fa63df0ee5d6a4dda636ba6c112` (explicit-resume binding), `e89baa37fb682e8279a48299a83d243a23a09087` (ToolAgent resume propagation), `f6914a5bbe58cdfc30f84189c3ef0c6d1b4176dc` (initial three regressions), `434d4fe74eaceb9866ad1c484ec0e1fcc505096e` (character-scope and ContextVar cleanup regressions), `392bb2655005e3f378f502893a0574cfcb4254c3` (fresh-turn isolation regression), `00773de97a9029ca38389eb7fb587ab7b42ec879` (exact-Run-ID fallback), and `802394c7dc9eb711eae6b4df75ae75cc7edb8e21` (fallback regression naming). No GitHub Actions were run. Cargo/rustc and a local checkout remain unavailable; no runtime acceptance is claimed.


---

# Source: `rust/docs/RUNSTORE_MIGRATION_PREFLIGHT_KRP-015_2026-12-08.md`

# RunStore and Durable State Migration Preflight — KRP-015

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-015 implementation is not started. KRP-005 executable baseline and KRP-011–014 contracts/runtime prerequisites remain open.
**Execution:** Source inspection only; no code, database schema, dependency, lockfile or test changes; no tests, Cargo commands, Python imports or GitHub Actions.

## 1. Existing durable owners

The project already has one Rust SQLite RunStore at kira_harness_runs.db. It is the only Run-state writer and is wrapped by Python compatibility adapters. Its current schema version is 3.

Current schema:
- runs: run_id, character, status, sequence, updated_at.
- pending: one serialized pending approval/checkpoint payload per Run.
- steps: step_id/status/updated_at per Run.
- leases: resource owner and expiry.
- idempotency: key, Run ID and optional result.
- docs: named JSON/text documents with update time; TaskStore uses the name tasks.

Current APIs include create/get/apply/stop_all, put_doc/get_doc, set_step/steps, acquire_lease/release_lease, claim_idempotent/record_idempotent/idempotent_result, save_pending/pending_all/take_pending. apply and take_pending use SQLite transactions; the RunStore already refuses a database schema newer than the running binary and recovers interrupted live Runs conservatively.

## 2. Current TaskStore migration state

kira/tools/tasks.py has already migrated the canonical TaskStore payload into RunStore.docs when a RunStore is supplied. The named document is tasks and the JSON payload currently uses version 1. On load, TaskStore reads the RunStore document first; if absent, it imports kira_tasks.json. The legacy JSON file is deliberately left untouched as a rollback source.

Important existing recovery semantics:
- malformed task data is not overwritten; TaskStore sets _load_failed and retains the original file.
- running/planning tasks become paused/interrupted after restart; running/awaiting steps return to pending.
- pending confirmation is never preserved across restart; the owner must be asked again.
- a step in review becomes unmet/uncertain because full tool output is memory-only.
- persisted goal_verified booleans are cleared after restart; goal evidence must be re-observed.
- history trimming preserves active plans per session and a bounded number of completed plans.

This is a useful first migration, but it is still Python-owned serialization and policy. TaskStore's entire plans array is replaced as one document write; Run status, step status and plan document are not yet one atomic checkpoint transaction.

## 3. Other execution state

### Harness Run and approval state
- Run transitions and sequence are persisted in the runs table.
- Pending approval payload contains owner, tool, args, expiry, nonce, ticket and bounded checkpoint data. It is stored in the pending table and consumed once.
- The Python JSON PendingStore fallback (kira_harness_pending.json) remains when the native RunStore is unavailable; this must not remain a second production persistence authority.
- The current checkpoint is attached to pending approval recovery; there is no general durable Run checkpoint API/table for every in-flight turn.
- Active-time budget, turns remaining and cancellation/timer state are currently held by Python/Rust in-memory budget objects and partially encoded in the approval checkpoint; the schema does not have a dedicated durable budget record.

### Steps, leases and idempotency
- The steps table stores only step_id/status/time, not typed step input, output reference, attempt count, verifier evidence or failure/recovery metadata.
- leases and idempotency tables exist, but callers must be audited for transaction coupling with the Run/step/checkpoint updates.
- A lease expiry is persisted as wall-clock time; the new contract must distinguish persisted UTC expiry from in-process monotonic deadlines.

### Kode mission state
- Kode creates a mission-specific workspace/session and stores checkpoint.json under its session directory. The checkpoint includes messages, step count, logs, run history, baseline snapshots and plan/check/review gate state.
- Workspace files, diffs, generated artifacts and project memory are separate user/project data; they must remain in the project workspace or approved artifact store, not be copied wholesale into RunStore.
- On resume, Kode compares the current workspace to its checkpoint, invalidates stale plan/check/review gates, and requires checks/review again. This fail-closed behavior is critical.
- kode_profile instruments Kode's existing Python loop and records coarse Run transitions; KRP-014 must move the loop, while KRP-015 must preserve mission checkpoint/recovery and artifact references.

### KSE and background
- KSE profile records phases as Run steps and uses a single-writer lease and idempotency keys for stage/deliver operations.
- BackgroundQueue and scheduled work are currently coordinated by Python; durable scheduling state and owner/session scoping must be traced before it is moved.

## 4. Data that must remain outside RunStore

Do not absorb or duplicate:
- canonical Chat transcript/history and conversation metadata (Chat domain owns them);
- long-term Memory records, vector indexes, ingestion watermarks or Emotion state/relationship journals;
- Settings, provider credentials, secrets or device preferences;
- raw screen/audio capture, unbounded model output or complete project working copies;
- arbitrary provider/tool response bodies without bounded, redacted artifact references.

RunStore may retain bounded execution metadata and a minimal redacted checkpoint required to safely resume a Run. Chat transcript and Run execution context are different records with different retention/authorization semantics.

## 5. Gaps to close in KRP-015

1. Define typed durable Run/Plan/Step/checkpoint/approval/lease/budget/idempotency/recovery records and schema versions; preserve current v1–v3 rows and legacy JSON import.
2. Persist explicit character/session/conversation/profile/policy scope, while keeping typed identity ownership in KRP-011/012 and avoiding breaking the existing database schema.
3. Add a general checkpoint/recovery model that records the last safe boundary and bounded state; do not imply that an interrupted side effect can be replayed safely.
4. Add transactional operations that atomically persist Run transition + step/checkpoint/approval/idempotency/lease changes where the domain invariant requires them. Existing individual methods are not sufficient to guarantee cross-record atomicity.
5. Persist remaining turns and active-time accounting safely across restart. Use wall-clock data only for persisted expiry; never serialize a monotonic Instant.
6. Replace whole-document TaskStore writes with a versioned, bounded, validated document or normalized tables where needed. Keep the existing import-only kira_tasks.json source intact until migration and rollback are proven.
7. Move Kode mission checkpoint metadata and gate state into the durable Run boundary while leaving workspace artifacts and project files in their proper storage owner. Preserve mandatory re-observation and re-review after restart.
8. Remove production JSON fallback for pending approvals only after native RunStore availability is a hard prerequisite and migration/backup/restore is proven.
9. Add backup integrity, interrupted migration, duplicate process, concurrent writer, corruption, newer-schema rollback and idempotent rerun tests.

## 6. Safe migration order

1. After KRP-005, KRP-011–014, capture a byte-level backup and schema fingerprint of existing kira_harness_runs.db and kira_tasks.json.
2. Add additive, versioned schema migrations only; refuse unknown newer versions; never rewrite or delete the original JSON source during the first import.
3. Import TaskStore JSON idempotently into the existing RunStore docs/table and record source hash, imported version and migration outcome transactionally.
4. Migrate Kode checkpoint metadata in a separate versioned step; verify workspace path, baseline hashes, artifacts and run_id associations before accepting a resumed mission.
5. Add atomic checkpoint APIs and recovery decisions, then test crashes between every write boundary.
6. Cut production reads/writes to the Rust-owned durable APIs; preserve a verified rollback backup and do not allow two concurrent writers.
7. Delete the JSON PendingStore fallback and legacy task file only after explicit compatibility acceptance and recovery drills; the old JSON file may remain read-only during the transition.

## 7. Required verification

Use temporary real SQLite files, not only in-memory stores. Test current v1/v2/v3 migrations, future-schema refusal, TaskStore import and source preservation, interrupted import, corrupted document preservation, concurrent claims, leases/expiry, approval take-once, checkpoint bounds, Kode workspace mutation/review invalidation, crash recovery, backup restore, and rollback to the previous supported release.

Run Python Harness/TaskStore tests and Rust RunStore tests against the same temporary DB and compare observable records. Verify that only one writer exists and that Chat, Memory, Emotion and Settings stores remain unchanged. Run the broader workspace gates only after KRP-005's owner-run baseline exists.

## 8. Evidence and limits

Reviewed: kira/tools/tasks.py, kira/harness/store.py, backup.py, plan_profile.py, kode_profile.py, kse_profile.py, auto_agent.py, auto_agent_workspace.py, run_recorder.py, rust/kira_harness_core/src/lib.rs and store.rs; plus focused RunStore/TaskStore recovery tests.

No runtime test or database migration was executed. This report does not claim that existing migrations pass in the owner environment or that all Kode/background/KSE persistence callers have been enumerated. The exact local DB contents, backups, user data and untracked files are not visible in this session.

**No source code or user data was modified.**


---

# Source: `rust/docs/EVENT_STREAM_CANCELLATION_PREFLIGHT_KRP-016_2026-12-08.md`

# Runtime Events, Streams and Cancellation Preflight — KRP-016

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-016 implementation is not started. KRP-005 and the shared Kernel/domain/Runtime foundations (KRP-011–013) remain prerequisites.
**Execution:** Source inspection only; no code or schema changes, no tests, Cargo commands, Python imports or GitHub Actions.

## 1. Existing event owners

### Application EventBus

kira/app/event_bus.py currently provides one bounded Python EventBus with a maximum of 256 pending publications, FIFO sequence assignment, typed and legacy publication paths, subscriber isolation and re-entrant publication queuing. Subscriber callbacks run outside the queue lock. A full queue raises EventBusBackpressureError rather than growing without bound. close() marks the bus closed and releases subscribers/queued state.

The typed PublishedEvent protocol currently carries event_type, event_id, timestamp, session_id, request_id, payload and metadata. The Harness event contract in kira/harness/contracts/event.py is separate and carries Run-scoped sequence/status data. These are useful source contracts but are not yet one Rust Runtime event authority.

### Harness lifecycle events

kira/harness/runtime.py stores only a bounded deque of the last 256 (sequence, status) transition tuples on each RunState and invokes subscribed callbacks after each transition. It catches subscriber failures so a UI callback cannot fail the Run. This is a per-Run status projection, not a general event bus or stream.

### Legacy bridge event/stream hub

kira/ui_bridge/events.py adapts application publishers into versioned event and stream envelopes. It maintains stream sequence counters keyed by (stream_id, request_id), emits stream chunks with done state and clears sequence state on terminal completion/interruption. kira/ui_bridge/runtime.py attaches it to Chat, Settings, Vision, Kode and other Python service events. It is a transitional QWebChannel transport owner and must disappear as production callers move to Tauri IPC.

### Qt workers and cancellation

kira/ui/workers.py contains separate QThread workers for streamed requests, attachments, search, tasks, benchmarks, provider tests, Vision analysis and Ollama work. Cancellation differs by worker: some expose threading.Event, Vision cancels its router request, and some tasks are non-cancellable. These are presentation/adapter execution wrappers, not the target application scheduler.

## 2. Frozen wire contract

KRP-004 already defines the transport semantics in docs/PLATFORM_IPC_CONTRACT_V1.md:
- Events have protocol_version, event_id, event_type, timestamp and payload, with optional character/session/request scope.
- event_id is unique per published event and can support deduplication.
- Streams are correlated by stream_id and optional request_id; chunks have monotonic sequence numbers and exactly one terminal outcome. Failed/interrupted streams also close their lifecycle.
- Cancellation targets the original request_id. It is cooperative, race-safe and does not fabricate a successful stop. The original request produces one terminal outcome; if completion wins the race, it remains completed.
- Non-idempotent side effects are not automatically replayed after cancellation.

The existing bridge wraps event and stream payloads with delivery kind metadata. Tauri must preserve the frozen envelope semantics or explicitly version a transport change; do not silently flatten or rename fields.

## 3. Target single Runtime authority

Rust Runtime owns the authoritative request registry, event sequencing, stream lifecycle, cancellation tree and deadlines. Domain modules publish typed events through a single injected event port. Tauri subscribes/forwards; React renders. Neither the UI nor each domain creates its own global queue or cancellation registry.

Required responsibilities:
- typed event envelope with stable event ID/type/version, wall-clock timestamp, explicit character/session/request/run/turn scope and typed domain payload;
- one request lifecycle registry mapping request IDs to cancellation handles and terminal state;
- one stream lifecycle per stream ID, with monotonic per-stream sequence, bounded buffering, backpressure and exactly one terminal frame;
- bounded subscriber queues and isolation so a slow/disconnected UI cannot block model/tool/device owners or other subscribers;
- cancellation propagation to model providers, tools, process workers, Voice, Vision and background work, with bounded acknowledgement and explicit uncertain-side-effect outcomes;
- event deduplication/correlation without assuming global ordering across independent producers;
- redaction and payload-size limits before events enter persistent diagnostics or leave the Runtime;
- explicit character/session scope on every character-owned event; no inference from the active tab.

Use KRP-011's injected wall-clock and monotonic deadline abstractions. Persist wall-clock timestamps/expiry where required; never serialize monotonic instants. Reuse the same cancellation/deadline authority for Run execution and request/stream lifecycles rather than adding a second Run timer or scheduler.

## 4. Queue and backpressure policy

Define separate bounded limits for event notifications, stream chunks and large tool/model output based on measured workloads. The policy must be explicit:
- low-volume lifecycle events must not be silently dropped; when a subscriber is full, disconnect/resync or return an observable backpressure error;
- high-volume stream chunks may be coalesced only where the domain contract permits it; never reorder chunks or drop the sole terminal frame;
- each subscriber has independent buffering and sequence tracking; a slow React view cannot block other subscribers;
- producer queues have hard memory bounds and a deterministic overflow outcome;
- reconnect/resubscribe supports a cursor or bounded snapshot where the product requires continuity; do not promise replay if the producer does not persist events;
- terminal events are reserved/delivered even during cancellation and shutdown, and no data frame follows terminal.

## 5. Migration map

- kira/app/event_bus.py: one Rust Runtime event publisher/subscriber contract; remove legacy Python bus after all consumers migrate.
- kira/core/interfaces/application_module.py PublishedEvent: map to KRP-011 Kernel event metadata and KRP-004 IPC v1 envelope; keep domain payload types in owning crates.
- kira/harness/runtime.py RunState.events and callbacks: Rust Run transition/event stream, using the same Run authority from KRP-014.
- kira/ui_bridge/events.py and runtime.py: thin Tauri event/stream adapter; remove QWebChannel-specific hub and Python attachments.
- kira/ui/workers.py QThread workers: Rust task/process/device owners with typed progress streams; Qt thread wrappers deleted per feature slice.
- threading.Event, Timer, provider cancel and worker-specific stop methods: shared Kernel cancellation/deadline token propagated through model/tool/process/device ports.

Do not port Qt QThread classes one-for-one into Rust. Port the owning work/lifecycle contract into the appropriate domain/runtime service; Tauri and React should not own background scheduling.

## 6. Required correctness tests

- concurrent publishers produce stable per-producer/per-stream sequence with no duplicate terminal frame;
- full queue and slow subscriber produce bounded, observable backpressure without blocking unrelated subscribers;
- subscriber panic/error is isolated and does not terminate the Runtime or corrupt sequence;
- stream completion, failure, cancellation and timeout races yield exactly one terminal outcome;
- late provider/tool callbacks after terminal are ignored and audited, not delivered as post-terminal chunks;
- cancellation before admission, during model call, during tool execution, during process wait, during Voice/Vision work and during shutdown;
- completion wins race correctly when it reaches terminal before cancellation is admitted;
- uncertain non-idempotent side effects are marked for reconciliation and never blindly replayed;
- explicit character/session/run correlation prevents Kira/Ren/Mika cross-delivery;
- reconnect and subscriber removal release buffers/handles; no leaked stream registry entries;
- terminal delivery is preserved under backpressure and shutdown deadlines;
- secrets, credentials, raw audio/screen frames and unbounded provider/tool outputs are never exposed in ordinary event payloads.

## 7. Verification boundary

This is a source-derived preflight only. No queue stress, cancellation race, provider interruption, QThread shutdown, Rust test or Tauri/React integration was run. KRP-005 remains blocked and KRP-016 implementation must wait for the shared Kernel and Runtime boundaries. No code was changed.
