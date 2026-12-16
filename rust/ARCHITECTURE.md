# Kira Rust Architecture

**Active implementation branch:** `new-main`  
**Status:** historical implementation description; owner build, import, test and real-data acceptance in this snapshot remain unverified.

**Current product target:** [Rust Core + one Web UI + Tauri, with complete Qt/Python-runtime retirement](../docs/PLATFORM_REBUILD_ARCHITECTURE.md). The active work queue is [Kira Optimization Tracker](../PROJECT_TRACKER.md). This older file records the Rust domain baseline, not the final application architecture.

## Purpose and ownership

The Rust workspace owns deterministic, character-scoped emotion state and long-term memory. Python remains the application integration layer: UI and avatar presentation, LLM/provider calls, audio/TTS, chat-database access, and platform-specific orchestration.

The emotion crate is `rust/emotional_engine`. Its production ownership chain is:

`PySelfAwarenessRuntime` → `SelfAwarenessRuntime` → `CharacterRegistry` → one `CharacterState` per validated `CharacterId`.

A character state owns its profile, emotional engine, relationship, processed-event ledger, self-model, emotional-memory store and learned profile. No state object is shared between Kira, Ren or Mika.

## Runtime boundaries

- `events`: typed canonical events, provenance, confidence and event validation.
- `runtime/character_state`: aggregate ownership, staged all-or-nothing event application, reset and snapshot coordination.
- `emotional_engine`: deterministic emotion/behavior transitions and runtime configuration.
- `relationship`: relationship state and deltas, owned by `CharacterState`.
- `memory`: short-form emotional memories owned by the emotion aggregate. This is distinct from the long-term memory engine.
- `introspection`: evidence-backed self-model, capability estimates and reflection hints.
- `learning`: character-scoped feedback evidence, bounded trait updates and rollback history.
- `policy`: versioned `EmotionPolicy`, registered defaults and validation.
- `projection`: production-facing emotion/self-awareness views.
- `python_bridge`: PyO3 adapter and Python-compatible API surface.

LLM-produced signals are proposals. Rust validates and applies them through typed events; model output does not directly mutate persisted state.

## State and isolation invariants

1. Every public state operation validates and carries a `CharacterId`.
2. Each character has independent runtime synchronization; the registry lock is not held while native character work runs.
3. Event application stages all affected domains and commits them together. Duplicate event IDs are no-ops; stale, malformed or foreign-scope events are rejected without partial mutation.
4. State-changing operations receive explicit timestamps. Time cannot move backwards.
5. Reset affects only the selected character and clears its emotion, relationship, learning, emotional memories and self-model together.
6. Self-model verification requires timestamped evidence; counter-only legacy evidence cannot establish a verified capability.
7. Python must surface native failures. There is no retired Python emotion-engine fallback.

## Canonical persistence contract

The complete character aggregate is serialized as **schema v5** (`AGGREGATE_SNAPSHOT_SCHEMA`). It is one versioned JSON document with these top-level members:

- `schema_version`, `character_id`, `captured_at`
- `profile`
- `emotional_state` and `runtime_config` as JSON objects
- `self_model` and `emotional_memories`
- `learning` fields (`revision`, `profile`, `history`) directly under the aggregate member; the old nested learning schema/character wrapper is flattened and inherits aggregate identity

The canonical document does not wrap another snapshot schema and does not encode domain JSON as strings inside JSON. SQLite stores this document as the per-character checkpoint payload and appends the same payload to its bounded journal in the checkpoint transaction. Read-only checkpoint loads do not create or modify files. The store validates database identity, schema and integrity; damaged databases are preserved before verified-backup recovery.

The atomic JSON sidecar reader remains only as a migration compatibility path. New sidecar writes use the direct schema-v5 aggregate document, not the former schema-2 wrapper.

### Compatibility window

- Schema v5 is the only format emitted by the current aggregate serializer.
- The decoder temporarily accepts bare schema-v3 snapshots and schema-v4 aggregate envelopes so existing data can be migrated.
- The sidecar migration reader temporarily accepts schema-1/2 wrappers.
- Legacy Python runtime files are imported by the native importer when no current Rust generation exists.
- These readers are **not removed** until the repository owner confirms successful migration against copies of real Kira, Ren and Mika data. No legacy source file is deleted automatically.

## Policy and character profiles

`EmotionPolicy` is versioned through the shared `kira_core::PolicyVersion`. Registered scoring, learning, memory, classifier, event, projection and prompt bounds are validated centrally. The runtime config persists the policy version.

The currently configured decay multipliers in `emotion_library/reactions.json` are Kira `0.8`, Ren `1.0`, and Mika `1.4` (the library contract defines `1.0` as shared half-lives; below 1.0 slows recovery and above 1.0 accelerates it). These are existing source-controlled values, not newly inferred tuning. The expanded per-character table—reaction tempo, absence/return sensitivity, ambiguity handling, momentum/recovery and hysteresis—remains owner-gated; agents must not infer or fill in those values. Shared defaults are not a substitute for approval of character-specific differences.

## Python application boundary

Python supplies validated application inputs, character profile data, explicit timestamps, legacy source paths and provider results. It calls the Rust lifecycle and typed APIs. Qt/UI, avatar rendering, LLM/audio/TTS providers and external tool execution remain Python-owned. See [`PYTHON_BRIDGE.md`](PYTHON_BRIDGE.md) for the concrete adapter contract.

## Long-term memory

The long-term memory engine is a separate Rust domain in `rust/memory_engine`, with shared primitives in `kira-core`. Its target and persistence details are documented in [`MEMORY_ARCHITECTURE.md`](MEMORY_ARCHITECTURE.md). Cross-domain DTOs and ownership rules are documented in [`CROSS_DOMAIN_CONTRACT.md`](CROSS_DOMAIN_CONTRACT.md).

## Owner acceptance still required

Source implementation does not establish build or runtime correctness. The owner must run the supported Windows release build and PyO3 import, Rust format/check/Clippy/tests, Python integration tests, Kira/Ren/Mika isolation and restart checks, legacy migration against copied real data, corruption/recovery checks, and behavioral-naturalness scenarios.

Profile values and behavioral scenario outcomes are recorded only after owner approval and actual execution.

## Core Kernel status and migration boundary — 2026-12-01

The current `kira-core` crate is the shared Rust foundation for the Emotion and Memory domains. It provides validated character identity, shared time/error primitives, policy versioning, cross-domain contracts, SQLite/recovery primitives and bounded native telemetry. It is **not yet the complete application Kernel**.

The application-level lifecycle currently remains in Python:
- `kira/ui/bootstrap.py` is the production composition root.
- `kira/app/dependency_container.py` owns dependency registration/resolution.
- `kira/app/module_manager.py` owns application feature registration, dependency-aware startup/shutdown and module states.
- The Python EventBus carries notifications; it is not a general-purpose service-call router.
- Feature factories and Qt/window-scoped controllers retain their current lifecycle responsibilities.

The target Rust Kernel may eventually own stable lifecycle contracts, module and capability registries, contract/version registration and core configuration. A future Rust Runtime may own bounded task scheduling, cancellation, deadlines and orchestration. Neither subsystem should be treated as implemented until source APIs and their Python compatibility adapters exist.

**Migration rule:** do not duplicate or remove the current Python ModuleManager, DependencyContainer or EventBus as a preliminary step. Introduce typed Rust contracts, adapt one boundary at a time, preserve existing startup/shutdown semantics, and require owner-run build/import/tests and Windows runtime acceptance before cutover.

The current implementation work is tracked in [Kira Platform Rebuild Tracker](../PROJECT_TRACKER.md). See the target architecture for the final Rust Core, Tauri and Qt-free product boundaries.
