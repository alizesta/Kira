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

## Implemented slice 2 — versioned Reflection prompt state and prompt projection

**Implementation (2026-12-10):**
- Added `rust/kira_app/src/brain_state.rs`, exported as `kira_app::brain_state`. This is an application-level low-priority prompt hint model, intentionally distinct from the evidence-backed `kira_emotional_engine::ReflectionHint`.
- Added a v1 state document with an explicit validated `CharacterId`; v0 imports the existing Python JSON shape, while v1 rejects missing/mismatched character identity. Malformed schema versions, unsupported future versions, non-object roots and invalid clocks fail closed.
- Legacy `writer` and other unknown top-level subdocuments are retained as opaque JSON during a read/modify/write projection. This prevents this slice from overwriting the memory-writer state that has a separate KRP-021 owner.
- Ported hint cleanup, the 220-character cap, URL/markup/control-character removal, 3,600-second TTL, two-turn read bound, one-completed-turn consumption behavior, one-active-hint rule, 12-entry signature history and eight-turn repeat suppression.
- Ported model-reflection reservation state with a 180-second spacing gate and six-per-hour limit. The caller must persist the reservation before starting the optional model request; failed persistence must prevent the request.
- Added Brain prompt projection to `kira_app::brain::extend_prompt`. It adds the deep block only for a known remote route or a known local route with context size above 4,096; missing/unknown route metadata is conservative. Reflection-off invalidates the pending prompt hint; Brain-off leaves it untouched. News context remains outside this function under its existing owner.
- Added 16 state tests and 4 prompt-projection tests (18 Brain classifier tests remain in the first module), including legacy import, writer-subdocument preservation, v1 round-trip, character mismatch, malformed/future schema, invalid clock, expiry, sanitization, turn consumption, duplicate signatures, bounded history, rate limits, unknown/small/large/remote route behavior, and Brain/Reflection off semantics.

**Additional commits:** state model `37f84070cea7db2397ce63cfff9a597cd3067be1`; module export `4ee1b8779f9abe57d6323959e589a48101ad678c`; schema/clock fail-closed `7e8c5ce8598b577800d3db2e104fd9730081edc9`; scope/version regressions `428bec1eb8bc28e033a9664958f6a22ae6fbf6f7`; serialization/scope round-trip `4f4275db3194bcf55dd716821b4853102d404c68`; prompt projection `c15f9326c009cbc7a688dbd23ef4e9cc4973ba0c`.

**Verification boundary:** GitHub readback confirms both modules are exported and contain 18 + 16 authored unit tests. No Rust build/test, Clippy, rustfmt, Python differential test or runtime test was executed. No data files were read/written. The new state model is not yet wired to a disk repository or production lifecycle; the old Python implementation remains the sole production writer/reader. The Tauri/Host IPC contract and React client remain unchanged.

## Implemented slice 3 — durable per-character state repository

**Implementation (2026-12-10):**
- Added `rust/kira_app/src/brain_state_store.rs`, exported as `kira_app::brain_state_store`.
- `BrainStateRepository` preserves the legacy file layout: Kira uses `DATA_DIR/kira_brain_state.json`; other character IDs use `DATA_DIR/brain/<first-24-hex-of-SHA256(lowercase-id)>/kira_brain_state.json`.
- Legacy v0 JSON loads into the v1 typed state document, with explicit CharacterId binding. Non-canonical mixed-case caller IDs are normalized to the same lowercase namespace used by the old Python owner.
- Reads reject symlink/non-regular data files, symlink/non-directory parent components, corrupt JSON and documents over 1 MiB. Failure does not replace, truncate or silently default a corrupt existing file.
- Commits use an FNV-1a revision token for optimistic stale-write rejection, one repository-instance mutex, a verified immutable backup of prior bytes, create-new+fsync temporary files, atomic replacement (MoveFileExW with WRITE_THROUGH on Windows; rename on Unix), and parent-directory fsync on Unix.
- The state document preserves the opaque memory-writer subdocument while migrating prompt-review and reflection-budget fields. The repository is **not registered in Runtime and is not invoked by production**; this avoids a dual-writer race with the currently active Python owner.
- Added **7 repository tests** for legacy Kira-file migration/backup, old character hash layout, mixed-case ID canonicalization, stale revision rejection, symlinked file/directory refusal, oversized data and corrupt-data preservation.

**Commits:** repository `9023da57e25ea436edff30cb9877dc394eeed400`; directory/backup hardening `f8f844ef01d2b55eea3eddc6752027e7728f448a`; SHA-256 dependency `b0b0e14d3b0c7718f7daa546ceb9298332a172e3`; lockfile `0d2aea319f336ec656fa8771062608d76d04d8e0`; module export `1f1c3347ea810c07c5e3f9d18b7e8075ad253181`; digest/import cleanup `d7ba17c7d9f10060d2b095cb818684d73e879ebd`; canonical character scope `c62e7cb2fcccf7849817555e997d48fe8c62d199`.

**Verification:** branch readback confirms the repository module/export, direct `sha2 0.10.9` dependency and root lockfile entry; 7 repository tests are present. No Cargo check/test, Clippy, formatting or Windows/Linux filesystem test was run. The per-instance mutex does not claim cross-process locking; the target architecture requires one Runtime owner. Explicit single-writer production registration/cutover remains a separate acceptance gate.

## Implemented slice 4 — deterministic post-turn Reflection checks

**Implementation (2026-12-10):**
- Added typed tool outcome statuses and review finding codes to `kira_app::brain`.
- Ported the deterministic Persian/English action-claim check: a response that says an action happened is flagged only when no tool succeeded and either a tool was expected or delivery mode is Task.
- Ported hidden-tool-failure detection: any Error/Denied/BadArgs/UnknownTool result is flagged when the response contains no failure disclosure. A successful tool does not mask a different failed tool.
- Added `review_completed_turn`: Brain-off leaves state untouched; otherwise the completed-turn counter/hint consumption advances; Reflection-off suppresses new findings; at most the first non-duplicate deterministic finding is stored, preserving the legacy ordering and signature cooldown.
- The memory-backed identity/name consistency check remains excluded until the KRP-021 Memory handle can be injected through its existing owner. No provider calls or model reflection are made by this pure function.
- Added 7 unit tests for Persian action claim, chat-vs-task/tool-expected gating, mixed success/failure results, failure disclosure, failure without an action claim, first-finding ordering/lifecycle, Reflection-off and Brain-off behavior.

**Commit:** `8ae83b126f38414f46459d3eee9aa68ea03f140f`.

**Verification:** GitHub readback confirms the new typed API and tests; no Rust build/test, Clippy, formatting, Python differential test or runtime integration was run. Production callers still invoke Python Brain/Reflection; no caller was redirected.

## Implemented slice 5 — Memory-backed identity check, reset/status, and one Runtime facade

**Implementation (2026-12-10):**
- Completed the legacy name-claim review rule. `check_reply_with_known_name` recognizes Persian `اسمت` / `اسم تو` and English `your name is`, skips replies containing a question mark, validates a 2–20 character alphabetic token, and flags a mismatched claimed name only when a known character-owned name is supplied.
- The normalization used for identity matching now mirrors `kira_memory_engine::text::normalize`: Arabic/Persian Yeh/Kaf, Teh Marbuta, Alef variants, Waw/Hamza variants, Arabic/Persian digits, diacritic/tatweel/directional-mark removal and ZWNJ whitespace normalization.
- Added `UserNameReader` as a narrow read-only port and implemented it for the existing KRP-021 `MemoryHandle` by calling `current_value(character_id, "user", "name")`. The CharacterId is explicit; no active-character inference, new Memory store or Python Memory wrapper is used. Memory errors suppress only this optional identity check. Brain-off and Reflection-off do not query Memory at all.
- Added `BrainStateDocument::reset_prompt_review` to match the Python reset contract: clear turn/hint/signatures while preserving the independent model-reflection budget and opaque writer metadata. Added a status projection for turn, pending hint and an externally supplied bounded/sorted list of background task names.
- Added repository-level `reset` (optimistic revision check) and `status` methods. Reset cannot overwrite an intervening writer and retains the reflection/writer subdocuments.
- Added `rust/kira_app/src/brain_runtime.rs`: `BrainRuntimeService` implements the existing `kira_app::Service` lifecycle and exposes one cloneable `BrainHandle`. The handle gates operations until Runtime readiness and owns the application sequence for decide, prompt projection, completed-turn review + CAS persistence, reset and status. It accepts Settings/route metadata from their existing owners and borrows the current Memory reader; it does not introduce a provider, event bus, scheduler or Memory owner.
- Exported the new facade as `kira_app::brain_runtime`. It is **not yet registered in the actual Host composition root**, so this code is a Runtime-ready service implementation but not a production cutover.
- Added 10 more Brain tests for name matching/normalization, Memory scope and failure isolation, disabled-reflection lookup suppression; 2 state tests for reset/status; 2 repository tests for persisted reset/status; and 3 Runtime facade tests for readiness, review→prompt→reset persistence, and character isolation.

**Commits:** wrong-name checks `5d205090560263278e1e2fadfab2e8d95443bedc`; existing MemoryHandle adapter `4da62010348e6aa1dd42a19b7285b3cdf817f83d`; Memory normalization and disabled-read correction `f27f7b2887a7bd7d9e09310ed5fa473922df7870`; typed lookup error `13282ec81e4b2a183af95d9bed654c8f59512b86`; reader-test contract fix `fde8650528349394747808f6649ecf572e0de561`; Arabic fixture fix `a88c3f7e66a784763d3a48ce1d789eab0734da29`; state reset/status `4dcaba1a066fd10b0ba517f129a041daac169839`; repository reset/status `330efcaae3dd6c3f072194eb6a711705f40e96b9`; Runtime facade `49ff6420671ae6757da6330ef4158332c7b068ed`; snapshot lifetime correction `2274ab04a4238d157fda325fef3389ff33b6bf51`; module export `e6c656e27d0c8545a0fb9da0a5ff5c8a1de9dc36`.

**Verification:** readback confirms `brain_runtime.rs` exports and contains 3 authored Runtime tests; source files currently contain 35 Brain, 18 state, 9 repository and 3 Runtime tests (**65 authored total**). None were run. Cargo/build, Clippy, rustfmt, Windows atomic replacement, cross-process writer behavior, Python differential parity and the actual Host Runtime registration/IPC path remain unverified. The repository mutex is process-local; production safety still requires one registered Runtime writer and retiring the Python writer before enabling Rust writes.

## Implemented slice 6 — single Host Runtime registration and Chat integration

**Implementation (2026-12-10):**
- Registered exactly one `BrainRuntimeService` in the existing `kira_host::Host` `RuntimeBuilder`; no second Runtime, scheduler, event bus or Memory store was created.
- Attached a `BrainChatConfig` to the existing Rust `ChatService`. The chat worker supplies typed Brain settings, the planned route metadata and the shared Memory reader. Brain role-route preference can only reorder a route already returned by the canonical Planner; it cannot add or authorize a provider.
- On Chat completion, Brain review runs only after the assistant response is persisted. It reuses the same Runtime-owned KRP-021 `MemoryHandle` and the explicit session CharacterId. Current Rust Chat v1 has no native tool-result payload yet, so this adapter passes no tool outcomes; tool-claim/hidden-failure rules are implemented in the pure Brain contract but are not yet fed real KRP-018 tool outcomes.
- The current Rust route model does not expose model context capacity. For a local route, Brain receives unknown capacity and suppresses Deep prompt injection conservatively; a known remote route may receive the Deep block.
- Correction after inspecting the canonical `kira/settings_schema.py`: it already declares `brain_mode`, `brain_reflection` and `role_routes` (the role routes are catalogued as nested leaf paths). Host now reads the two scalar settings and each approved `role_routes.<role>` leaf through the existing `SettingsHandle`, then constructs `BrainSettings`; no parallel settings store or raw file reader was introduced. Settings read/recovery failure remains fail-safe via `BrainSettings::default()`. Added a Host integration regression that initializes `brain_reflection=off`, runs a completed Chat turn and verifies state advances without creating a hint (authored, not run).
- Added a Host Chat integration test that runs a Rust turn, saves the assistant response, performs the character-scoped name review and verifies the pending hint in Brain state. Test authored, not run.

## Pre-cutover persistence isolation — required while Python remains active

The Host/Chat path is not allowed to overwrite the file that the legacy Python Brain still owns. `BrainStateRepository` now has two explicit modes:
- `new(root)` selects `SharedLegacy`, targeting the canonical Python-compatible paths; it is reserved for after Python has stopped being the writer.
- `new_shadow(root)` selects `Shadow`: it imports the canonical Python state **read-only** when no Rust state exists, then writes to the separate `kira_brain_state.rust-v1.json` in the same character directory. Once a shadow exists, later Python file changes are not silently merged over the Rust state.
- `BrainRuntimeService::new` uses Shadow mode, so the Host composition does not write `kira_brain_state.json`. Existing Kira/hashed-character source paths and v0 parsing remain unchanged.
- Shadow mode retains optimistic revisions, backups, atomic replacement and path validation. A Unix regression rejects a symlinked canonical legacy import source; another test proves the legacy bytes remain unchanged while Rust shadow bytes persist separately.
- This avoids ordinary two-writer overwrites during staged rollout. The repository lock is still process-local; it is **not** a cross-process lock. The product still requires one Host Runtime process and a separately accepted final single-writer transition before promotion to SharedLegacy. No automated shadow-to-canonical promotion is implemented yet.

**Commits for Host/Chat and shadow slice:** Host Runtime registration `bdfa4be05236fc546d7d5a37a076bd96e1b0a9b9`; Chat lifecycle integration `4261f3c39274292d3f8211d1aa76f413064f9f33`; Chat integration regression `0afafbda1ecc3dbc19d20392a39d11596d45698e`; Brain role-route reorder (admitted routes only) `363aba2d5e2387ba022fde0b79a8d4074de2de56`; shared Memory-reader trait-object fixes `29ad57a78cb023f3dcd5116e8d53dee36b81f9e4` and `a8b3662dc52d157f761e5ebd52dfa5c3bb6c80fe`; optimistic retry `41e644b86f63b0cb29637a54d394a08401174040`; concurrent retry regression `2f8a3fb043de079b1d4deb181c45aee125aa53dd`; shadow repository `8e73969caff2f8d98f79d4d777b72c453d5756d6`; Runtime shadow selection `033008db6116e35fdafe9982283861866e513974`; Chat test shadow path `e4fa800891057773cb79707593805ef931f62101`; shadow symlink test `b31157ac392fa1cf3e9dd281839474a803ebf37d`.

**Verification:** GitHub readback confirms Brain is registered in the existing Host Runtime, Chat attaches it, and the staged repository constructor is used by `BrainRuntimeService`. Authored KRP-027 coverage currently comprises 35 Brain classifier/review/prompt tests, 18 state tests, 11 repository tests, 4 Runtime tests and 1 Host Chat integration regression (**69 tests authored, 0 run**). No Cargo/Python build/test, Clippy, rustfmt, Host runtime test, Windows filesystem test, or GitHub Actions workflow was executed. Python production callers and the legacy writer have not been redirected or deleted.

## Follow-up — Settings ownership and first-shadow-write race protection

- Corrected the Host Brain settings adapter to read `brain_mode` and `brain_reflection` through the existing typed `SettingsHandle`, and to read `role_routes.surface/deep/reflection/memory` individually through their catalogued leaf paths. The canonical Python settings schema already declares these values; the Rust Host no longer hardcodes defaults when settings are available. A read/recovery error falls back safely to `BrainSettings::default()`.
- Added a Host integration regression that starts with `brain_reflection=off`, runs a completed Rust Chat turn and checks that the turn counter advances without creating a hint. Test authored, not run.
- Hardened Shadow-mode first commit: a read-only import records the exact legacy source revision in an internal migration field. Before creating the first Rust shadow file, commit re-reads the canonical Python file and rejects the write if those source bytes changed since import. Runtime's bounded CAS retry reloads the newer source state instead of silently shadowing a stale snapshot.
- Added a regression for a Python legacy-file update racing between first import and first shadow commit. Test authored, not run.
- Repository tests now total 12; full KRP-027 authored coverage is **71 tests** (35 Brain, 18 state, 12 repository, 4 Runtime, 2 Host integration), zero executed.
- Commits: Settings adapter `d05768f288003a3cb625257ec6df24104ddf9227`; role-route leaf correction `cdfa370c714007a60ad9f471182bb96eca6d1c0f`; Host Settings regression `45be42e227f0837508e1dd0551dc288420b0e5be`; Settings documentation correction `01bfbab23676767e31a34759507d732b6ecd878d`; tracker integration update `e4eedf322054252bb2ce1bc123b97c4914ba36c9`; shadow source-revision CAS and regression `74f174b31b919cc17182e28267dfb076ffe95283`.

The Host still does not expose Brain-specific UI commands or a React Settings screen. Python production call sites and the Python writer remain active; Shadow storage is mandatory until a reviewed single-writer cutover.

## Implemented slice 7 — optional model-reflection contract and budget reservation

- Added a bounded model-review system prompt and request-body builder. User text is clipped to 900 characters, reply to 1,500 characters, and at most four known facts are included (160 characters each). Facts and conversation text are explicitly treated as data, not instructions. The eventual Provider adapter must run canonical secret redaction before transport.
- Added strict JSON response parsing: at most 8 KiB, an object with only the allowed issue/hint keys, a boolean issue value, and a non-empty hint when issue=true. Fenced JSON is tolerated; malformed or oversized output is rejected.
- Validated model hints are clipped to 180 characters and passed through the same URL/markup/control sanitizer, active-hint protection and signature cooldown as deterministic findings.
- Added Runtime-owned reservation and result APIs. Reservation is allowed only for Deep + Model mode, a reply of at least 80 characters, and no deterministic finding; the hourly budget write commits before the provider call. Storing a model result requires the same active decision and a recent persisted reservation.
- Added five Brain unit tests and two Runtime tests for clipping, output parser bounds, no-issue behavior, hint sanitization/dedupe, active-hint protection, eligibility, cooldown and reservation-backed persistence.
- **Provider execution is still not connected.** No detached thread or second scheduler was introduced. The eventual adapter must use the existing Chat/Provider execution and lifecycle owner, source facts via the same scoped Memory handle, redact secrets and obey its bounded cancellation/deadline path.
- Current authored coverage: **79 tests** (41 Brain, 18 state, 12 repository, 6 Runtime, 2 Host integration); zero have been run.

## Implemented slice 8 — character-scoped Brain status/reset IPC and Settings controls (2026-12-12)

- Added `brain.status` and `brain.reset` to the existing Host `Dispatcher`, reusing the one Runtime-owned `BrainHandle`. Both commands require an explicit, validated `character_id` that resolves to a registered CharacterProfile; neither infers the active character. If the envelope also carries a top-level CharacterId, it must match the payload scope. Status returns the existing bounded `turn`, `hint_pending` and `background_running` projection. Reset uses the repository's optimistic reset path and preserves the model-reflection budget and opaque Memory-writer fields.
- Registered the handlers in `Host::start` while retaining a cloned handle for the existing Chat integration. No second Brain service, store, scheduler or Tauri-side policy was introduced; the existing generic Tauri v1 dispatch transports these commands.
- Added both command payload schemas to the canonical `kira/ui_bridge/ui-bridge-v1.schema.json`; the Rust IPC registry consumes this schema directly. Added the commands to the Settings domain-client union.
- Added a React Brain panel to Assistant Settings. It loads status for the explicitly selected character, shows turn count / pending hint / background work, and requires confirmation before issuing the character-scoped reset. Persian and English labels are included.
- Added Host integration test `host_exposes_character_scoped_brain_status_and_reset`, covering Kira/Ren/Mika status reads, reset response, and rejection of missing, unknown and envelope-mismatched character scopes.
- Changed paths: `rust/kira_host/src/brain_reflection.rs`, `rust/kira_host/src/bootstrap.rs`, `rust/kira_host/tests/bootstrap.rs`, `kira/ui_bridge/ui-bridge-v1.schema.json`, `ui/packages/settings/src/domain-client.ts`, `ui/packages/settings/src/domain-panels.tsx`.
- Commits: Host handlers `dd88ad383b31fec6930734f524f57e456181f1f5`; Host registration `50f3aaabe14e85ca7d76e11d1613395a4c42e97f`; IPC schema `13c156d6de19d90d4e5beb200e7925ac5e29e09b`; Settings command types `37fac12e7009b94e706d3be5aac60d90065237d1`; React panel `e061f039e8915cff9c7360f561be7e5388ab5439`; Host regression `bb49075dfd8e8aca95b8538f82033ce7846faa30`; registered-profile and envelope-scope enforcement `8b1d8a0c3751bdca8e336450706a9ac3f82c9c52`, `463444fa14a19886371dc2188ddac16e917f0486`; unknown/mismatched scope regression `4e0a5d1f9db9076cc9f7f5be53efd1ace91f22b5`; final source formatting `dea856c14f027c404d3f352e235ca591a3dd75a6`.
- Verification: source readback only. The new Host regression is authored but not run; no Cargo/rustc, TypeScript typecheck, Vite build, IPC schema test, Windows/Tauri runtime test or Actions workflow was executed. No claim of runtime acceptance is made.
- Remaining: actual Chat v1 tool outcomes are not yet passed into deterministic review; Python Brain callers and writer remain active pending one-writer migration/parity. Background task status currently reports an empty list because no Brain-owned background registry is exposed; the UI now explicitly says this view does not report background tasks.

## Implemented slice 9 — per-request cancellation propagation for model reflection (2026-12-12)

- `ChatService` now passes the originating request's `CancelToken` into `ModelReflector::spawn`. The reflector creates a child token, so cancellation of the request propagates into the optional reflection gateway call without giving the child authority to cancel its parent.
- The worker passes the child's atomic flag to the existing `ModelGateway::run`; it checks cancellation before durable budget reservation and again before opening the worker gate. The provider gateway therefore receives the same cooperative cancellation signal used by the request lifecycle.
- `ModelReflector` tracks its one active child token. Dropping the ChatService/Host owner cancels that child; a worker guard clears the active token and releases the one-host-wide busy flag on normal exit, panic/unwind or failed thread creation.
- No watcher thread, second scheduler, queue or provider path was added. The worker remains one-at-a-time and uses the existing 30-second bounded gateway timeout.
- Commits: reflector cancellation `11c6138bfc4a4e5017b54a8fb10f09d1fa5469b7`; Chat request-token wiring `f8b769edc563c5c4cfcbc22cba60bec71a26a302`; source formatting `3a49a99120e3dfd3f036c144d53092f218135b2a`.
- Verification: source readback only; no Rust compiler or runtime cancellation race test was available. The existing 80 authored KRP-027 tests remain unrun. No Actions were triggered.
- Cancellation scope: the reflection work is a child of the originating request while that request remains live, and also remains cancellable by Host/ChatService teardown. Once the originating request has reached its terminal Completed outcome, the request registry correctly rejects later cancellation; this change does not create a new public background-task cancellation command.
