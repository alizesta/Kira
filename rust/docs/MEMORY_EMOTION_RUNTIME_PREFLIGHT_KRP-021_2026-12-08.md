# Memory and Emotion Runtime Integration Preflight — KRP-021

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-021 implementation is not started. KRP-005 and KRP-011–013 Runtime/domain foundations remain prerequisites.
**Execution:** Source inspection only; no memory/emotion user data, databases, code, dependencies or lockfiles were modified; no tests, Cargo commands or Actions were run.

## 1. Existing Rust domain owners

### Emotion

rust/emotional_engine is already a substantial Rust domain implementation. Its public surface exports EmotionalEngine, typed Emotion events/payloads, CharacterId/CharacterProfile and character-scoped emotional memory types. It includes policy/classification, transition effects, relationship/bond state, learning/introspection, projections, snapshots and a SelfAwarenessRuntime integration.

Character identity is the shared kira_core::CharacterId. Emotional state and emotional memories are explicitly scoped to CharacterId; Rust tests exercise Kira/Ren/Mika separation, reject cross-character restore/create and verify that resetting one character does not reset another.

Persistence is already Rust-owned and character-isolated. journaled_store.rs creates a separate {character}.emotion.sqlite3 database with checkpoint and bounded event journal tables, validates character ID and schema-v5 aggregate payload, appends journal + checkpoint in a transaction, maintains generations, rotates verified backups and preserves corrupt files before attempting verified recovery.

The production Python RustEmotionRuntime wrapper loads the PyO3 extension and requires SelfAwarenessRuntime; its documentation and failure paths explicitly disallow Python emotion fallback. It opens/restores each character, imports legacy files once, calls native classification/transition/relationship/learning APIs and closes/persists character state.

### Memory

rust/memory_engine is already the Rust-owned long-term memory engine. It reuses kira_core::CharacterId and exports typed MemoryStore, facts/evidence/habits/summaries, lifecycle, ingestion, retrieval, prompt-building and vector/index APIs. Its SQLite store is character-scoped and separate from the Emotion database and Chat transcript store.

kira/services/memory_service.py is an application adapter, not the memory policy owner. It creates a native MemoryEngine per character, warms Kira/Ren/Mika, validates returned CharacterId scope, schedules native observation/backfill/vector workers, handles bounded embedding queries, exposes item/initiative operations and drains workers/checkpoints/backups on shutdown. It explicitly fails if the native memory extension is missing; a Python memory fallback is disabled.

## 2. Remaining Python runtime/orchestration owners

Although domain algorithms and persistence are Rust-owned, Python still owns substantial integration:
- RustEmotionRuntime creates/holds the PyO3 SelfAwarenessRuntime and exposes many method-by-method wrappers.
- kira/services/mood_service.py is the sole application adapter to legacy kira.mood and wraps calls in a ContextVar-backed character scope.
- kira/services/memory_service.py owns per-character engine instance maps, warm-up/backfill/embedding threads, settings hooks, worker drain and backup orchestration.
- RuntimeSettingsApplicationService currently configures native memory adapters for the built-in Kira/Ren/Mika characters.
- Python composition/shutdown owns the timing and ordering of Emotion close, Memory worker drain, checkpoints, verified backups and native telemetry flush.

KRP-021 should integrate the existing Rust crates directly into the one Rust Runtime, not port their algorithms a second time and not create another Python-like service runtime in Rust.

## 3. Target single Runtime integration

Rust Runtime owns one Emotion service handle and one Memory service handle, each backed by its existing domain crate. Each domain retains its own store, schema, recovery rules, retention policy and typed API. The Runtime injects validated CharacterId and the shared Kernel clock/deadline/cancellation/telemetry contracts.

Required ownership:
- Emotion domain: mood state transitions, decay/hysteresis/confidence, reply classification, relationship/bond updates, learning/introspection, emotional memories and journaled persistence.
- Memory domain: long-term fact/evidence/habit/summary storage, ingestion, retrieval, embeddings/vector index, lifecycle/retention, prompt-context projection and observation worker lifecycle.
- Runtime/application layer: choose when to observe a Chat turn, request a memory context, apply user/reply/event emotion signals, schedule bounded work and publish typed events.
- Tauri/React: render safe state projections only; never instantiate an engine or open a domain database.
- Settings owner: supplies typed per-character configuration; no Emotion/Memory crate writes settings.

Character state must remain isolated by validated CharacterId at every API boundary. Do not use the active tab, global active character or mutable ContextVar as the authorization source.

## 4. Persistence and migration constraints

- Keep Emotion per-character journal/checkpoint files and Memory per-character store schema separate; they are different domains and have different recovery/retention semantics.
- Preserve Emotion schema-v5 aggregates, event journal generations, verified backup rotation and corrupt-file preservation.
- Preserve Memory schema migrations, observation watermarks, fact/evidence provenance, vector/index consistency and its existing recovery/backup behavior.
- Do not copy Chat transcript into either domain store. Chat history remains Chat-owned; Memory ingests explicitly selected observations with message IDs/provenance.
- Do not move Emotion journals, Memory facts or vectors into Harness RunStore.
- Legacy Python emotion/memory files may be imported only through the existing verified one-time import path; never silently merge two character stores.
- Startup recovery must complete or report a domain-specific degraded/unavailable state before Runtime advertises the corresponding capability as ready.

## 5. Integration sequence

1. KRP-011/012 finalize shared CharacterId, clock/deadline, typed errors/events and domain ports.
2. KRP-013 constructs exactly one Emotion and Memory owner in the Rust Runtime.
3. Replace PyO3 application wrapper calls with direct Rust crate APIs where composition permits; retain Python extensions only as temporary compatibility adapters for unmigrated legacy callers.
4. Move Memory warm-up, observation scheduling, backfill, vector work, query deadlines, shutdown drain and backup coordination into Rust Runtime/Memory application services. Keep provider embedding/network operations behind an explicit provider port.
5. Move MoodStateService and ContextVar character scoping into typed Emotion use cases; ensure every call carries CharacterId.
6. Replace RuntimeSettingsApplicationService callbacks with typed settings-change events from KRP-020.
7. Integrate Chat observation/context calls through KRP-018 and explicit message/conversation IDs; avoid duplicate observation or stale memory context.
8. Integrate Initiative/relationship projections through their owning domain APIs; no direct UI reads of internal engine state.
9. Remove Python RustEmotionRuntime/MemoryServiceAdapter and legacy mood facade only after all callers and shutdown hooks use the single Rust Runtime owner.

## 6. Required correctness tests

- concurrent Kira/Ren/Mika state updates and independent snapshots, resets, memories and settings;
- cross-character CharacterId mismatch rejected on every read/write/restore path;
- Emotion decay, hysteresis, confidence thresholds, signal deduplication, reply emotion normalization and relationship/bond transitions using injected clock;
- journal/checkpoint transaction rollback, generation ordering, schema-v5 restore, corrupt-file preservation and verified backup fallback;
- Memory ingestion idempotency, source/message watermark, provenance, fact/evidence lifecycle, forgetting/reset and per-character store recovery;
- vector/embedding timeout or provider failure falls back to bounded lexical retrieval without blocking Chat latency;
- one observation per committed message/turn; retries and duplicate events do not duplicate Memory or Emotion effects;
- worker cancellation/drain and shutdown deadlines; no store checkpoint before workers have safely drained;
- no Python fallback or duplicate Rust engine instance after cutover;
- no Chat transcript, secret, raw capture or unrelated RunStore state leaks into either domain store.

## 7. Verification boundary

Reviewed: emotional_engine public surface, CharacterId/CharacterProfile, Emotion runtime isolation tests, journaled SQLite store, memory_engine public surface/store, MemoryServiceAdapter, MoodStateService, RustEmotionRuntime and RuntimeSettingsApplicationService.

No owner database was opened, no user memory/emotion data was read, and no Rust/Python tests were executed. This report does not certify the currently installed PyO3 extensions match source ABI or that owner Windows backups can be restored. KRP-021 implementation remains ordered after KRP-011–013 and gated by KRP-005.

**No source code or personal memory data was modified.**