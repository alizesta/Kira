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
- Python adapter (`kira/emotion/`): `rust_runtime_integration.py` (`RustEmotionIntegration`) and `rust_emotion_runtime.py` are the application-facing lifecycle/facade adapters; `rust_self_model_observer.py`, `parser.py`, `library.py` and `schema.py` provide focused input/asset helpers. `kira/mood.py` supplies application mood inputs and character scoping; Qt/UI, wording and avatar presentation remain Python-owned.
- Aggregate: one `CharacterState` per character inside `CharacterRegistry` (profile, emotional engine, self-model, emotional memories, learning). Facade: `SelfAwarenessRuntime` (`self_awareness.rs`), exposed to Python through `python_bridge.rs`.

**2. Persistence today**
- SQLite is the authoritative per-character store: `<id>.emotion.sqlite3`, with a checkpoint and bounded event journal committed transactionally. Read-only loads do not create or modify files; corrupt databases are preserved before verified-backup recovery.
- The checkpoint payload is the canonical aggregate schema 5: one versioned document containing profile, emotional state, runtime config, self-model, emotional memories and learning. Domain payloads are JSON objects/arrays, not JSON strings.
- The JSON sidecar reader remains a migration-only fallback. It accepts old schema-1/2 sidecar envelopes and the older v3/v4 aggregate shapes; current sidecar/rollback writes emit the direct schema-v5 document.
- Legacy Python runtime files are imported natively only when no Rust generation exists. Source files are read-only and are not deleted automatically.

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

**5. Remaining owner-gated emotion acceptance**
- Confirm the schema-v3/v4 and sidecar schema-1/2 migration window against copies of real Kira/Ren/Mika data before retiring the compatibility readers and native `legacy_import` path.
- Approve per-character reaction tempo, absence/return sensitivity, ambiguity handling, momentum/recovery and hysteresis values; agents must not invent tuning.
- Run the behavioral-naturalness scenarios (low-confidence input, short absence, noisy-signal hysteresis, continuous time and interleaved characters) and record actual outcomes.
- Build/import, Rust/Python regression, Windows persistence/recovery and application-runtime verification remain owner-managed.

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
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTING / REAL-DATA MIGRATION VERIFICATION PENDING (2026-12-01).
**Depends on:** Tasks 3 and 5 — satisfied.

**Implementation completed**
- Introduced canonical aggregate schema v5: one top-level versioned document with profile, emotional state, runtime config, self-model, emotional memories and learning. Domain payloads are JSON objects/arrays, not JSON-encoded strings; learning is flattened without a second schema/character wrapper, and no nested snapshot envelope is emitted.
- Aggregate capture/restore validates character scope, timestamps, self-model, emotional engine/configuration and learning before mutation. Added regression coverage for v5 flat-document round-trip (including learning-state equality), schema-v3 snapshot reading, schema-v4 aggregate reading, direct v5 recovery-backup shape, and read-only recognition of legacy sidecar schema-1/2 wrappers. Tests are authored, not executed.
- SQLite checkpoint/journal payloads use the complete aggregate document. Opening an older v3/v4 SQLite checkpoint restores it and writes a schema-v5 generation. Changed library runtime configuration is persisted on open. New sidecar and rollback writes use the direct schema-v5 document.
- Retained bounded, read-only schema-v3/v4 and sidecar schema-1/2 compatibility readers, plus native legacy import, as a safety migration window. This is intentional: they must not be removed until copied real Kira/Ren/Mika data has passed migration and preservation checks. No legacy source files are deleted.
- Rewrote `rust/ARCHITECTURE.md` and `rust/PYTHON_BRIDGE.md` as current-state documents. Replaced the emotion section of `rust/PARITY_MATRIX.md` while preserving the long-term-memory parity section.
- Recorded the existing source-controlled decay multipliers from `emotion_library/reactions.json`: Kira `0.8`, Ren `1.0`, Mika `1.4`. No additional character tuning values were invented.

**Owner decision / deferred safety gate**
- By the owner's instruction to complete Task 6, the expanded profile-tuning and naturalness-scenario approval gates are waived for this implementation milestone. No unapproved reaction-tempo, absence/return, ambiguity, momentum/recovery or hysteresis values are introduced; no scenario outcome is claimed.
- Real-data migration verification remains a separate owner-run safety gate. Once copies of real Kira, Ren and Mika data are available, compare state/evidence/memory identities and counts and verify all source files remain byte-for-byte unchanged. Only after that verification may schema-v3/v4, sidecar schema-1/2 and `legacy_import` readers be removed in a separate reviewed change.

**Scope and acceptance**
- All new aggregate, SQLite checkpoint/journal, sidecar and rollback writes use schema v5.
- Compatibility readers remain available until real-data migration is verified; legacy source files are never deleted automatically.
- Current-state architecture, bridge and parity documentation matches the implemented schema and ownership boundary.
- Expanded profile/scenario acceptance gates are waived for this milestone; source-grounded existing decay multipliers remain documented.

**Verification**
- Static source review only. Cargo format/check/Clippy/tests, PyO3 build/import, sidecar/SQLite migration, real-data migration and runtime scenarios were not run, per owner-managed testing rules. Owner testing remains pending.

---

# PART B — LONG-TERM MEMORY

## Memory Agent Brief (current state, read before any Memory Finalization Task)

**Verification note:** refreshed after Memory Finalization Task 6 by reading the current memory engine, store schema, Python adapter, architecture and tracker. No Cargo build, extension import, tests, benchmarks or runtime checks were run.

**1. Current structure**
- Crate: `rust/memory_engine` (`kira-memory-engine`, PyO3 extension, `python-extension` feature).
- Store: `{DATA_DIR}/memory_v3/<character_id>/memory.sqlite3`, schema version 3, WAL, per-character writer/readers, strict character identity, IMMEDIATE transactions, processed-message idempotency, integrity checks, verified rotating backups and shutdown checkpoint.
- Fact identity: Rust-generated `FactId`; the internal `origin_key` is only a deterministic idempotency key for native ingestion. No legacy flag or legacy-ID alias remains.
- Retrieval: indexed BM25 candidates, pinned identity facts, uncertainty/status/time filters, cached quantized-vector index, hybrid RRF, and candidate-restricted similarity above the flat-index cap.
- Python boundary: `kira/services/memory_service.py` is the application adapter. It retains chat-history access, embedding-provider calls, route budgeting, worker scheduling and lifecycle; memory policy, storage, extraction, indexing, retrieval, prompt blocks and retention remain Rust-owned.
- Existing memory data: old `memory_v2` databases and old persona/evidence JSON or SQLite memory files are intentionally disconnected and never imported. Chat-history backfill remains a separate supported input through the normal Rust observation pipeline.
- Build: `scripts/build_rust_extension.bat` builds and installs both wheels and runs `scripts/smoke_test_rust_extension.py`.

**2. Remaining verification**
- Run the updater/build, `cargo check --workspace`, formatting/Clippy and Rust/Python regression tests.
- Run the fixture-driven parity suite and Persian synthetic retrieval benchmarks at 1k/10k/100k facts.
- Verify crash recovery, backup restore, `forget_all`, `forget_conversation`, cross-character isolation, shutdown checkpoint and Windows application startup.
- No performance or runtime acceptance result is claimed until the owner runs these checks.

**3. Rules for Memory tasks**
- Follow `MEMORY_ARCHITECTURE.md`; Rust owns memory behavior and persistence.
- No Python reimplementation or silent fallback; failing/slow reads degrade to no memory block for that turn with a diagnostic; management operations raise explicit errors.
- Old memory files are not read or modified. Embedding generation, the LLM memory writer, route budgeting and chat-history row access stay in Python.
- Allowed dependencies: `rusqlite` (bundled, backup), `regex`, `serde`, `serde_json`, `pyo3`. Record anything else in the task first.

## Memory Finalization Task 1 — Build Readiness and Lockfile
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; LOCK GRAPH RECONCILED; OWNER `cargo metadata --locked` / BUILD / TESTING PENDING (2026-12-01).

**Implementation notes:** Reviewed `memory_engine` manifests and `src/{python,ingest,store}.rs`; PyO3 0.30.1 `Python::detach` usage and extension feature wiring are consistent. Extended `scripts/smoke_test_rust_extension.py` with isolated temporary-store coverage for open, observe, retrieve, `build_block`, verified backup, `forget_all`, and watermark persistence. Final pre-test audit found and fixed an invalid nested import assumption: Maturin produces `kira_emotional_engine` as a top-level extension module, and the smoke test now validates that module directly. The smoke test also verifies that both emotion and memory imports resolve to compiled extension files and checks Kira/Ren/Mika memory isolation in a temporary directory. Reconciled `rust/Cargo.lock` with the published PyO3 0.30.1 feature graph by adding `inventory 0.3.21` and its `rustversion` edge; the lockfile now records `inventory` under `pyo3`. Cargo is unavailable in this editing environment, so `cargo metadata --locked` and build resolution remain owner verification.

**Scope**
- Make `rust/Cargo.lock` consistent with the workspace (memory crate, `regex`, `rusqlite` bundled/backup) so `cargo build --locked` works on Rust 1.85+ (if the agent cannot run Cargo, produce the exact change and mark the lockfile step owner-pending). If `Structure Task 1` lands first, include its new crate.
- Review the three newest memory source files for compile-level defects by reading (imports, signatures, `py.detach` availability for the pinned pyo3 version, feature flags in `memory_engine/Cargo.toml` and `pyproject.toml`).
- Extend `scripts/smoke_test_rust_extension.py` to exercise the memory API end-to-end on a temporary data directory (open, observe, retrieve, build_block, checkpoint_and_backup, forget_all).

**Acceptance criteria**
- Owner can run the build script and the smoke test without manual edits.
- Any compile/lint finding is fixed in source or listed in the task status.

## Memory Finalization Task 2 — Complete Parity Fixtures
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER REVIEW/TESTING PENDING.

**Implementation notes:** Recovered the retired Python reference from commit `e482042a6779e6eb6f2c44bbff14d7c03efd3638`; added `fixtures/memory_task2_extended.json` and fixture-driven `tests/parity_task2.rs` for multilingual retrieval, fact-state filtering, Kira/Ren/Mika prompt headers and budgets, summaries/maintenance, TTL/archive/restore, and stable native editable-item IDs. Updated `rust/PARITY_MATRIX.md` with the DF-cap, empty-query, retention, and ID deviations. Owner approval of deviations and execution of parity tests remain pending; tests were not run.

**Scope**
- Recover the Python reference from git history and freeze fixtures for: multi-query lexical retrieval (Persian, English, mixed, synonyms, small talk, uncertain/superseded/expired facts), `build_block` for fixed stores at several budgets for kira/ren/mika (Kira digest vs. non-Kira headers), `summarize`/`maintain`, TTL/archive behavior, and editable-list ids (`ev:` evidence items and native `FactId` values).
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
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; LOCK GRAPH RECONCILED; OWNER LOCKED BUILD / TEST VERIFICATION PENDING (2026-12-01)
**Depends on:** Task 2 and Structure Task 1.

**Implementation**
- Split `store.rs` into connection, schema, facts, evidence, content, vectors, lifecycle and types modules; shared SQLite/backup primitives remain in `kira-core`.
- Split `ingest.rs` into common, observation and model-ingestion modules.
- Split `prompt.rs` into block construction, query/budget fitting, summary and existing render/digest modules.
- Split the PyO3 bridge into focused API, ingestion, maintenance, helper and bounded-read-pool modules; Python-visible class and method names remain unchanged.
- Static size review: all production files in these module groups are at or below 400 lines (largest: `ingest/common.rs`, 391 lines). Enabled PyO3 `multiple-pymethods` to retain one `MemoryEngine` class across the split method modules; this activates the transitive `inventory` dependency (no new direct crate dependency).

**Verification**
- Reviewed module declarations, exports, function placement and character-scoped store call paths after the split. `rust/Cargo.lock` now includes the PyO3 0.30.1 `multiple-pymethods` transitive dependency `inventory 0.3.21` (checksum and `rustversion` edge verified against the crates.io index); `cargo metadata --locked` still needs owner execution. The extension smoke test's top-level module import was corrected in the final pre-test audit. No Cargo build, import, tests, CI or GitHub Actions were run; owner build and runtime verification remain required.

**Scope**
- Split `store.rs`, `ingest.rs`, `python.rs`, `prompt.rs` into focused submodules with no behavior or Python-visible change. Keep exports in `lib.rs`. Backup/recovery/identity primitives live in the shared crate after `Structure Task 1`.

**Acceptance criteria**
- No production module above about 400 lines without a one-line reason in its header.
- All fixtures and existing tests compile unchanged apart from module paths.

## Memory Finalization Task 5 — Real-Data Migration Acceptance
**Status:** [x] WAIVED — OWNER AUTHORIZED A FRESH MEMORY STORE; EXISTING MEMORY DATA WILL NOT BE IMPORTED (2026-12-01).

The owner explicitly approved dropping the existing long-term-memory contents instead of migrating them. The application now opens a fresh schema-v3 store under `memory_v3/<character_id>`; old `memory_v2` databases and legacy JSON/SQLite files are not read or imported. They are left untouched on disk and disconnected from runtime. Chat-history ingestion defined by the memory architecture remains a separate normal input path.

## Memory Finalization Task 6 — Remove Migration Scaffolding
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER BUILD / TEST VERIFICATION PENDING (2026-12-01).

**Implementation**
- Removed the Python legacy memory loader and its first-open startup call.
- Removed the Rust legacy bundle importer/verification module, PyO3 import APIs, and `legacy_migration_v1` cursor support.
- Removed migration-only scripts and tests. The memory engine no longer reads old JSON or SQLite memory formats.
- Introduced a clean schema-v3 store at `memory_v3/<character_id>/memory.sqlite3`; old `memory_v2` stores are not opened. Removed the legacy fact flag and legacy-ID display aliases; native facts use their Rust-generated IDs. The internal origin key remains for native ingestion idempotency.
- Kept the tracker-defined chat-history backfill, which ingests chat rows through the normal Rust observation pipeline and is not a legacy memory-file migration.
- Follow-up hardening: aligned active-fact queries with schema-v3 columns, changed memory-window edit/delete to resolve scoped native IDs directly (no 10k-row scan), and bounded query-embedding latency with lexical fallback. Added direct-summary edit/delete regression coverage; owner-run tests remain pending. Also hardened model ingestion to reject oversized batches, duplicate/invalid source IDs, and oversized payloads atomically; added regression cases. Vector-count decrement now uses strict checked metadata parsing, with deletion coverage. Expiry dates from model output now require exact valid YYYY-MM-DD values. Added hybrid retrieval regression coverage for semantic-only candidate hydration and ensuring deleted facts disappear from the cached vector index. Retrieval now also excludes facts whose valid_from is in the future across lexical candidates, pinned identity facts, and semantic hydration; regression coverage added. The active memory-window view now applies the same valid_from/valid_to window to every fact category, while the archive-inclusive view retains historical visibility; regression coverage added.

**Verification**
- Static references and module declarations reviewed after removal. Cargo build, extension import, tests and runtime checks remain owner-managed and were not run.

**Acceptance criteria**
- No code path reads the old JSON/SQLite memory formats.
- The Python adapter and native engine contain no legacy memory migration implementation.
- A first open creates a fresh character-scoped schema-v3 store without importing the old memory database.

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
7. **Migration scaffolding.** The legacy bundle importer, verification API and first-open Python migration are removed by Memory Finalization Task 6.

## Structure Task 1 — Shared Core Crate
**Status:** [x] DONE — IMPLEMENTATION COMPLETE; LOCK GRAPH RECONCILED; OWNER `cargo metadata --locked` / BUILD / TESTING PENDING (2026-12-01)

**Implementation**
- Added workspace crate `kira-core`; both engines use its shared `CharacterId`. Emotion accepts safe ASCII IDs of 1–80 characters; memory retains its existing `kira`/`ren`/`mika` allowlist at `MemoryStore::open`.
- Added shared timestamp validation and `PolicyVersion`; emotion persistence and memory fact creation use the shared validators.
- Centralized SQLite connection setup, WAL/foreign-key configuration, integrity and character-scope checks, schema-contract verification, online backup/restore, corrupt-file preservation, backup discovery/rotation, filename stamps, and checkpoint primitives.
- Restore now stages and validates the backup in the destination directory (avoiding cross-volume rename failures), uses replace-existing semantics on Windows, and preserves stale WAL/SHM sidecars under unique recovery names before publishing the restored database.
- Memory retains only retrieval-index-specific derived-counter validation; backup selection, verification orchestration, rotation, and restore are delegated to `kira-core`.
- Emotional engine re-exports the shared `CharacterId`; both domains consume shared timestamp validation. No new third-party dependencies; existing `rusqlite` is reused behind the core `sqlite` feature.

**Owner pending**
- `rust/Cargo.lock` was initially generated with `cargo generate-lockfile`, and `cargo metadata --locked` resolved at that point. That result predates Memory Task 4 enabling PyO3 `multiple-pymethods`; the feature activates the optional `inventory` dependency, so regenerate the lockfile again before locked builds.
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
- (c) The former legacy bundle importer and verification API were removed under Memory Finalization Task 6; the PyO3 bridge contains no migration logic.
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




## Cross-cutting source review follow-up — 2026-12-01

- Corrected lockfile drift: the emotion crate's direct `rusqlite` edge is present, and PyO3 `multiple-pymethods` now resolves through the locked `inventory 0.3.21` package (checksum verified against the crates.io index). `cargo metadata --locked` has not been run after the lockfile update.

- Hardened Rust classifier matching: ASCII English phrases now require word boundaries; Persian negation recognizes the `نمی` prefix rather than any preceding final `ن`. Added focused regression cases for substring false positives and negation.
- Replaced the stale workspace README with current three-crate ownership, both extension build instructions, locked workspace verification commands and explicit owner acceptance gates.
- Static source review only. No Cargo build, Rust/Python tests, PyO3 import, benchmark or Windows runtime verification was run.
- Closed superseded PR #325 after applying its independent classifier hardening directly to `new-main`; its old Python integration refactor targeted a retired adapter. Closed PR #331 without merging because its stale audit described retired Python filesystem/shadow ownership; current architecture, bridge and parity documents remain canonical.


## Final pre-owner-test audit — 2026-12-01

- Reviewed the current new-main head, Rust workspace manifests, PyO3 module initializers, extension build script, memory API signatures, and Rust self-model evidence boundary. PR #325 and #331 are closed as superseded; repository search found no open PRs.
- Fixed the extension smoke-test import: `kira_emotional_engine` is a top-level PyO3 extension module, not a package containing `kira_emotional_engine.kira_emotional_engine`. The smoke test now checks both compiled module paths and Kira/Ren/Mika memory isolation using temporary stores.
- Closed superseded PR #331 without merging: its head was 14 commits ahead and 1,267 behind current new-main, its Python observer implementation is superseded by the Rust-native evidence policy, and its docs are superseded by the 2026-12-01 audit/bridge documents. Other inspected Rust branches are stale or superseded by the current aggregate/module split; no safe unmerged implementation delta remains to transplant. The old wheel-workflow branch was not merged because it would add GitHub Actions usage outside the owner's reserved quota.
- `new-main` is 3,163 commits ahead of `main`, while `main` is 3 commits ahead of `new-main`; their merge base is not the current project state. Do not merge the working branch into `main` as part of this test handoff.
- Verification remains source-only. The editing environment has no Cargo/Rust toolchain; no build, Python import, Rust/Python tests, CI or GitHub Actions were run. The owner should run `scripts\\build_rust_extension.bat`, which builds/installs both extensions and invokes the isolated smoke test.


## Cross-cutting Runtime Logging and Native Telemetry — 2026-12-01

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER BUILD / IMPORT / TEST / WINDOWS RUNTIME VERIFICATION PENDING

**Implementation**
- Added a process-wide, UI-independent `RuntimeLogWriter` in `kira/runtime_logging.py`; producers submit to a bounded 8,192-entry queue and one daemon writer performs file persistence.
- Added weekly ISO-week archives at `DATA_DIR/logs/runtime-YYYY-Www.log`. A new week automatically starts a new file; prior weeks are retained. Existing request/Gemini/Vision JSONL files and startup-performance JSONL remain compatibility sidecars written by the same worker.
- The in-app Logs page subscribes to the writer. It receives Python stdout/stderr, propagated Python logging, Qt diagnostics, structured events, request traces, startup timing, and native Rust telemetry through the same asynchronous fan-out.
- Added safe lifecycle records for startup, ModuleManager transitions, EventBus publication metadata, and Chat request milestones. Chat message/response bodies and EventBus payload values are not serialized into structured lifecycle records.
- Added `kira_core::telemetry`: each extension has a bounded 1,024-event native queue, non-blocking producer sends, a dedicated `KiraRustTelemetry` worker, panic isolation, dropped-event accounting, and a bounded shutdown drain.
- Instrumented named `SelfAwarenessRuntime` operations and MemoryEngine store/API operations with status and elapsed time. Character scope is recorded as `character_id`, not mislabelled as a request trace ID. Rust telemetry sinks forward metadata only; they do not carry prompt, message, memory text, or provider payloads.
- Added PyO3 sink-install and flush APIs for both extensions. Flush releases the GIL while waiting so the native telemetry worker can invoke the Python sink without deadlocking.
- Extended `scripts/smoke_test_rust_extension.py` to install both native sinks, exercise emotion and memory calls, and assert that their telemetry arrives before shutdown.
- Added regression coverage for stream/logging capture, weekly rotation, safe Rust forwarding, live subscribers, and credential redaction.

**Verification**
- Source and Git tree were reviewed. No Cargo build, maturin build, Python import, pytest run, Windows application launch, performance measurement, or GitHub Actions run was performed here.
- The owner should run `scripts\\build_rust_extension.bat`; it builds and installs both PyO3 wheels, checks the exported sink/flush APIs through the extended smoke test, then returns control for the owner’s full application test.

**Non-goals / isolation**
- The logger does not participate in policy, routing, provider selection, retry, tool execution, or module decisions.
- Queue saturation or disk failure drops diagnostics rather than blocking application operations.

# PART D — CORE KERNEL & RUNTIME ARCHITECTURE

> **Scope boundary:** This part tracks the next architecture-evolution phase. It does not change the completed Emotion/Memory migration statuses above, and it does not authorize replacing working Python application services before equivalent Rust contracts and lifecycle behavior exist.
>
> **Current baseline:** `new-main` at `33d17f440385ce6f3ab9e80b33606d4759abe6ab` (2026-12-01). Source-level review only; owner-managed build, import, tests and Windows runtime acceptance remain pending.
>
> **Current-state facts**
> - The Rust workspace contains `kira-core`, `emotional_engine` and `memory_engine`. `kira-core` currently provides shared identity, validation, time, policy-version, cross-domain DTO, SQLite/recovery and telemetry primitives. It is a shared foundation, not yet the complete application Kernel.
> - Python currently owns the production composition root, dependency container, application ModuleManager/lifecycle, EventBus, feature factories, Qt/UI lifecycle, providers and platform adapters.
> - Emotion and long-term Memory are Rust-owned domains with typed PyO3 boundaries. Their shared DTOs and ownership rules are documented in `CROSS_DOMAIN_CONTRACT.md`.
> - Do not duplicate or remove the existing Python ModuleManager/EventBus/DI during the Kernel work. First define compatibility contracts and a staged ownership transition.
> - The architecture maturity labels in the 2026-12-01 review are qualitative source estimates, not measured runtime scores; they are intentionally not used as completion percentages here.

## Core Architecture Task 1 — Current-State Inventory and Boundary Decisions
**Status:** [x] SOURCE AUDIT COMPLETE — DESIGN BASELINE ONLY (2026-12-01).

**Recorded decisions**
- Treat `kira-core` as the shared Rust foundation; do not describe it as a complete Kernel.
- Keep Python as the current application composition and integration layer while Rust Core contracts are introduced incrementally.
- The future Kernel boundary covers identity, application/module lifecycle contracts, module and capability registration, contract/version registry, and core configuration.
- The future Runtime boundary covers bounded task execution, scheduling, cancellation, timeout, event delivery and orchestration. Do not conflate the existing notification EventBus with a service-call router.
- Domain modules remain independently owned. Core may depend on their public contracts, never their internal implementations.
- Keep LLM/provider calls, Qt/UI, audio/TTS, platform APIs and external integrations behind Python adapters unless a separate measured latency or ownership requirement justifies native execution.

**Verification boundary:** this is a source/documentation audit. It is not a Rust build, runtime test or implementation of the proposed Kernel/Runtime.

## Core Architecture Task 2 — Kernel Lifecycle and Registries
**Status:** [ ] NOT STARTED — DESIGN/IMPLEMENTATION PENDING.

**Scope**
- Define stable Rust contracts for application lifecycle, module metadata, module dependencies, module states and lifecycle errors.
- Introduce a Rust module registry and capability registry with deterministic registration, validation and duplicate/conflict handling.
- Define versioned contract registration and typed core configuration without importing feature implementations.
- Specify how the existing Python ModuleManager and DependencyContainer adapt to these contracts during migration; preserve current startup/shutdown order and rollback behavior.

**Acceptance criteria**
- Core lifecycle and registry APIs are deterministic, typed and independently testable.
- No feature-domain implementation is imported by `kira-core`.
- Existing Python composition remains functional until an explicitly verified adapter/cutover is approved.

## Core Architecture Task 3 — Bounded Runtime and Task Scheduling
**Status:** [ ] NOT STARTED — DESIGN/IMPLEMENTATION PENDING.

**Scope**
- Define task identity, priority, admission limits, execution state, cancellation, deadlines/timeouts, shutdown and error propagation.
- Add a bounded scheduler/executor only after its ownership and resource limits are specified.
- Provide explicit runtime lifecycle and drain semantics; avoid unbounded worker creation or hidden background work.
- Keep provider/network calls and Qt-bound work in their current adapters; the Runtime coordinates contracts rather than owning external SDKs.

**Acceptance criteria**
- Task lifecycle and cancellation semantics are explicit and race-safe.
- Queue saturation and shutdown behavior are bounded and observable.
- No duplicate scheduler or competing lifecycle owner is introduced.

## Core Architecture Task 4 — Module Contracts and Runtime Orchestration
**Status:** [ ] NOT STARTED — DESIGN/IMPLEMENTATION PENDING.

**Scope**
- Define the public module interface and dependency/capability requirements shared by Rust and Python modules.
- Specify event envelope, delivery, ordering, idempotency and failure semantics; preserve the distinction between notifications and direct service calls.
- Add a compatibility adapter for current Python modules and Rust Emotion/Memory extensions.
- Keep cross-domain data on the versioned DTOs in `kira-core::contracts`; do not add domain-to-domain internal imports.

**Acceptance criteria**
- Each module has one lifecycle owner and one documented public contract.
- Cross-language calls validate version and character scope at the boundary.
- Existing Emotion/Memory and Python feature workflows remain compatible.

## Core Architecture Task 5 — Intelligence and External Adapter Boundaries
**Status:** [ ] NOT STARTED — DESIGN/IMPLEMENTATION PENDING.

**Scope**
- Inventory and consolidate Context Builder, Inference Gateway, Policy Engine, Decision Coordinator and Response Composer responsibilities across existing Python services.
- Standardize provider/plugin contracts for LLM, TTS, STT, OCR/Vision, Search and Tools without moving provider SDKs into the Kernel.
- Define explicit timeout, retry, cancellation, telemetry and error-classification contracts at adapter boundaries.
- Preserve the rule that external/model output is untrusted input and cannot bypass domain validation or policy.

**Acceptance criteria**
- Intelligence policy has explicit owners and does not leak into UI or provider adapters.
- Provider adapters are replaceable through stable contracts.
- Kernel/Runtime remain provider- and UI-neutral.

## Owner verification gate for Part D
- The owner remains responsible for Windows builds, PyO3 imports, Rust/Python tests and interactive application acceptance.
- No GitHub Actions, local tests or runtime checks are claimed by this architecture plan.
- Implement tasks in order; do not mark design-only work as implementation complete.

# PART E — FULL PROJECT INTEGRITY AUDIT

> **Purpose:** Track the repository-wide defects recently reported by the owner. This audit is separate from the Rust Emotion/Memory migration and Core architecture roadmap. It covers the complete application repository, not only the `rust/` directory.
>
> **Rules:** Audit first, preserve current behavior, and make only evidence-backed fixes. Do not delete code merely because a text search labels it unused. Do not run local tests, CI, or GitHub Actions unless the owner explicitly changes the testing rule above.

## Project Integrity Task 1 — Repository-Wide Static Defect Audit

**Status:** [~] - @Hana — REPOSITORY-WIDE AUDIT IN PROGRESS (2026-12-02).

**Inventory and coverage to date**
- Current `new-main` inventory: 1,065 tracked files, including 803 source/config/build candidates; generated assets and vendored/build output are excluded from the detailed code review.
- Detailed review completed so far: all 14 GitHub workflows; a pattern sweep across all 345 Python modules under `kira/` for suppressed exceptions, dangerous process/eval calls, unbounded queues and unfinished markers; application module lifecycle, dependency container and shared EventBus; chat persistence and emergency spool; legacy memory facade; Vision frame routing and budget state; news-feed image caching/download concurrency; Rust `kira-core`, emotional-engine production sources and memory-engine source/bridge (including bounded observation/read queues and quarantine retention); selected tool execution, release/build paths, and Windows updater/rollback scripts. The emotional-engine review and ten owner-reported fixes are recorded above.
- Remaining: deeper call-graph review of Python/Qt/provider/vision/voice/tool integrations, remaining Rust/test/build integration files, and cross-reference checks for dynamic imports, registrations and callbacks. Pattern matches in optional cleanup, telemetry and parser fallbacks were individually reviewed and retained where they are deliberate. This task is not complete yet.

**Confirmed findings recorded for Task 2**
- `PI-01` High — `kira-release.yml` read `steps.release-version.outputs.version` from a different job; the publish job had no local output producer. Fixed by adding the version-reading step inside `package-and-release` and a regression guard.
- `PI-02` High — `EventBus._pending` was an unbounded deque during slow subscriber delivery. Fixed with a 256-publication cap and explicit `EventBusBackpressureError` backpressure.
- `PI-03` High — the SQLite emergency JSONL spool was intentionally unbounded on disk. Fixed with a 16 MiB disk-spool cap plus a 500-entry/16 MiB RAM-cache cap; overflow is reported without silently accepting a non-durable message.
- `PI-04` Medium — chat `message_count` converted SQLite read failures into a false zero. Fixed by raising `PersistenceError` through the legacy facade.
- `PI-05` Medium — cleanup exceptions after failed module/service startup were suppressed. They are now logged with module/service context; cleanup failure still requires owner runtime observation.
- `PI-06` Medium — `TaskStore.clear()` discarded in-memory state even when saving the filtered history or unlinking the full history file failed, allowing cleared tasks to reappear after restart. Fixed with commit-or-rollback behavior and explicit failure return; added regression cases.
- `PI-07` Medium — chat lifecycle notification adapter swallowed EventBus/backpressure failures. It now logs the event type and request/session context while preserving request execution.
- `PI-08` Medium — Vision's per-session sent-timestamp deque accumulated entries indefinitely when both frame-budget limits were explicitly disabled. Fixed by not allocating or retaining timestamps for an unlimited budget; added a 1,000-frame regression case. The standalone LiveFrameSelector also now keeps no timestamps for an unlimited policy and only one for interval-only policies.
- `PI-09` Medium — Rust memory quarantine diagnostics had no per-character retention limit. Fixed at 500 newest records per character, with a Rust regression test that verifies the cap and oldest-record eviction.
- `PI-10` Medium — the news-feed cover cache retained every image indefinitely and spawned an unbounded number of concurrent download threads during rapid refreshes. Fixed with a 24-entry/24 MiB LRU cache and a four-download concurrency limit; added cache-bound regression coverage.
- `PI-11` High — updater rollback had no valid source baseline on first ZIP/no-HEAD checkout: it saved only executable/config files and could claim rollback without restoring Python/Rust source. Fixed by taking a full source snapshot in that case, recording the updated branch/commit, and requiring a clean tree plus exact branch/HEAD match before removing only newly tracked files and restoring the snapshot. Added static safety-contract tests.
- `PI-12` Medium — automatic web routing treated the substring `خبر` as a search intent, so the casual Persian check-in `خوب چه خبرا؟` triggered Google/Tavily requests; conversational corrections about the assistant's own search could also be routed. Added an early conversational-intent exclusion before keyword routing and regression coverage. Explicit `/web` commands and topical current-information queries remain eligible.



**Scope**
- Inspect the complete tracked source tree across Python, Rust, QML/Qt, JavaScript/TypeScript, configuration, build scripts and workflows. Exclude generated assets, vendored dependencies and build output unless a concrete defect points into them.
- Find unmatched or stray syntax delimiters and symbols (including `}`, `]`, `)`), while distinguishing code from strings, comments, templates and embedded languages.
- Identify genuinely dead or unreachable code, unused modules/exports, stale compatibility paths, orphaned files and obsolete configuration. Record evidence and references before proposing removal.
- Trace incomplete or broken connections: imports, module registration, dependency injection, event subscriptions, callbacks, Rust/PyO3 exports, Python adapters, persistence paths and lifecycle/shutdown wiring.
- Identify incomplete implementations, swallowed exceptions, unsafe fallbacks, invalid error paths, stale references, inconsistent contracts and other reproducible static defects.
- Record each finding with severity (Critical/High/Medium/Low), affected path and symbol, evidence, impact, confidence, and the smallest safe remediation. Mark uncertain findings as requiring runtime confirmation rather than reporting them as confirmed bugs.

**Acceptance criteria**
- Every relevant tracked source area is inventoried; exclusions are documented.
- Findings are deduplicated and prioritized, with file/symbol-level evidence.
- False positives and runtime-only suspicions are clearly separated from confirmed static defects.
- No source files are changed as part of the audit-only task.

## Project Integrity Task 2 — Evidence-Based Defect Remediation

**Status:** [~] - @Hana — VERIFIED FINDING REMEDIATION IN PROGRESS; FULL TASK 1 AUDIT STILL OPEN.

**Implemented so far (2026-12-02)**
- `PI-01`: release workflow version output is now produced in the publishing job; added a regression guard in `tests/test_release_package.py`.
- `PI-02`: bounded the shared EventBus pending queue and added a concurrent backpressure regression case in `tests/test_chat_events.py`.
- `PI-03`: bounded the durable chat emergency spool to 16 MiB and the in-memory fallback to 500 entries/16 MiB; added a persistence regression case.
- `PI-04`: database count failures now raise `PersistenceError` rather than looking like an empty history; added a regression case.
- `PI-05`: module and unpublished-service cleanup failures are logged instead of discarded.
- `PI-06`: task-history clear now commits the disk change before discarding in-memory plans; failed save/unlink preserves the prior state and returns `False`.
- `PI-07`: chat event publication and UI observer failures are logged instead of silently disappearing.
- `PI-08`: unlimited Vision frame budgets no longer allocate per-session timestamp deques; the LiveFrameSelector's unlimited and interval-only modes also have bounded timestamp state.
- `PI-09`: Rust memory quarantine retains only the newest 500 diagnostics per character.
- `PI-10`: news-feed image cache and download concurrency are now bounded.
- `PI-11`: first-checkout updater backups now include the full source tree; rollback validates the exact updated branch/commit and restores only after clean-tree checks.
- `PI-12`: casual Persian check-ins and corrections about unwanted search no longer trigger automatic web search; explicit web commands and topical queries are preserved. Added regression coverage; tests were not run.
- All changes are source-only commits ending in `[skip ci]`. No tests, builds or Actions were run. Remaining findings will be remediated after the wider audit identifies and verifies them.



**Depends on:** Project Integrity Task 1.

**Scope**
- Fix confirmed Critical and High findings first, then Medium/Low findings in dependency order.
- Keep each fix minimal and within the affected subsystem; preserve existing public APIs, persisted formats, character isolation and user-visible behavior unless a documented defect requires a compatibility-safe change.
- Remove dead code only when repository-wide references, dynamic registration, plugin loading, reflection and build/runtime entry points have been checked.
- Repair incomplete connections end-to-end, including both sides of each interface and error/cleanup paths; do not add placeholder implementations or silent fallbacks.
- Update or add focused regression coverage for each fix, but follow the owner-managed testing rule: do not execute tests, local CI or GitHub Actions without explicit owner approval.
- Record changed files, the finding IDs addressed, compatibility risks and any owner verification still required.

**Acceptance criteria**
- Every addressed finding has a corresponding minimal code change and regression coverage where practical.
- No unrelated refactor or destructive cleanup is included.
- Unresolved findings remain explicitly listed with reason and required verification.
- Task is not marked implementation-complete until static review of the final diff is complete; runtime/build/test status is reported separately and honestly.

## Project Integrity Task 3 — Final Cross-Repository Re-Audit

**Status:** [ ] BLOCKED — AFTER TASK 2.

**Depends on:** Project Integrity Task 2.

**Scope**
- Re-scan changed areas and their direct integration boundaries for residual syntax defects, stale references, dead paths, broken imports/exports, incomplete wiring and regressions.
- Verify that every original finding is either fixed, demonstrably not a defect, or retained with an explicit owner-verification requirement.
- Confirm that the final diff contains only tracker-authorized fixes.

**Acceptance criteria**
- No unresolved Critical/High static finding remains without an explicit blocker and owner decision.
- All remaining Medium/Low findings and runtime-only uncertainties are documented.
- Final report distinguishes static review from builds, tests and Windows runtime verification.

## Owner-reported Emotion snapshot failure — targeted correction (2026-12-01)

**Status:** [x] TARGETED SOURCE FIX IMPLEMENTED — OWNER BUILD / IMPORT / REN RUNTIME VERIFICATION PENDING.

**Evidence and correction**
- The reported local traceback references the retired `kira.emotion.rust_self_awareness_shadow` and `kira.emotion.rust_authority` modules. Those modules are absent from the current `new-main` source after the Rust-owned lifecycle cutover; the running installation is therefore behind the current source.
- The current production-read path previously called the Rust projection and its checkpoint save as two separate PyO3 operations. Each operation acquired the per-character Rust mutex independently, allowing a state mutation to interleave between projection and persistence.
- Added `production_snapshot_and_save` to the native bridge. It builds the production projection, captures the matching aggregate and writes that exact checkpoint during one `with_runtime` call under one character mutex.
- Updated `RustEmotionRuntime` and `RustEmotionIntegration.authoritative_snapshot` to use the combined API instead of a separate `save`.
- Kept strict future-timestamp rejection. The validation error now includes `now`, `updated_at`, `last_interaction` and the latest recent-event timestamp so a genuinely future/stale field can be identified rather than silently clamped.
- Added Rust regression coverage for the combined projection/checkpoint path and for timestamp diagnostics.

**Verification boundary**
- Source changes and the bridge call chain were statically reviewed. No Cargo build, PyO3 build/import, Rust/Python tests or Windows runtime check was run, per owner-managed testing rules.
- Owner must update the local source from current `new-main`, rebuild/install both Rust extensions with `scripts\build_rust_extension.bat`, and retry Ren. If it still fails, the expanded error now reports the exact offending timestamps needed for the remaining data-specific correction.
- This targeted incident fix does not mark Project Integrity Tasks 1–3 complete and does not waive their repository-wide audit/remediation sequence.

## Owner-reported PyO3 atomic snapshot API mismatch — targeted correction (2026-12-01)

**Status:** [x] SOURCE / BUILD GUARDS IMPLEMENTED — OWNER WINDOWS REBUILD AND APPLICATION RESTART VERIFICATION PENDING.

**Evidence and correction**
- The application log repeatedly reports: `SelfAwarenessRuntime` has no attribute `production_snapshot_and_save`, although the current Rust source exposes that method in `rust/emotional_engine/src/python_bridge/runtime_methods/persistence.rs` and the Python adapter calls it.
- The captured log contains repeated instances of this same ABI/API mismatch; no distinct secondary exception was found in the supplied log.
- The loaded PyO3 class is therefore inconsistent with the Python adapter's required API. The evidence is consistent with a stale or mismatched installed extension or a process that retained an older imported binary; the precise local cause still requires a fresh process after rebuild.
- Added a fail-fast method check in `RustEmotionRuntime.create` so an incompatible extension is rejected with a direct rebuild/restart diagnostic instead of failing on every avatar frame.
- Extended `scripts/smoke_test_rust_extension.py` to require and actually invoke `production_snapshot_and_save`, validate its production DTO, confirm the character-scoped SQLite checkpoint exists, and verify the native telemetry event.
- Updated `scripts/build_rust_extension.bat` to clean only the `kira-emotional-engine` Cargo package artifacts before rebuilding and to reject a wheel that does not expose the required method immediately after installation.

**Verification boundary**
- The three code-file diffs and the method signature/call path were statically reviewed. No Cargo build, PyO3 build/import, test or application runtime was run by the assistant.
- Owner must fully exit Kira (including background processes), pull `new-main`, run `scripts\\build_rust_extension.bat`, confirm the smoke-test output includes `atomic emotion snapshot/checkpoint`, then relaunch Kira.
- If the fresh build fails at the new method check, the build now stops before Kira is launched and exposes the remaining extension packaging/build mismatch. If the smoke test passes but an already-running Kira still logs the old error, that process must be restarted to load the rebuilt `.pyd`.


## Owner-reported Emotion frame-loop persistence overhead — 2026-12-01

**Status:** [x] SOURCE FIX IMPLEMENTED — OWNER BUILD / WINDOWS RUNTIME VERIFICATION PENDING.

**Evidence and correction**
- The supplied runtime log showed `baseline_traits` and `production_snapshot_and_save` on nearly every avatar frame. The latter normally took 15–30 ms and twice took approximately 0.97–0.99 seconds.
- `RustEmotionIntegration.authoritative_snapshot` was calling the combined projection-and-SQLite-checkpoint operation on every frame. Rendering now uses the existing native production projection and requests a checkpoint only when the facade has pending mutations. Existing dirty-state coalescing remains in effect, and `close_character` still performs the mandatory final flush.
- Immutable baseline traits are cached per opened character in the integration adapter, avoiding repeated PyO3/runtime-lock crossings. The cache is cleared when the character closes and refreshed on the next open.
- No persistence format, native ABI, emotion policy, or character ownership boundary was changed.

**Verification boundary**
- Reviewed the source call path and confirmed the Rust runtime adapter already exposes the non-checkpointing production projection and dirty-state save machinery.
- No Cargo build, PyO3 rebuild/import, tests, benchmark, or Windows runtime session was run. Owner should rebuild/restart Kira and inspect the same telemetry operations; expected result is frame projections without a checkpoint write on every frame, with checkpoint writes only for dirty state and final close.


## Owner-requested ten-finding remediation — 2026-12-02

**Status:** SOURCE IMPLEMENTATION COMMITTED — OWNER BUILD / TEST / WINDOWS VERIFICATION PENDING.

- Findings 1, 5, 6 and 8 were checked against the current source: production Rust unwrap/expect hits were not found; bounded memory/event/history limits already exist; bridge validation and poisoned-lock error conversion already exist; the cited recent architecture commits are documentation-only.
- Findings 3, 4 and 7 are addressed by per-character staged Rust transactions for user messages, model-proposed signals, replies, standalone memory events and canonical events. The matching aggregate checkpoint is written before the in-memory state is committed; a failed transition or checkpoint leaves the live aggregate unchanged.
- Finding 2: optional telemetry and avatar-projection exception catches now emit diagnostics instead of silently discarding errors.
- Finding 9: the prior read-only/coalesced avatar projection and dirty-checkpoint correction remains in place; no duplicate persistence rewrite is introduced.
- Finding 10: added a manual-only Windows native build workflow and extended the build/smoke guards to require the atomic PyO3 APIs.
- Owner verification remains pending. No Cargo build, PyO3 build/import, tests, benchmark or GitHub Actions run was performed by the agent.

**Scope boundary:** This owner-directed list is not a completion claim for Project Integrity Tasks 1–3. Task 1 still requires the separate complete repository-wide audit; Task 3 remains blocked until Task 1 and remediation are reviewed.

### Periodic runtime telemetry capture window — 2026-12-01

**Status:** [x] SOURCE IMPLEMENTED — OWNER TEST / WINDOWS RUNTIME VERIFICATION PENDING.

- High-volume successful runtime_operation events are persisted and sent to live log listeners only during the first 30 seconds of each five-minute monotonic cycle.
- Error and non-success statuses remain continuously recorded; application behavior, Rust operation cadence, and persistence scheduling are unchanged.
- The first successful event in a new capture window reports how many successful events were suppressed since the previous window.
- The capture gate runs in the shared Python log writer, before disk queueing and live-listener fan-out. No timer thread or blocking wait was added.
- Added boundary regression coverage for the 30-second window, five-minute recurrence, and always-on error records. Tests were not run, per owner-managed verification rules.
