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
