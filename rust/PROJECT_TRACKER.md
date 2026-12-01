# Kira Rust — Migration Tracker (Emotion & Memory)

> **Active Branch:** `new-main`
> **Last Updated:** 2026-12-01
> **Scope:** Finish and harden the Rust ownership of (1) the emotion/self-awareness system and (2) the long-term memory module, and give both a shared structure. The earlier migration tasks are complete at source level and have been removed from this tracker; only remaining work is listed.
> **Naming:** Emotion work is `Emotion Hardening Task N`; memory work is `Memory Finalization Task N`; cross-cutting structure work is `Structure Task N`. Groups are independent unless a task states a dependency.
> **Ordering note:** `Structure Task 1` (shared crate) should land before `Emotion Hardening Task 3` and `Memory Finalization Task 4` so that persistence/store code is not rewritten twice. `Structure Task 3` part (b) must land before `Emotion Hardening Task 5`.
> **Designs:** Memory target design: [`MEMORY_ARCHITECTURE.md`](MEMORY_ARCHITECTURE.md). Emotion ownership boundary: [`ARCHITECTURE.md`](ARCHITECTURE.md) (current-state contract).

## Mandatory Tracker & Agent Rules

1. **Single Source of Truth:** Every agent MUST read this tracker before starting a task and update its status. Claim a task before coding with `[~] - @Agent`; do not work on an already claimed task without coordination.
2. **Branch Discipline:** Work on the designated working branch `new-main`. Never commit directly to `main` or the legacy `کیرا-rust` branch. Do not create extra branches or repository copies unless explicitly requested.
3. **Targeted Scope:** Read only files directly relevant to the assigned task. Do not make unrelated refactors or change unrelated behavior.
4. **Strict Character Isolation:** All emotion, memory, profile, persistence, and recovery operations MUST be scoped by `character_id` (`kira`, `ren`, `mika`). Cross-character leakage is a critical defect.
5. **Rust Quality:** Do not use `.unwrap()` or `.expect()` in non-test Rust code. Do not leave `todo!`, `unimplemented!`, placeholders, or incomplete implementations.
6. **Testing Is Owner-Managed:** The repository owner performs and is responsible for running tests and runtime verification. Agents MUST NOT run local tests, CI, or GitHub Actions for these tasks unless the owner explicitly requests it. Agents must not claim tests passed when they were not run.
7. **Completion Approval:** Once implementation and code review are complete, the agent marks the task `[x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING PENDING`. Do not leave a task in progress solely because owner-run tests are pending. Record any known verification limitation directly in the task status, not as a separate historical report.
8. **Concise Updates:** Keep task descriptions and status updates short and factual. Do not append investigation diaries, progress reports, or duplicate handoff histories to this tracker.
9. **Dependencies & Interfaces:** Inspect existing module declarations and public interfaces before changing signatures. Record any new Cargo dependency in the relevant task before adding it.
10. **No Unrequested UI/3D Scope:** Keep avatar rendering, animation, Qt/UI, and other presentation work in Python unless a task explicitly requires otherwise.

---

# PART A — EMOTION / SELF-AWARENESS

## Emotion Agent Brief (current state, read before any Emotion Hardening Task)

**Verification note:** written from reading `rust/ARCHITECTURE.md`, `rust/emotional_engine/Cargo.toml`, `src/persistence.rs`, `src/runtime.rs`, `src/self_awareness.rs`, `kira/emotion/rust_runtime_integration.py` and file listings of `rust/emotional_engine/src` and `kira/emotion`. NOT read in detail: `python_bridge.rs`, `emotional_engine.rs`, `events.rs`, `behavior.rs`, `memory.rs`, `introspection.rs`, `learning/`, `legacy_import.rs`, `kira/emotion/rust_self_awareness_shadow.py`, `kira/mood.py`. Nothing has been built or run (owner verification waiver); source implemented is not runtime-confirmed.

**1. Where things are**
- Crate `rust/emotional_engine` (`kira-emotional-engine`, lib `kira_emotional_engine`, `pyo3 0.30.1`, `serde`, `serde_json`, rust-version 1.85; extension feature `python-extension`).
- Source sizes (bytes): `python_bridge.rs` 49k, `self_awareness.rs` 42k, `runtime.rs` 32k, `emotional_engine.rs` 29k, `legacy_import.rs` 26k, `persistence.rs` 25k, `emotion_library.rs` 22k, `events.rs` 22k, `behavior.rs` 20k, `memory.rs` 18k, `classifier.rs` 14k, `introspection.rs` 14k, `aggregate_snapshot.rs` 12k, `relationship.rs` 10k, `emotion_prompt.rs` 9k, `learning.rs` 8k, `emotion_parser.rs` 6k, `identity.rs` 6k, `snapshot.rs` 5k, plus `emotional_engine/`, `introspection/`, `learning/`, `memory/` submodule directories.
- Python adapter (`kira/emotion/`): `rust_runtime_integration.py` 27k (class `RustMoodShadowIntegration`), `rust_self_awareness_shadow.py` 35k (class `RustSelfAwarenessShadow`), `rust_authority.py` (`RustAuthorityGate`), `rust_director.py`, `rust_policy.py`, `rust_self_model_observer.py`, `lifecycle.py`, `parser.py` (model-tag syntax only), `library.py`, `schema.py`; plus `kira/mood.py` (21k), `kira/character/decision.py` (wording only), `kira/character/traits.py` (baseline constants).
- Aggregate: one `CharacterState` per character inside `CharacterRegistry` (profile, emotional engine, self-model, emotional memories, learning). Facade: `SelfAwarenessRuntime` (`self_awareness.rs`), exposed to Python through `python_bridge.rs`.

**2. Persistence today (what Emotion Hardening Tasks replace)**
- Directory `DATA_DIR/rust_feedback_shadow/`; per character: `<id>.self_awareness.shadow.json` (+ `.bak`), `<id>.authority.rollback.json`, `<id>.authority.active.json`, `<id>.authority.disabled.json`.
- Layers: sidecar envelope schema 2 → aggregate schema 4 → nested character snapshot v3 whose emotional engine/config are JSON strings inside the JSON. Legacy sidecar schema 1 is still readable. Writes are atomic (temp file, fsync, replace via `MoveFileExW` on Windows), keep one backup generation, refuse to overwrite when both copies are invalid or when a newer generation exists, read back and compare after write; 32 MiB read limit.
- `authoritative_snapshot()` in Python calls `production_snapshot` and then `save()`; every save loads/parses both files, writes backup and primary, and reads back (a semantic read causes disk writes).

**3. Guarantees to preserve (do not weaken)**
- Every API takes a validated `CharacterId`; all accessors check scope; registry never shares state across characters.
- `CharacterState::apply_event` stages engine/learning/memories/self-model on clones and commits all-or-nothing; duplicate `event_id` is a no-op; stale or foreign-scope events are rejected; LLM output is a proposal only.
- Time is explicit on every state-changing call; time never moves backward; reset is per-character and clears emotion, relationship, learning, memories and self-model together.
- Self-model: `Verified` needs timestamped evidence IDs; counter-only legacy evidence is downgraded to `Unknown`.

**4. Constants that must stay (see `ARCHITECTURE.md`)**
- Half-lives: emotion 22 min, behavior 55 min; per-character decay rates Kira 0.8, Ren 1.0, Mika 1.4; energy recovery 0.0032 points/s; active-emotion hysteresis 8 points.
- Learning: band ±0.12 around baseline, threshold 2, cooldown 8 h (strict `<`), per-update cap 0.012, minimum evidence confidence 0.8, 16 history versions.
- Emotional memory: kinds interaction (TTL 45 d) / character-emotion (TTL 90 d), cap 120, reinforcement +4 capped at 100, recall score impact×0.22 + 14-day recency half-life + 5 signal bonus + 24 per token overlap, strict threshold > 8.
- Model-signal default weight 0.6, default reply intensity 35.0; self-model evidence cap 128, per-estimate evidence ids 16, reflection hint TTL 3600 s.

**5. Problems found in the audit (the tasks below fix them)**
- Python keeps a vestigial authority/shadow state machine (gates, acceptance dict, active/disabled/rollback markers, `set_authority_enabled(False)` prohibited) and "shadow" names in production paths/files.
- Concurrency is in Python (per-character `RLock`, `WeakValueDictionary`, lock-order comments); Rust runtime is `&mut self`.
- Saving on every read, whole-aggregate JSON rewrite, stacked schemas, JSON strings as the PyO3 payload format.
- `self_awareness.rs` builds the production DTO (energy labels, 16/20 thresholds) and contains self-model evidence policy and magic numbers (3600, 16, 128, 280, 64, 180); files exceed the 150–400-line rule (`python_bridge.rs`, `self_awareness.rs`, `runtime.rs`, `emotional_engine.rs`).
- Per-character profile table (reaction tempo, absence sensitivity, ambiguity handling, momentum/recovery, hysteresis) is still "TBD — owner approval"; tuning must not be invented.

## Emotion Hardening Task 1 — Remove Authority/Shadow State Machine; Rust-Owned Lifecycle
**Status:** [x] CODE COMPLETE — OWNER TESTS / REAL-DATA VERIFICATION PENDING (2026-12-01)

**Implementation completed**
- Removed the Python RustAuthorityGate, acceptance-gate API, authority marker helpers, interrupted-authority recovery path, and their dedicated module.
- Added Rust-native open_character_json and close_character lifecycle APIs. Open restores the newest valid generation or performs native legacy import when no Rust generation exists; restore failures fail closed.
- Moved production persistence to data/emotion_runtime/<character>.emotion.json. Rust reads the former rust_feedback_shadow directory and *.self_awareness.shadow.json filenames as migration-only sources, writes the new generation, and never deletes or modifies legacy files.
- Added an application shutdown hook that flushes every opened character through Rust.
- Replaced the Python production facade/module with RustEmotionRuntime; retained the explicit native previous-generation restore API.
- Replaced obsolete authority-gate tests with adapter lifecycle coverage. Tests were not executed, per the owner’s testing workflow.

**Owner verification still required**
- Build/import the PyO3 extension and run the relevant Rust/Python tests.
- On real data, verify Kira, Ren, and Mika each restore their latest state and that legacy files remain byte-for-byte untouched.
- Verify orderly shutdown writes the current generation and that a failed open/flush surfaces an explicit error without Python fallback.

**Scope**
- Delete the Python authority gate (`RustAuthorityGate`, required-gates/acceptance dict, `set_authority_enabled`, active/disabled/rollback-journal markers, `recover_interrupted_authority`) and every code path that exists only for them.
- Move open/recover/close into Rust: opening a character restores the latest valid generation (or imports legacy once), explicit "restore previous generation" stays a Rust API, and shutdown flushes state. Python only calls open/close.
- Remove "shadow" from production names (classes, module names, `rust_feedback_shadow` directory, `*.self_awareness.shadow.json`): rename with a one-time migration that reads the old locations and never deletes them automatically.
- Preserve the existing safety behavior: failures surface as explicit errors; no Python emotion fallback.

**Acceptance criteria**
- No authority-state, gate, acceptance or marker logic remains in Python.
- First start after the change restores the same character state as before (verified by owner on real data); old files remain untouched.
- Every public Python adapter method either maps 1:1 to a Rust call or is removed.

## Emotion Hardening Task 2 — Rust-Owned Concurrency
**Status:** [x] CODE COMPLETE — OWNER TESTS / BUILD VERIFICATION PENDING (2026-12-01)

**Implementation**
- `PyCharacterState` owns its own `Arc<Mutex<CharacterState>>`; state operations run through `Python::detach`.
- `PySelfAwarenessRuntime` resolves a validated character ID to its own `Arc<Mutex<SelfAwarenessRuntime>>`. The registry `RwLock` is used only to clone/create handles and is released before native work; distinct characters therefore have distinct state mutexes.
- Stateful and CPU-heavy PyO3 calls release the GIL. Rust lock ordering is documented: resolve/clone under registry lock, release it, then acquire only the selected character mutex; never reacquire the registry while holding a character mutex.
- Removed Python `RLock`, `WeakValueDictionary`, mood transition locks and lock-order workarounds. `mood.py` has no state locks. Integration retains a short registry-only `Lock` and per-character `Event` solely to prevent duplicate runtime construction; neither is held across native calls.
- Added Rust regression test `runtime_registry_uses_one_lock_per_character` to verify same-character lock identity and cross-character lock independence.

**Verification**
- Static source review completed: no stale Python RLock/WeakValueDictionary/transition-lock references; no old single-runtime field references; Rust delimiters balanced; per-character isolation regression test present.
- Cargo build/import and tests were not run, per owner-managed verification rules. Owner must run the new Rust test plus the relevant extension build/import and application concurrency checks before approval.

**Depends on:** Task 1 (may be claimed together with it by one agent).

**Scope**
- Make the PyO3 runtime thread-safe internally (one lock per `CharacterState`, no global lock); release the GIL during native calls; define and document lock ordering inside Rust.
- Remove all Python `RLock`/`WeakValueDictionary`/lock-order workarounds in `kira/emotion/` and `kira/mood.py`.

**Acceptance criteria**
- Concurrent operations on different characters never block each other; operations on one character are serialized by Rust.
- Python contains no lock around emotion state.
## Emotion Hardening Task 3 — Persistence: Reads Do Not Write; Journaled Storage
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD / IMPORT / TEST / REAL-DATA VERIFICATION PENDING (2026-12-01)

**Implementation completed**
- Added a per-character SQLite store with WAL, foreign-key enforcement, schema and character-scope validation, atomic checkpoint+journal transactions, a 4,096-record journal bound, and verified rotating backups.
- SQLite is now the primary open/restore/save path. Existing schema-1/2 sidecars and aggregate-4 payloads remain read-only migration sources; migration writes a verified SQLite generation and leaves every legacy file untouched.
- Read-only checkpoint loads use SQLite read-only mode. Corrupt or unreadable databases are preserved with their WAL/SHM files before attempting verified-backup recovery; newer generations cannot be overwritten.
- Added Python dirty tracking and a bounded save-request debounce; orderly character close always flushes the latest aggregate.
- Added regression coverage for read-only missing-store behavior, per-character isolation, latest-generation restore, and rejection of older checkpoints.

**Verification**
- Static source review completed. Cargo build, PyO3 import, Rust/Python tests, crash-recovery exercises, and real-data migration checks were not run, per owner-managed verification rules.
**Depends on:** Task 1 and Structure Task 1 (shared crate provides the store/backup/recovery primitives).

**Scope**
- Semantic/projection reads must not write to disk. Persist through a dirty flag with bounded debounce plus an append-only event journal (or equivalent) and periodic checkpoint; saves must not parse both files and rewrite both copies each time.
- Storage: a per-character SQLite store built on the shared primitives from `Structure Task 1` (WAL, scope check on open, integrity check, verified rotating backup, corrupt-file preservation). Do not duplicate that code in the emotion crate.
- Keep every current guarantee: atomicity, no overwrite of newer/corrupt data, character scope on every record, durable event ledger with bounded size.
- Import existing sidecar generations (schema 1/2, aggregate 4) one time and verify before switching.

**Acceptance criteria**
- A read-only operation causes zero file writes.
- After a crash, the latest committed generation is restored; a corrupt file is preserved, not discarded.
- Migration from existing sidecars is repeatable and verified; old files are not modified.

## Emotion Hardening Task 4 — Typed Boundary, Projection Module, Policy Placement
**Status:** [x] CODE COMPLETE — OWNER BUILD / IMPORT / TEST VERIFICATION PENDING (2026-12-01)

**Implementation completed**
- Extracted production snapshot assembly into `projection.rs`; `SelfAwarenessRuntime` now gathers the aggregate inputs and delegates projection.
- Moved tool-evidence ID generation, confidence normalization, evidence caps/overflow handling, reflection publication and user-confirmed capability policy into `introspection::SelfModel`. The facade stages a model clone and commits only after the policy operation succeeds.
- Added typed PyO3 boundaries and updated `RustEmotionRuntime` for event dictionaries, user/reply signal lists, unseen model signals, classification, interaction/reply-memory policy, behavior decisions, baseline traits, memory-event payloads, character views and production-snapshot dictionaries.
- Kept lifecycle, aggregate snapshot/restore and management APIs on their existing serialization contract; the high-frequency application calls no longer pass JSON strings across the Python boundary.
- Added Rust regression coverage for projection output, inferred tool evidence, failed tool evidence and user-confirmed verified evidence.

**Verification**
- Static source review completed: facade delegates projection and introspection policy; Python adapter calls the typed methods; Rust delimiter and method-boundary checks report no structural issues.
- Cargo build, extension import, Rust/Python tests and application runtime checks were not run, per owner-managed verification rules.

**Scope**
- Replace JSON-string payloads across PyO3 with typed DTOs/dicts for the hot paths (events, projections, snapshots remain a Rust-internal format).
- Move production-snapshot assembly (`production_snapshot_json`: energy labels, thresholds, secondary/behavior ranking) from `self_awareness.rs` into a dedicated `projection` module.
- Move self-model tool-evidence and reflection policy (`observe_tool_evidence_json`, evidence-id generation, caps) into `introspection`; the facade only coordinates.

**Acceptance criteria**
- The facade contains no emotion tables, thresholds, or self-model policy.
- Python receives typed results for all hot-path calls; no behavior or output-contract change (same keys/values).

## Emotion Hardening Task 5 — Policy Registry and Module Split
**Status:** [x] CODE COMPLETE — @Tina (2026-12-01). Owner build/import/regression validation remains intentionally deferred.

**Implementation completed**
- Added the versioned `EmotionPolicy` aggregate backed by the shared `kira_core::PolicyVersion`. The aggregate contains registered defaults, scoring modifiers, retention limits, event bounds, classifier weights, emotion-library rules, prompt thresholds and projection limits; validation covers numeric ranges, signed impulses, learning tables, scoring tables, capacities and ordered thresholds.
- Split policy implementation into focused modules: `policy/constants.rs`, `policy/validation.rs`, `policy/signal_effects.rs`, `policy/transition_effects.rs`, and `policy/behavior_scoring.rs`. `policy.rs` remains the atomic versioned aggregate and documents why its schema/default construction stays together.
- Centralized behavior scoring matrices, user-signal effects, reply/feedback effects, contextual score modifiers, relationship impulses, learning baselines/rules, memory scoring and tokenization bounds, event/identity/evidence bounds, energy/decay defaults, emotion-library defaults, classifier weights, prompt output caps, and projection thresholds. Shared scale values use aliases rather than duplicate tuning definitions.
- Runtime configuration serializes `policy_version`; serialized runtime configuration is stored in `CharacterSnapshot.runtime_config_json`, so the policy version travels with persisted snapshots. Older runtime configurations default to the shared initial policy version.
- Split `PyCharacterState` and stateless PyO3 functions into dedicated modules. Split `PySelfAwarenessRuntime` method registrations into four responsibility modules while retaining one Python class and existing method names; the existing PyO3 `multiple-pymethods` feature supports this.
- Extracted `CharacterRegistry`; split `CharacterState` into core, event, introspection, learning, memory and snapshot modules.
- Split the self-awareness facade into registry, event, introspection, learning, memory, projection and snapshot modules.
- Reduced `emotional_engine.rs` to its class/module coordinator and split Python API, native configuration, native state, native observation and runtime helpers. Split deterministic transitions into lifecycle, observation and reply/event modules.
- Added policy regression tests for default compatibility values, registered scoring-table validity, and rejection of invalid/non-finite/inconsistent values.

**Owner validation pending (not run by agent)**
- `cargo check`, `cargo test`, `cargo clippy`
- Real PyO3 extension build/import and Python API compatibility checks
- Existing emotion regression, Rust/Python parity and runtime behavior tests

**Dependencies:** Emotion Task 4 and Structure Task 3 part (b) — satisfied.

**Acceptance status**
- Policy values and defaults are centralized in the versioned registry; policy version is persisted through runtime configuration/snapshots.
- Responsibility-based module split is implemented with public Rust/Python surfaces retained.
- No intentional behavior/tuning changes were made. Compile-time and runtime regression confirmation remains with the owner as requested.

## Emotion Hardening Task 6 — Schema Unification, Legacy Removal, Documentation, Profile Acceptance
**Status:** [~] — canonical schema and current-state documentation implemented; legacy-reader retirement and profile/scenario approval remain owner-gated (2026-12-01).
**Depends on:** Tasks 3 and 5 — satisfied.

**Implemented**
- Introduced canonical aggregate schema v5: one top-level versioned document with profile, emotional state, runtime config, self-model, emotional memories and learning. Domain payloads are JSON objects/arrays, not JSON-encoded strings; no nested snapshot envelope is emitted.
- Aggregate capture/restore validates character scope, timestamps, self-model, emotional engine/configuration and learning before mutation. Added a schema-v5 flat-document round-trip regression test (authored; not executed).
- SQLite checkpoint/journal payload remains the complete aggregate document. New sidecar writes use the direct schema-v5 document; the in-memory restore adapter normalizes it for the existing restore coordinator.
- Kept bounded schema-v3/v4 and sidecar schema-1/2 readers as migration-only compatibility paths. They are intentionally retained until the owner verifies migration against copied real Kira/Ren/Mika data; legacy files are not deleted.
- Rewrote `rust/ARCHITECTURE.md` and `rust/PYTHON_BRIDGE.md` as current-state documents. Replaced the emotion section of `rust/PARITY_MATRIX.md` while preserving the long-term-memory parity section.

**Owner-gated — not completed**
- Confirm repeatable migration on copies of real Kira, Ren and Mika data; compare state/evidence/memory identities and counts and verify source files remain byte-for-byte unchanged. Only then authorize removal of schema-v3/v4, sidecar schema-1/2 and `legacy_import` compatibility readers.
- Approve per-character reaction tempo, absence/return sensitivity, ambiguity handling, momentum/recovery and hysteresis values. No values were invented.
- Run and approve low-confidence input, short absence, noisy-signal hysteresis, continuous-time and interleaved-character naturalness scenarios.

**Verification**
- Static source review only. Cargo format/check/Clippy/tests, PyO3 build/import, sidecar/SQLite migration, real-data migration and runtime scenarios were not run, per owner-managed testing rules.

---

# PART B — LONG-TERM MEMORY

## Memory Agent Brief (current state, read before any Memory Finalization Task)

**Verification note:** written from reading `rust/memory_engine/src/{lib,store,retrieve,python}.rs`, `fixtures/memory_task3_retrieval.json`, `kira/services/memory_service.py`, `kira/memory_migration.py`, `scripts/build_rust_extension.bat`, the previous tracker progress notes, and file listings. NOT read in detail: `ingest.rs`, `extract.rs`, `prompt.rs`, `lifecycle.rs`, `text.rs`, `index.rs`, `vectors.rs`, `tests/store.rs`, `examples/memory_retrieval_bench.rs`, `scripts/memory_shadow_parity.py`. Nothing has been built or run.

**1. What exists**
- Crate `rust/memory_engine` (`kira-memory-engine`, lib `kira_memory_engine`, `maturin` package, feature `python-extension`; workspace member). Source sizes (bytes): `store.rs` 92k, `ingest.rs` 47k, `python.rs` 38k, `prompt.rs` 28k, `lifecycle.rs` 20k, `extract.rs` 19k, `retrieve.rs` 18k, `index.rs` 18k, `text.rs` 13k, `vectors.rs` 5k, `error.rs` 3k, `ids.rs` 2k. Tests: `tests/store.rs` plus inline unit tests. Example: `examples/memory_retrieval_bench.rs`. Fixtures: `memory_task2_parity.json` (about 11 KB) and `memory_task3_retrieval.json` (about 0.4 KB: ONE query over four documents).
- Store: `{DATA_DIR}/memory_v2/<character_id>/memory.sqlite3`, schema version 2, WAL, one writer connection (mutex) and a new read-only connection per read, `character_id` verified on open, IMMEDIATE transactions, idempotency through `processed_messages`, `integrity_check` + foreign-key check, damaged files preserved, verified online backups (keep 3), checkpoint on shutdown. Tables: meta, characters, facts (tier active/archive, status, `origin_key`), evidence, summaries, voice_samples, habits, processed_messages, quarantine, postings, doc_stats, term_stats, vectors (quantized), embedding_indexes, pending_vectors.
- Retrieval: candidate-only BM25 from `postings` (k1 1.4, b 0.75, relative threshold 0.35, per-term DF cap 2 000 — terms above the cap are skipped), pinned identity facts (name, nick, pref_len, max 3), uncertain weight 0.7, "earlier value" window 14 days, hybrid RRF (k 60) with cosine floor `max(0.45, best − 0.15)`. Vector flat-index cap 20 000 (passed from `python.rs`); above it, candidate-restricted similarity.
- Python boundary: `kira/services/memory_service.py` (`MemoryServiceAdapter`, alias `MemoryService`) calls `kira_memory_engine.MemoryEngine` (timeout 250 ms per read; reads run on a worker thread; native calls release the GIL via `py.detach`). It owns worker scheduling (observation queue 5 000, backfill, vector, warm-up), query-embedding with a 120 ms budget, route-based `budget_for`, and shutdown draining with a 15 s deadline. While an engine is still warming up, `build_block` returns an empty block for that turn.
- Legacy: `kira/memory_migration.py` imports the old JSON/SQLite once per character (read-only, marker `legacy_migration_v1`, verified by counts and ids). Removed from `kira/`: `persona_memory.py`, `evidence_memory*.py` except `evidence_memory_embeddings.py` (provider-only). `kira/memory.py` is only the chat-history shim; `kira/voice_memory.py` is unrelated (TTS/ASR resources). `scripts/memory_shadow_parity.py` is an optional harness.
- Build: `scripts/build_rust_extension.bat` builds and installs both wheels and runs `scripts/smoke_test_rust_extension.py`.

**2. Known gaps (the tasks below fix them)**
- `rust/Cargo.lock` has not been regenerated for `regex`, `rusqlite` and the memory crate, so a `--locked` build fails.
- No frozen parity fixtures for the memory block, summaries/maintain, lifecycle, or multi-query retrieval; the Python reference was deleted, so the reference outputs must be recovered from git history (`kira/persona_memory.py`, `kira/evidence_memory*.py` before their removal).
- Hybrid retrieval rebuilds the in-process flat vector index from SQLite on every query (up to 20 000 vectors), contrary to the design; lexical retrieval issues one SELECT per candidate; each read opens a new SQLite connection and spawns a thread.
- `store.rs`, `ingest.rs`, `python.rs`, `prompt.rs` exceed the repository's module-size rule.
- Nothing has been compiled, tested, benchmarked, or run on real user data.

**3. Rules for Memory tasks**
- Port behavior, not defects; fixtures are the reference. Every intentional deviation is listed in `PARITY_MATRIX.md`.
- No Python reimplementation or silent fallback; failing/slow reads degrade to no memory block for that turn with a diagnostic; management operations raise explicit errors.
- Legacy files are never modified or deleted by migration. Embedding generation, the LLM memory writer, route budgeting and chat history stay in Python.
- Allowed dependencies: `rusqlite` (bundled, backup), `regex`, `serde`, `serde_json`, `pyo3`. Record anything else in the task first.

## Memory Finalization Task 1 — Build Readiness and Lockfile
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; `Cargo.lock` GENERATED (2026-12-01; `cargo metadata --locked` resolves); OWNER BUILD/TESTING PENDING.

**Implementation notes:** Reviewed `memory_engine` manifests and `src/{python,ingest,store}.rs`; PyO3 0.30.1 `Python::detach` usage and extension feature wiring are consistent. Extended `scripts/smoke_test_rust_extension.py` with isolated temporary-store coverage for open, observe, retrieve, `build_block`, verified backup, `forget_all`, and watermark persistence. The lockfile must be regenerated by the owner from `rust/` with `cargo generate-lockfile` (Rust 1.85+ toolchain); it was not hand-edited.

**Scope**
- Make `rust/Cargo.lock` consistent with the workspace (memory crate, `regex`, `rusqlite` bundled/backup) so `cargo build --locked` works on Rust 1.85+ (if the agent cannot run Cargo, produce the exact change and mark the lockfile step owner-pending). If `Structure Task 1` lands first, include its new crate.
- Review the three newest memory source files for compile-level defects by reading (imports, signatures, `py.detach` availability for the pinned pyo3 version, feature flags in `memory_engine/Cargo.toml` and `pyproject.toml`).
- Extend `scripts/smoke_test_rust_extension.py` to exercise the memory API end-to-end on a temporary data directory (open, observe, retrieve, build_block, checkpoint_and_backup, forget_all).

**Acceptance criteria**
- Owner can run the build script and the smoke test without manual edits.
- Any compile/lint finding is fixed in source or listed in the task status.

## Memory Finalization Task 2 — Complete Parity Fixtures
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER REVIEW/TESTING PENDING.

**Implementation notes:** Recovered the retired Python reference from commit `e482042a6779e6eb6f2c44bbff14d7c03efd3638`; added `fixtures/memory_task2_extended.json` and fixture-driven `tests/parity_task2.rs` for multilingual retrieval, fact-state filtering, Kira/Ren/Mika prompt headers and budgets, summaries/maintenance, TTL/archive/restore, and legacy editable IDs. Updated `rust/PARITY_MATRIX.md` with the DF-cap, empty-query, retention, and ID deviations. Owner approval of deviations and execution of parity tests remain pending; tests were not run.

**Scope**
- Recover the Python reference from git history and freeze fixtures for: multi-query lexical retrieval (Persian, English, mixed, synonyms, small talk, uncertain/superseded/expired facts), `build_block` for fixed stores at several budgets for kira/ren/mika (Kira digest vs. non-Kira headers), `summarize`/`maintain`, TTL/archive behavior, and editable-list ids (`ev:` and persona ids).
- Add Rust tests that consume the fixtures; document every deviation in `PARITY_MATRIX.md` (including the DF-cap behavior and the `None`/`""` block semantics).

**Acceptance criteria**
- Fixtures cover every category above; Rust tests compare against them.
- Deviations are explicit and approved by the owner before being marked final.

## Memory Finalization Task 3 — Retrieval Hardening
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING/BENCHMARK PENDING.

**Implementation notes:** Added per-character cached quantized-vector indexes with invalidation on vector writes, contract changes, and fact-state mutations; batched lexical/hybrid fact, vector, uncertainty, and earlier-value reads; added a four-connection read-only pool and bounded persistent native read workers (4 workers / 8 pending calls) preserving per-call timeouts. Extended the benchmark to report lexical-only and hybrid-vector p50/p95 at 1k/10k/100k facts. No new dependencies. Tests and benchmark were not run; flat cosine search remains bounded by the configured 20k in-memory index cap, while larger stores use candidate-restricted vector fetches.
**Depends on:** Task 2 (fixtures protect behavior).

**Scope**
- Cache the quantized vector index in-process per character (invalidate on contract change and vector writes) instead of rebuilding it per query.
- Replace per-candidate SELECTs with batched fetches; reuse read connections (small pool) and avoid a thread spawn per read while keeping the per-call time budget and the pending-reads cap.
- Extend the benchmark to report p50/p95 with and without vectors at 1k/10k/100k facts.

**Acceptance criteria**
- Results are unchanged against the Task 2 fixtures.
- Query cost no longer scales with total stored vectors when a cached index is valid.
- The benchmark reports numbers; the agent does not claim any.

## Memory Finalization Task 4 — Split Oversized Modules
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER LOCKFILE REGENERATION / BUILD / TEST VERIFICATION PENDING (2026-12-01)
**Depends on:** Task 2 and Structure Task 1.

**Implementation**
- Split `store.rs` into connection, schema, facts, evidence, content, vectors, lifecycle and types modules; shared SQLite/backup primitives remain in `kira-core`.
- Split `ingest.rs` into common, observation and model-ingestion modules.
- Split `prompt.rs` into block construction, query/budget fitting, summary and existing render/digest modules.
- Split the PyO3 bridge into focused API, ingestion, maintenance, helper and bounded-read-pool modules; Python-visible class and method names remain unchanged.
- Static size review: all production files in these module groups are at or below 400 lines (largest: `ingest/common.rs`, 391 lines). Enabled PyO3 `multiple-pymethods` to retain one `MemoryEngine` class across the split method modules; this activates the transitive `inventory` dependency (no new direct crate dependency).

**Verification**
- Reviewed module declarations, exports, function placement and character-scoped store call paths after the split. `rust/Cargo.lock` has not yet been regenerated for PyO3's `inventory` feature. No Cargo build, import, tests, CI or GitHub Actions were run; owner lockfile generation and verification remain required.

**Scope**
- Split `store.rs`, `ingest.rs`, `python.rs`, `prompt.rs` into focused submodules with no behavior or Python-visible change. Keep exports in `lib.rs`. Backup/recovery/identity primitives live in the shared crate after `Structure Task 1`.

**Acceptance criteria**
- No production module above about 400 lines without a one-line reason in its header.
- All fixtures and existing tests compile unchanged apart from module paths.

## Memory Finalization Task 5 — Owner Acceptance on Real Data
**Status:** [ ] TODO — owner-run
**Depends on:** Tasks 1–3.

**Preparation:** Added `tests/test_native_memory_migration.py` with isolated synthetic coverage for Kira/Ren/Mika source separation, persona/evidence merging, read-only SQLite access, corrupt-source fail-closed behavior, and migration-marker verification. Raised migration import limits; removed silent iterator truncation and added preflight rejection for malformed/oversized bundles (100k facts/summaries/voice/quarantine, 100k evidence per fact, 1m evidence total). Made fact/evidence/summary/voice/quarantine/habit writes replay-safe, deduplicated evidence after all legacy fact rows are merged, and made evidence reports retry-stable. Verification now queries every legacy fact origin, summary ID, and voice ID without the former 100k display cap. SQLite row counts and per-fact evidence volume are preflighted before loading. The Python adapter now fails closed on malformed persona collections, conflicting summary IDs, malformed source references, and habit data that would otherwise be truncated; it imports all valid legacy voice samples instead of silently keeping only the last 30. Added Rust boundary/shape and store-level replay tests, plus Python fixtures for duplicate evidence across merged facts, malformed source collections, habits, conflicting summaries, and retention of more than 30 voice samples, and preservation of `first_seen_date`. Added `scripts/audit_native_memory_migration.py`: it copies only legacy Kira/Ren/Mika source files into disposable directories, runs a fresh native import, compares fact/evidence/summary/voice/quarantine/habit identities and counts, and verifies both copied and original legacy files remain byte-for-byte unchanged. The Rust importer now rejects a pre-existing native fact whose content conflicts with the same legacy origin instead of treating the origin key alone as proof of equivalence. Habit bundles are fully parsed and validated in Rust before any import write (24 bounded counters, calendar-valid unique day keys, bounded timestamps); absent habits remain absent instead of creating a zero-filled record. Python and Rust now agree on strict `YYYY-MM-DD` validation. Conflicting evidence rows that reuse one `persona_id` but disagree on fact content fail closed rather than silently merging; duplicate persona IDs with conflicting content are also rejected. Supersession JSON and legacy aliases are validated before import, so malformed links cannot silently disappear. Store-level Rust coverage checks fact-origin replay, evidence uniqueness, summary/voice upserts, and quarantine deduplication; new Rust/Python migration cases cover malformed habits, missing habits, impossible dates, conflicting identities and malformed supersession links. Not executed, per owner-managed testing rules.

**Checklist (owner)**
- Run `python scripts/audit_native_memory_migration.py --data-dir "<copy-of-data-dir>"` against a copied data directory; inspect per-character identity/count reports and source-file immutability.
- Build with the updater/build script; run `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` for `rust/memory_engine`, and the smoke test.
- Run migration on a COPY of the real data directory for kira, ren and mika; compare per-category counts and ids; confirm legacy files are untouched.
- Run the 1k/10k/100k benchmark; compare against the targets in `MEMORY_ARCHITECTURE.md` (retrieval p95 ≤ 25 ms at 100k facts excluding embedding-provider time; observation ≤ 10 ms per message).
- Crash/recovery checks (kill during write, corrupt primary with and without backup), `forget_all`/`forget_conversation` behavior, cross-character isolation, shutdown checkpoint, updater rollback.
- Record the outcome here (pass/fail per item).

## Memory Finalization Task 6 — Remove Migration Scaffolding
**Status:** [ ] TODO — BLOCKED until Task 5 passes and the owner approves

**Scope**
- Remove `kira/memory_migration.py`, `import_legacy_bundle_json`/`verification_json` and the `legacy_migration_v1` cursor handling, and `scripts/memory_shadow_parity.py`; update docs.

**Acceptance criteria**
- No code path reads the old JSON/SQLite memory formats; the adapter and native engine contain no migration code.

---

# PART C — SHARED STRUCTURE (emotion + memory)

## Structure Agent Brief (what the audit found; read before any Structure Task)

**Verification note:** findings 1–4 and 6–7 come from reading code; finding 5 comes from reading `ARCHITECTURE.md` and `runtime.rs` and is NOT confirmed against `relationship.rs`/`emotional_engine.rs` (not read in full) — Structure Task 3 starts by confirming it.

1. **Duplicated foundations.** `CharacterId` and validation exist twice (`emotional_engine/src/identity.rs`, `memory_engine/src/ids.rs`); error enums, timestamp validation, SQLite/backup/recovery logic (`memory_engine/src/store.rs`) and atomic-file persistence (`emotional_engine/src/persistence.rs`) are separate implementations.
2. **No contract between domains.** Memory receives per-message state labels from Python (summaries use the mood service's state names) and Initiative reads emotion and memory through Python glue; there is no typed interface between emotion, memory and initiative.
3. **Two idempotency models.** Emotion uses an event envelope (`event_id`, `character_id`, `occurred_at`, `confidence`, `provenance`) with a ledger inside the engine; memory is idempotent only by `message_id` (`processed_messages`). Both are valid, but the shared rules are not written down.
4. **Ambiguous naming.** "Emotional memory" (inside the emotion aggregate: interaction / character-emotion records) and "memory" (the long-term memory engine) share a word and are unrelated data domains.
5. **Relationship and ledger ownership (to confirm).** A `relationship` module exists and the engine also applies relationship transitions; the processed-event ledger lives inside the engine instead of the aggregate.
6. **Python orchestration.** `kira/services/memory_service.py` (about 28 KB) owns the observation queue (5 000), history backfill, vector job loop, warm-up and shutdown draining; it is more than a thin adapter. Embedding provider calls and route budgeting legitimately stay in Python.
7. **Business logic in a bridge file.** `import_legacy_bundle_json` and `verification_json` are implemented inside `memory_engine/src/python.rs`.

## Structure Task 1 — Shared Core Crate
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER LOCKFILE GENERATION / TESTING PENDING (2026-12-01)

**Implementation**
- Added workspace crate `kira-core`; both engines use its shared `CharacterId`. Emotion accepts safe ASCII IDs of 1–80 characters; memory retains its existing `kira`/`ren`/`mika` allowlist at `MemoryStore::open`.
- Added shared timestamp validation and `PolicyVersion`; emotion persistence and memory fact creation use the shared validators.
- Centralized SQLite connection setup, WAL/foreign-key configuration, integrity and character-scope checks, schema-contract verification, online backup/restore, corrupt-file preservation, backup discovery/rotation, filename stamps, and checkpoint primitives.
- Restore now stages and validates the backup in the destination directory (avoiding cross-volume rename failures), uses replace-existing semantics on Windows, and preserves stale WAL/SHM sidecars under unique recovery names before publishing the restored database.
- Memory retains only retrieval-index-specific derived-counter validation; backup selection, verification orchestration, rotation, and restore are delegated to `kira-core`.
- Emotional engine re-exports the shared `CharacterId`; both domains consume shared timestamp validation. No new third-party dependencies; existing `rusqlite` is reused behind the core `sqlite` feature.

**Owner pending**
- `rust/Cargo.lock` was generated with `cargo generate-lockfile` (not hand-edited, 2026-12-01); `cargo metadata --locked` resolves.
- Run `cargo check --workspace`, tests, and runtime verification. No build, local tests, CI, or GitHub Actions were run by this agent. A restore regression test was added but remains unexecuted.

**Scope**
- Create workspace crate `kira-core` containing: the validated `CharacterId` newtype, common error conventions, timestamp validation helpers, a policy-version type, and (behind a cargo feature) the SQLite store primitives now living in `memory_engine/src/store.rs`: open with WAL, identity/schema verification, integrity check, corrupt-file preservation, verified rotating online backup, restore, and checkpoint.
- Before unifying `CharacterId`, compare both implementations' validation rules; if they differ, record the difference here and keep the stricter rule only if no existing character ID becomes invalid. Serialized formats and Python-visible names must not change.
- Switch `memory_engine` to the shared crate first; make `emotional_engine` re-export the shared `CharacterId` (SQLite primitives are consumed by `Emotion Hardening Task 3`, not before).
- Record new Cargo dependencies here before adding them (expected: existing `rusqlite` with `bundled`/`backup`, only under the SQLite feature).

**Acceptance criteria**
- One `CharacterId` type and one copy of backup/recovery/identity-check code exist.
- No on-disk format, error text relied on by Python, or exported name changes.

## Structure Task 2 — Cross-Domain Contract, Naming and Event Rules
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD / IMPORT / TEST VERIFICATION PENDING (2026-12-01)
**Depends on:** Structure Task 1.

**Implementation**
- Added versioned, validated `kira_core::contracts` DTOs: `MessageAffect`, `EmotionProjection`, `MemoryCandidate`, and `InitiativeContext`; mirrored the application-facing DTO adapters in `kira/core/contracts.py`.
- Emotion → memory: the summary bridge accepts `MessageAffect`, validates character/message scope and version, and passes its state labels into the existing summary path; legacy `state_labels` remains readable.
- Emotion → Initiative: the Rust emotion runtime exposes a versioned `EmotionProjection`; the Python runtime adapter and mood service pass it to Initiative.
- Memory → Initiative: the Rust memory engine projects scoped event/promise records as `MemoryCandidate`; the service adapter validates them and Initiative validates the joined `InitiativeContext` before policy evaluation.
- Added `rust/CROSS_DOMAIN_CONTRACT.md` defining field ownership, immutable projection boundaries, explicit time, scope validation, and separate idempotency keys (`event_id` for emotion; `message_id` for memory). Added Rust and Python validation regression tests; tests were not run.
- Naming boundary: **AffectiveTrace** is the proposed future name for emotion-aggregate `EmotionalMemory`; **LongTermMemory** remains reserved for facts, moments, summaries and voice samples. The rename is deferred; current Rust types and persisted keys stay backward-compatible.

**Naming decision**
- Rename is explicitly deferred to a separate, owner-approved compatibility/migration task. Keep the existing `EmotionalMemory` Rust type names and persisted JSON keys unchanged in this migration; do not silently alter snapshot formats.
- Build/import and owner-run tests remain pending. No tests, local CI, or GitHub Actions were run.

**Scope**
- Define a typed contract (documented plus DTOs in `kira-core`) for the data that crosses domains: emotion → memory (per-message state labels used by summaries), emotion/memory → Initiative (emotion projection, memory candidates), and which side owns each field. Replace the ad-hoc Python glue with calls through the contract.
- Resolve the naming ambiguity: propose unambiguous names for "emotional memory" versus the long-term memory engine in the task status and apply the rename (Rust types, JSON keys only where a documented migration exists) after the owner approves the names.
- Write one short document of shared event/idempotency rules: stable id, validated scope, explicit time, duplicate delivery is a no-op, rejected input leaves state unchanged; state which key each domain uses (`event_id` for emotion, `message_id` for memory) and why they are not merged.

**Acceptance criteria**
- Every cross-domain data flow is listed in the contract and implemented through it.
- No domain imports another domain's internals; the rename is complete or explicitly deferred by the owner.

## Structure Task 3 — Orchestration and State Ownership
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD / IMPORT / TEST / REAL-DATA VERIFICATION PENDING (2026-12-01)

**Implementation**
- (a) Moved the bounded 5,000-entry observation queue, observation worker, backfill-batch execution, flush barrier and shutdown drain into the per-character Rust memory engine. Python now submits bounded batches and retains only chat-database access, embedding-provider calls and route budgeting.
- (c) Legacy bundle import and verification business logic live in `memory_engine/src/migrate.rs`; the PyO3 bridge only parses/dispatches and maps results.
- (b) `CharacterState` is now the sole relationship owner alongside the canonical processed-event ledger. `RelationshipState` was removed from `EmotionalState`; transition APIs receive the aggregate-owned relation explicitly.
- Typed user turns, model signals, replies, feedback, library events, absence/return/initiative transitions, time advancement and reset stage emotional and relationship state together; rejected operations leave both unchanged.
- Schema-v3 snapshots retain the existing nested `relationship` key. Restore extracts and validates it into `CharacterState`; legacy payloads without the key receive the default relation.
- `SelfAwarenessRuntime` and `PyCharacterState` now route mutation and emotional-state serialization through the aggregate API. No new Cargo dependency was added.

**Remaining scope**
- No implementation work remains in this task. Owner build, PyO3 import, tests and real-data verification are pending.

**Verification**
- Static source review: no relationship field or `state.relationship` references remain in `EmotionalState`/transition code; aggregate-managed engine instances have no standalone relationship; adapter calls use `CharacterState`; snapshot-v3 key shape is preserved; event and transition updates are staged atomically.
- No Cargo build, Python import, tests, local CI or GitHub Actions were run. Owner verification remains pending.

**Acceptance criteria**
- Each piece of state and scheduling has exactly one documented owner.
- Bridge files contain no business logic.
- Ledger/relationship moves keep snapshots readable (or a documented migration exists).


