# KRP-027 — Python Application Authority Preflight

**Date:** 2026-12-10  
**Branch:** `new-main`  
**Inspected HEAD:** `00e4d7a95fbda500062f5af4ae4f400a7e736ec9`  
**Owner:** ChatGPT  
**Status:** In progress — ownership inventory only; no production behavior cut over.

## Objective

Remove Python as an application-policy, orchestration, state and lifecycle authority. Python may remain only as a temporary, explicitly bounded adapter during migration or as developer-only tooling. Every vertical slice must move to its already-designated Rust/Tauri/React owner, preserve data and character scope, switch production callers, and delete the replaced Python implementation in the same cutover.

## Source-backed inventory

The current Python application graph is registered in `kira/app/feature_modules.py` (24 feature modules). Factories defer imports, but this is still a Python-owned DI container and lifecycle graph. The source inventory under `kira/app/`, `kira/services/` and `kira/harness/` shows these remaining owners:

| Python owner / responsibility | Existing target task / owner | KRP-027 handling |
|---|---|---|
| Chat, context, provider routing and Chat persistence | KRP-018 | Do not overlap; wait for Rust handlers and caller cutover. |
| Session, character profiles and conversation identity | KRP-017 | Do not duplicate identity/session authority. |
| Harness admission, Run lifecycle, Plan/Kode custom loops | KRP-014 / KRP-025 | Keep Rust Engine/Broker as sole authority; migrate custom loops only through their task owners. |
| Capability catalogue, authorization and execution | KRP-019 | Do not create another policy engine or dispatcher. |
| Settings, secret and configuration ownership | KRP-020 | Rust Settings service is target; KRP-019 production authorizer remains a prerequisite. |
| Memory and Emotion service graph | KRP-021 (@Hana) | Explicitly excluded from this work; do not edit its paths or integration. |
| Voice and device lifecycle | KRP-022 | Excluded from KRP-027 implementation; keep device owner singular. |
| Vision, capture and Game Mode | KRP-023 | Excluded from KRP-027 implementation; keep capture/device owner singular. |
| Research, News, Skills and MCP | KRP-024 (@Hana) | Explicitly excluded; do not edit its paths or integration. |
| Kode/code execution | KRP-025 | Do not duplicate its worker, workspace or approval lifecycle. |
| Diagnostics/Supervisor | KRP-026 | Reuse the existing Rust diagnostics owner. |
| Native window/OS services | KRP-032+ | Tauri owns OS/window APIs; Rust owns policy. |

### Unclaimed Python application policy found during inspection

- `kira/app/brain_application.py` and `kira/app/reflection_application.py` are thin wrappers, but their implementation authority remains `kira/brain.py`.
- `kira/brain.py` contains deterministic stage selection, role-route selection, per-character reflection hint state, cooldown/rate-limit state, optional background reflection and memory-writer orchestration. Its state is stored in `kira_brain_state.json` for Kira and hashed per-character paths for other characters.
- The Rust `emotional_engine::introspection::reflection` module is not by itself proof of parity with the application-level Brain/Reflection contracts; it must not be substituted without mapping the public behavior and persisted state.
- `kira/app/background_application.py` owns a Python background queue/advisor wrapper around Harness. Its Run execution path overlaps KRP-014 and must not be independently migrated here.
- `kira/app/initiative_application.py` owns cross-domain policy over Memory, Emotion, Chat and Settings. Its state/domain dependencies overlap KRP-017/018/020/021; do not migrate it by bypassing those service owners.

## Safe sequencing and gates

1. Complete the source inventory and identify each Python authority's canonical target owner (this document).
2. For each remaining slice, require the owning task's Rust service/typed IPC handler, explicit CharacterId/SessionId, Settings/Capability authorization, persistence compatibility and lifecycle hooks to exist first.
3. Select one non-overlapping slice only after those prerequisites are present. Initial candidate for a later vertical slice is Brain/Reflection, subject to a public-contract and state-format parity review.
4. Add contract tests for success, invalid settings, malformed state, clock boundaries, cooldown/rate limits, cancellation and Kira/Ren/Mika isolation. Preserve existing state files and migrate atomically; no silent reset.
5. Switch the production caller and delete the corresponding Python policy/state owner in the same commit only after parity and recovery evidence. A wrapper remaining for presentation is acceptable only if it contains no policy/state authority.
6. Repeat until the Python composition root, DI/module lifecycle and remaining services are no longer required by the installed application. Do not delete shared bootstrap/Qt paths ahead of their named KRP-030–069 replacements.

## Constraints and exclusions

- Active concurrent owners: KRP-021 (@Hana) and KRP-024 (@Hana); no files owned by those tasks may be modified here.
- No second Runtime, event bus, scheduler, RunStore, capability broker, settings store or device owner.
- No GitHub Actions are to be run.
- Tests/builds are not claimed as run in this preflight. The available GitHub source connector cannot execute the repository's local Cargo/Python/Windows test commands.
- No Python code has been deleted and no production call path has been redirected by this preflight.

## Initial result

KRP-027 is now claimed and its ownership inventory is recorded. It is not blocked as a whole, but most domain slices are intentionally sequenced behind their active owner tasks. The first safe implementation slice will be selected from the unclaimed Brain/Reflection authority only after its persisted-state and caller contracts are fully mapped.

## Brain/Reflection contract map (follow-up inspection)

Inspected `kira/brain.py`, `kira/app/brain_application.py`, `kira/app/reflection_application.py`, `tests/test_brain_quality.py` and `tests/test_brain_reflection_ownership.py`.

### Public application contract

- `BrainApplicationService`: `decide`, `default_decision`, `extend_prompt`, `reset_state`, `status`.
- `ReflectionApplicationService`: `after_turn`; it also performs a best-effort shadow observation into the Rust self-model, which must not become an authoritative dependency or alter an already-delivered reply.
- `Decision` carries stage, reasons, role route, reflection mode and brain mode. Stage selection is deterministic and must remain model-call-free.
- Explicit local-only intent overrides deep routing. The decision path normalizes Persian/Arabic text (including ZWNJ) through `kira.modes`; this normalization and the safety keyword corpus are part of the behavior contract, not incidental implementation details.
- Deep prompt contribution is conditional on route metadata. Unknown, failed or context-constrained route inspection must not inject the deep prompt.
- Reflection findings include hidden tool failures and contradictions; hints are low-priority untrusted input, bounded by TTL, turn count, size and repeat-signature cooldown. Reflection never rewrites or re-asks the completed response.
- Optional model reflection and memory writing are budget-gated and rate-limited. Budget-hook failures fail closed. Memory-writer cursor advancement is allowed only after verified ingestion; invalid model output or storage failure must leave the cursor unchanged and back off.
- Character state is isolated by character ID. Kira retains the legacy root file `kira_brain_state.json`; non-Kira IDs use a SHA-256-derived directory under `brain/<digest>/`. State normalization rejects malformed/future timestamps, fractional/boolean counters and malformed nested structures.

### Existing regression surface

`tests/test_brain_quality.py` covers deterministic routing, Persian normalization/local-only precedence, code/deep detection, mode fallbacks, constrained-route prompt suppression, malformed/future hint rejection, state recovery, writer cursor safety, budget failure, per-character memory access, hidden partial tool failure and duplicate-hint handling.

`tests/test_brain_reflection_ownership.py` covers service delegation, exactly-once reflection delegation, UI-to-legacy import direction and Runtime registration/injection.

### Cutover blockers

1. The current Rust reflection module is introspection-domain logic, not a demonstrated implementation of this complete Brain application contract.
2. No verified Rust owner or typed IPC contract for the Brain decision/role-routing/prompt contribution surface was found in the inspected files.
3. The Brain state JSON has no Rust-owned versioned migration/backup/recovery path recorded here. Do not redirect writes or delete the Python state owner until a loss-aware migration and restart test exists.
4. The decision's Persian normalization and local-only keyword policy must be ported from frozen fixtures; a simplified English-only Rust matcher would be a security/behavior regression.
5. Optional model reflection and memory-writer work depends on KRP-018 provider routing, KRP-019 capability/authorization, KRP-020 Settings and KRP-021 Memory ownership.

**Decision:** Brain/Reflection remains the first candidate slice, but it is not yet safe to cut over. The next implementation step is to design the Rust-owned typed contract and versioned per-character state repository after confirming the exact crate/Runtime ownership; until then, keep the existing Python path intact. No code path or persisted file was changed by this follow-up.

## Implemented slice 1 — deterministic Brain decision core

**Implementation (2026-12-10):**
- Added `rust/kira_app/src/brain.rs` and exported it as `kira_app::brain`.
- Added typed `BrainStage`, `BrainMode`, `ReflectionMode`, `BrainReason`, `BrainSettings` and serializable `BrainDecision`.
- Ported the deterministic decision path: complex-plan/unfinished-task signals, analysis-intent patterns, code-intent patterns, local-only override, long non-chat request threshold, attachment handling, safe setting defaults and stage-specific role route lookup.
- Ported the Persian/Arabic text normalization relevant to Brain classification: lowercasing, Arabic Yeh/Kaf folding, ZWNJ/RLM normalization and truncation before the three legacy attachment trailer markers. The standalone Persian hacking token retains explicit Unicode word-boundary checking.
- Added the already-locked `regex 1.13.2` as a direct `kira-app` dependency and updated the root lockfile dependency list.
- Added **14 unit tests** in the new module for ordinary chat, English/Persian analysis, local-only override, hacking word boundaries, long chat/task, attachment payload exclusion, complex plan/task reasons, surface-only, invalid setting fallbacks, disabled Brain and role route selection.

**Commits:** source `8d87e8bdca2390205622fe16ff098edc0aaeec3d`; manifest `cae833940c545914ab23e556e39ec75c10767ff2`; module export `2d6995de586c29e6953d4e4ea0a0a8af3a02a64b`; lockfile `3eee5cb912320de5aef07653e9bd7775ac04925d`.

**Boundary:** this is a Rust-owned pure policy module, not yet a production cutover. No Python Brain caller was redirected or deleted; no Reflection state, model reflection, memory writer, prompt assembly or route execution was ported. The Tauri/Host IPC command and canonical generated TypeScript contract have not been added. The current Python implementation remains authoritative until parity, state migration/recovery and caller cutover are complete.

**Verification:** source and manifest/lockfile readback confirmed the module export, decision API and 14 authored tests. Cargo check/test, Clippy, formatting, Python parity and runtime integration were not run. GitHub Actions were not triggered.
