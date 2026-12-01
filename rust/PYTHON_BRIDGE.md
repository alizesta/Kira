# Python ↔ Rust bridge contract

## Production ownership

The production emotion path uses one native Rust aggregate per character. After first-access migration, Rust is authoritative for deterministic emotional decisions and state. The Python layer is an application adapter; it must not calculate emotion state, maintain a second authoritative state, or silently fall back after a Rust error.

| Responsibility | Owner |
|---|---|
| Classification, validation, emotion/behavior transitions, decay, energy, relationship and initiative policy | Rust |
| Emotional memory, learning, self-model evidence acceptance and reflection limits | Rust |
| Emotion tag parsing/normalization, library/config schema validation and resolution | Rust |
| Emotional prompt-state composition and behavior decision | Rust |
| Aggregate schema, snapshots, persistence, recovery, rollback and per-character storage | Rust |
| Model/provider/audio calls, raw tool-result collection, application lifecycle and OS integration | Python |
| Model transport cleanup, user/body metadata extraction, typed DTO handoff and timestamp supply | Python |
| Prompt prose outside the emotional-state block, avatar asset selection/rendering and Qt/UI | Python |

The Python compatibility facade may format Rust projections for existing callers. Such formatting is not a second decision engine. Model-emitted tags and tool results are untrusted proposals; Rust validates scope, provenance, vocabulary, confidence and bounds before accepting state.

## Native boundary and runtime lifecycle

- The PyO3 module is kira_emotional_engine; python_bridge.rs owns the wrappers while domain modules remain PyO3-independent.
- SelfAwarenessRuntime is the character-scoped aggregate facade. Every character-owned call is supplied with a validated character_id.
- Python's kira/mood.py binds the active character context and sends canonical, timestamped events through kira/emotion/rust_runtime_integration.py.
- On first access, the adapter checks for an interrupted authority marker and asks the native facade to recover the newest valid acknowledged aggregate before exposing the character.
- A Rust error after authority activation propagates to the caller. There is no Python emotional-engine fallback.
- Kira, Ren and Mika have independent aggregate instances, sidecars, recovery markers and rollback state. Shared code/configuration does not imply shared mutable state.

## Persistence, recovery and rollback

Rust owns the emotional snapshot envelope, schema/version validation, candidate selection, recovery and rollback decisions, and the sidecar file operations in rust/emotional_engine/src/persistence.rs through the PyO3 facade. Python supplies the application data directory and validated character identifier; it does not deserialize or edit emotional state.

The bridge exposes native operations for:
- Saving the current aggregate as a versioned per-character generation.
- Restoring the newest valid primary/recovery generation without partially applying a rejected candidate.
- Recovering an interrupted authority transition from its marker and acknowledged generation.
- Capturing and restoring a durable pre-transition rollback point.
- Reading/writing/clearing authority and rollback markers, and sealing a recovery generation.

State-changing canonical events, emotional-memory writes and Self-Model evidence mutations (tool observations and user-confirmed capability evidence) are persisted at their mutation boundary. Semantic snapshots also persist time-driven expiry/progression before returning. Therefore shutdown does not own the only save point: a graceful-shutdown checkpoint is not required for durability, although normal application shutdown must still release its resources. Startup recovery is mandatory and fail-closed.

## Failure and compatibility rules

- Invalid character IDs, cross-character payloads, malformed snapshots, unsupported schemas, impossible timestamps and invalid numeric values fail explicitly.
- Restore validates the candidate before replacing the active aggregate. A failed candidate leaves the current in-memory state unchanged; recovery can try the next validated generation.
- Legacy Python emotion files are migration inputs only. The native importer reads and converts them; the Python adapter supplies paths and immutable profile/config inputs.
- A Rust persistence, classification, decision or projection failure must be surfaced. It must not be hidden by a neutral/default Python result.
- Snapshot schema compatibility and migration behavior are defined in the Rust persistence and aggregate modules; do not infer acceptance from the existence of compatibility code.

## Runtime verification status

Source-level integration and ownership are implemented. The repository owner is responsible for local tests and Windows runtime acceptance. No test, Cargo build, PyO3 import, parity run, crash-injection test or Windows restart test is claimed by this document.

Owner acceptance checklist:
1. Build the native extension with the supported Windows toolchain and import it in Kira's target virtual environment.
2. Run the Rust workspace checks and the relevant Python/native integration suites.
3. Verify first-access migration and restart recovery for Kira, Ren and Mika.
4. Verify simultaneous operations and strict storage/state isolation across all three characters.
5. Exercise invalid/corrupt primary snapshots, recovery-generation fallback and interrupted authority markers.
6. Exercise per-character rollback and confirm another character is unchanged.
7. Launch Kira, send/receive messages, observe emotional prompt/avatar projections, close normally, relaunch and confirm the recovered state.

The source cutover is not equivalent to a runtime PASS. Record actual owner-run results separately from source implementation status.


## Long-term memory native boundary

The long-term memory engine is a separate PyO3 extension, `kira_memory_engine`, built from `rust/memory_engine` by the same `scripts/build_rust_extension.bat` used for the emotional engine. The updater rebuilds and installs both wheels whenever Rust memory sources or the memory adapter/migration inputs change. A failed native build is an update failure; the updater does not report success or fall back to Python memory logic.

- `MemoryEngine(data_dir, character_id, timeout_ms=250)` owns exactly one validated character database under `memory_v2/<character_id>/`.
- Blocking database/domain calls release the GIL. Read operations use a bounded detached worker and raise Python timeout/storage/validation exceptions rather than silently switching stores.
- `kira/services/memory_service.py` is the only application-facing contract. It keeps the established list/edit/delete/forget/observe/prompt methods and routes memory decisions, persistence, retrieval, lifecycle and prompt composition through Rust.
- The system-prompt block uses Rust hybrid retrieval (BM25 + optional vector RRF), pinned identity facts, the configured `memory_top_k`, and the Rust budget-aware formatter. Python supplies the latest user query and an optional provider-generated query vector; query embedding has a 120 ms chat-path budget and falls back to lexical retrieval.
- Python retains only chat-row access, local timestamp/style-probe inputs, embedding provider calls/cooldowns/usage reporting, the model-writer prompt/call, and route-specific prompt-budget calculation.
- Initialization, live observation, and history backfill run in background workers. History backfill supplies at most 500 eligible chat rows per batch (user turns and complete assistant replies). Rust commits processed-message IDs and the per-character watermark. Shutdown drains workers and checkpoints/verifies a backup for each opened character database.
- The first open performs a read-only import of legacy persona JSON, per-character voice JSON, evidence SQLite facts/evidence/summaries/habits/quarantine and legacy cursors. Native writes are idempotent by legacy origin key; evidence and quarantine are deduplicated. The migration marker is written only after native fact/evidence/summary/voice/quarantine/habit counts are verified. Legacy source files and databases are never opened for writing.
- The optional `scripts/memory_shadow_parity.py` compares the native retrieval result with the frozen retrieval fixture in an isolated temporary database. It is owner-run and is not part of startup.

A slow/failed prompt read is logged and produces an empty memory block for that turn. Management operations deliberately propagate native errors. No Python implementation remains on this production service path; retired Python persona/evidence implementations are removed under Memory Task 6.

### Startup and graceful shutdown

The Memory application service is registered through `ServiceModule` and started with the application module graph. Each character engine is opened on demand; opening verifies the database identity and integrity and completes the repeatable read-only legacy import before caching the engine. ModuleManager shutdown runs in reverse creation order, so Memory is stopped after the services that consume it.

On stop, `MemoryServiceAdapter` rejects new background scheduling, waits up to 15 seconds for active initialization, observation, history-backfill, vector and query-embedding workers to finish, then calls `MemoryEngine.checkpoint_and_backup()` for every opened character. The PyO3 method releases the GIL and delegates to Rust `MemoryStore.checkpoint_and_backup`, which performs `wal_checkpoint(TRUNCATE)` and creates a verified rotating online backup. A drain timeout or failed backup is surfaced; the service does not claim a successful shutdown checkpoint. Queued observations that could not start are recoverable from durable chat history on the next startup via the native history watermark. Disposal releases the cached native handles.

### Owner acceptance checklist (not agent-executed)

1. Build both release PyO3 wheels on supported Windows Python 3.11/3.12 with Rust 1.85+ and verify native imports.
2. Compare frozen normalization, extraction, ingestion, retrieval and fixed-store prompt-block fixtures against Rust output; record every intentional deviation in `PARITY_MATRIX.md`.
3. Run concurrent Kira/Ren/Mika isolation checks for observe, retrieve, prompt, edit, forget, migration and restart.
4. Run transaction crash-injection, damaged-primary preservation, verified backup restore and shutdown-checkpoint recovery checks.
5. Run repeatable read-only migration against a copy of real legacy data and verify category/evidence/quarantine counts and unchanged source files.
6. Run the synthetic 1k/10k/100k retrieval benchmark and record p50/p95 against the architecture targets.

These are owner-run acceptance gates. Source review and the presence of test/benchmark code are not test or runtime passes.
