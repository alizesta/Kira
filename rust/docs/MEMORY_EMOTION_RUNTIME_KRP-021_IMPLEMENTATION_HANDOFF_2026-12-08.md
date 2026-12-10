# KRP-021 — Rust Memory and Emotion Runtime Integration

**Status: implementation in progress; executable verification is pending.**  
**Branch:** `new-main`  
**Owner:** `@Hana`  
**Scope:** integrate the existing `kira-memory-engine` and `kira-emotional-engine` into the one `kira_app::Runtime`. This is not a new domain implementation and does not add a second runtime or scheduler.

## Files changed

- `rust/kira_app/src/memory_emotion.rs` — typed domain errors, Runtime services, per-character Emotion and Memory handles, recovery, committed observation and history-backfill APIs, CRUD/forget/context/retrieval APIs, bounded queue and single Memory work worker, provider binding and shutdown.
- `rust/kira_app/src/memory_embedding.rs` — deadline-aware embedding contract/port, vector validation and bounded off-caller provider requests.
- `rust/kira_app/src/lib.rs` — exports the two application modules.
- `rust/kira_host/src/bootstrap.rs` — wires the real legacy Emotion source files and exact prior storage roots into the one Runtime. Emotion uses `DATA_DIR/emotion_runtime`; legacy sidecars use `DATA_DIR/rust_feedback_shadow`; Kira uses `kira_emotional_state.json` / `kira_mood.json`; Ren and Mika use `characters/<id>/emotional_state.json` / `legacy_mood.json`; Memory receives `DATA_DIR` as its root so its existing engine continues to open `memory_v3/<id>/memory.sqlite3`. It also resolves each built-in Emotion profile's display name and baseline traits from the Runtime-owned Character Profiles handle during recovery; Emotion declares a lifecycle dependency on `character_profiles`, so it cannot import learned traits against an empty or stale baseline.
- `rust/kira_host/tests/memory.rs` — adds a host-level regression that seeds the previous Kira Emotion files, verifies the imported memory becomes visible, verifies original files remain, asserts both native database paths, and restores Ren's canonical schema-v5 sidecar from the historical `rust_feedback_shadow` directory.
- `rust/kira_app/Cargo.toml`, `rust/Cargo.lock` — add the existing Emotion and Memory domain crates to `kira-app`; lockfile package dependencies reconciled with the current app manifest.
- `rust/emotional_engine/src/legacy_restore.rs` — moves validated sidecar restore into a native, Python-independent module.
- `rust/emotional_engine/src/lib.rs` — exports the native legacy-restore API and already-existing persistence/import modules needed by the app owner.
- `rust/emotional_engine/src/python_bridge/functions.rs`, `rust/emotional_engine/src/python_bridge.rs` — keep the old bridge entry point as a compatibility re-export; the new application owner imports the native API from the crate root rather than depending on Python bridge code.

No Python production caller was switched or deleted in this task yet; caller cutover and exact legacy-wrapper deletion remain part of the owning migration sequence after parity and integration tests.

## Ownership and behavior implemented

### One Runtime and deterministic lifecycle

`MemoryEmotionServices::register_into` registers one `EmotionService` and one `MemoryService` into the supplied `RuntimeBuilder`, returning handles to those exact service instances. Both implement the existing `Service` recovery/start/stop contract. No independent Runtime, RunStore, service graph or Timer is created.

### Emotion

Each registered character has its own `SelfAwarenessRuntime` behind its own mutex; there is no shared Emotion-state lock serializing Kira, Ren and Mika. The host resolves saved profile names and baseline traits from the existing Character Profiles service after that service has recovered and before Emotion imports any legacy learning state. User-message observations, assistant replies, model signals, typed feedback events, emotional-memory events, projection advance, view, baseline traits, memory recall, snapshot export and snapshot restore all use the existing Rust transition engine.

State-changing calls stage a candidate generation, persist the candidate to the existing journaled SQLite checkpoint, and publish it only after persistence succeeds. Event IDs are explicit and validated by the domain engine. No active-tab or global-character inference is used.

Recovery order is: existing journaled SQLite checkpoint; validated native sidecar candidate; explicitly supplied legacy runtime/mood source files through the existing Rust importer; otherwise a new registered character state. The original sidecar/legacy files are retained. A present but invalid sidecar, a SQLite database without a recoverable checkpoint, or a future-dated checkpoint fails closed and never gets replaced with an empty state.

### Memory

Each character has one existing `MemoryStore` handle. The registry lock is held only long enough to acquire a per-character operation lease; SQLite work happens after that lock is released. Explicit APIs cover committed observations, context construction, lexical/hybrid retrieval, notes/items CRUD, forget-current-conversation, forget-all and history watermark, summary maintenance, expired-item archival, initiative candidates, model-fact ingestion, writer cursor, and vector-index state.

Chat history remains owned by Chat. The Memory API accepts explicitly scoped, bounded pages from Chat; it never opens or copies the Chat transcript itself. Backfill validates strictly increasing numeric message IDs, stores each processed message idempotently, and advances the Memory watermark only after that message transaction commits. A crash between observation and watermark update replays safely.

One bounded Memory work queue owns committed observation, history-backfill, flush-barrier and vector-index work. The queue is bounded by both job count and aggregate payload bytes. Overflow is returned as a typed error; callers can recover by replaying the durable Chat history. Per-character vector requests are coalesced. The single worker yields between vector batches so queued observations/backfill for other characters can proceed. It is not a second Scheduler or RunStore. Asynchronous observation now uses the committed Chat row's persisted timestamp, not the worker's later execution time; this preserves retention age and event chronology under queue delay.

### Embedding boundary

Memory does not read Settings or credentials. An external Settings/Provider adapter supplies a validated, per-character `MemoryEmbeddingBinding` containing model tag, index version, batch bounds, flat-index cap and an embedding port. Query embedding receives the caller's parent `Deadline`; if the provider is unavailable, malformed, expired or fails, hybrid retrieval falls back to the existing lexical ranking. Vector indexing is bounded and owned by the single Memory worker. Provider calls execute off the caller thread with a cap of two outstanding requests per binding; a provider that ignores its cooperative deadline cannot block Chat or create unlimited detached work.

### Shutdown and persistence

Emotion and Memory close admission, drain active operations within a finite shutdown budget, then persist/backup character stores. Memory drains queued observations/backfill and stops vector work before taking backups. If shutdown exceeds its budget, it reports the condition and skips backup rather than snapshotting a store while a worker may still be modifying it. Unfinished Chat-derived work remains replayable from Chat history; undrained vector rows remain durable in Memory SQLite for a later index pass.

## Data and compatibility

- Existing Emotion checkpoint schema and existing Memory store/schema remain owned by their current Rust engines; this integration does not create a replacement database.
- Legacy Emotion sidecars and runtime/mood files are read through the existing verified import/restore paths. The host composition root now passes the exact paths used by `kira/emotion/rust_runtime_integration.py` and `kira/mood.py`; source files are not deleted or rewritten.
- The host now passes the original `DATA_DIR` to `MemoryStore::open` rather than a new `DATA_DIR/memory` subdirectory, preserving the established `memory_v3/<character>/memory.sqlite3` layout.
- Chat transcript storage is unchanged and remains Chat-owned. Memory receives explicit committed rows, IDs, timestamps and host-local observation flags.
- Character scope is explicit on every application operation. Kira, Ren and Mika have independent Emotion state and Memory stores.
- Unsupported custom character IDs are rejected by this integration because the existing Memory store itself only supports its current Kira/Ren/Mika identity contract. This is intentionally not a widening of the underlying storage contract.
- Provider credentials and settings do not cross into Memory; the Settings owner supplies immutable embedding bindings.

## Tests authored (not yet executed)

Unit tests were added in `memory_emotion.rs` and `memory_embedding.rs` for:

- one Runtime recovering/starting/stopping both owners and re-opening persisted character data;
- Emotion profile-provider dependency ordering and preservation of per-character baseline traits;
- Emotion state/lock isolation across characters, model-signal de-duplication, feedback, emotional memory and snapshot round-trip;
- legacy Emotion source-file and sidecar one-time restore, retaining the original sources, and failing closed on invalid legacy data;
- Memory observation idempotency, CRUD, forget semantics, summary/backfill watermark, replay and character isolation;
- observation-queue flush, coalescing, job-count and aggregate-byte backpressure, shutdown drain, timeout behavior, pending-vector replay and preservation of the original committed-message timestamp;
- per-character vector indexing, provider result shape validation, hybrid retrieval, lexical fallback and deadline behavior.

**Execution result:** not run. The current agent/container environment has no `cargo`, `rustc` or `rustfmt` executable and no local Kira checkout. GitHub Actions was not dispatched for this task. No compile, test, Clippy, formatting or Windows result is claimed.

## Required acceptance before marking KRP-021 complete

1. Run `cargo fmt --all --check` and fix only formatting in the KRP-021-owned files.
2. Run `cargo test -p kira-app --locked` and `cargo clippy -p kira-app --all-targets --locked`.
3. Run focused `kira-emotional-engine` and `kira-memory-engine` tests plus `cargo test --workspace --locked`; triage pre-existing workspace failures separately.
4. The host paths are now source-matched to the previous Python production adapters; still verify them against the actual installed user's data directory on Windows before production cutover.
5. Wire the Settings owner’s per-character embedding bindings and the Chat owner's committed-message/backfill calls; keep both authorities outside Memory. The worker-side timestamp handoff is now source-correct, but the production Chat caller still must submit the committed rows. The host now reads saved profile baselines through the Runtime dependency; confirm the actual Windows profile registry values on the owner's installation.
6. Verify real SQLite backup/restore, repeated startup/shutdown, cancellation and injected failures on the supported Windows environment.
7. Only then mark the tracker row `[x]`. Until these gates have actual results, the tracker stays `[~]`.

## Continuation commits
- `6f0da535ef488098843d9a70c100a8faf4de65a2` — resolve Emotion profiles from the Runtime-owned Character Profiles service with an explicit lifecycle dependency.
- `956f603eabf1b7fb6aa3e40bb6c2a725496917f6` — host supplies saved per-character display names and baseline traits during Emotion recovery.


- `36fd2158cb8bd2c4267e33ac7a060f1b515e930b` — production Emotion/Memory data-path correction in the host.
- `a23ee689da26231af97b6e834e3eb5c8474dc7ae`, `72e4de66b0dffd89581c34b5a35c6a71e33e9c8c`, `1b70b33365c34590cf8dad8c3c8279374be79e49` — host migration regression, current-time fixture and historical sidecar path.
- `9bd2b51fca36003dd5cdced69997608e01bc7975` — preserve original Chat timestamps in asynchronous Memory ingestion and assert the persisted fact timestamp.
- `e7e7622518ddce3dbfe6df98171b45d58cc7ccf7`, `dabe3e1bedc1cae8bf75653ad6f51eb3c65ca2c9`, `84b88851911521775447e06e37a3c18931c183aa`, `f9bbfc152dfd3f096a95c7a17b958e21dd706a55` — handoff/tracker evidence updates.

These are source and regression-test commits only. The test commands above have not been executed.

## Rollback

Revert the KRP-021-owned integration commits and the native legacy-restore extraction/re-export changes together. No user data or schema was changed by source edits; runtime migrations remain additive and preserve legacy inputs. Do not remove the original Python Memory/Emotion owners until the production callers have switched and parity has been verified.
