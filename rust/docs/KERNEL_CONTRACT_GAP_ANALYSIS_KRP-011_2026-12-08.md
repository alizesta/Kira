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
