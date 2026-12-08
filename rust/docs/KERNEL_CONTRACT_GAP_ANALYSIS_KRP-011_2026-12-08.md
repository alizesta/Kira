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
