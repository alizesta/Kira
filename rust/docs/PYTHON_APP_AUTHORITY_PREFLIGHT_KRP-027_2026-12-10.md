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
