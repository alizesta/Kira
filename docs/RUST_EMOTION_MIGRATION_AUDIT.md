# Rust Emotion Migration — Source Audit

**Audit date:** 2026-11-30  
**Audited branch:** `new-main` (documentation changes are being prepared on `docs/rust-emotion-authority-audit-2026-11-30`)  
**Scope:** production emotion lifecycle for Kira, Ren and Mika; static source audit, not a runtime acceptance report.

## Executive result

The deterministic emotional domain has been cut over to the native Rust aggregate. Python is no longer the production owner of emotional state or emotional policy after a character's first-access migration.

**Ownership estimate (responsibility-weighted, not line-count):**
- **Core emotional decisions and persistent state: 100% Rust / 0% Python.**
- **Complete emotion-related subsystem, including adapters, prompt wording, metadata parsing, library/configuration and avatar presentation: approximately 85% Rust / 15% Python.**

The second split is an architectural estimate, not a measured LOC ratio. Python still has meaningful integration and presentation responsibilities; those are not counted as Python emotional-state logic.

## Responsibility audit

| Responsibility | Current owner | Evidence / boundary |
|---|---|---|
| User emotional-state classification | Rust | `classifier.rs` exposed through `SelfAwarenessRuntime`; `mood.detect_user_states` delegates to the Rust integration |
| Explicit feedback classification | Rust | Native classifier and Rust learning/feedback event path |
| Reply-emotion validation and weak keyword classification | Rust | Native classifier and reply normalizer; Python parser only extracts model metadata syntax |
| Emotion intensity, multi-emotion state, transition effects, momentum, decay and active-emotion hysteresis | Rust | `emotional_engine.rs`, `events.rs`, `runtime.rs`, `self_awareness.rs` |
| Conversational energy and time progression | Rust | Native emotional engine and character aggregate |
| Relationship continuity and decay | Rust | `relationship.rs` and aggregate event transitions |
| Behavior selection, safety/sensitive-context overrides, secondary tendencies and initiative normalization | Rust | `behavior.rs` exposed through the character-scoped PyO3 facade |
| Emotional-memory eligibility, candidate selection, create/reinforce, recall and retention | Rust | `memory.rs` and aggregate event handling |
| Feedback learning, learned traits, evidence, self-model and reflection limits | Rust | `learning.rs`, `introspection.rs`, `self_awareness.rs` |
| Character isolation and snapshot validation/restore | Rust | `CharacterId`, per-character registry/aggregate and versioned snapshots |
| Tool-result evidence candidate assembly and reflection-hint text | Python adapter | \`kira/emotion/rust_self_model_observer.py\` converts application tool summaries into candidate evidence and hint payloads; Rust validates and stores them and enforces self-model/reflection policy |
| Model tag syntax extraction and removal from visible reply | Python adapter | `kira/emotion/parser.py`; tags are untrusted transport metadata and Rust validates accepted values |
| Emotion library definitions, aliases, reaction/gesture/animation assets and character decay profile input | Python data/config adapter | `kira/emotion/library.py`, `emotion_library/*.json`; numeric runtime effects/config are validated and applied by Rust |
| Prompt wording and DTO construction | Python presentation | `kira/mood.py`, `kira/character/decision.py`; decision selection itself delegates to Rust |
| Avatar face/pose interpolation and rendering | Python/UI presentation | `kira/emotion/rust_director.py` projects Rust-selected state into library-defined visual assets |
| Legacy file discovery, sidecar/journal filesystem I/O and application lifecycle | Python adapter | `kira/mood.py`, `rust_runtime_integration.py`, `rust_self_awareness_shadow.py`; Python persists Rust-owned envelopes and does not interpret their emotional policy |

## Production flow

1. Python selects a validated character ID and parses only transport-level model metadata.
2. The adapter sends typed/canonical events and explicit timestamps to the character-scoped Rust aggregate.
3. Rust validates identity, provenance, vocabulary, confidence, numeric bounds and event ordering, then applies the domain transition.
4. Python writes/reads the versioned Rust aggregate envelope through the persistence adapter.
5. Prompt and avatar layers consume Rust projections; they do not recalculate emotional state.

After cutover, failures propagate. The active path does not silently fall back to a Python emotion engine. The former Python runtime path is retired; the old JSON files are migration inputs, not a parallel live authority.

## Important remaining Python responsibilities

Python is still present in the emotion subsystem, but these responsibilities are deliberately outside the deterministic emotional domain:
- Qt/application lifecycle and per-character context binding.
- Model-output metadata parsing and visible-text cleanup.
- Loading the external emotion library and supplying explicit configuration/effect data.
- Prompt phrasing, repetition guard integration, avatar reaction/pose rendering.
- Durable filesystem operations for Rust-owned snapshots and migration journals.

These areas explain why the whole subsystem is not described as 100% Rust. In addition, the application-side self-model observer assembles tool-result evidence candidates and reflection text in Python before submitting them to Rust; Rust remains responsible for validation, ownership, capability status and reflection constraints. Moving UI rendering, model transport parsing or filesystem calls into the Rust domain crate would violate the intended boundary.

## Verification status — do not conflate source cutover with acceptance

**Statically confirmed on `new-main`:**
- The production mood API reads Rust projections and dispatches canonical mutations to Rust.
- User-state and feedback classifiers, reply normalization, behavior decisions and memory policies call native Rust.
- `kira/character/decision.py` is a Rust decision adapter plus prompt wording/DTO formatting; it contains no Python scoring fallback.
- Rust authority is per character; the aggregate and sidecar contracts carry character identity.
- Python fallback/rollback to the retired emotion engine is explicitly rejected after cutover.

**Not established by this static audit:**
- Full behavioral parity across all historical fixtures.
- Restart/recovery acceptance for Kira, Ren and Mika on the target Windows installation.
- Simultaneous multi-character concurrency/isolation under real application load.
- End-to-end character rollback/recovery acceptance.
- Full Rust test suite, PyO3 rebuild/import and Windows desktop acceptance for the current HEAD.

The user previously reported a successful native extension build/import and that Kira answered after the timestamp regression fix. That is useful smoke evidence, but it does not prove all five acceptance gates above.

## Documentation drift found

The previous `rust/PYTHON_BRIDGE.md` still described KR-09/KR-12 diagnostic shadow mode, Python as authoritative, Python fallback, and Python-owned persistence. Those statements describe an earlier migration phase and contradict the current KR-13 source cutover. The bridge document is being rewritten to describe the current boundary. The older emotional-state and character-decision guides also contained references to the retired `kira/emotion/runtime.py` and Python-owned `kira_mood.json`; their current-architecture notices must supersede those historical descriptions.

## Audit conclusion

**Code ownership:** the emotional domain logic is Rust-owned. Python remains the application adapter and presentation layer.  
**Release confidence:** source cutover is implemented, but complete runtime acceptance is still pending. Do not describe the migration as fully verified until the outstanding Windows, parity, restart, concurrency and rollback gates have been executed.
