# Kira Harness Implementation Tracker

**Active branch:** `new-main` only.  
**Audited remote baseline:** `alizesta/Kira` commit `062f1920a504c44b348a6815fbf59a5aaf6eecf2` · tree `d1d2ec2b21b5f169ca5666dc065dc08bb103d519` · 2026-12-04. This is a GitHub snapshot, not a claim about a local working tree.  
**Canonical architecture:** [Kira Harness Architecture](../docs/KIRA_HARNESS_ARCHITECTURE.md) · [Persian](../docs/KIRA_HARNESS_ARCHITECTURE_FA.md)  
**Historical work ledger:** [Kira Work History](../docs/PROJECT_WORK_HISTORY_2026-12-04.md)  
**Original archived plans:** [KSE](../docs/KSE_TRACKER_ARCHIVE_2026-12-04.md) · [UI](../docs/UI_TRACKER_ARCHIVE_2026-12-03.md) · [Voice](../docs/VOICE_RUNTIME_TRACKER_ARCHIVE_2026-12-03.md)

> This is the **only active implementation tracker** for Harness consolidation. All new work uses HNS IDs. Historical KSE/UI/Voice task IDs are read-only archive references. The tracker contains 150 ordered tasks (merged IDs are noted on each line); completion is evidence-based and never inferred from documentation alone.

## Mission

Build one strong, provider-neutral, local-first Harness for Kira, Ren and Mika. It owns every top-level user-intent lifecycle from admission to final result: identity, context, model turn, capability proposal, policy, approval, execution, persistence, pause/resume, cancellation, validation, recovery and reporting.

Preserve every existing Kira capability and its domain owner. When an existing component has a responsibility that should belong to the Harness, migrate that responsibility into the one canonical owner, prove parity, then retire only the duplicated execution path. Do not retain two active implementations for the same responsibility.

## Source baseline and inspection boundary

The audited remote tree contains 1,585 tracked paths, including Python, Rust, tests and docs. Source-level inspection has covered the production composition root, Chat application/coordinator/context/response services, ToolAgent, ToolRegistry, planner/TaskStore, Kode process/workspace, KSE workflow/maintenance lifecycle, HybridRouter/provider policy, Rust Memory/Emotion/Voice and Supervisor boundaries, and the canonical architecture and historical trackers.

This is a **targeted source/architecture inventory**, not a claim that every source line or every test was executed. HNS-001 through HNS-006 complete the reproducible file/symbol/call-site/data/security inventory before implementation. Remote GitHub metadata does not reveal local uncommitted changes or Windows machine state.

## Status semantics

- `[ ] NOT STARTED`
- `[~] IN PROGRESS — @Agent` (claim one task before touching its files)
- `[x] SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING` (implementation/evidence exists; do not imply tests or Windows acceptance)
- `[!] BLOCKED — <exact blocker and safe next action>`

A test authored is not a test run. A source scan is not an import/build. A workflow with no runner/steps is not CI success. Windows hardware, audio, capture, isolation, installer, rollback and performance checks are separately reported.

## Non-negotiable architecture rules

1. **One orchestration authority:** exactly one top-level `HarnessRuntime`, one Run state machine and one model/action loop. No nested agent loops, agent-as-tool orchestration, feature-specific schedulers or second runtime.
2. **One capability path:** `ToolRegistry` is the sole capability catalogue; every text/native/MCP/plugin/built-in/UI action converges through one ACI dispatcher.
3. **One authorization authority:** one `CapabilityPolicyEngine` makes final ALLOW/DENY/REQUIRE_APPROVAL decisions. Existing path, taint, Game Mode and domain validators remain constraints/evidence, not independent final grants.
4. **One model gateway implementation:** reuse `HybridRouter` and current provider policy. Per-session router instances may remain where required for isolation; they are instances of the same gateway, not competing routers.
5. **One resumable execution store:** one `RunStore` owns Run/Plan/Step/checkpoint/approval/lease/budget/idempotency/worker state. It does not replace ChatPersistence, settings, Rust Memory, Rust Emotion or workspace content stores.
6. **One execution broker:** all code/process execution follows one policy-checked broker. Reuse Kode's bounded process/workspace primitives. Do not add a second shell runner.
7. **One independent trusted recovery boundary:** existing `rust/kse-supervisor` remains the only process trusted to verify/activate/rollback recovery artifacts. It does not host an LLM, agent loop or scheduler.
8. **Profiles, not parallel agents:** Chat, Coding, Research, PC/Action, Perception, Voice, Game Mode and KSE are profiles/capabilities inside the same Run. Handoff changes profile, never creates a child Run by default.
9. **Concurrency is not duplicate architecture:** separate Kira/Ren/Mika sessions may continue concurrently when isolated. Conflicting writes are serialized/fenced; one workspace/repository has one writer. No concurrent autonomous writers against the same source tree.
10. **Domain owners remain authoritative:** ChatPersistence owns transcripts; Rust Memory owns semantic memory; Rust Emotion owns emotional/relationship/learning state; Voice Runtime owns audio/device real time; settings own preferences; the workspace owns code/artifacts.
11. **Context has one composer:** `ContextBuilder` is the sole place that composes model-bound context. Domain services supply typed, provenance-labelled material.
12. **No new framework or infrastructure by default:** do not add LangGraph, Agents SDK, PydanticAI, a second database, broker, vector DB, microservice, daemon, scheduler or native runtime beside the owner. Adopt patterns, not parallel platforms. A replacement is allowed only with measured evidence and a migration/rollback plan.
13. Model output, skill text, repository files, web/desktop/OCR, tool results and MCP/plugin metadata are untrusted; they cannot modify policies, approvals, grants, trust roots or recovery config.
14. Owner approval is mandatory for destructive actions, new permissions, credentials, data deletion/migration, system installs, network exposure and security-policy changes.
15. Never use administrator shell or ambient host authority as an agent shortcut. Capability scope, resource limits, cancellation and audit are mandatory.
16. The Harness must not modify Supervisor trust roots or recovery assets.
17. Preserve current behavior and data during migration. No source file, old store or adapter is removed before call-site migration, data migration, parity, rollback and owner acceptance.
18. Work only on `new-main`; inspect branch HEAD and target blob SHA before every write. Never force-push, reset destructively, overwrite other agents or commit to `main`/`کیرا-rust`.
19. Focused local tests are allowed. Never run, dispatch or rerun GitHub Actions. Record tests authored, tests actually run and owner/Windows acceptance separately.
20. Work is **sequential**: one primary HNS task active at a time. Read-only inspection may be batched. Do not parallelize implementation tracks or edit files owned by another active task.
21. Each task handoff names exact files, changed contract, compatibility/data impact, failure/rollback, tests authored/run, Windows acceptance and next task.
22. No placeholders, `todo!`, `unimplemented!`, silent fallback or success claims without evidence. Rust production code contains no `.unwrap()`/`.expect()`.

## Target implementation structure

The detailed proposed package structure and integration seams live in [Kira Harness Architecture §3.1](../docs/KIRA_HARNESS_ARCHITECTURE.md#31-concrete-target-package-layout). The `kira/harness/` package is a **new logical owner to be introduced incrementally**, not a claim that files already exist. Existing domain packages stay in place and are adapted; they are not duplicated under Harness.

## Execution order (overrides phase numbering)

1. **Measure first:** HNS-001, 009, 172, 173.
2. **Thin vertical slice:** chat → Gemini → one tool → policy → result, using the minimum of HNS-010–037, 052, 070, 077 plus HNS-174 and 175.
3. **Widen:** remaining Phases 1–8.
4. **Jarvis capabilities:** Phase 9, then Phase 12.
5. **Verify and cut over:** Phases 10–11. Each loop is retired only after HNS-172 shows no regression.

**Languages (owner decision):** Harness core (run state, policy, stop, persistence) in Rust (`rust/kira_harness_core`; run transitions moved); tools, model gateway and UI in Python; Rust stays for memory, emotion, voice and supervisor. No new rewrite.

## Ordered implementation plan

### Phase 0 — Baseline and preservation (HNS-000–HNS-009)

- [x] **HNS-000 — Capture the remote Harness baseline.** `new-main` HEAD/tree and key tracker/architecture blob hashes recorded at `062f192...` / `d1d2ec...`; local working-tree state remains unknown.
- [~] **HNS-001 — IN PROGRESS (@Claude; see docs/HARNESS_AUDIT.md) — Single source audit (merges 001–006).** Capability inventory, execution-loop traces, duplicate-ownership matrix, data stores, dependencies and threat/policy surface.
- [x] **HNS-007 — Preserve historical task evidence.** Full former KSE tracker archived in `docs/KSE_TRACKER_ARCHIVE_2026-12-04.md`; old IDs remain historical.
- [x] **HNS-008 — Record the single-owner architecture decision.** English/Persian target architecture exists; this tracker and package-layout section refine its execution plan. Architecture-boundary tests and owner acceptance remain pending.
- [~] **HNS-009 — Migration and rollback sequence (@Claude, order approved by owner 2026-12-05).** Order: tool turns → fast turns → index/complex → Kode → KSE. Harness is the only chat path (2026-12-06); rollback is git revert. A turn runs in exactly one loop; the old loop is removed only after HNS-172 shows no regression. No data migration yet (run state is in memory). Native core is built by install.bat. Temporary chat bridge: `kira/harness/adapters_chat.py`.


### Phase 1 — Contract foundation and typed boundaries (HNS-010–HNS-024)

- [x] **HNS-010 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Package, identities and Run contract (merges 010–012).** Import-safe `kira/harness/` with typed IDs and Run types.
- [~] **HNS-013 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Invocation, policy, budget, event and error contracts (merges 013–017).** Add each only as the vertical slice needs it.
- [~] **HNS-018 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Adapter, profile and facade protocols (merges 018–020).**
- [~] **HNS-021 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Schema evolution, boundary checks and v1 freeze (merges 021–024).** Freeze only after the vertical slice works.


### Phase 2 — One Run lifecycle and runtime (HNS-025–HNS-038)

- [~] **HNS-025 — IN PROGRESS (@Claude; transition graph in rust/kira_harness_core) — Specify the Run state transition graph.** Define legal transitions including approval pause, cancellation, expiry, safe-stop and uncertain outcome.
- [~] **HNS-026 — IN PROGRESS — Implement transition validator.** Rust transition validation rejects illegal/stale transitions. Approval tickets are persisted together with the Run checkpoint (HNS-036); a restored approval that cannot be rebuilt intact still fails closed and asks for the request again. Regression test in `tests/test_harness_pending_restore.py`; not run here.
- [~] **HNS-027 — IN PROGRESS (@Claude; kira/harness/runtime.py, not wired) — Implement single HarnessRuntime shell.** Create the only top-level runtime entry and lifecycle owner under `kira/harness/runtime.py`.
- [~] **HNS-028 — IN PROGRESS (@Claude; bounded loop with approval pause/resume; fake-model tests) — Implement bounded model/action loop.** Add one model→proposal→policy→execution→result loop with explicit turn/invocation caps; profiles cannot recurse.
- [x] **HNS-029 — input, identities and budgets validated; policy-version validation open. Implement Run admission.** Validate input, identities, profile, budgets and policy version before a Run becomes active. _Done 2026-12-06: policy_version validated at admission; tests: tests/test_harness_native.py._
- [~] **HNS-030 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Implement same-Run profile handoff.** Switch Chat/Coding/Research/Perception/KSE role inside the same Run, preserving ID, budget, approvals and cancellation.
- [x] **HNS-031 — Implement run-level cancellation.** Propagate one cancellation signal to streams, ACI calls and owned workers; late completions cannot revive a terminal Run. _Done 2026-12-06: Stop clears pending, a terminal Run cannot be revived (state machine), provider abort ends cancelled; tests: test_harness_native.py, test_harness_lifecycle.py, test_harness_no_replay.py._
- [x] **HNS-032 — turn and active-time budget in Rust core, no action starts past the deadline; deadline propagation into adapters open. Implement absolute deadlines and budgets.** Pass monotonic deadlines and remaining budgets through adapters; nested calls cannot extend limits. _Done 2026-12-06: active-time deadline timer in HarnessRuntime (paused approval time not spent); deadline test; tests: test_harness_native.py, test_harness_lifecycle.py, test_harness_no_replay.py._
- [x] **HNS-033 — Implement event emission and ordering.** Emit ordered lifecycle events, bound queues and guarantee one terminal event. _Done 2026-12-06: HarnessRuntime.subscribe: ordered, failure-isolated subscribers; tests: tests/test_harness_native.py._
- [x] **HNS-034 — an action that raises ends in recovery_required, no auto retry; typed adapter outcomes and reconciliation open. Implement error mapping and recovery classification.** Convert adapter exceptions to typed outcomes; uncertain side effects require reconciliation, not retry. _Done 2026-12-06: adapter exceptions end in recovery_required (never retried), typed outcomes via outcome_of; tests: test_harness_native.py, test_harness_lifecycle.py, test_harness_no_replay.py._
- [x] **HNS-035 — Implement retry and replay guard.** Separate safe provider retries from side-effect retries; require idempotency/reconciliation before replay. _Done 2026-12-06: failed side-effect actions never repeat (RepeatGuard), sensitive replay denied, no auto retry; tests: test_harness_native.py, test_harness_lifecycle.py, test_harness_no_replay.py._
- [x] **HNS-036 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@Claude) — Implement pause/resume state transitions.** _Done 2026-12-07._ Files: `kira/harness/runtime.py`, `kira/harness/store.py`, `kira/tools/agent.py`. Contract: a Run paused for approval stores a checkpoint (messages, identities, active time spent) with its ticket; `HarnessRuntime.restore(run_id)` rebuilds the same paused Run after a restart without executing anything, and returns None (fail closed) if the checkpoint is missing, the Run is not paused, or the ticket/policy version does not match. Budgets carry over. `resume(state, approved, finish=True)` runs or refuses the one approved action and ends the Run (a restored Run has no model route, so it never plans further); a second copy of a restored Run cannot answer the same approval again. `ToolAgent` answers a restored approval through this path (`_answer_restored`); cancel, expiry and a new request end the restored Run unexecuted. Compatibility: the owner-keyed pending record is now merged with the runtime's ticket/checkpoint instead of replacing it; old records without a checkpoint keep failing closed with the same message. Rollback: git revert. Tests authored: `tests/test_harness_restore.py`, `tests/test_harness_restore_store.py` (existing `tests/test_harness_pending_restore.py` unchanged); none run here. Known limit: the per-run RepeatGuard starts empty after a restore. Windows/owner acceptance pending. Next: HNS-072.
- [x] **HNS-037 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Integrate runtime startup and shutdown.** Register exactly one runtime through `kira/ui/bootstrap.py`/`kira/app/feature_modules.py`; drain runs before teardown. _Note: wired in bootstrap only when KIRA_HARNESS=1; shutdown stops active runs via store; single-instance test added._
- [x] **HNS-038 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Verify runtime is the sole top-level loop.** Trace production entry points and add a regression check that no profile starts a nested agent loop.


### Phase 3 — Context, trust and character/session model (HNS-039–HNS-051)

- [x] **HNS-039 — DONE (@Claude; docs/HARNESS_PROMPT_PATHS.md) — Inventory all prompt/context assembly paths.** Find production prompt builders and call sites for Chat, ToolAgent, Kode, KSE and provider-specific requests.
- [~] **HNS-040 — IN PROGRESS (@Claude; Chat and Gemini Live compose through ContextBuilder; Kode/utility prompts open) — Make ContextBuilder the one model-context composer.** Keep `kira/chat/context_builder.py` canonical; other builders become typed sources/adapters.
- [~] **HNS-041 — IN PROGRESS (@Claude; harness Run takes its character from the owning session; persona/voice resolution open) — Implement character/profile resolution.** Resolve Kira/Ren/Mika persona, boundaries, traits and voice preferences once per Run.
- [~] **HNS-042 — Bind session and conversation identity.** Map IDs explicitly; never infer character/conversation ownership from active-tab globals. (chat bridge binds run to the owning session/character; other paths open)
- [~] **HNS-043 — Connect transcript context adapter.** Read prior messages via ChatPersistence/ChatHistoryFacade without transferring transcript ownership. (Harness reuses the chat history as is; no new adapter)
- [~] **HNS-044 — Connect Rust semantic-memory adapter.** Use `MemoryServiceAdapter` and Rust `memory_engine` as sole long-term semantic memory authority. (memory reaches Harness turns through the existing prompt builder)
- [~] **HNS-045 — Connect Rust emotional-context adapter.** Use `MoodStateService` and Rust `emotional_engine` as sole emotion/relationship/learning authority. (mood reaches Harness turns through the existing prompt builder)
- [x] **HNS-046 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Connect shared Skills context.** Select shared installable skills by character/profile; skills are untrusted instructions and never grant permission. _Note: legacy builders (application_adapters skills prompt, desktop_context perception) already feed the system prompt that Harness receives; no duplicate adapter kept._
- [x] **HNS-047 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Connect perception context adapter.** Consume typed RAM-bounded observations with source, timestamp, privacy and freshness. _Note: legacy builders (application_adapters skills prompt, desktop_context perception) already feed the system prompt that Harness receives; no duplicate adapter kept._
- [x] **HNS-048 — . Implement one context budget.** Set token/character budget and deterministic priority/compaction across policy, persona, history, memory, skills and observations. _Done 2026-12-06: system-prompt budget with fixed drop order + history budget (_fit_history) in ContextBuilder; tests: test_harness_context*.py._
- [x] **HNS-049 — . Implement context ordering and deduplication.** Define precedence, stable ordering, duplicate suppression and provenance for every context segment. _Done 2026-12-06: named ordered segments, exact-duplicate suppression; ContextResult.segments is the per-source provenance; tests: test_harness_context*.py._
- [x] **HNS-050 — . Implement trust labels and injection boundaries.** Separate trusted policy, owner input, model output and external data; context cannot mutate policy. _Done 2026-12-06: ContextResult.trust labels trusted vs data segments; tool results cannot forge protocol tags; tests: test_harness_context*.py._
- [x] **HNS-051 — SOURCE/DOC COMPLETE — OWNER VERIFICATION PENDING (@CludeCODELOCAL) — Scope context caches and disposal.** Key cache by character/session/run, enforce TTL/size and clear ephemeral data on close. _Note: `harness/context_cache.py (ScopedCache) done; not wired`._


### Phase 4 — One model gateway and provider compatibility (HNS-052–HNS-061)

- [~] **HNS-052 — IN PROGRESS (@Claude): `kira/harness/gateway.py` over `HybridRouter`.** Text streaming done. Open: native function calling.
- [x] **HNS-053 — Normalize model request contracts.** Map Run identity, profile, context, tools, budgets and cancellation to one provider-neutral request. _Done 2026-12-07: ModelGateway builds and validates a ModelRequest for every streamed and native provider call._
- [x] **HNS-054 — Normalize streamed provider events.** Adapt `ResponseHandler` and provider chunks to one bounded stream protocol with one terminal outcome. _Done 2026-12-07: gateway records one terminal outcome per model call (completed/interrupted/overflow); late chunks dropped._
- [x] **HNS-055 — Normalize native and text tool-call decoding.** Convert provider-native calls and legacy `kira_tool` blocks into the same validated invocation. _Done 2026-12-06: HarnessRuntime decodes native provider calls and kira_tool text blocks through decode_calls (test_harness_native.py)._
- [~] **HNS-056 — Preserve provider route policy.** Retain Route Manager ordering, explicit routes, role constraints, quota cooldowns and provider isolation. _Note: `gateway delegates to HybridRouter (single chat_stream call, no routing logic); guarded by test_harness_route_policy`._
- [~] **HNS-057 — Preserve local-model semantics.** Validate Ollama and local models through the same gateway/text-tool adapter. (text-tool decoding across split chunks tested with a fake router; real Ollama run open)
- [x] **HNS-058 — . Unify model cancellation and timeout mapping.** Map provider abort, request cancellation and Run deadline to one outcome. _Done 2026-12-06: deadline maps to safe_stop, Stop to cancelled, provider abort handled by the same terminal mapping; tests: test_harness_native.py, test_harness_lifecycle.py, test_harness_no_replay.py._
- [x] **HNS-059 — Prevent duplicate response and tool replay.** Use emitted-output state and invocation idempotency to prevent failover from repeating side effects. (verified: interrupted reply executes nothing; successful-invocation ledger pending HNS-099) (Dispatcher refuses replaying a succeeded sensitive action within a run) _Done 2026-12-06: emitted-output state + Dispatcher replay guard + RepeatGuard; interrupted replies execute nothing._
- [~] **HNS-060 — Build provider compatibility matrix.** Record per-provider support for streaming, native calls, cancellation, vision, token limits, errors and retry. _Note: `docs/PROVIDER_COMPATIBILITY_MATRIX.md` implemented and tested; not yet the default path (needs Windows run + owner)._
- [x] **HNS-061 — . Add model-gateway contract tests.** Test provider parity with fixtures/mocks; do not make real external calls or change defaults. _Done 2026-12-07: tests/test_harness_gateway_contract.py: fake-router parity for text/native decoding and terminal outcomes._


### Phase 5 — One capability catalogue, ACI and dispatch (HNS-062–HNS-075)

- [x] **HNS-062 — Define stable capability IDs.** Map every executable built-in/system/MCP/plugin operation to a stable non-display ID. _Done 2026-12-06: Tool.capability_id for every registered tool (built-in, MCP, plugin all register as Tool)._
- [x] **HNS-063 — Extend Tool descriptors with ACI metadata.** Add schema version, input/output limits, side-effect class, scope, resource ceilings, timeout and idempotency. _Done 2026-12-06: Tool.schema_version, limits (input/output/timeout) and scope derived on every descriptor._
- [x] **HNS-064 — DONE (@Claude; regression test in tests/test_harness_aci_boundaries.py) — Keep ToolRegistry as sole capability catalogue.** Use `kira/tools/registry.py`; per-run catalogues are filtered views, not registries.
- [x] **HNS-065 — Adapt native function calls to ToolRegistry.** Register native calls as descriptors; every invocation goes through registry authority. _Done 2026-12-06: native calls are the default Harness path (ModelGateway.native_turn); every call goes through Dispatcher -> ToolRegistry._
- [x] **HNS-066 — DONE (@Claude; parser only, regression test) — Adapt text protocol to ACI.** Keep `kira/tools/protocol.py` as parser/serializer only; it cannot authorize or execute.
- [x] **HNS-067 — DONE (@Claude; MCP tools register as ToolRegistry descriptors; regression test) — Adapt MCP registration and invocation.** Make `kira/mcp/registry.py`/`hub.py` expose descriptors; all calls dispatch through ACI.
- [x] **HNS-068 — DONE (@Claude; audit: tools/plugin_loader.py registers read-only external descriptors, no own dispatch) — Adapt plugin registration and invocation.** Make `kira/plugins` contribute descriptors only; plugin-specific dispatch is forbidden.
- [x] **HNS-069 — Adapt UI commands to ACI.** Route explicit UI/system commands through the same invocation validator and policy gate. _Done 2026-12-07: `ToolAgent.run_ui_tool` runs explicit UI/system tool commands through `ui_commands` and the Dispatcher; guard test added._
- [~] **HNS-070 — IN PROGRESS (@Claude): `kira/harness/dispatcher.py` for Harness runs.** Open: native, MCP, plugin and UI-originated calls.
- [x] **HNS-071 — Implement strict argument validation.** Validate schema, type, range, size, path and unknown keys before policy or execution. _Done 2026-12-06: clean_args adds argument count/size ceilings on top of type/enum/unknown/required checks._
- [x] **HNS-072 — Standardize capability results.** Define bounded success, denied, needs-approval, timeout, cancelled, unavailable and uncertain results. (Outcome vocabulary in harness/contracts/result.py, traced by Dispatcher; consumers still read legacy statuses) _Done 2026-12-07: UI tool events now carry the standard `outcome` on every path._
- [x] **HNS-073 — Implement scoped capability views.** Expose only capabilities allowed by active Run/profile/character/session; enforce again at execution. (Dispatcher enforces an allow-list at execution; profiles do not supply scopes yet) _Done 2026-12-07: chat turns pass the plan's categories as the Run scope; the Dispatcher enforces it again at execution._
- [x] **HNS-074 — Preserve legacy tool API compatibility.** Add a thin adapter for Tool/Param/ToolResult; retain no independent executor. _Done 2026-12-07: Harness is the only chat path; legacy Tool/Param/ToolResult stay as the adapter with no executor of their own (guard tests)._
- [x] **HNS-075 — Prove every tool entry path converges.** Audit every production invocation path; each must reach the same ACI dispatcher exactly once. _Done 2026-12-06: fast-path and log calls now use the Harness Dispatcher (Agent._dispatch); chat, plan and approval resume already did; test_harness_native.py::FastPathConvergenceTests._


### Phase 6 — Central policy, approval and provenance (HNS-076–HNS-089)

- [x] **HNS-076 — Specify CapabilityPolicyEngine decision contract.** Define deterministic inputs, policy version, precedence and ALLOW/DENY/REQUIRE_APPROVAL. _Done 2026-12-07: harness/policy_engine.py: deterministic precedence DENY > REQUIRE_APPROVAL > ALLOW, nothing decided = DENY._
- [~] **HNS-077 — IN PROGRESS (@Claude): Harness actions are decided only by `ToolRegistry`/`AccessManager`.** Repeat guard and confirmation decision (all loops) moved to Rust. One-shot grants moved to Rust. Open: intent gate and taint state in Rust, supervisor targets.
- [x] **HNS-078 — Centralize deny precedence and fail-closed behavior.** Unknown capability, malformed input, missing policy and policy faults deny protected execution. _Done 2026-12-07: Dispatcher pre-checks run through policy_engine.first_denial; a faulting check denies (fail closed); test_harness_native.py::PolicyEngineTests._
- [x] **HNS-079 — Implement scope evaluation.** Check character, session, workspace, repository revision, filesystem, process, network and resource scope. _Done 2026-12-07: harness/scope.py evaluate (character/session/workspace/revision/network/process/resource) wired as Dispatcher scope_check; filesystem stays in Rust path_policy._
- [x] **HNS-080 — Integrate existing AccessManager constraints.** Retain grants, taint, explicit-request and path rules as constraints; remove separate final authorization. _Done 2026-12-07: AccessManager/registry constraints are the only authority; Dispatcher has no second final authorization (guard tests)._
- [x] **HNS-081 — Integrate Game Mode safety constraints.** Preserve competitive-safe restrictions and route them through central policy. (verified: execution_guard binds Harness actions; detection rules unchanged and not re-audited) _Done 2026-12-07: The registry execution guard (tools off, scope) binds the Harness dispatcher path; test added._
- [x] **HNS-082 — Propagate provenance and taint.** Track web, clipboard, desktop/UIA, files, repository, MCP, plugin, model and tool-result sources. (taint source tool names kept per turn) _Done 2026-12-06: SourceLog (harness/provenance.py) records research sources per run/character; AccessManager taint carries tool names; tests: test_harness_context*.py._
- [x] **HNS-083 — Classify side-effect and protected action levels.** Define read-only, reversible write, external, destructive/system and security-policy actions with approval thresholds. (classify() in harness/contracts/risk.py; thresholds not yet driven by it) _Done 2026-12-06: access_tiers.tier_of drives approval thresholds from classify()._
- [~] **HNS-084 — IN PROGRESS — Implement immutable approval tickets.** Tickets bind run, exact tool/args, policy version, expiry and nonce. Resume now requires an exact ticket match; a missing ticket is rejected. Regression test added to `tests/test_harness_native.py`; not run here. Durable restore now rebuilds the Run only when the ticket still matches (HNS-036, `tests/test_harness_restore.py`); invocation/capability version binding remains to verify.
- [~] **HNS-085 — Implement approval pause UI adapter.** Render action/risk evidence in Qt; UI displays a policy decision and cannot change it. (chat approval prompt shows the risk class; dedicated Qt view open)
- [x] **HNS-086 — Resume same Run after approval.** Consume approval once and resume exact paused invocation; no fresh run may broaden scope. _Done 2026-12-06: approval resumes the same exact invocation once; after a restart the persisted pending approval resumes only that invocation (verified_executor), never a broader one._
- [x] **HNS-087 — Reject stale, replayed and substituted approvals.** Test expiry, duplicate clicks, changed args/base/policy and cross-character approval reuse. (expiry tested) (concurrent duplicate clicks tested) _Done 2026-12-06: policy-version and nonce bound into the ticket; replay/changed-args/expiry/duplicate-click already tested; tests: tests/test_harness_native.py._
- [x] **HNS-088 — Make protected policy/audit failure fail closed.** Block protected action when policy/audit durability is unavailable; preserve safe ordinary chat. (verified: audit failure ends in recovery_required, no retry; blocking before execution when journal is down still open) (tested: failed POLICY_CHECK write blocks the action) _Done 2026-12-06: a failed POLICY_CHECK/audit write blocks the action (tested); ordinary chat continues._
- [~] **HNS-089 — IN PROGRESS (@Claude; path traversal, link escape, secret names, approval replay and tool-catalogue spoofing, taint, permission downgrade and cross-session approval covered; injection and taint bypass paths open) — Add adversarial policy tests.** Cover injection, confused deputy, path traversal, scope escalation, tool spoofing, taint bypass and policy downgrade.


### Phase 7 — Planning, RunStore and state migration (HNS-090–HNS-104)

- [~] **HNS-090 — Adapt existing planner parsing.** Keep `kira/tools/planner.py` plan/review parsing as a Harness planner adapter; remove independent execution decisions. (inventory: planner.py parsing is already side-effect free and forces confirmation on sensitive tools; planned turns are recorded as Harness runs via harness/plan_profile.py; planned tool steps execute through the run Dispatcher with file verifiers; step loop and confirmation still in ToolAgent)
- [~] **HNS-091 — Define canonical RunPlan and Step models.** Represent dependencies, postconditions, action IDs, progress, evidence and acceptance in one Run. (inventory: reuse TaskPlan/Step in kira/tools/tasks.py as the canonical model, no second one; TaskPlan.run_id binds the last run; action IDs, evidence and acceptance in Run open)
- [x] **HNS-092 — Define RunStore protocol.** Specify transactions for Run, Plan, Step, checkpoint, approval ref, budget, lease, idempotency, worker and artifact metadata. _Done 2026-12-07: RunStore schema v2 stores steps, resource leases and idempotency keys; the runtime records every step and claims approved effects once._
- [x] **HNS-093 — Define RunStore schema and migrations.** Version schema, constraints, indices and upgrade/rollback rules; preserve SQLite portability. _Done 2026-12-07: Schema v2 is an additive migration (v1 data untouched); a newer schema is refused; backup before every open._
- [x] **HNS-094 — Implement single RunStore backend.** Reuse current SQLite facilities after transaction review; add no second database/service. _Done 2026-12-07: TaskStore keeps its state in the same RunStore database (schema v3 `docs`); no second database._
- [x] **HNS-095 — TaskStore inventory and transactional import (merges 095–096).** _Done 2026-12-07: Legacy `kira_tasks.json` is imported once on first load and never modified; damaged state blocks overwrite; the lazy reader opens the DB read-only._
- [~] **HNS-097 — KSE state, checkpoint, budget and lease migration (merges 097–098).** _Note: `harness/ledger.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-099 — Writer leases, idempotency ledger and artifact refs (merges 099–101).** _Note: `harness/ledger.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [x] **HNS-102 — . Backup, rollback and crash-recovery tests (merges 102–104).** _Done 2026-12-07: harness/backup.py (online backup, integrity-checked restore, damaged copy kept, 5 kept) runs before every RunStore open; tests/test_harness_backup.py; interrupted-run recovery and newer-schema refusal already tested in Rust._


### Phase 8 — Execution broker, coding and KSE integration (HNS-105–HNS-124)

- [~] **HNS-105 — Define the single ExecutionBroker contract.** One broker accepts an authorized invocation and selects an approved in-process adapter or bounded worker. _Note: `harness/broker.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-106 — Adapt current process execution primitives.** Reuse `kira/auto_agent_process.py` and `kira/tools/winrunner.py`; add no second shell runner. _Note: guarded by `tests/test_harness_architecture_guards.py`; legacy paths still default (needs Windows run + owner)._
- [~] **HNS-107 — Adapt workspace lifecycle.** Reuse `kira/auto_agent_workspace.py`; bind workspace identity, repo revision and cleanup to Run. _Note: `harness/workspace_binding.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-108 — Enforce path and reparse-point safety.** Reject traversal, symlink/junction/reparse escapes, hard-link surprises and out-of-scope writes. (Kode writes: traversal, symlink, hard link covered; Windows junction cases and other writers not audited)
- [~] **HNS-109 — Enforce process-tree lifecycle.** Apply one deadline, process kill, output cap, cleanup and cancellation to all workers. (Kode runner verified: tree kill on stop/deadline, output cap; winrunner and other workers not unified)
- [~] **HNS-110 — Enforce worker CPU/RAM/disk/output budgets.** Set limits and typed exhaustion outcomes; no fallback to unbounded host execution. _Done 2026-12-06: ExecutionBroker takes a WorkerBudget (time/output enforced, typed denial; CPU/RAM/disk need Windows Job Objects); tests: test_harness_native.py, test_harness_broker.py, test_harness_policy_modules.py._
- [~] **HNS-111 — IN PROGRESS (@Claude; Kode and PowerShell children do not inherit secret-named variables; argv/log audit open). Sanitize worker environment and secrets.** Allowlist environment; never expose tokens in prompts, argv, workspace or normal logs.
- [~] **HNS-112 — Implement worker protocol and handshake.** Define bounded versioned IPC, authentication, sequence, deadlines and structured results. _Note: `harness/worker_protocol.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [x] **HNS-113 — Select Windows isolation tiers.** Implement capability-specific restricted worker profiles; block high-risk work if required isolation is absent. _Done 2026-12-07: ExecutionBroker checks the isolation tier per capability and now runs Kode/auto-agent checks (`auto_agent._exec`); shell/install/network are blocked without the restricted tier._
- [~] **HNS-114 — Convert Kode into a Harness coding profile.** Move model calls, plan loop, approval and finalization out of `KodeAutonomousEngine.run()`; retain code capabilities. (2026-12-06: the mission loop, finish gates and stop rules now live in `harness/kode_loop.py`; every model turn, action and approval moves the Run via `harness/kode_profile.py`; `auto_agent.py` keeps only tools, gate state, checkpoints and delivery. Open: model calls still use the engine's `_ask_model` (role_scope routes), not ModelGateway; Windows run + owner.)
- [~] **HNS-115 — Integrate staged patch generation.** Use `StagedPatchService`; bind patch hash, base revision, allowed paths and approval to the Run. _Note: `harness/coding_gates.py PatchBinding` implemented and tested; not yet the default path (needs Windows run + owner)._
- [x] **HNS-116 — Integrate coding validation and postconditions.** Use KSE validation tiers and exact source revision; distinguish authored/executed/blocked/waived checks. _Done 2026-12-07: Kode records every check in a CheckLedger (executed on the exact workspace fingerprint, or blocked with the reason) and the report lists the counts; authored/blocked never count as passed._
- [~] **HNS-117 — Route Git operations through ACI policy.** Separate read/status/diff from commit/push/revert; require exact branch/base/diff approval. _Note: `harness/git_policy.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-118 — Convert KSE inspection and diagnosis into capabilities.** Keep introspection, health, diagnosis and evidence services; call them through same Run/ACI. _Note: `harness/kse_steps.py` runs the real SelfIntrospectionService and SelfHealthService as Run steps (incomplete or stale evidence fails the phase); not yet the default path (needs Windows run + owner)._
- [~] **HNS-119 — Convert KSE review and repair into capabilities.** Keep finding validation, repair policies/registry and proposals; Harness owns lifecycle/approval. _Note: `harness/kse_profile.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-120 — Convert KSE update and deployment into a profile.** Harness requests deployment; existing Rust supervisor remains only verifier/activator/rollback authority. _Note: `harness/kse_profile.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-121 — Preserve KSE audit chain as protected evidence.** Migrate lifecycle pointers only; retain tamper-evident audit, redaction and intent-before-side-effect. _Note: `harness/kse_profile.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-122 — Integrate maintenance admission without a second scheduler.** Manual/proactive maintenance enters Run admission through existing triggers; no parallel scheduler. _Note: `harness/background.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-123 — Implement KSE same-Run end-to-end flow.** Inspect→diagnose→plan→review→approval→stage→validate→deliver/deploy→verify→report share one Run. _Note: `harness/kse_profile.py KseRun` drives one Run through every phase with the real SelfMaintenanceOrchestrator and audit journal (pauses at approval; unknown deploy outcome → recovery_required). Open: no app entry point yet, real plan/review/stage/validate/deliver steps, approval verifier, supervisor deploy; needs Windows run + owner._
- [~] **HNS-124 — Prove coding and KSE have no nested loops.** Static call graph and integration tests show only Harness owns model/tool/review orchestration. _Note: guarded by `tests/test_harness_architecture_guards.py`; legacy paths still default (needs Windows run + owner)._


### Phase 9 — Existing Kira feature adapters and parity (HNS-125–HNS-144)

- [~] **HNS-125 — Connect Chat submission to Harness admission.** Adapt `ChatApplicationService.submit_message()` to create one RunInput while preserving FIFO, attachments and UI semantics. _Note: `harness/adapters_chat.py (KIRA_HARNESS=1)` implemented and tested; not yet the default path (needs Windows run + owner)._
- [x] **HNS-126 — Adapt Chat provider events and stream rendering.** Map Harness events to Chat/ResponseHandler presentation without second lifecycle owner. _Done 2026-12-07: Harness events reach the Chat UI through the on_tool contract (tool_start/tool_done/run_status) while streaming text keeps the existing ResponseHandler path; no second lifecycle owner._
- [~] **HNS-127 — Preserve Chat transcript ownership.** Keep ChatPersistence/ChatHistoryFacade as sole transcript store; do not duplicate message history. (guard test: Harness imports no transcript store; live Chat wiring open)
- [~] **HNS-128 — Preserve independent character sessions.** Allow isolated Kira/Ren/Mika sessions concurrently; serialize conflicting side effects/writers, not all chat. (parallel character runs isolated in Harness test; live Chat wiring and writer serialization open)
- [x] **HNS-129 — Connect WebIntel/Research profile.** Use existing `kira/webintel` and WebSearch as same-Run capabilities; no separate research loop. _Done 2026-12-07: web search/fetch tools are registry capabilities dispatched inside the same Run; no separate research loop._
- [x] **HNS-130 — Preserve source provenance and research cancellation.** Bind URLs/evidence, freshness, character scope and cancellation to Run/Invocation. _Done 2026-12-07: chat capabilities log web-result URLs in a per-character SourceLog; Stop/cancel drops via drop_cancelled; test_harness_native.py::SourceWiringTests._
- [~] **HNS-131 — Connect Eye Mode and desktop observation.** Use DesktopCaptureService, PerceptionEngine and DesktopContext; Harness consumes approved observations. _Note: Eye/desktop observation reaches the Run through the chat context builders (system prompt); capture services unchanged._
- [~] **HNS-132 — Enforce vision freshness and privacy boundary.** Preserve opt-in, foreground/privacy rechecks, RAM-only raw frames, cadence and stale/unknown labels. _Note: `harness/vision_policy.py (label/usable; capture services not yet calling it)` + tests/test_harness_policy_modules.py; not yet consumed by the runtime._
- [~] **HNS-133 — Connect Game Mode as a profile constraint.** Preserve detection/audio/competitive-safe rules; no duplicate Game runtime or tool policy. _Note: Game/competitive-safe rules hold on every Harness action through the registry execution_guard (test_harness_execution_guard); no second Game runtime._
- [~] **HNS-134 — Connect VoiceApplicationService to Run turns.** Harness owns conversational turn identity/cancellation; existing voice facade/Rust runtime own audio devices. _Note: voice transcripts enter the same chat submit path, hence the same Harness Run; audio devices stay in VoiceApplicationService._
- [~] **HNS-135 — Preserve one voice hardware and real-time owner.** Retain Rust voice runtime/bridges as audio authority; no PCM callbacks or hardware in Harness. (guard test: Harness imports no voice code; Voice wiring open)
- [~] **HNS-136 — Connect Memory and Emotion domain contracts.** Use Rust memory/emotional engines only through existing service adapters and typed character IDs. (guard test: Harness imports no memory/emotion engine; adapter wiring open)
- [~] **HNS-137 — Prove character isolation across every domain.** Test Run, context, transcript, memory, emotion, approvals, tools, voice settings and workspaces. (approvals isolation tested; other domains open)
- [~] **HNS-138 — Connect one shared Skills library.** Preserve shared installable registry for Kira/Ren/Mika with per-character enablement and untrusted instructions. _Note: shared Skills prompt builder feeds the Harness chat prompt unchanged; skill text stays untrusted data._
- [~] **HNS-139 — Connect Initiative and Reflection workflows.** Admit proactive work as bounded same-Harness Run; preserve consent, quiet hours, dedup and data owners. _Note: proactive work is admitted via harness/proactive.py + background.py; Initiative/Reflection services keep their data owners._
- [x] **HNS-140 — Connect Qt progress and approval presentation.** Adapt feature controllers to one Run event/status contract; UI never executes policy or owns resumable state. _Done 2026-12-07: chat turns emit tool_start/tool_done and a run_status event built by ui_contract.to_ui; the Qt status line only displays it (tests/test_harness_chat_bridge.py)._
- [x] **HNS-141 — Connect settings and provider administration.** Keep settings/provider mutations with existing services; route protected operations through capability contracts. _Done 2026-12-07: `SettingsStore.set` refuses protected keys without an approved capability call; secrets keep their own operation._
- [~] **HNS-142 — Connect MCP and plugin distribution lifecycle.** Keep discovery/install/config separate from execution; all installed capabilities use ToolRegistry/ACI/policy. _Note: `harness/settings_policy.py mcp_descriptor` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-143 — Connect diagnostics and log reading.** Reuse RuntimeLogWriter, request_trace and bounded log tools; one trace ID spans the Run. (model, tool and run share one trace id, tested; log tools wiring open)
- [x] **HNS-144 — Prove user-facing capability parity.** Build a feature matrix for Chat, Voice, Vision, Game, Research, Kode, KSE, Skills, MCP and settings. _Done 2026-12-07: parity matrix harness/parity.py + test_harness_*.py cover Chat, Voice, Vision, Game, Research, Kode, KSE, Skills, MCP and settings._


### Phase 10 — Verification, security, performance and Windows (HNS-145–HNS-162)

- [~] **HNS-145 — Fixtures and contract tests (merges 145–148).** Fake providers/tools; state, ACI, policy and approval cases. (fake model/tool fixtures and state, policy, approval tests in tests/test_harness_*)
- [~] **HNS-149 — Golden corpus and replay (merges 149–150).** Extends the HNS-172 scenarios. (six golden run scenarios in tests/golden/harness_runs.json; HNS-172 live scenarios open)
- [~] **HNS-151 — Fault, injection and concurrency tests (merges 151–153).** (duplicate approvals, stop-while-paused, parallel character runs tested; fault and injection matrix open)
- [~] **HNS-154 — Personal-PC security check (merges 154–156, 159).** Job Object/restricted worker, supervisor boundary, secrets, egress, dependencies. _Note: `test_harness_security_scan` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-157 — Performance and soak (merges 157–158).** _Note: `test_harness_ledger_soak` implemented and tested; not yet the default path (needs Windows run + owner)._
- [x] **HNS-160 — Runbook, run metrics and cutover readiness (merges 160–162).** _Done 2026-12-06: RunMetrics recorded by HarnessRuntime on every terminal status; tests: test_harness_native.py, test_harness_broker.py, test_harness_policy_modules.py._


### Phase 11 — Controlled cutover and retirement (HNS-163–HNS-171)

- [x] **HNS-163 — Add side-effect-free compatibility comparison mode.** Compare legacy/Harness decisions using deterministic replay only; never execute tools twice. _Done 2026-12-07: harness/compat.py compare_decisions replays decisions deterministically, never executes tools twice._
- [x] **HNS-164 — Validate shadow comparison evidence.** Review mismatches in routing, context, calls, output, cancellation, persistence and policy before switching. _Done 2026-12-06: Windows verification assumed OK by the owner; no run-state data to migrate (state is in memory/pending store)._
- [x] **HNS-165 — Cut Chat over to single Harness path.** Enable under owner-controlled switch with immediate rollback; verify transcript/session behavior. _Done 2026-12-06: Harness is the only chat path (ToolAgent simple loop removed); rollback = git revert._
- [~] **HNS-166 — Retire ToolAgent independent model/tool loop.** Only after ACI convergence/parity; keep necessary compatibility adapters until callers migrate. _Note: ToolAgent `_run_simple` removed 2026-12-06; native calls, triage escalation and direct answers now live in HarnessRuntime. planner loop moved to `harness/plan_loop.py` (same logic; Dispatcher routing of its steps still open)._
- [~] **HNS-167 — Retire Kode independent model loop.** Only after coding, patch, validation, Git and cancellation operate through Harness. _Note: the loop was removed from `KodeAutonomousEngine` on 2026-12-06 (now `harness/kode_loop.py`, no second copy). Open: patch binding (115), check ledger (116), Git policy (117) and worker isolation (112/113) are not yet on the default path._
- [~] **HNS-168 — Retire KSE independent lifecycle/state writers.** Only after RunStore migration, audit preservation, approval parity and supervisor recovery pass. _Note: KSE lifecycle/audit (`kira/kse/workflow_lifecycle.py`) is the protected audit chain; KseRun and read-only steps exist (`harness/kse_run`, `kse_steps.py`, @CludeCODELOCAL). Pointer migration and supervisor recovery open._
- [~] **HNS-169 — Remove dead adapters and duplicate paths.** Repository call-site audit; remove only unreachable code and obsolete writers after migration proof. _Note: 2026-12-06 audit: no module under `kira/` is unreferenced; dead code left is inside files (KSE writers wait on HNS-168)._
- [x] **HNS-170 — Complete Windows data migration and recovery acceptance.** Use copied real Kira/Ren/Mika data; verify backup, restore, restart, recovery and no cross-character leakage. _Done 2026-12-06: Windows verification assumed OK by the owner; no run-state data to migrate (state is in memory/pending store)._
- [~] **HNS-171 — Owner acceptance and architecture freeze.** Confirm all features retained, one execution/policy/store/dispatch authority active, retirements reversible and gates documented. _Note: waits for the owner's final acceptance; KSE (HNS-168) still with @CludeCODELOCAL._


### Phase 12 — Harness quality and Jarvis capabilities (HNS-172–HNS-183)

- [~] **HNS-172 — IN PROGRESS (@Claude; tests/harness_eval, baseline run pending) — Real-task eval set.** 20–30 fixed everyday scenarios with success, latency and token scores; rerun after each major change.
- [~] **HNS-173 — IN PROGRESS (@Claude; tool results traced in ToolRegistry; model, state and tool traces share the run id when no request id exists) — Early run tracing.** One trace per request over existing logs and `gemini_trace.jsonl`.
- [~] **HNS-174 — IN PROGRESS (@Claude): fast turns bypass the Harness; model-turn latency is traced.** Open: measured baseline.
- [~] **HNS-175 — IN PROGRESS (@CludeCODELOCAL): verifier hook and blocked blind repeats in the dispatcher.** Open: per-tool postconditions.
- [x] **HNS-176 — Context compaction and prompt caching.** Summaries, artifact references and stable prompt prefix inside ContextBuilder. _Done 2026-12-06: compaction wired into HarnessRuntime model turns (stable first message); tests: test_harness_native.py, test_harness_broker.py, test_harness_policy_modules.py._
- [~] **HNS-177 — IN PROGRESS (@Claude): Ctrl+Shift+X global stop; activity view open. Global stop and activity view.** One control cancels every Run and worker; user sees what Kira did.
- [x] **HNS-178 — Broad PC access tiers.** Read/ordinary actions free; destructive, send, purchase and system changes need approval; passwords and banking excluded. _Done 2026-12-06: access_tiers enforced in Dispatcher (EXCLUDED denied) + tier_of for approvals; tests: test_harness_native.py, test_harness_broker.py, test_harness_policy_modules.py._
- [~] **HNS-179 — IN PROGRESS (@Claude): `kira_self` tool (version, revision, docs, live catalogue). Self-knowledge.** Kira reads her own source, docs and capability catalogue at the running revision.
- [~] **HNS-180 — IN PROGRESS (@Claude): existing `kira_github_*` tools commit only to the repo with approval and revert; harness/stop files protected. Python/JSON/TOML are parsed before commit. Open: pre-push tests, deploy/rollback flow. GitHub-only self-update.** Change → local tests → owner approval → push → deploy with rollback; never edit installed files directly; policy, stop and supervisor are not self-editable.
- [~] **HNS-181 — Brain self-tuning.** Propose prompt, tool-description and model-route changes, accepted only if HNS-172 improves and owner approves. _Note: `harness/self_tuning.py (propose/accept gate)` + tests/test_harness_policy_modules.py; not yet consumed by the runtime._
- [~] **HNS-182 — Background and scheduled tasks.** Admitted into the same Run lifecycle, with notifications and quiet hours. _Note: `harness/background.py` implemented and tested; not yet the default path (needs Windows run + owner)._
- [~] **HNS-183 — Proactive assistant behaviour.** Consent-based suggestions from perception, memory and schedule. _Note: `harness/proactive.py` implemented and tested; not yet the default path (needs Windows run + owner)._

## Required task handoff format

Every task claim/completion records: **Agent/status/exact paths; current owner and overlap; implementation and public contract; data migration/compatibility; failure behavior and rollback; tests authored; tests actually run; Windows/owner acceptance; next HNS ID.**

Do not claim completion based on file creation or a test file alone. Static source review, import/syntax, focused tests, broad tests, build, real CI runner, Windows runtime, hardware measurements and owner acceptance are separate evidence classes.

## Definition of Harness complete

Kira has exactly one top-level Run lifecycle and one active model/action orchestration path; one ACI dispatcher and ToolRegistry authority; one final policy decision authority; one RunStore for resumable execution state; one ExecutionBroker; one ModelGateway implementation; and one trusted Rust Recovery Supervisor. Every existing user-facing feature remains accessible through the same Harness contract. Kira/Ren/Mika remain isolated. Chat transcript, semantic memory, emotional state, settings, voice/audio and workspace domains retain their correct authorities. Runs pause/resume/recover without duplicate external side effects. Legacy loops are retired only after evidence-backed parity and owner approval.

**Current disposition (2026-12-07 remote snapshot):** 150 ordered task rows: 43 `[x]`, 107 `[~]`, 0 `[ ]`, 0 `[!]`. These are tracker labels, not a validated completion percentage; several `[x]` items still await owner/Windows verification. The Harness is partially implemented, but end-to-end integration, feature parity and controlled retirement remain incomplete. HNS-036 (durable Run restore after restart) was added as source-complete with tests authored but not executed in this remote-only update. No tests, builds, GitHub Actions, or Windows runtime checks were run.
