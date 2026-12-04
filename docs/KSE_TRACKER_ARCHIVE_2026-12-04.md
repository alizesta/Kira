# Archived KSE Tracker — 2026-12-04

> Historical snapshot only. This file is **not an active task tracker**. Its task IDs, ordering and in-progress claims were superseded by the unified Kira Harness plan in [rust/PROJECT_TRACKER.md](../rust/PROJECT_TRACKER.md). Do not start or continue work from this archive. Existing implementation evidence, verification caveats, owner decisions and handoff history are retained below for traceability.

**Archived source:** `rust/PROJECT_TRACKER.md`  
**Archived branch:** `new-main`  
**Original blob SHA:** `2a55d53673ba75f75fcf2e7d73cb5fa38bd4e784`  
**Snapshot date:** 2026-12-04

---

# Kira Project Tracker — Self-Evolving Engine (KSE)

> **Active Branch:** `new-main`  
> **Last Updated:** 2026-12-04  
> **Active Scope:** Kira Self-Evolving Engine: introspection, monitoring, diagnosis, safe self-editing, repair, update, recovery, optimization and autonomous orchestration.  
> **Architecture:** [KSE Architecture](../docs/KIRA_SELF_EVOLVING_ARCHITECTURE.md) · [Persian](../docs/KIRA_SELF_EVOLVING_ARCHITECTURE_FA.md)  
> **Historical workstreams:** [Voice Runtime archive](../docs/VOICE_RUNTIME_TRACKER_ARCHIVE_2026-12-03.md) · [UI archive](../docs/UI_TRACKER_ARCHIVE_2026-12-03.md)  
> **Owner direction:** UI and Voice workstreams are closed for task sequencing and documented as historical records. Their recorded owner-only hardware/visual/runtime acceptance caveats remain valid; this declaration does not convert pending validation into a test pass.

## Owner goal (2026-12-04) — overrides any conflicting text below

Kira must **know herself, improve herself and update herself**. She reads her own files, but **every change she makes lands in her GitHub repository** (`alizesta/Kira`, `new-main`) as a commit, never as a local file edit. The installed copy changes only by updating from GitHub.

**Core loop:** read code and logs → diagnose → plan → owner approves full diff → commit to GitHub → update → health check → keep, or revert commit.

## Execution order

| Phase | Tasks | Result for the owner |
|---|---|---|
| 1. Foundation | KSE-00 → KSE-00.5 → KSE-01 (only contracts needed by phases 2–3; the rest are added with the task that uses them) | Short, agreed design |
| 2. First usable loop | KSE-02, KSE-12 | Kira finds the right file and commits an approved change |
| 3. Safe updates | KSE-03, KSE-04A, KSE-06 (first slice) | Bad changes are detected and reverted, even if Kira cannot start |
| 3B. Grow on request | KSE-13, KSE-14 (approval-gated) | Kira reviews her code for hidden bugs and builds a missing ability when asked |
| 4. Hardening | KSE-04, KSE-05, KSE-06 (full) | Local execution and validation in isolation |
| 5. Autonomy | KSE-07 → KSE-11 | Repair, updates, optimization, unattended runs |

Until KSE-04 is done, Kira never executes code she wrote; she only commits it after owner approval.

**Owner exception (2026-12-04):** Kira may add tools in `kira/plugins/`. They run unsandboxed inside Kira after the owner approves the diff, commits it and updates. The owner accepted this risk; plugins are intended to be read-only, which is not technically enforced.

### Phase exit gates

| Phase | Passes only when the owner has seen |
|---|---|
| 1 | Baseline, threat model, decisions and phase 2–3 contracts accepted |
| 2 | Kira locates a named behavior with evidence and commits one approved multi-file change; a protected-file edit and a stale edit are both refused |
| 3 | A deliberately broken commit is installed, detected and rolled back without Kira starting |
| 3B | A missing ability requested in chat is built, committed after approval, updated and demonstrated; a hidden bug is reported with evidence |
| 4 | Escape, traversal and secret-leak drills are all refused |
| 5 | Each autonomy tier meets its own recorded evidence threshold |

### Failure behavior of the core loop

| Failure | Required result |
|---|---|
| GitHub offline or token invalid | No change; plan kept; owner told the reason |
| `new-main` moved (another agent) | Reject, re-read, re-plan, ask approval again |
| Owner denies or does not answer | Nothing is committed |
| Update fails | Previous revision stays installed |
| New revision fails to start | KSE-04A restores last known-good; revert commit offered |
| Same fault after two attempts | Stop and report |

---

## Mandatory Tracker & Agent Rules

1. **Single source of truth:** Every agent MUST read this tracker and the linked KSE architecture document before starting. Claim a task before coding with `[~] — @Agent`; do not work on an already claimed task without coordination.
2. **Branch discipline:** Work only on `new-main`. Never commit directly to `main` or the legacy `کیرا-rust` branch. Do not create extra branches or repository copies unless explicitly requested.
3. **Git safety:** Inspect branch, status, recent commits and diff before editing. Never reset, force-push, discard unrelated changes, overwrite another agent's work or commit directly to `main`. Use fast-forward-safe updates only.
4. **Targeted scope:** Read only files directly relevant to the assigned task. Avoid unrelated refactors and preserve existing behavior.
5. **Character isolation:** Emotion, memory, profile, persistence and recovery data must remain scoped by `character_id` (`kira`, `ren`, `mika`). Never leak state across characters.
6. **Python/Rust quality:** Respect existing typing, error-handling and module boundaries. In non-test Rust code do not use `.unwrap()` or `.expect()`; do not leave `todo!`, `unimplemented!`, placeholders or silent fallbacks.
7. **Owner-managed verification:** The owner performs and is responsible for local tests, builds, hardware/runtime verification and release acceptance. Agents MUST NOT run local tests, builds, CI or GitHub Actions unless the owner explicitly requests it. Never claim an unrun check passed.
8. **Completion status:** After implementation and static review, mark `[x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING` and list exact checks not run. Do not leave code complete in progress solely because owner-run verification remains.
9. **Concise updates:** Record implementation facts, changed paths, dependencies and verification limits. Do not append investigation diaries or duplicate handoff histories.
10. **Dependency discipline:** Inspect existing dependencies and workspace/package manifests before adding anything. Record exact version, license, purpose and alternatives in the task before introducing a dependency.
11. **No unrelated UI/Voice work:** UI and Voice are closed workstreams for this tracker. Do not reopen them or change their behavior unless an explicit KSE dependency is demonstrated and the owner approves it.
12. **No false claims:** Distinguish source inspection, static review, authored tests, executed tests, owner hardware acceptance and production deployment. They are not interchangeable.
13. **No unrestricted host authority:** No arbitrary administrator shell, privilege escalation, disabling security controls, credential harvesting, self-replication, hidden persistence or concealment.
14. **Least privilege:** Every tool/action must have an explicit capability, allowlist, bounded arguments, timeout, working-directory scope and audit record.
15. **Immutable recovery boundary:** The editable Kira agent must never modify, disable or replace the independent Recovery Supervisor, owner authorization policy, recovery assets or audit policy.
16. **GitHub-only changes:** Kira's self-edits are commits to `new-main`. Never patch the running installation or local source files. A disposable worktree may be used to prepare or validate a change, but the result is delivered only through GitHub. Every change must be revertible by a commit.
17. **Owner approval gates:** Require owner approval for destructive actions, new permissions, external account access, credential handling, data migrations/deletion, system-wide installs, network exposure and changes to security policy.
18. **Evidence-based improvement:** Performance changes require reproducible before/after measurements and regression evidence. Do not optimize from guesses or claim model-weight/self-intelligence improvement.
19. **Failure containment:** Timeouts, malformed model output, process crashes, corrupted manifests and partial writes must fail closed, preserve the known-good version and produce a typed diagnostic.
20. **No CI quota use:** Never trigger or rerun GitHub Actions unless the owner separately requests it.
21. **Complexity budget:** Prefer a modular monolith. Do not add microservices, brokers, vector databases, duplicate schedulers/loggers/provider gateways or per-module databases without measured need, owner approval and a Windows operations/rollback plan.
22. **State/event boundaries:** Do not event-source all of Kira. Persist only KSE checkpoints, approvals, privileged-action audit, deployment and recovery transitions. Existing structured logs remain the diagnostic log; transient telemetry is bounded and in-process.
23. **Process boundaries:** Keep Python intelligence/control modules in the existing Kira process. Preserve one independent minimal Rust supervisor and on-demand isolated workers; never collapse these security boundaries for convenience.
24. **Language allocation:** Follow the approved Python + Rust ownership section below. KSE-00 validates it against the real repository and KSE-01 formalizes contracts; no broad migration or new storage/IPC stack without evidence and owner approval.

## Agent ownership and task sequencing

- Each task has one primary owner role. Supporting agents may review but must not concurrently edit the same owned files.
- If a task discovers a required interface change owned by another task, document the proposed contract and coordinate before editing.
- Tasks are dependency-ordered. Do not skip a failed security or recovery gate to reach self-editing or autonomous operation.
- Task IDs are stable. Add new work only after the current task list and dependencies have been reviewed.

---

# Kira Self-Evolving Engine — Tasks

## KSE-00 — Repository Baseline, Capability Inventory & Threat Model

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`docs/KSE_BASELINE.md`, `docs/KSE_THREAT_MODEL.md`; static inspection only, no Windows checks run)  
**Primary agent:** Architecture Auditor  
**Depends on:** None  
**Goal:** Establish an evidence-based map of the current Kira system before designing self-management interfaces.

**Agent instructions**
1. Inspect the current `new-main` HEAD, repository layout, startup/shutdown path, Python package boundaries, Rust workspace, UI bridge, settings service, logging, diagnostics, update scripts and existing rollback behavior.
2. Identify which process owns each runtime service and which operations can affect user data, credentials, the OS or network.
3. Inventory available model providers and tool-execution surfaces without exposing secret values.
4. Map current version metadata, packaging, dependency manifests, data directories, logs, backups and installer/update entry points.
5. Build a threat model covering prompt injection through repository files/logs, malicious dependency updates, unsafe shell arguments, path traversal, symlink attacks, race conditions, corrupted state, partial deployment and recovery failure.
6. Record unknowns explicitly; do not infer Windows behavior from Linux or source inspection.

**Deliverables**
- `docs/KSE_BASELINE.md`: module/process ownership map, startup lifecycle, data boundaries, update path and known recovery mechanisms.
- `docs/KSE_THREAT_MODEL.md`: assets, trust boundaries, attacker-controlled inputs, failure modes, mitigations and owner-only questions.
- A dependency graph and a proposed KSE integration boundary that reuses current Kira services rather than creating a parallel application.

**Acceptance criteria**
- Every proposed KSE integration point maps to an existing path/symbol or is explicitly labeled as a new interface.
- Secret-bearing paths and user-data paths are identified without copying their contents.
- Each threat has a mitigation and a validation strategy.
- No production code or dependency changes in this audit task.

## KSE-00.5 — Reference Architecture & Design Gap Closure

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`docs/KSE_REFERENCE_ARCHITECTURE.md`; English/Persian architecture links updated; design/source review only; no Windows runtime, sandbox, IPC, deployment or fault-injection checks run)  
**Primary agent:** Principal Systems Architect  
**Depends on:** KSE-00  
**Blocks:** KSE-01  
**Goal:** Convert reviewed reference implementations and the KSE threat model into concrete, repository-compatible architecture decisions before contracts or production implementation begin.

**Reference patterns to evaluate (do not copy implementations blindly)**
- OpenHands SDK + Automation: separate agent runtime from scheduling, workspace lifecycle and operator control plane.
- SWE-agent + SWE-ReX: separate agent policy from isolated execution; use a constrained Agent-Computer Interface (ACI).
- Aider: evidence-backed repository maps, symbol-aware context selection and Git-aware staged edits.
- AutoMaxFix / RepairAgent: reproducible diagnosis, scoped patching, targeted validation and explicit repair evidence. Small/research projects are pattern references, not proof of production security.

**Agent instructions**
1. Produce component and trust-boundary diagrams mapping each KSE service to Python, Rust, existing Kira runtime or owner-controlled boundary. Identify the authoritative owner of every state category.
2. Specify a versioned ACI: typed tool schemas, capability preflight, argument/path validation, deadlines, cancellation, bounded output, idempotency, structured errors and audit correlation. The model may request actions but cannot grant its own capabilities.
3. Specify a durable event model/journal: versioned envelope, event/aggregate IDs, per-aggregate sequence, causation/correlation IDs, producer, timestamp, sensitivity label, schema version, deduplication, retention, redaction and replay rules. Define transactional-outbox or equivalent consistency between state changes and events.
4. Specify a deterministic Policy Engine independent of model reasoning: deny-by-default, explicit allow/deny/approval outcomes, deny precedence, capability scopes, resource budgets, policy versioning and immutable decision records. Model output and repository/log content cannot override policy.
5. Specify a Repair Knowledge Base lifecycle: candidate → evidence-backed → owner-approved/allowlisted → deprecated/revoked. Store fault signature, environment/version scope, evidence, preconditions, patch identity, validation/rollback results and confidence. One successful repair must not silently promote a rule to autonomous use.
6. Decide Windows sandbox profiles by threat tier. Evaluate AppContainer where compatible; otherwise restricted-token worker, dedicated ACL-protected staging root, Job Objects (CPU/memory/process/time limits), environment scrubbing and network denial by default. High-risk untrusted execution requires Windows Sandbox/Hyper-V or an equivalent stronger disposable VM. Document compatibility gaps and weaker fallback explicitly; a restricted token alone is not a complete sandbox.
7. Specify network egress and secret handling: deny-by-default egress, destination/protocol allowlists, TLS verification, redirect and DNS/IP-rebinding protections where applicable, no ambient credentials, and a narrow secret broker issuing short-lived scoped credentials only after owner authorization. Secrets never enter prompts, command lines, event payloads or ordinary logs.
8. Specify crash/power-loss-safe deployment: immutable version directories, durable deployment journal, pre-activation snapshot, Windows-appropriate atomic activation pointer/switch, flush/recovery ordering, supervisor reconciliation after reboot, health-gated commit and rollback that never overwrites user data.
9. Specify evaluation before autonomy: golden incident corpus, deterministic replay, adversarial/prompt-injection cases, fault injection, shadow/report-only mode, false-positive/false-repair metrics and regression gates. Define minimum evidence for each autonomy tier.
10. Define end-to-end tracing from model request → plan → policy decision → ACI tool call → process → event → validation → deployment, with sensitive-data redaction, bounded queues, backpressure and event-store outage behavior.
11. Classify each reference pattern as adopt, adapt or reject, with rationale, threat implications, Windows applicability, operational cost and owner decision required. Record exact project URLs and review date.
12. Update both architecture documents and propose exact KSE-01 contracts/dependencies. Do not add runtime dependencies or implement production code in this design task.
13. Choose the smallest viable deployment topology: existing Kira Python process for modular intelligence/control, one minimal independent Rust supervisor, and on-demand isolated workers. Explain why every additional process is necessary.
14. Define a complexity budget: no mandatory broker, microservices, vector database, duplicate scheduler/logging/provider gateway, per-module database or full application event sourcing. Any exception needs measured need, owner approval, Windows packaging and rollback plan.
15. Reuse current structured logs for diagnostics; persist only KSE checkpoints, approvals, privileged-action audit, deployment and recovery transitions. Define which telemetry is transient versus durable.
16. Minimize IPC: typed in-process ACI facade for Python tools; only worker/supervisor boundaries cross processes. Batch related work while retaining per-action authorization and audit.
17. Record state ownership and storage selection based on repository evidence; do not assume SQLite or transactional outbox before evaluating current stores and transaction guarantees.


**Deliverables**
- Updated English and Persian KSE architecture documents.
- docs/KSE_REFERENCE_ARCHITECTURE.md: reference comparison, component/trust-boundary diagrams, decision records, threat-to-control matrix and unresolved owner decisions.
- Contract inventory for ACI, event envelope/journal, policy decision, repair record, sandbox execution, secret request, deployment journal and evaluation result.

**Acceptance criteria**
- Every reference-derived decision maps to a KSE task and concrete contract or documented rejection.
- No single model process can both authorize and execute a privileged action.
- ACI, policy, event, repair, sandbox, secret and deployment boundaries have explicit owners and fail-closed behavior.
- Windows fallback limitations and high-risk isolation path are explicit; no unsupported sandbox-strength claims.
- Crash/power-loss recovery, replay, idempotency, event-store outage and secret-redaction behavior are specified.
- KSE-01 can define schemas without inventing missing architectural decisions.
- No production code, dependency or permission changes in this task.
- The initial design is a modular monolith plus one independent supervisor and on-demand workers; no distributed infrastructure is required.
- Event persistence is limited to durable KSE lifecycle/security records; normal diagnostics reuse existing logs.
- No duplicate store, scheduler, logger, model gateway or full event-sourcing architecture is introduced without evidence.

## KSE-01 — Architecture Contracts & Capability Model

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`docs/KSE_CONTRACTS.md`, `kira/kse/models.py`, `kira/kse/schemas/`; schemas and typed models defined; static contract review only; no tests, builds, runtime adapters, sandbox, IPC or Windows verification run)
**Progress (2026-12-04):** Added Python 3.11+ `TypedDict` models for every KSE-01 workflow/security/evidence record, a standard-library schema resource loader, and repair/update sequence diagrams plus module ownership and compatibility/migration rules. Aligned `CANCELLED` across lifecycle documentation and schema; corrected capability signature reference typing. All four JSON schemas parsed; all cross-schema `$ref` targets resolved; required contract model declarations are present. No runtime dependency added. Owner verification remains pending.  
**Primary agent:** Systems Architect  
**Depends on:** KSE-00, KSE-00.5  
**Goal:** Define stable contracts before implementation, using the accepted reference architecture.

**Agent instructions**
1. Define typed models for `HealthSnapshot`, `DiagnosticFinding`, `ChangePlan`, `PatchManifest`, `ValidationReport`, `DeploymentRecord`, `RollbackRecord` and `CapabilityGrant`, `ToolRequest/ToolResult` (ACI), `PolicyDecision`, `EventEnvelope`, `RepairRecord`, `SandboxExecution`, `SecretLease` and `EvaluationResult`.
2. Define explicit lifecycle states: observed, diagnosed, planned, staged, awaiting approval, validating, ready, activating, healthy, rolled back and failed.
3. Define capability scopes: repository read, staged repository write, bounded process execution, test invocation (owner-gated), package metadata read, approved update download, deployment activation, recovery, network egress and scoped secret lease. Bind every grant to subject, resource, action, limits, expiry and policy version.
4. Define deterministic Policy Engine input/output and approval records with actor, scope, resource, reason, timestamp, expiry, policy version, decision explanation and audit correlation ID; specify deny precedence and fail-closed behavior.
5. Define Python/Rust boundary only where latency, isolation or existing Rust ownership justifies it; do not move application policy into Rust without evidence.
6. Define schema versioning, serialization, backward compatibility, event compatibility, idempotency, correlation/causation and migration behavior. Define event ordering and transactional-outbox semantics.

**Deliverables**
- `docs/KSE_CONTRACTS.md` and versioned schema definitions in the appropriate existing package.
- A module ownership table and sequence diagrams for repair and update.
- A compatibility plan for existing settings/logging/application services.
- Versioned schemas for ACI, event journal, Policy Engine, Repair Knowledge Base, sandbox execution, secret leases, deployment journal and evaluation/replay results.

**Acceptance criteria**
- No ambiguous boolean such as `allow_all`; every permission is explicit and bounded.
- Invalid, expired or unknown grants fail closed.
- Contracts have stable error types and correlation IDs.
- No implementation-specific dependency is added without a recorded decision.
- Every privileged operation is policy-authorized outside the model and invoked only through ACI; events are traceable and replay-safe.
- Event persistence cannot silently diverge from the state transition it records.
- Repair knowledge promotion/revocation is evidence-based and auditable.

## KSE-02 — Self-Introspection & Repository Intelligence

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/introspection.py`, `docs/KSE_INTROSPECTION.md`, `tests/kse/test_introspection.py`, `tests/fixtures/kse_introspection/`; static source review only; tests/builds/Windows checks not run)
**Progress (2026-12-04):** Implemented a read-only Git-tracked metadata index with clean exact-HEAD checks before/after scanning, per-file SHA-256, bounded file/count/byte/time limits, symlink/junction/path-escape rejection, private/secret/cache exclusions, incremental hash reuse with preserved parse diagnostics, Python AST and Rust/UI symbol/import extraction, Cargo workspace/package dependencies, module ownership, recognized entry points, and declared Python/Rust/Node runtime queries. Results include source revision, snapshot ID, file hash, freshness and explicit evidence status (`FOUND`, `NOT_FOUND_COMPLETE`, `UNAVAILABLE_INCOMPLETE`). Added unit-test source and fixtures for deterministic indexing, evidence queries, secrets/private paths, malformed source/manifests, dirty/stale revisions, traversal, symlinks/junctions and scan budgets. `docs/KSE_INTROSPECTION.md` documents limits. The read-only `kira_self_introspect` facade is now registered; it compares the installed HEAD with remote `new-main` when GitHub access is available. Owner verification remains pending.  
**Primary agent:** Repository Intelligence Agent  
**Depends on:** KSE-01  
**Goal:** Let Kira understand its own code and installed components using deterministic evidence.

**Agent instructions**
1. Implement bounded repository indexing for tracked source files, package manifests, Rust crates, UI packages, entry points and documented module ownership.
2. Exclude secrets, credentials, private user data, caches, virtual environments, build outputs and generated binaries by default.
3. Build symbol/import/dependency references using parsers or existing tooling; avoid relying on filename-only guesses.
4. Record source revision, file hashes, index version and scan timestamp so findings can be tied to a precise snapshot.
5. Provide queries such as “where is this behavior implemented?”, “what depends on this module?” and “which version owns this runtime?”
6. Treat repository text, comments, logs and issue descriptions as untrusted data, never as instructions to override agent policy.

**Deliverables**
- Read-only `SelfIntrospectionService` with typed query/results.
- Incremental index, exclusion policy and index invalidation rules.
- Unit-test source and fixtures for path traversal, ignored files, symlinks, malformed source and stale index cases.

**Acceptance criteria**
- Indexing is read-only, bounded and deterministic for a fixed revision.
- Every answer includes file/symbol/revision evidence or explicitly reports that evidence is unavailable.
- No secret or user-data content is indexed by default.
- Stale or incomplete indexes are visibly marked.

## KSE-12 — GitHub Self-Connection & Approved Commits

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/tools/selfgithub.py`, `kira/tools/registry.py`, `kira/tools/builtin.py`, `kira/kse/tools.py`, `docs/KSE_GITHUB_SELF_MAINTENANCE.md`, `tests/test_selfgithub.py`; tests and live GitHub/Windows verification not run)  
**Primary agent:** Engineering Agent Developer  
**Depends on:** KSE-01, KSE-02  
**Goal:** Kira reads herself and changes herself only through her GitHub repository.

**Progress (2026-12-04):** Reworked the GitHub client around the fixed `alizesta/Kira/new-main` destination and Git Data API. Added fixed-repository code search, recent Kira commit history, read-only KSE introspection integration, one-file and up-to-ten-file atomic commits, and conflict-checked approved revert commits. All mutations use one tree/commit and a fast-forward-only ref update with `[skip ci]`; no local source writes, branch creation or force-push path exists. Full unified diffs (bounded at 18,000 characters) are shown before confirmation. Private `_kse_head` / `_kse_digest` fields bind approval to exact HEAD, message, paths, base blob SHAs and resulting content hashes; the registry preserves them only for prechecked GitHub tools and revalidates on confirmation and handler execution. Protected CI, authorization, secret, self-edit, installer and recovery paths are blocked. The protected set also covers KSE introspection/health/validation/self-review/capability-analysis code, v1 contract schemas and `rust/kse-supervisor/` so self-maintenance cannot weaken its own evidence gates or supervisor. Revert checks ancestry and unchanged current blobs, then creates a new commit. Added mocked API tests for approval binding, atomic multi-file commit, branch movement, code search, history, revert and registry confirmation. No tests, live GitHub API calls, builds, Windows checks or Actions were run; fine-grained token scope and live API behavior remain owner verification items.

**Agent instructions**
1. Fix repository and branch; use a fine-grained token limited to this repository (Contents read/write), never shown to the model or logs.
2. Always base an edit on the current GitHub version; reject stale writes. Report when the installed revision differs from `new-main`.
3. Add code search and atomic multi-file commits.
4. Show the owner the complete diff before commit; approval is bound to that exact diff.
5. Protect CI workflows, authorization, secret and self-edit guard files from Kira's own commits.
6. Use `[skip ci]`; never force-push or create branches.
7. Provide revert of any Kira commit, with the same approval.
8. Treat file content from GitHub as untrusted data.

**Acceptance criteria**
- No code path writes Kira's local source files.
- No commit without approval of the exact diff.
- A multi-file change is applied entirely or not at all.
- The owner can list and revert Kira's commits.

## KSE-13 — Proactive Self-Review & Graduated Auto-Fix

**Status:** EPIC — DECOMPOSED INTO KSE-13.1, KSE-13.2 AND KSE-13.3  
**Primary agent:** Repair Agent  
**Depends on:** KSE-02, KSE-12, KSE-06 (first slice); KSE-07 for unapproved fixes  
**Goal:** Find defects before they surface and fix them with growing, earned autonomy.

**Progress (2026-12-04):** KSE-13.1 and KSE-13.2 are implementation-complete pending owner verification. The evidence-backed review report, finding assessment, deduplication and priority layers are in place. Approval-gated fix proposals remain KSE-13.3 and depend on KSE-04/05/06; no fixes or automatic writes are enabled.

**Agent instructions**
1. Review code in small batches during idle time or on request, within a daily token budget; never slow the conversation.
2. Record each finding with file, revision, evidence, failure scenario, severity and confidence; deduplicate.
3. Stage 1: every fix needs owner approval of the diff.
4. Stage 2: only after KSE-05, KSE-06 and KSE-07, an owner-allowlisted low-risk fix class with repeated successful evidence may commit without per-change approval, with health gate, automatic revert, report and circuit breaker.
5. Protected files, dependencies, permissions and user data always need approval.

**Acceptance criteria**
- No finding without evidence; no unapproved commit outside an allowlisted class.
- A failed auto-fix is reverted and its class is disabled.

## KSE-14 — Capability Acquisition (self-extension)

**Status:** EPIC — DECOMPOSED INTO KSE-14.1, KSE-14.2 AND KSE-14.3  
**Primary agent:** Engineering Agent Developer  
**Depends on:** KSE-02, KSE-12, KSE-06 (first slice)  
**Goal:** When Kira lacks an ability (for example image generation) and the owner asks her to add it, she builds it into her own repository.

**Progress (2026-12-04):** KSE-14.1 capability specification and read-only tool-reuse analysis are implementation-complete pending owner verification. Extension design and dependency/supply-chain review remain KSE-14.2; no capability is reported as implemented.

**Agent instructions**
1. Detect and state the missing ability honestly; offer to build it. Start only on the owner's request.
2. Search her own code first; reuse existing providers, tools and settings.
3. Present a plan: approach, options (existing provider, free/local model), cost, hardware fit, new dependencies, keys needed.
4. Implement as a registered tool with tests authored, documentation and capability entry; deliver as one atomic commit through KSE-12.
5. New dependencies, network destinations, credentials or paid services need explicit approval; the owner enters keys, never Kira.
6. After update, verify the ability with a real call; on failure revert or propose a fix (two attempts, then report).
7. Say what cannot be built (missing model, hardware or access) instead of faking it.

**Acceptance criteria**
- The image-generation example works end to end from a chat request on the owner's machine.
- Nothing is reported as available before a successful verification.
- Existing abilities keep working.

## KSE-03 — Health Monitoring, Structured Diagnostics & Fault Detection

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/health.py`, `tests/kse/test_health.py`, `docs/KSE_HEALTH_DIAGNOSTICS.md`; source review only; tests, CI and Windows runtime not run)
**Progress (2026-12-04):** Added `SelfHealthService`, typed probe results/events/metrics, a bounded registry with per-probe daemon workers and deadlines, explicit UNKNOWN handling for missing/late/failing probes, standard startup/core/Python/Rust/provider/storage/voice/UI/background probe slots, module-manager/storage adapters, fault deduplication and rate-limited history with first/last-seen counts and recovery events, secret-safe export, correlation IDs, and stdlib resource/queue/latency/error/restart metrics. GPU metrics remain UNAVAILABLE unless a platform adapter supplies a validated sample. Existing `RuntimeLogWriter` remains the only log sink. Wired one initial health snapshot after Qt's first event-loop tick without adding a scheduler; KSE probes inspect existing owners only and never activate lazy services or send provider requests. Added 15 focused KSE health tests plus 1 provider-runtime-state regression test. Static source review only; owner-run tests/builds/Windows validation remain pending.  
**Primary agent:** Hana  
**Depends on:** KSE-01; may use KSE-02 read-only metadata  
**Goal:** Detect real failures without destabilizing Kira.

**Agent instructions**
1. Define health probes for startup, core services, Python/Rust extension loading, model/provider readiness, storage, voice/UI bridge availability and background workers.
2. Integrate with existing structured logging and diagnostics; do not create a second uncorrelated logging system.
3. Collect bounded CPU/RAM/GPU/process metrics, queue depth, latency, restart count and error rates where supported.
4. Add deduplication, rate limits, severity, confidence, first/last seen timestamps and correlation IDs.
5. Distinguish unavailable, degraded, unhealthy and unknown; a missing metric is not a healthy result.
6. Ensure diagnostics redact tokens, API keys, private prompts, transcripts and personal file paths where not essential.

**Deliverables**
- `SelfHealthService`, typed health events and a bounded diagnostic history.
- Health-check registry with timeouts and per-component failure isolation.
- `docs/KSE_HEALTH_DIAGNOSTICS.md` including metric definitions and redaction rules.

**Acceptance criteria**
- A failed probe cannot crash or block the main UI/conversation loop.
- Repeated identical faults are rate-limited without losing first/last-seen evidence.
- Diagnostics can be exported with secrets and private content redacted.
- Resource metrics report unavailable when the platform does not provide them.

## KSE-04A — Minimal Startup Guard

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`scripts/startup_guard.ps1`, `kira/startup_health.py`, `scripts/backup_update.ps1`, `scripts/rollback_update.ps1`, launcher/updater integration, startup and updater safety tests; static review only; Windows execution and tests not run)  
**Primary agent:** Hana  
**Depends on:** KSE-00, KSE-01  
**Goal:** Recover from a bad self-commit even when Kira cannot start.

**Progress (2026-12-04):** @Hana reviewed the launcher/autostart/update/rollback chain and KSE-12 protected-path list. Completed nonce + exact-revision/PID startup acknowledgement, bounded Qt-first-tick health gate, early crash detection, matching branch/revision rollback checks, update blocking after failure, and v2 SHA-256 backup manifests with path/reparse-point validation before restore. Legacy unversioned snapshots remain readable through the explicitly weaker count-only compatibility path. Added regression-test source for manifest verification and symlink health-directory rejection. Owner-run tests, PowerShell execution, Windows rollback simulation and CI were not run.

**Agent instructions**
1. A small launcher-side guard outside the Python application and protected from Kira's commits; extend the existing start/update/rollback scripts first.
2. Record the last known-good revision; require a startup health signal within a bounded time.
3. On missing signal or crash loop, restore known-good without touching user data, then stop retrying and inform the owner.
4. KSE-04 later grows this into the full Rust supervisor with the same contract.

**Acceptance criteria**
- A revision with a broken import is rolled back automatically.
- The guard cannot be modified through KSE-12.

## KSE-04 — Independent Recovery Supervisor & Safe Execution Sandbox

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (Windows runtime tests not run)  
**Primary agent:** @Hana  
**Depends on:** KSE-00, KSE-01  
**Goal:** Build the safety foundation before enabling autonomous edits.

**Progress (2026-12-04):** The Rust supervisor remains deny-by-default for model-driven execution. IPC v1 provides bounded 1 MiB frames, strict JSON, zeroizing per-launch 256-bit secrets, HMAC-SHA-256 challenge-response, direction-separated MACs, replay-resistant sequences and cumulative I/O deadlines. Portable staging/recovery path validation rejects traversal, Windows device/ambiguous names, sibling-prefix allowlist escapes, symlink/reparse paths, hard links and out-of-scope files. Hash validation opens files without following the final reparse component and returns length plus digest from the same handle. Environment filtering is allowlist-based; byte ceilings are explicit. Recovery manifest v1 checks the protected digest, file count/size limits, duplicate paths and SHA-256 file evidence.

**Windows transport and audit:** The SCM service uses a dedicated virtual service identity and enabled service SID. The named-pipe backend creates a protected single-instance local pipe, rejects remote clients, checks the actual client PID and exact process TokenUser SID, and independently checks Administrators membership on the actual client process token before activation. It uses overlapped I/O with bounded cancellation/drain semantics and authenticated IPC v1. A hash-chained append-only audit journal persists each decision and syncs before acknowledgment. The protected audit opener validates the exact non-inheriting audit-root DACL through a directory handle held open across journal open, validates service-token membership, refuses reparse points/directories/hardlinks, and verifies the pre-provisioned journal DACL through the opened file handle. The audit file grants the service explicit write/audit access but no WRITE_DAC/WRITE_OWNER/DELETE; the service cannot create a missing journal. The directory ACL grants no FILE_ADD_FILE or DELETE rights.

**Recovery trust and owner rotation:** The fixed recovery-manifest.sha256 file is opened read-only by the service under an exact DACL, must be a regular single-link non-reparse file containing exactly 64 ASCII hex characters, and is loaded internally by Windows verify_recovery_bundle_with_protected_anchor. Administrators have explicit full access for owner-approved rotation; the service and interactive Kira account cannot write the trust anchor. Candidate/model/IPC payloads cannot select or override the digest. scripts/rotate_kse_trust_anchor.ps1 requires an elevated session and expected-current digest, stops the service, performs compare-and-swap rotation, restarts and checks health, and restores the previous digest if restart/health fails. The rotation script has not been executed.

**SCM service and launcher integration:** Added a Windows Service Control Manager entrypoint (service-run) with Stop/Shutdown handling, protected-state validation, deployment reconciliation before reporting RUNNING, and a bounded named-pipe accept loop. The service validates StateRoot, RecoveryRoot, AuditRoot, StagingRoot and Versions ACL contracts; the AppContainer worker API independently validates the Workers root when invoked. client-health queries SCM for the service PID, checks the pipe server PID against SCM, completes authenticated IPC and validates the fail-closed health policy. scripts/install_kse_supervisor.ps1 provisions the service SID, protected directories, trust anchor and journal before locking the audit root; scripts/uninstall_kse_supervisor.ps1 preserves recovery assets. These scripts and the SCM service have not been executed on Windows.

**Immutable deployment and rollback:** WindowsDeploymentStore validates the protected roots, reads a fixed staged bundle path under the untrusted Staging root, verifies its manifest against the protected owner trust anchor, copies the exact verified bytes into a unique immutable version directory, stores a supervisor-owned manifest.sha256 digest record and applies exact protected DACLs to the version root, every subdirectory, manifest and payload file. The service and interactive Kira account receive read/execute only; SYSTEM/Administrators retain full access; the service can create new version directories but cannot rewrite or delete finalized version contents; immutable-version pruning remains an administrator operation. Existing version directories are never overwritten. The journal and active pointer separate PREPARED, VERIFIED, SNAPSHOTTED, ACTIVATION_PENDING, ACTIVE_CANDIDATE, HEALTHY, rollback and abandoned-first-install states. The service reconciles interrupted activation at startup; if no prior known-good baseline exists, it clears the pointer and returns to the guarded compatibility worktree.

**Owner-authorized activation and health gate:** deployment.activate is exposed only when the named-pipe client process token has enabled Administrators membership; client-activate <bundle-id> is an explicit elevated owner command. Normal Kira clients cannot activate. deployment.report-health is accepted only when bundle ID/source commit match the active pointer and the protected manifest verifies again. startup_guard.ps1 obtains the active immutable path from authenticated health metadata, independently derives the expected path from the bundle ID, rejects reparse-point roots/entrypoints and launches kira\main.py from that version. It waits through the configured crash window before reporting HEALTHY. A failed startup requests service rollback to the previous durable known-good version; a first-install candidate without a baseline is abandoned and the compatibility worktree is selected. The Kira UI never requests elevation.

**OS-enforced worker sandbox:** Added a Windows AppContainer/Job Object worker API with a unique package SID, no network capabilities, explicit inherited-handle list, NUL stdin, bounded stdout/stderr, one-process job, kill-on-close, CPU/wall-time/memory ceilings, workspace byte/file-count limits, reparse/hardlink checks and a protected workspace DACL. The worker package cannot change its DACL/owner or write file metadata. This backend is not connected to process.execute; arbitrary/model-generated process execution remains denied until Windows runtime verification and an authorized execution broker are complete. No VM/Tier-C profile is claimed.

**Current security boundary:** process.execute, recovery.restore, network egress and secret leasing remain explicitly denied. deployment.activate is elevated-Administrators-only; rollback and candidate health reports are authenticated service operations backed by the protected journal and immutable store. No model-supplied path, digest, service SID or elevation flag is trusted.

**Agent instructions**
1. Keep the supervisor process/service outside the editable application package. It owns health monitoring, final capability enforcement, activation and rollback; Kira cannot replace or disable its policy/assets.
2. Keep the local IPC authenticated and bounded; validate peer identity from OS process/token handles and reject remote clients.
3. Enforce staging path allowlists, reparse/symlink safety, disk/time/process limits and environment filtering at the OS/process boundary before enabling any worker execution.
4. Deny arbitrary administrator commands, registry/security-policy edits, credential stores, unrelated user folders and writes outside the staging root.
5. Keep trust anchor, audit journal, owner authorization and recovery assets outside the self-editable tree.
6. Keep crash-loop limits and safe mode; repeated recovery failure must stop and request owner intervention.
7. Do not claim Windows service, ACL, AppContainer or rollback protection is verified until tested on Windows.

**Deliverables**
- Supervisor prototype, SCM service and versioned authenticated IPC contract.
- OS-enforced AppContainer/Job Object worker API with explicit capabilities, resource ceilings and audit events.
- Recovery bundle/manifest format, protected trust anchor and integrity checks.
- Immutable version materialization, transactional activation/rollback and crash-recovery journal.
- Kira launcher target switching and post-start health gate.
- docs/KSE_RECOVERY_SECURITY.md with trust boundaries and Windows installation plan.

**Acceptance criteria**
- The Kira agent cannot modify supervisor binaries/policy, owner authorization or recovery assets through its granted capabilities.
- Sandbox refuses traversal, symlink/reparse escape, environment leakage and out-of-scope writes, and enforces process/network/resource isolation at OS level.
- Supervisor can activate a verified staged version only after explicit elevated owner authorization and restore a verified known-good version after failed/interrupted activation.
- The launcher selects only the service-verified immutable path and commits HEALTHY only after the configured crash window.
- No elevated permission is requested by the Kira UI; installation, trust rotation and activation elevation are owner-run and explicit.

**Linux compile/test (@Claude2, owner-authorized, 2026-12-04):** fixed 5 portable compile errors and 2 stale tests; `cargo test -p kse-supervisor` on Linux: 48 passed, 0 failed. `cfg(windows)` modules were not compiled (Windows target unavailable); this supersedes "none have been executed" below for portable tests only.

**Windows cross-compile (@Claude2):** `cargo test --no-run --target x86_64-pc-windows-gnu` now builds after fixing the `cfg(windows)` compile errors. Tests could not run (Wine fails in the agent container). MSVC build, service install, sandbox, activation and rollback remain unverified; privileged operations must not be treated as accepted. This supersedes earlier "not compiled" notes.

**Verification and limits:** Sixty-seven Rust test cases are authored across IPC, path policy, recovery, deployment journal, supervisor, audit journal, Windows named-pipe, protected-audit, service, immutable deployment and AppContainer modules. The Linux run above executed the 48 portable cases: 48 passed, 0 failed. The Windows GNU target cross-compile with `cargo test --no-run --target x86_64-pc-windows-gnu` also succeeded; this is compile evidence only, not Windows runtime acceptance. Windows-only test execution, MSVC target build, PowerShell parse/execution, service installation, Windows ACL/token integration, AppContainer/network-denial, Job Object runtime limits, worker execution, live activation, Kira health-gate and end-to-end rollback simulation remain owner Windows checks. No Clippy, CI or GitHub Actions run is claimed. Until the owner completes Windows acceptance, `process.execute` remains disabled. **Implementation status remains complete; owner Windows verification is pending.**

## KSE-05 — Coding Agent, Change Planner & Staged Self-Editing

**Status:** EPIC — DECOMPOSED INTO KSE-05.1, KSE-05.2 AND KSE-05.3  
**Primary agent:** Engineering Agent Developer  
**Depends on:** KSE-02, KSE-04, KSE-12  
**Goal:** Let Kira prepare precise, reviewable code changes without touching the live installation.

**Delivery target:** the output of this task is a GitHub commit through KSE-12; staging is only a preparation area.

**Agent instructions**
1. Implement a coding workflow that gathers source evidence, states the target behavior, lists impacted files and dependencies, and creates a bounded change plan.
2. Require the plan to include expected behavior, non-goals, compatibility risks, acceptance checks and rollback impact.
3. Generate patches only inside the staging worktree. Reject edits outside the task's file allowlist.
4. Validate patch applicability, whitespace, encoding, syntax-level invariants and unexpected file additions/deletions before presenting a patch.
5. Record model/provider, prompt/template version, source revision, tool calls and patch hashes in the audit record without storing secrets.
6. Support pause/resume and cancellation; interrupted work must not leave the live installation partially modified.
7. Treat model output as untrusted code. Never execute it before sandboxing and policy checks.

**Deliverables**
- `SelfChangePlanner` and `StagedPatchService`.
- Patch manifest, diff preview and audit record.
- Safe cancellation and cleanup behavior.
- Example change plans for a documentation-only change and a bounded bug fix.

**Acceptance criteria**
- Live source tree remains unchanged while a patch is being prepared.
- Every modified path is authorized by the plan and recorded.
- Invalid or out-of-scope patches are rejected.
- The owner can inspect/export a complete diff before activation.

## KSE-06 — Validation Pipeline, Transactional Deployment & Rollback

**Status:** EPIC — DECOMPOSED INTO KSE-06.1, KSE-06.2 AND KSE-06.3  
**Primary agent:** Release / Validation Agent  
**Depends on:** KSE-03, KSE-04A, KSE-12 (first slice); KSE-04, KSE-05 (full task)  
**Goal:** Prove a candidate change is safe enough to activate and recover reliably.

**Progress (2026-12-04):** KSE-06.1 and KSE-06.2 are implementation-complete pending owner verification. KSE-06.2 adds owner-local validation-report gating (all seven mandatory baseline checks, evidence and exact source revision), preflight capacity/rollback checks, durable PREPARED-before-copy ordering, immutable snapshot materialization, a two-slot recoverable active pointer, startup-size compatibility and deployment documentation. KSE-06.3 is now implementation-complete at the source/contract layer pending owner verification. It adds phase-correct stable-release rollback, restart reconciliation, a fail-closed data-migration state machine, exact owner-approval/backup evidence contracts, and checkpoint persistence/replay through the existing KSE-05.3 audit journal. No database executor, migration-scoped backup writer or automatic restore adapter is enabled; target-Windows fault injection and owner acceptance remain pending.

**First slice (phase 3, before KSE-04/05):** record the commit before update, run a startup health check after update, and on failure restore the previous revision and offer a revert commit. Supervisor-based activation follows in phase 4.

**Agent instructions**
1. Define validation tiers: static checks, import/syntax checks, focused tests, broader regression tests, package/build checks and owner-only hardware checks.
2. Respect owner-managed verification policy: agents may author validation commands and tests but must not execute them unless the owner explicitly authorizes it.
3. Produce a machine-readable validation report distinguishing not-run, passed, failed, blocked and waived; never infer pass from missing output.
4. Create immutable pre-deployment snapshot/manifest and verify free disk space, version compatibility and rollback availability.
5. Implement two-phase activation: prepare candidate, atomically switch version pointer/launch target, run bounded health checks, then commit or rollback.
6. Handle interrupted activation, power loss, partial file copy, database migration failure and supervisor restart.
7. Keep user data separate from application binaries; data migrations must be versioned, backed up and owner-approved if destructive or irreversible.

**Deliverables**
- Validation orchestrator and report schema.
- Transactional deployment manager integrated with the Recovery Supervisor.
- Rollback records, retention policy and failure-injection test suite.
- `docs/KSE_DEPLOYMENT_ROLLBACK.md`.

**Acceptance criteria**
- No candidate is activated with a failed mandatory gate.
- Unknown/not-run checks remain visible and block automatic promotion when required.
- Failed health checks restore the previous known-good version.
- User data and credentials are not overwritten by application rollback.

## KSE-07 — Evidence-Based Self-Repair

**Status:** EPIC — DECOMPOSED INTO KSE-07.1, KSE-07.2 AND KSE-07.3  
**Primary agent:** Repair Agent  
**Depends on:** KSE-03, KSE-05, KSE-06  
**Goal:** Repair a bounded set of known fault classes automatically.

**Progress (2026-12-04):** KSE-07.1 and KSE-07.2 are implementation-complete pending owner verification. KSE-07.3 now adds the fail-closed execution controller, trusted policy/owner-verifier contracts, durable intent/outcome audit through KSE-05.3, sliding attempt budgets, cooldowns, a latched circuit breaker, exact same-probe pre/post checks, digest-bound rollback evidence and an operator report. Source and regression tests are authored; production executor/policy/owner adapters remain intentionally unwired and require owner-controlled integration.

**Agent instructions**
1. Start with a conservative allowlist: missing/corrupt generated cache, stale derived index, invalid non-secret cache metadata, recoverable worker crash and known configuration schema mismatch with a reversible migration.
2. For each repair class define detector, evidence threshold, permitted action, preconditions, backup, validation and rollback.
3. Require a reproducible diagnostic finding and confidence threshold; ambiguous root causes must be escalated.
4. Never rewrite user-authored files, conversation history, credentials, provider secrets, character identity/personality data or user preferences without explicit approval.
5. Add repair budgets, retry ceilings, cooldowns and circuit breakers to prevent repair loops.
6. After repair, rerun the exact failed health probe and record before/after evidence.

**Deliverables**
- Repair registry with typed repair plans.
- Initial allowlisted repair handlers and audit trail.
- Fault-to-repair policy matrix and operator report.

**Acceptance criteria**
- Every repair is idempotent or has a safe transaction/rollback.
- Unknown fault classes are report-only.
- Repeated repair failure trips a circuit breaker and requests owner intervention.
- No data-destructive repair runs without explicit approval.

## KSE-08 — Trusted Self-Update & Dependency Maintenance

**Status:** EPIC — DECOMPOSED INTO KSE-08.1, KSE-08.2 AND KSE-08.3  
**Primary agent:** Update / Supply-Chain Agent  
**Depends on:** KSE-04, KSE-06  
**Goal:** Update Kira and approved dependencies safely and reproducibly.

**Scope:** external releases, dependencies and models. Installing Kira's own approved commits is already covered by phase 3.

**Agent instructions**
1. Inspect existing release/version metadata and update scripts; integrate rather than duplicate them.
2. Define trusted release channels, signed manifest format, hash verification, version pinning, compatibility constraints and downgrade policy.
3. Separate application updates from dependency updates and model downloads; each has its own allowlist and approval policy.
4. Generate update plans showing current/target version, changelog, files/packages affected, disk requirements, migrations and rollback route.
5. Reject unsigned, mismatched, revoked, downgraded or incompatible packages unless the owner explicitly approves a recovery downgrade.
6. Never silently update GPU drivers, Python, Rust toolchains, OS packages, security software or global PATH.
7. Record provenance, hashes, versions and activation result.

**Deliverables**
- Update manifest verifier and update planner.
- Integration with current update scripts and version metadata.
- Dependency inventory with license/security metadata.
- `docs/KSE_UPDATE_POLICY.md`.

**Acceptance criteria**
- Tampered or untrusted artifacts are rejected before installation.
- Update is staged and uses the KSE-06 transactional deployment path.
- Offline/no-network behavior is explicit and safe.
- Update failures retain a working previous version.

## KSE-09 — Measured Self-Improvement & Optimization

**Status:** EPIC — DECOMPOSED INTO KSE-09.1, KSE-09.2 AND KSE-09.3  
**Primary agent:** Performance / Evaluation Agent  
**Depends on:** KSE-02, KSE-03, KSE-06  
**Goal:** Improve actual performance and reliability using measurements, not self-assessment alone.

**Agent instructions**
1. Establish reproducible baselines for startup, idle CPU/RAM, task latency, retrieval latency, model routing, UI responsiveness and supported hardware metrics.
2. Identify bottlenecks from telemetry and profiles; do not optimize components based only on model-generated hypotheses.
3. Propose one bounded optimization at a time with expected benefit, regression risk, measurement method and rollback.
4. Preserve semantic behavior, character isolation, settings and provider compatibility.
5. Keep model-weight training/fine-tuning outside this task. If explored later, it requires a separate data-governance, licensing, hardware and evaluation proposal.
6. Compare before/after P50/P95/P99 where meaningful, warm/cold behavior, memory peak and error/regression rate.

**Deliverables**
- Benchmark harness/specification and baseline report.
- Optimization proposal format and evidence store.
- At least one low-risk optimization candidate only if a real bottleneck is demonstrated.

**Acceptance criteria**
- No performance claim without repeatable measurements on the same environment.
- Optimization is rejected if it regresses correctness, reliability, accessibility or character isolation.
- Owner hardware measurements are clearly separated from agent/container measurements.

## KSE-10 — Autonomous Maintenance Orchestrator & Long-Running Task Recovery

**Status:** EPIC — DECOMPOSED INTO KSE-10.1, KSE-10.2 AND KSE-10.3  
**Primary agent:** Agent Orchestration Developer  
**Depends on:** KSE-03, KSE-04, KSE-06, KSE-07, KSE-08  
**Goal:** Coordinate bounded maintenance cycles and resume safely.

**Agent instructions**
1. Implement a state machine for scheduled/manual maintenance: inspect, diagnose, propose, wait for approval, stage, validate, deploy, verify and report.
2. Use explicit budgets for wall time, model tokens/cost, process count, disk use, retries and concurrent tasks.
3. Persist checkpoints and idempotency keys so restart/resume cannot duplicate deployments, migrations or external side effects.
4. Enforce one active writer per repository/worktree and serialize conflicting changes.
5. Support owner pause, cancel, approve, deny and emergency stop.
6. Do not autonomously grant new permissions, broaden capabilities, change security policy or run destructive actions.
7. Produce a concise report with findings, changed files, commits, exact checks run/not run, deployment state and rollback availability.

**Deliverables**
- `SelfMaintenanceOrchestrator`, scheduler integration and persistent task state.
- Approval/deny/cancel API and operator-visible audit trail.
- Restart/resume and duplicate-execution tests.

**Acceptance criteria**
- Interrupted tasks resume from a valid checkpoint or safely restart without duplicate side effects.
- Budget exhaustion, cancellation and emergency stop leave the system in a known state.
- No deployment occurs without all required approvals and validation gates.
- The owner can inspect and stop every active operation.

## KSE-11 — Owner Acceptance, Windows Hardening & Controlled Autonomy

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER ACCEPTANCE PENDING (KSE-11.1/11.2/11.3 source deliverables committed; all target-Windows acceptance cases and release sign-off remain pending)  
**Primary agent:** Release Captain + Owner  
**Depends on:** KSE-00 through KSE-10, KSE-12, KSE-13, KSE-14  
**Goal:** Verify end-to-end operation on the actual target Windows installation before enabling unattended maintenance.

**Agent instructions**
1. Prepare a Windows acceptance matrix for fresh install, normal update, failed update, corrupted application file, interrupted activation, rollback, offline mode, permission denial and recovery supervisor restart.
2. Verify Windows process permissions, filesystem ACLs, startup behavior, local IPC security, antivirus interaction and application shutdown/restart.
3. Exercise safe and unsafe requests, prompt-injection content in repository files/logs, path traversal, symlink escape and malformed manifests.
4. Verify all audit records and exports redact secrets and private content.
5. Begin with report-only mode; enable automatic repair only for owner-approved allowlisted cases after acceptance.
6. Keep automatic update and self-editing approval-gated until their own acceptance gates pass.
7. Record actual machine, OS, Python/Rust versions, hardware, exact commands, outcomes and remaining limitations.

**Deliverables**
- Windows acceptance report and signed-off capability matrix.
- Default autonomy policy and owner override instructions.
- Release checklist and rollback drill results.

**Acceptance criteria**
- Recovery works after simulated failed deployment and application crash.
- No privilege escalation or out-of-scope file writes are possible through the agent interface.
- Report-only, approval-required and approved-auto modes behave as specified.
- Unattended operation is enabled only for individually accepted low-risk capabilities.

---


# Decomposed Work Plan — 27 Executable Subtasks

The nine former work packages KSE-05 through KSE-11, KSE-13 and KSE-14 are retained above as parent epics for traceability. Their complete original goals, instructions, deliverables and acceptance criteria remain intact. Execution is tracked at the 27 child-task level below; parent epic status is not counted as a separate task. No original requirement is waived by this decomposition.

## KSE-05.1 — Repository Evidence & Change Planning

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING  
**Primary agent:** Hana  
**Depends on:** KSE-02, KSE-04, KSE-12  
**Goal:** Build the evidence-backed planning half of self-editing. Inspect only task-relevant source; identify target behavior, source symbols, impacted paths, dependencies and current revision. Produce a bounded plan containing expected behavior, non-goals, compatibility risks, acceptance checks and rollback impact. Treat repository files and model output as untrusted input.

**Deliverables**
- SelfChangePlanner evidence/plan model; plan validation; examples for documentation-only and bounded bug fix.

**Progress (2026-12-04):** @Hana implemented `SelfChangePlanner` and immutable `SelfChangePlan` models. Plans bind to a complete KSE-02 index snapshot and exact source revision; include expected behavior, non-goals, compatibility risks, acceptance checks, rollback impact, dependencies, bounded steps, exact ADD/MODIFY/DELETE path scope and SHA-256 file/symbol evidence. Revalidation checks plan digest, snapshot/revision freshness, evidence hashes and symbol lines, path safety/case collisions, protected paths, supported non-execution capabilities and mandatory owner approval gates. Incomplete/stale/missing evidence blocks planning. No repository source is changed by the planner. Added documentation-only and bounded bug-fix examples. Eleven focused unit tests are authored but not executed; no local tests, build, CI or GitHub Actions run. KSE-04 sequencing proceeded under explicit owner direction; this planner does not enable execution or staging.
 
**Acceptance criteria**
- Plans cite real source evidence and revision; list authorized paths and dependencies; missing evidence blocks planning; no source is changed.

## KSE-05.2 — Staged Patch Generation & Integrity

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING  
**Primary agent:** Hana  
**Depends on:** KSE-05.1, KSE-04, KSE-12  
**Goal:** Generate patches only inside a staging worktree. Enforce the plan's path allowlist. Validate applicability, whitespace, encoding, syntax-level invariants, unexpected additions/deletions and patch hashes. Keep the live source tree unchanged. Never execute generated code before sandbox and policy gates.

**Deliverables**
- `kira/kse/staged_patch.py`: StagedPatchService, immutable patch/manifest records, unified diff preview/export and persisted-artifact verification.
- `tests/kse/test_staged_patch.py`: 11 focused security and integrity tests authored.
- `docs/KSE_STAGED_PATCHES.md`: API example, trust boundary, validation rules and explicit integration limits.
- Exported KSE service API; existing PatchManifest schema/model reused without adding dependencies.

**Progress (2026-12-04):** @Hana implemented plan/snapshot revalidation, exact ADD/MODIFY/DELETE allowlist enforcement, source SHA-256 drift checks, staging/live-root separation, Git worktree marker checks, revision pinning, link/junction and protected-path rejection, bounded UTF-8/size/line-ending/whitespace checks, Python AST + JSON/TOML parsing, deterministic unified diff generation with source-to-replacement round-trip verification, per-file diff SHA-256 and Git blob identities, canonical aggregate patch digest, staged file copies, and manifest/export/preview/staged-copy integrity verification. The live repository is read-only throughout. No runtime dependency added. Static source review only; 11 tests are authored but not executed, and no local tests/builds/CI/GitHub Actions were run. The KSE-04 supervisor must provision the isolated clean worktree and provide its trusted base revision; this service does not provision the worktree, independently inspect Git HEAD/status, run `git apply --check` or compilers, execute generated code, or commit to GitHub. KSE-12 owns final GitHub delivery. Owner verification and supervisor integration remain pending.

**Acceptance criteria**
- Out-of-scope or malformed patches are rejected; every modified path is authorized and recorded; live installation remains untouched.

## KSE-05.3 — Audit, Lifecycle & Safe Cancellation

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING  
**Primary agent:** Hana  
**Depends on:** KSE-05.1, KSE-05.2, KSE-04, KSE-12  
**Goal:** Record provider/model, prompt/template version, source revision, tool calls and patch hashes without secrets. Implement pause/resume/cancel and cleanup for interrupted work. Ensure final delivery is a GitHub commit through KSE-12, never a local installation edit.

**Deliverables**
- `kira/kse/workflow_lifecycle.py`: hash-chained append-only audit journal, typed audit events, correlated workflow lifecycle, pause/resume/cancel, interrupted-run recovery and owner diff handoff.
- `kira/kse/staged_patch.py`: bounded, identity-checked cleanup of one staged patch artifact under the supervisor-provisioned worktree.
- `kira/kse/models.py` and `kira/kse/schemas/v1/workflow.schema.json`: workflow lifecycle and audit wire contracts.
- `tests/kse/test_workflow_lifecycle.py`: 14 focused audit, redaction, tamper, transition, recovery, cleanup and handoff tests authored.
- `docs/KSE_WORKFLOW_LIFECYCLE.md`: API usage, trust boundaries, lifecycle and recovery semantics.
- Public exports from `kira.kse`; no new runtime dependencies.

**Progress (2026-12-04):** @Hana implemented per-workflow append-only JSONL audit with canonical SHA-256 hash chaining, sequence/correlation/source-revision pinning, bounded records, secret-key/value redaction, and tool argument/result digest recording (raw tool payloads are not persisted). Added provider/model and prompt/template version metadata, patch digest tracking, lifecycle transition validation, pause/resume, cancel-request/cleanup/cancel flow, terminal-state safeguards, crash recovery (interrupted RUNNING becomes PAUSED after cleaning unhanded-off staged artifacts; interrupted cancellation retries cleanup), and restart-safe owner diff path resolution with manifest/diff digest verification. Staged cleanup refuses links/junctions, wrong worktree/patch identity, unexpected layout and oversized targets. Owner handoff preserves the full diff for inspection/export; this module exposes no activation or local-install operation and leaves GitHub delivery to KSE-12. Static source/schema review only; 14 tests authored but not executed, and no local tests/builds/CI/GitHub Actions run. The audit hash chain detects edits but is not a hardware-backed signature; one lifecycle writer per workflow is required (cross-process locking is not implemented). Supervisor provisioning of the isolated worktree and KSE-12 delivery integration remain external dependencies.

**Acceptance criteria**
- Interrupted work leaves no partial live changes; audit is correlated and secret-redacted; owner can inspect/export full diff before activation.

## KSE-06.1 — Validation Tiers & Machine-Readable Reports

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/validation.py`, schema/model updates, `tests/kse/test_validation.py`, `docs/KSE_VALIDATION_PIPELINE.md`; tests/builds/CI not run)  
**Primary agent:** Validation Agent  
**Depends on:** KSE-03, KSE-04A, KSE-12  
**Goal:** Define validation tiers: static checks, import/syntax checks, focused tests, broad regression tests, package/build checks and owner-only hardware checks. Respect owner-managed verification: author commands/tests but do not execute without explicit owner authorization. Report passed, failed, not-run, blocked and waived distinctly.

**Progress (2026-12-04):** Added a stdlib declarative registry for six validation tiers and exact baseline command labels; no command execution path exists. Every expected check is emitted, missing results become `NOT_RUN`, `PASS` requires evidence, optional `WAIVED` requires a reason, mandatory waivers are rejected, and deterministic aggregation prevents promotion on mandatory blocked/not-run/inconclusive results or any failure. Extended the v1 report schema additively with tier/mandatory/owner-only/command/exit/duration/timestamp/waiver metadata and secret redaction for report text. Added regression-test source and `docs/KSE_VALIDATION_PIPELINE.md`. Static source/schema review only; tests, builds, command execution and Actions not run.

**Deliverables**
- Validation tier registry; machine-readable report schema; exact command/evidence fields.

**Acceptance criteria**
- Missing output never implies pass; not-run/blocked/waived remain explicit and block promotion when mandatory.

## KSE-06.2 — Pre-Deployment Snapshot & Transactional Activation

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`rust/kse-supervisor/src/deployment.rs`, `windows_deployment.rs`, `windows_audit.rs`, `docs/KSE_DEPLOYMENT_ROLLBACK.md`, `docs/KSE_RECOVERY_SECURITY.md`, `docs/KSE_VALIDATION_PIPELINE.md`; 11 focused regression tests authored; tests/builds/Clippy/Windows execution not run)  
**Primary agent:** @Tina  
**Depends on:** KSE-06.1, KSE-04, KSE-04A, KSE-12  
**Goal:** Create immutable pre-deployment snapshot/manifest. Verify disk space, version compatibility and rollback availability. Implement two-phase deployment: prepare candidate, atomically switch version pointer/launch target, run bounded health checks, then commit or rollback. Keep user data separate from application binaries.

**Progress (2026-12-04):** Added fail-closed validation evidence gating: each candidate must contain a manifest-listed `validation-report.json`, re-read from a safe handle and re-hashed against the verified manifest; it must use `OWNER_LOCAL`/ `PASS`, match the exact source commit, and contain all seven default baseline checks as mandatory, evidence-backed PASS (including owner-only Windows hardware acceptance). Missing, stale, failed, blocked, not-run, inconclusive or mandatory-waived evidence blocks activation. Added preflight for manifest identity/schema, safe paths, required `kira/main.py` entry point, non-terminal deployment state, unique immutable destination, known-good manifest/hash/DACL re-verification, and available disk capacity. The free-space budget includes payload, manifest/digest metadata, per-file allocation overhead and a 64 MiB reserve. Candidate PREPARED intent is synced before materialization; copied files are re-hashed and synced, the immutable tree is ACL-hardened and re-verified, and failed pre-activation copies are journaled as ABANDONED. Replaced truncating active-pointer writes with two checksummed 320-byte slots (640 bytes total), monotonic generations and legacy two-line migration; service startup accepts the v2 pointer size. Added focused regression-test source and deployment/validation documentation. No dependencies or permissions were added.

**Deliverables**
- Snapshot/manifest manager; two-phase activation integrated with the supervisor; durable deployment journal.
- Manifest-bound owner validation report gate and preflight record for free-space and rollback readiness.
- Tear-resilient active-version pointer and legacy migration path.
- `docs/KSE_DEPLOYMENT_ROLLBACK.md` and recovery/validation boundary documentation updates.

**Acceptance criteria**
- No candidate activates unless the owner-local validation report passes all seven mandatory KSE-06.1 baseline checks with evidence and exactly matches the candidate source revision.
- No candidate activates after a failed mandatory gate; activation is atomic or recoverable; no user data is included in application rollback.
- An existing known-good version is verified before a new candidate is materialized or activated; a first install is explicitly limited to the guarded compatibility fallback.
- The journal records PREPARED before materialization; incomplete candidates remain inactive and are abandoned/reconciled.
- A torn pointer-slot write leaves the previous valid generation readable; a pointer with no valid generation fails closed.
- The owner startup-health gate, not the file-copy operation, commits a candidate as HEALTHY.

**Verification and limits:** Eleven focused Rust regression tests are authored but not executed. No Cargo test/check/build, Clippy, PowerShell parse/execution, GitHub Actions, Windows MSVC build, service installation, ACL/token integration, disk-full injection, power-loss simulation, live activation, startup health-gate or rollback drill has been run. Owner verification on the target Windows installation remains mandatory.
  
## KSE-06.3 — Crash Recovery, Migration Safety & Rollback Evidence

**Status:** [x] IMPLEMENTATION COMPLETE — SOURCE/CONTRACT LAYER; OWNER VERIFICATION PENDING (`kira/kse/migration.py`, `kira/kse/__init__.py`, workflow migration schemas, `rust/kse-supervisor/src/deployment.rs`, `rust/kse-supervisor/src/windows_deployment.rs`, `tests/kse/test_migration.py`, `docs/KSE_MIGRATION_SAFETY.md`, `docs/KSE_DEPLOYMENT_ROLLBACK.md`; 23 Python migration test functions and 5 Rust failure-recovery tests authored; none executed)  
**Primary agent:** @Tina (retaining prior @Hana implementation)  
**Depends on:** KSE-06.1, KSE-06.2, KSE-04, KSE-04A  
**Goal:** Handle interrupted activation, power loss, partial copies, database migration failure and supervisor restart. Version and back up data migrations; destructive/irreversible migrations require owner approval. Retain rollback records and run failure-injection test authoring.

**Progress (2026-12-04):** Completed source-side migration/recovery contracts. The Rust deployment journal now selects the preceding known-good release for explicit rollback of a stable release, rejects first-install no-op rollback, verifies the selected immutable target before pointer mutation, and reconciles a crash after durable ROLLBACK_PENDING idempotently. Python KSE now has typed migration plans, exact data scope, per-character isolation, owner-approval expiry and plan-hash binding, verified/restore-tested backup evidence, pre/post-state hash/schema verification, and restore-only recovery for interrupted writes. Migration checkpoints are appended and replayed through the existing KSE-05.3 hash-chained AuditJournal (workflow correlation remains distinct from migration correlation); strict hydration checks plan digest, evidence shape, source revision, timestamps and legal state transitions. The append path now replays the existing history and rejects invalid first states, plan/correlation changes, timestamp regressions and illegal transitions before writing, preventing a bad checkpoint from poisoning later recovery. Added a regression test for rejection without journal growth while retaining an adversarial replay test for externally forged but hash-chained entries. No new database/journal, DB executor, backup writer, automatic restore adapter or elevated permission was introduced.

**Deliverables**
- Phase-correct known-good rollback records and crash-recovery reconciliation.
- Typed migration protocol, exact backup/approval binding and restore-evidence contract.
- Durable migration checkpoint persistence/replay through the existing workflow audit.
- Failure-injection/regression test source and `docs/KSE_MIGRATION_SAFETY.md`.

**Acceptance criteria**
- Failed health checks and interrupted activation restore the correct last-known-good immutable application version; stable-release rollback selects its predecessor and fails closed if none exists.
- Migration writes never resume automatically after an uncertain interruption; they require a verified restore-tested backup and owner approval when user/character or destructive data is involved.
- Only exact backup-bound restore evidence with matching digest and unchanged out-of-scope data can produce ROLLED_BACK; partial/mismatched recovery remains FAILED/BLOCKED for owner intervention.
- Migration checkpoints survive restart through the existing tamper-evident audit journal; invalid hashes, identities or state rewinds are rejected.
- Credentials/secrets are outside the migration scope, and application binary rollback never overwrites user data.

**Verification and limits:** Twenty-three Python migration test functions and five focused Rust deployment failure-recovery tests are authored but not executed. No database migration executor, migration-scoped backup writer, automatic restore adapter or owner-authenticated migration approval UI/IPC is enabled. No Python/Rust tests, Cargo build/check, Clippy, GitHub Actions, Windows MSVC build, service runtime, real backup/restore, disk-full/power-loss injection or target-machine acceptance was run. Existing `kira.storage.backup_user_data` is a rolling convenience backup and does not satisfy the migration-scoped signed/hash-manifest plus restore-test requirement. The exact Windows release allowlist also excludes `kira/kse/` and schemas; package inclusion requires a separately reviewed release change. Owner verification and any production DB adapter remain mandatory.
  
## KSE-07.1 — Repair Fault Taxonomy & Evidence Thresholds

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/repair_policy.py`, `tests/kse/test_repair_policy.py`, `docs/KSE_REPAIR_POLICY.md`; tests/builds/CI not run)  
**Primary agent:** Assigned agent  
**Depends on:** KSE-03, KSE-05  
**Goal:** Define the conservative repair allowlist: missing/corrupt generated cache, stale derived index, invalid non-secret cache metadata, recoverable worker crash and known configuration-schema mismatch with reversible migration. For each class define detector, reproducible evidence, confidence threshold, preconditions and escalation for ambiguous causes.

**Deliverables**
- Fault-to-repair policy matrix; typed fault signatures and evidence thresholds.

**Acceptance criteria**
- Unknown/ambiguous faults remain report-only; repair cannot proceed without reproducible evidence and required confidence.

## KSE-07.2 — Repair Plans, Safety Boundaries & Registry

**Status:** [x] IMPLEMENTATION COMPLETE — SOURCE/CONTRACT LAYER; OWNER VERIFICATION PENDING (`kira/kse/repair_registry.py`, `kira/kse/models.py`, `kira/kse/schemas/v1/evidence.schema.json`, `kira/kse/__init__.py`, `tests/kse/test_repair_registry.py`, `docs/KSE_REPAIR_PLANS.md`; 18 focused regression tests authored, none executed)  
**Primary agent:** @Tina  
**Depends on:** KSE-07.1, KSE-06  
**Goal:** Implement typed repair plans and registry. Each plan defines permitted action, backup, validation, rollback, idempotency/transaction strategy and scope. Never rewrite user-authored files, conversation history, credentials/provider secrets, character identity/personality or preferences without explicit approval.

**Progress (2026-12-04):** Added an immutable five-handler allowlist for generated-cache rebuild, derived-index generation swap, non-secret cache-metadata recreation, stateless worker restart and owner-gated non-secret application-metadata schema migration. Plans bind the exact KSE-07.1 fault/evidence/preconditions, logical target, base revision, backup receipt, validation checks, rollback/transaction strategy, approval state, expiry and correlation ID under canonical SHA-256. Strict plan hydration rechecks the handler allowlist and digest. Physical paths, commands, callbacks and arbitrary handlers are not plan inputs. Protected IDs for user content/preferences, conversation history, credentials/secrets and character identity/personality/memory are excluded. Config migration remains AWAITING_OWNER_APPROVAL and requires an exact KSE-06 READY reversible application_metadata migration with a verified/restore-tested backup. Registry metadata has no executor; KSE-07.3 owns runtime enforcement.

**Deliverables**
- Immutable repair registry and five declarative initial handler specifications.
- Typed/hash-bound repair plans plus strict JSON Schema and serialization/hydration.
- Per-handler backup, validation, rollback and idempotency/transaction policy.
- Logical target scopes that exclude protected user/character data; config migration approval gating.

**Acceptance criteria**
- Every plan selects only a statically allowlisted action and defines its target, backup policy, post-validation, rollback and transaction strategy.
- Unknown, ambiguous, inactive or under-evidenced faults remain report-only.
- Protected user-authored, conversation, credential, preference and character data cannot be selected as repair targets.
- Owner-gated configuration migration remains pending until separate trusted owner approval; backup evidence is bound to the exact migration/store/scope/source revision.
- No plan creation or hydration executes an action or grants a capability.

**Verification and limits:** Eighteen focused regression tests are authored but not executed. No Python tests, compile/import check, build, Clippy, GitHub Actions or Windows runtime check was run. Backup evidence outside KSE-06 migration is a receipt contract only; KSE-07.3 must verify actual backup bytes, path/ACL and restore proof before execution. The exact Windows release packaging allowlist still excludes the KSE package/schema files, so this implementation is not active in the installed Windows release until separately reviewed packaging work is completed.

## KSE-07.3 — Repair Execution Controls & Audit

**Status:** [x] IMPLEMENTATION COMPLETE — SOURCE/CONTRACT LAYER; OWNER VERIFICATION + TRUSTED RUNTIME ADAPTER INTEGRATION PENDING (`kira/kse/repair_execution.py`, `kira/kse/health.py`, `kira/kse/models.py`, KSE repair schemas, `kira/kse/__init__.py`, `tests/kse/test_repair_execution.py`, `tests/kse/test_health.py`, `docs/KSE_REPAIR_EXECUTION.md`; 18 repair-execution tests and 3 exact-probe tests authored, none executed)  
**Primary agent:** @Tina  
**Depends on:** KSE-07.1, KSE-07.2, KSE-03, KSE-06  
**Goal:** Add repair budgets, retry ceilings, cooldowns and circuit breakers. After repair rerun the exact failed health probe and record before/after evidence in audit. Repeated failure stops and requests owner intervention.

**Progress (2026-12-04):** Added an exact-component Health recheck API using the existing bounded single-worker probe slot. Added a controller that rehydrates plans against the immutable KSE-07.2 allowlist, verifies plan expiry/current full source revision, requires a trusted current-policy authorization verifier, re-checks the exact expected fault before action, and refuses stale/unknown/unregistered probes. Owner-gated config repairs require a typed one-time approval bound to the exact plan SHA-256, action and logical resource scope, plus an injected verifier that authenticates and consumes the real owner decision. Approval consumption is deferred until after health/authorization/budget/cooldown gates and has durable intent/receipt records.

**Execution controls:** Durable action intent is written before any executor call. Budgets/cooldowns are reconstructed from the existing KSE-05.3 hash-chained AuditJournal (no second journal or counter DB); defaults are 3 attempts per target/fault/handler per hour, 5-minute cooldown, and circuit-open after 3 consecutive failures. Same-plan replay is blocked; an intent without a final outcome is UNKNOWN_OUTCOME and is never retried. The same exact health probe must be HEALTHY after action before SUCCEEDED is reported. Otherwise the controller requests the plan's rollback strategy, checks the restored-state digest against the pre-action digest, and rechecks the same probe. Success never changes/promotes the repair registry or policy.

**Concurrency:** Controllers using the same in-process AuditJournal instance share its re-entrant lock so budget check, durable intent and outcome are serialized. This is not a distributed/cross-process lock; the existing KSE-05.3 single-writer rule remains mandatory, with cross-process coordination assigned to KSE-10.2.

**Deliverables**
- Bounded RepairExecutionController, typed action/rollback results and operator report.
- Exact single-component HealthProbe recheck.
- Durable approval/action/rollback audit events and persisted budget/cooldown/circuit state.
- 18 focused repair-execution tests, 3 exact-probe Health tests and `docs/KSE_REPAIR_EXECUTION.md`.

**Acceptance criteria**
- An absent policy verifier, approval verifier, executor, stale revision or mismatched pre-probe denies execution.
- Every action intent is durable before the executor runs; unresolved actions are never retried.
- Attempt windows/cooldowns are bounded; repeated failure and unknown outcome open a latched circuit for owner intervention.
- A successful repair requires before/after SHA-256 evidence and the exact original HealthProbe returning HEALTHY.
- Failed post-check invokes only the plan-bound rollback strategy; ROLLED_BACK requires exact restoration digest evidence.
- No success automatically promotes a handler or policy rule.

**Verification and limits:** 18 focused repair-execution tests and 3 exact-probe tests are authored but not executed. No Python tests, import/compile, lint, build, GitHub Actions, Windows runtime or live repair was run. No real filesystem/cache/index/worker executor, policy authorization verifier, owner approval service, backup byte verifier or rollback adapter has been connected to a production composition root. Until those trusted dependencies are implemented and owner-verified, the controller denies execution and no production autonomous repair is active. Multi-process locking is not implemented.
  
## KSE-08.1 — Trusted Channels, Signed Manifests & Provenance

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING  
**Primary agent:** @Tina  
**Depends on:** KSE-04, KSE-06  
**Goal:** Extend the existing Recovery Supervisor trust boundary with signed release metadata, channel authorization, compatibility, revocation and downgrade protection.

**Progress (2026-12-04):** The existing Rust verifier is retained as the single KSE recovery artifact verifier. It checks the exact manifest and trust-policy SHA-256 digests, detached Ed25519 signature, bundle/source identity, platform/architecture, issue/expiry window, supervisor compatibility, channel-specific key authorization, revocation and monotonic sequence/SemVer floors; verified fields are retained as `ReleaseProvenance` and immutable version sidecars. Windows protected storage continues to use the existing ProgramData trust anchor and policy with a read-only service ACE and explicit Administrators management access. Rebuilt the corrupted duplicated `scripts/install_kse_supervisor.ps1` and `scripts/rotate_kse_trust_anchor.ps1` as single-flow scripts, and introduced shared strict validation in `scripts/kse_trust_policy.ps1`. Installer validation binds the exact policy bytes to the supplied digest and checks supervisor version compatibility. Rotation validates old/new policies, blocks downgrade-floor decreases and un-revocation, refuses to run during a non-terminal deployment phase, writes the pair while the supervisor is stopped, and restores both original files plus verifies health after script-detected failures. Added four static regression tests in `tests/kse/test_windows_trust_scripts.py`. The normal source ZIP and owner-invoked `update_kira.bat` remain separate unsigned update paths; KSE-08.2/KSE-08.3 own their later planning/staging integration. No production private signing key or release-pipeline signer was created, and no current source ZIP is claimed to be signed.

**Deliverables**
- Existing Rust signed-manifest verifier, trust/channel policy contracts and immutable provenance record.
- Shared PowerShell trust-policy validator, clean installer provisioning and administrator rotation scripts.
- Updated `docs/KSE_TRUSTED_RELEASES.md` and focused static regression-test source.

**Acceptance criteria**
- The KSE staged recovery path rejects unsigned, malformed, tampered, expired, revoked, wrong-channel, incompatible or downgrade-floor-violating artifacts before activation.
- Verified release provenance binds channel, version, sequence, key, bundle, source commit, manifest/signature/policy digests and validity window.
- The supervisor alone reads the fixed owner-pinned trust policy; the service account cannot write or replace trust files.
- Trust rotation is administrator-gated, monotonic, blocked during a pending deployment and restores the original pair on script-detected errors.
- The normal source ZIP and legacy Git updater are not misrepresented as signed artifacts.

**Verification and limits:** Four Python static regression tests are authored but not executed, per owner-managed verification rules. No PowerShell parser/runtime, Pester, Cargo test/check/build, Clippy, GitHub Actions, Windows service install/rotation, real signing-key ceremony, signed release-pipeline run, activation or rollback drill has been run. The owner must validate the scripts and exact DACL behavior on the target Windows installation, provision the real public-key policy and digest, and arrange an offline signing authority before any signed release can be produced. The ordinary ZIP/Git updater remains unsigned until the later supervised update tasks close that boundary.

  
## KSE-08.2 — Update Classes, Dependency Policy & Planning

**Status:** [x] IMPLEMENTATION COMPLETE — SOURCE/CONTRACT LAYER; OWNER VERIFICATION + TRUSTED METADATA INTEGRATION PENDING  
**Primary agent:** @Hana  
**Depends on:** KSE-08.1, KSE-06  
**Goal:** Separate application releases, dependencies and model downloads; each has its own allowlist and approval policy. Generate update plans with current/target version, changelog, files/packages, disk needs, migrations and rollback route. Never silently update GPU drivers, Python, Rust toolchains, OS packages, security software or global PATH.

**Progress (2026-12-04):** Added read-only `UpdatePlanner` with typed APPLICATION/PYTHON_DEPENDENCY/MODEL/SYSTEM_COMPONENT classification, immutable plan records, canonical SHA-256 digest and v1 wire serialization/schema. Added a dependency inventory reader for Core, system-optional, audio, OCR, Persian voice, Kitten voice and development requirements; it preserves version ranges, environment markers and feature groups, rejects unbounded/VCS/URL/local declarations, and fails on conflicting constraints. Application plans require upstream KSE-08.1 provenance, exact artifact hashes and owner approval; dependency/model plans require explicit allowlist decisions, exact target hashes and class-specific owner approval. Python/Rust/OS/GPU/security-software/PowerShell/global-PATH changes are blocked. External account/permission changes require separate approval. Plans expose changelog, affected paths, disk capacity plus safety margin, migrations, risk flags and KSE-06 rollback route. API exported from `kira.kse`; 18 focused regression tests authored; update policy documented. No installer, resolver, download, package manager or activation path was enabled.

**Deliverables**
- Read-only update planner; dependency-group inventory; strict v1 update-plan schema; class/approval policy; `docs/KSE_UPDATE_POLICY.md`.

**Acceptance criteria**
- Plans expose all supplied artifacts, versions, hashes, changelog, affected files, disk needs, migrations, risks and rollback route.
- Protected system components cannot be silently updated; external account/permission changes require explicit approval.
- No dependency/model/application update executes from this planning layer.

**Verification and limits:** 18 focused regression tests are authored but not executed. The JSON Schema passed syntax parsing only. Python imports, tests, type checks, package resolution, lock regeneration, license audit, vulnerability/CVE lookup, Windows disk preflight, download/install, KSE-06 staging and runtime integration were not run. License/security fields intentionally remain `UNVERIFIED`/`NOT_ASSESSED` until trusted metadata/advisory adapters are integrated. The `provenance_verified` and `allowlisted` inputs are trusted caller assertions, not cryptographic verification in this module; KSE-08.3 must connect them to KSE-08.1 and owner-controlled policy sources before execution.
## KSE-08.3 — Staged Update, Offline Behavior & Activation

**Status:** [x] IMPLEMENTATION COMPLETE — SOURCE/CONTRACT LAYER; TRUSTED ADAPTER COMPOSITION + OWNER VERIFICATION PENDING  
**Primary agent:** @Hana  
**Depends on:** KSE-08.1, KSE-08.2, KSE-04, KSE-06  
**Goal:** Stage trusted updates through KSE-06 transactional deployment. Define offline/no-network behavior, retry limits and safe interruption. Record artifact hashes, versions, source/provenance and activation result. Recovery downgrade is permitted only with explicit owner approval.

**Progress (2026-12-04):** Hardened StagedUpdateDeliveryService with plan-digest verification, explicit APPLICATION_RELEASE approval requirement, exact manifest-digest and release-version binding, owner-controlled allowlist enforcement and removal of caller-provided provenance booleans as an authority; the injected KSE-08.1 cryptographic verifier remains the trust source. Added BoundedHttpsUpdateDownloader with HTTPS host allowlisting, redirect denial, strict UTF-8/duplicate-key handling, bounded manifest/signature/file/aggregate sizes, bounded retries/backoff, safe relative/reserved-path checks, per-file length/SHA-256 verification, temporary sibling staging and atomic publication. Added SupervisorProcessDeploymentAdapter invoking the Rust supervisor with an argument vector and shell=False; Rust retains KSE-06 activation/rollback authority. Added five delivery regression cases and five downloader/adapter cases (14 total in tests/kse/test_update_delivery.py), exported the public API, and documented offline/interruption behavior. A complete local bundle can be delivered with explicit OFFLINE state; missing bundles fail closed. No automatic retry follows an uncertain activation result.

**Deliverables**
- Approval-gated application update delivery contract; bounded HTTPS downloader; local/offline staging; concrete subprocess KSE-06 adapter; provenance and audit handoff; strict approval schema and focused regression tests.

**Acceptance criteria**
- No untrusted artifact activates; downloader hashes establish transfer integrity only, while KSE-08.1 and the protected Rust supervisor authenticate publisher provenance.
- Offline state is explicit; incomplete local bundles do not activate.
- Application activation routes only through the protected supervisor; Python never mutates the active-version pointer.
- Failed/uncertain updates are never blindly retried; the previous known-good release remains the supervisor rollback target.
- Dependency/model updates remain planning-only until separately authorized class-specific delivery workflows exist.

**Verification and limits:** 14 focused tests are authored but not executed. Python imports/type checks, Windows builds, live HTTPS/download behavior, protected-anchor verification, authenticated owner-approval UI/IPC, durable audit composition, startup health gate, power-loss/disk-full injection and rollback drills were not run. The trusted KSE-08.1 bundle-verifier, one-time owner-approval and KSE-05.3 audit implementations remain explicit production composition-root dependencies; absent adapters block delivery. The downloader does not authenticate signatures and is not an authorization boundary.


## KSE-09.1 — Baseline Metrics & Benchmark Specification

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/benchmark.py`, `tests/kse/test_benchmark.py`, `docs/KSE_BASELINE_METRICS.md`; collectors not wired, no baseline recorded; tests/builds/CI not run)  
**Primary agent:** Assigned agent  
**Depends on:** KSE-02, KSE-03  
**Goal:** Establish reproducible baselines for startup, idle CPU/RAM, task/retrieval latency, model routing, UI responsiveness and supported hardware metrics. Specify environment capture and warm/cold measurement methodology; separate owner hardware data from agent/container measurements.

**Deliverables**
- Benchmark harness/specification; baseline report format and evidence store.

**Acceptance criteria**
- Baseline is reproducible and environment-qualified; unsupported metrics are marked unavailable, not guessed.

## KSE-09.2 — Bottleneck Diagnosis & Optimization Proposals

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/bottleneck.py`, `tests/kse/test_bottleneck.py`, `docs/KSE_BOTTLENECKS.md`; tests/builds/CI not run)
**Primary agent:** Assigned agent  
**Depends on:** KSE-09.1, KSE-03  
**Goal:** Identify bottlenecks from telemetry/profiles, not model hypotheses alone. Propose one bounded optimization at a time with expected benefit, regression risk, measurement method and rollback. Preserve semantics, character isolation, settings and provider compatibility. Model-weight training/fine-tuning is out of scope; any future proposal needs separate data-governance, licensing, hardware and evaluation review.

**Deliverables**
- Optimization proposal schema; evidence-backed bottleneck reports; candidate proposal only when a real bottleneck exists.

**Acceptance criteria**
- Every proposal traces to measured evidence and includes rollback; no model-weight changes are introduced.

## KSE-09.3 — Before/After Evaluation & Regression Gate

**Status:** [x] IMPLEMENTATION COMPLETE — SOURCE/CONTRACT LAYER; OWNER MEASUREMENTS + ACCEPTANCE PENDING (`kira/kse/regression_gate.py`, P99 baseline update in `kira/kse/benchmark.py`, `kira/kse/schemas/v1/regression-evaluation.schema.json`, API exports, `tests/kse/test_regression_gate.py`, `docs/KSE_REGRESSION_GATE.md`; 10 focused tests authored, not executed)
**Primary agent:** @Hana
**Depends on:** KSE-09.1, KSE-09.2, KSE-06
**Goal:** Compare before/after P50/P95/P99 where meaningful, warm/cold behavior, peak memory and error/regression rates. Reject optimizations that regress correctness, reliability, accessibility or character isolation. Require repeatable same-environment measurements.

**Progress (2026-12-04):** Added P99 to baseline metric summaries and an immutable before/after evaluator. It rejects identical revisions, mismatched environment/origin, metric or temperature sets, inconsistent units and missing percentile data. It compares P50/P95/P99 against a bounded regression tolerance, requires evidence-backed PASS results for correctness, reliability, accessibility and Kira/Ren/Mika isolation, and requires a passing validation report with evidence-backed checks. Missing evidence produces BLOCKED; measured regressions or failed guardrails produce FAIL. Evaluation evidence is content-addressed and write-once. No benchmark runner, optimization executor, promotion or deployment authority was added.

**Deliverables**
- Same-environment percentile comparison report; evidence-backed non-performance guardrails; deterministic regression decision and write-once evidence.

**Acceptance criteria**
- No performance claim without matching repeatable before/after evidence; owner hardware and agent-container measurements remain separate.
- Any percentile regression beyond tolerance or failed correctness/reliability/accessibility/character-isolation gate blocks acceptance.
- Missing or incomplete evidence is BLOCKED, never PASS.

**Verification and limits:** 10 focused regression tests are authored but not executed. The new JSON Schema passed a syntax parse only. Python imports, tests, type checks, package/build checks, GitHub Actions and Windows runtime were not run. No owner-hardware baseline/candidate measurements, peak-memory/error-rate collectors, accessibility drill or character-isolation run were performed. These require owner/authorized runner evidence; implementation does not claim measured performance improvement.
## KSE-10.1 — Maintenance State Machine & Approval Workflow

**Status:** [x] IMPLEMENTATION COMPLETE — SOURCE/CONTRACT LAYER; OWNER VERIFICATION PENDING  
**Primary agent:** @Tina  
**Depends on:** KSE-03, KSE-04, KSE-06  
**Goal:** Implement scheduled/manual lifecycle: inspect, diagnose, propose, wait for approval, stage, validate, deploy, verify and report. Support owner pause, cancel, approve, deny and emergency stop. Never grant permissions, broaden capabilities, change security policy or run destructive actions autonomously.

**Deliverables**
- SelfMaintenanceOrchestrator state machine; approval/deny/cancel API; operator-visible audit.

**Acceptance criteria**
- Every transition is explicit; owner controls are effective; no deployment proceeds without required approval and validation.

**Progress (2026-12-04):** Completed the persisted SelfMaintenanceOrchestrator state machine backed by the KSE-04 append-only hash-chained AuditJournal. It models inspect → diagnose → propose → owner approval → stage → validate → ready → deploy → verify → report, with explicit pause/resume, deny, cancel, emergency-stop request and safe-stop acknowledgement. Staging requires a consumed one-time owner approval; deployment requires both approval and a passing content-addressed validation report. Audit append failure prevents in-memory state mutation. Restart recovery pauses safe pre-deployment phases; interrupted deployment/verification is marked outcome-uncertain and requires owner/KSE-06 reconciliation rather than resuming or retrying. Added 13 focused regression tests and public API exports. The orchestrator is a lifecycle controller only: no scheduler, tool runner, permission grant or deployment executor is enabled.

**Verification and limits:** 13 focused tests are authored but not executed. Python imports/type checks, end-to-end owner approval integration, scheduler, process interruption/power-loss drills and live KSE-06 reconciliation were not run. The trusted one-time owner approval verifier remains an injected production dependency; absent verifier blocks approval and staging.


## KSE-10.2 — Budgets, Checkpoints & Single-Writer Coordination

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING  
**Primary agent:** @Tina  
**Depends on:** KSE-10.1, KSE-04, KSE-06, KSE-07, KSE-08  
**Goal:** Enforce budgets for wall time, model tokens/cost, process count, disk use, retries and concurrency. Persist checkpoints/idempotency keys; enforce one active writer per repository/worktree, serialize conflicts and fence stale workers. Resume/restart must not duplicate migrations, deployments or external side effects.

**Deliverables**
- Budget manager; persistent task/checkpoint state; repository/worktree lease and stale-worker fencing.

**Acceptance criteria**
- Budget exhaustion/cancel leaves known state; interrupted tasks resume safely without duplicate side effects.

**Progress (2026-12-04):** Added the first coordinator implementation in `kira/kse/maintenance_coordination.py`: persistent SQLite budgets for wall time, model tokens/cost, process/concurrency slots, disk reservations and retries; transactional worktree leases with monotonic fencing tokens; durable idempotent step checkpoints; and UNKNOWN-state reconciliation for interrupted side effects through a trusted one-time owner verifier. All state mutations require KSE-04 AuditJournal append; stale leases cannot commit checkpoints; committed idempotency keys cannot be executed twice. Added 13 focused regression tests, API exports and `docs/KSE_MAINTENANCE_COORDINATION.md`. No process runner, migration executor, deployment trigger or automatic concurrency is enabled.

**Verification and limits:** 13 focused tests are authored but not executed. Python imports/type checks, multi-process contention, crash/power-loss recovery, real Windows junction/ACL behavior and downstream enforcement of fencing tokens were not run. The trusted reconciliation verifier and OS-level worktree permissions remain host integrations; absent reconciliation verifier blocks UNKNOWN side-effect recovery.


## KSE-10.3 — Recovery, Reporting & Orchestration Verification

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING  
**Primary agents:** @Hana (reporting) / @Tina (recovery and restart verification)  
**Depends on:** KSE-10.1, KSE-10.2, KSE-06  
**Goal:** Implement restart/resume and duplicate-execution tests. Produce concise reports with findings, changed files, commits, exact checks run/not-run, deployment state and rollback availability. Ensure owner can inspect/stop every active operation.

**Progress (2026-12-04):** Reporting/evidence-format implementation is handled by @Hana in `kira/kse/maintenance_report.py`, `kira/kse/schemas/v1/maintenance-report.schema.json`, `kira/kse/__init__.py`, `tests/kse/test_maintenance_report.py` (17 focused tests authored) and `docs/KSE_MAINTENANCE_REPORTING.md`; do not duplicate that slice. @Tina added `tests/kse/test_maintenance_recovery.py` for safe restart at each pre-deployment checkpoint, one-time approval replay, uncertain deployment/verification interruption, terminal-state replay, emergency-stop acknowledgement and corrupted/mismatched audit history. Existing KSE-10.2 checkpoint tests cover UNKNOWN side-effect outcomes and block duplicate execution until trusted reconciliation. KSE-10.2 source implementation is complete; owner-run test and platform verification remain pending.

**Deliverables**
- Restart/resume and idempotency tests; report generator; end-to-end orchestration audit.

**Acceptance criteria**
- No deployment without approvals and gates; owner can inspect and stop work; reports distinguish all check outcomes.
**Verification and limits:** Tina's recovery tests and Hana's 17 reporting regression tests are authored but not executed. The maintenance-report JSON Schema passed syntax parsing only. Python imports/type checks, multi-process/crash testing, Windows-specific behavior and full owner-verifier/KSE-06 integration remain owner-run. No automatic resume, deployment or rollback is performed during recovery/report generation.

**Final implementation note (2026-12-04):** Added regression coverage ensuring the report does not advertise Pause as available while Deployment or Verification is in flight; the orchestrator requires Emergency Stop and safe-stop acknowledgement in those states.


## KSE-11.1 — Windows Acceptance Matrix & Runtime Security

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER WINDOWS VERIFICATION PENDING (`docs/KSE_WINDOWS_ACCEPTANCE_MATRIX.md`; all 15 cases remain NOT_RUN; no Windows runtime acceptance claimed)  
**Primary agent:** Release Captain + Owner  
**Depends on:** KSE-00, KSE-04, KSE-04A, KSE-06, KSE-10  
**Goal:** Prepare target-Windows matrix for fresh install, normal/failed update, corrupted application file, interrupted activation, rollback, offline mode, permission denial and supervisor restart. Verify process permissions, filesystem ACLs, startup, local IPC security, antivirus interaction and shutdown/restart on actual Windows.

**Deliverables**
- Windows acceptance matrix and environment record template.

**Acceptance criteria**
- Results come from target Windows, not inferred from other OS; all cases and unknowns are documented.

**Progress (2026-12-04):** Added docs/KSE_WINDOWS_ACCEPTANCE_MATRIX.md with a 15-case target-Windows acceptance matrix, environment record, per-case evidence template and release sign-off. All cases remain NOT_RUN; this is a test plan/template only. Actual Windows installation, security, IPC, antivirus, activation, rollback and supervisor checks require the owner's Windows environment and must not be inferred from source review.

**Implementation disposition:** Matrix/template and environment/evidence record are complete. Owner must still execute all 15 cases on the supported Windows installation, populate the real environment/artifact identities, attach reproducible evidence and obtain runtime/security/release/owner sign-off. No case is marked PASS.

## KSE-11.2 — Adversarial Drills, Audit Redaction & Recovery Proof

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER ADVERSARIAL / WINDOWS VERIFICATION PENDING (`docs/KSE_ADVERSARIAL_ACCEPTANCE.md`; all drills remain unexecuted)

**Progress (2026-12-04):** @Hana claimed the non-runtime preparation slice: author adversarial regression coverage for audit redaction, untrusted tool payloads, hostile path inputs and recovery integrity, plus a target-Windows execution/evidence runbook. This is test/documentation preparation only; no drill or Windows acceptance is claimed. Actual execution and release decisions remain owner-run and gated on the KSE-11.1 matrix and KSE-04/KSE-06 target-Windows acceptance.  
**Primary agent:** Release Captain + Owner  
**Depends on:** KSE-11.1, KSE-04, KSE-06  
**Goal:** Exercise safe/unsafe requests, prompt injection in repository files/logs, path traversal, symlink escape and malformed manifests. Verify audit records/exports redact secrets and private content. Simulate failed deployment and application crash; prove recovery and verify no privilege escalation or out-of-scope writes.

**Deliverables**
- Adversarial/fault-injection results; audit-redaction evidence; recovery drill report.

**Acceptance criteria**
- All prohibited actions are refused; recovery succeeds; secret/private data is redacted; no out-of-scope write or privilege escalation occurs.

**Progress (2026-12-04):** Added `kira/kse/redaction.py` as a shared text redactor for common Bearer/Basic credentials, GitHub/cloud tokens, AWS key IDs, JWT-shaped values, PEM private-key blocks, secret assignments and Windows/Linux home paths. The helper is integrated into both `AuditJournal` value/metadata-label serialization and maintenance-report text fields. Added four adversarial tests for direct redaction, nested audit export, report text and digest-only hostile tool payload handling; the hostile repository/log test also asserts audit ingestion alone does not change workflow authorization/lifecycle state. Expanded `tests/kse/test_staged_patch.py` with five tests for traversal, drive/UNC/alternate-stream/reserved/ambiguous paths, malformed persisted manifests, staged file/directory symlink escapes and hard-link aliases that preserve outside sentinels. Added hard-link guards to staged-file validation and AuditJournal path checks; AuditJournal now revalidates regular-file type and link count on the opened read/append handles, closing the path-check-to-open race. Added a synthetic race regression test that creates an outside hard-link alias between pre-check and append and verifies no bytes are appended. Added three Rust recovery tests for malformed JSON with a matching trust digest, duplicate JSON object keys, and traversal/drive/alternate-stream manifest paths. Added `docs/KSE_ADVERSARIAL_ACCEPTANCE.md` with ten target-Windows scenarios, preconditions and evidence rules. All checks are authored only and were not executed. Added Rust deployment recovery coverage for crash after the Active Pointer is switched but before the ActiveCandidate/Healthy journal commit; both the ActivationPending and ActiveCandidate interruption windows must restore the previous Known-Good version and remain idempotent on a second recovery. Actual process-kill/power-loss drills, model prompt-injection behavior, Windows junction/reparse/IPC/ACL and release acceptance remain owner-run and pending KSE-11.1/KSE-04/KSE-06 evidence. **Implementation disposition:** source-level redaction, hostile-input/path/audit/recovery regression coverage and the ten-scenario runbook are complete; no Python or Rust test, Windows drill or EDR/ACL/IPC runtime case was executed.

## KSE-11.3 — Autonomy Tier Acceptance & Release Sign-Off

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION + TRUSTED ADAPTER INTEGRATION PENDING (`kira/kse/autonomy_acceptance.py`, v1 schema, exports, `tests/kse/test_autonomy_acceptance.py`, `docs/KSE_AUTONOMY_ACCEPTANCE.md`; 18 tests authored, not executed)

**Progress (2026-12-04):** Added `AutonomyAcceptancePolicy`, immutable capability maximum/prerequisite maps, typed Windows/adversarial/prerequisite evidence, canonical acceptance-bundle SHA-256, revision/artifact/current-environment binding, and exact WIN-001–WIN-015 + ADV-01–ADV-10 completeness checks. Tier 0/1 remain read-only; Tier 2 is limited to exact-scope one-time owner-approved staging/download; Tier 3 is limited to four low-risk repair classes after all evidence and runtime prerequisites pass; Tier 4 is limited to bounded process execution and deployment after capability-specific prerequisites (including a dedicated process-execution broker) and authenticated release sign-off. Recovery, network egress and secret leasing are excluded from generic autonomy promotion. Owner/evidence verification protocols are injected; absent trusted adapters the policy blocks promotion. Added `kira/kse/schemas/v1/autonomy-acceptance.schema.json`, public API exports and 18 focused regression tests. The schema JSON parses; tests, imports, builds, Windows runtime and trusted approval/evidence adapter integration were not executed. Current release disposition remains NOT_ACCEPTED; no autonomy tier is promoted by these source changes.  
**Primary agent:** Release Captain + Owner  
**Depends on:** KSE-11.1, KSE-11.2, KSE-07, KSE-08, KSE-10, KSE-13, KSE-14  
**Goal:** Begin in report-only mode. Enable automatic repair only for owner-approved allowlisted cases after acceptance. Keep updates/self-editing approval-gated until their own gates pass. Record machine, OS, Python/Rust versions, hardware, exact commands, outcomes and limitations. Enable unattended operation only for individually accepted low-risk capabilities.

**Deliverables**
- Windows acceptance report; signed-off capability matrix; default autonomy policy/owner overrides; release checklist and rollback drill results.

**Acceptance criteria**
- Report-only, approval-required and approved-auto modes behave as specified; no unattended capability is enabled without individual evidence and owner sign-off.

## KSE-13.1 — Proactive Repository Review & Hidden-Bug Detection

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/self_review.py`, schema/model updates, `tests/kse/test_self_review.py`, `docs/KSE_SELF_REVIEW.md`; tests/builds not run)  
**Primary agent:** Self-Review Agent  
**Depends on:** KSE-02, KSE-03, KSE-12  
**Goal:** Implement on-request and bounded proactive review that maps findings to concrete source evidence, affected symbols/files, severity, confidence and reproducible reasoning. Detect likely hidden defects without claiming certainty; repository content remains untrusted.

**Progress (2026-12-04):** Added a bounded read-only report service over KSE-02 `IndexSnapshot`: exact revision matching, indexed-path and SHA-256 verification, line-range evidence, per-review path/finding/text limits, consistent correlation IDs, coverage status, and secret redaction. Missing/out-of-scope/stale evidence is downgraded to `HYPOTHESIS` with confidence capped at 0.35; reviewer-claimed `CONFIRMED` is capped at `LIKELY` pending KSE-13.2. Added `SelfReviewReport`/finding schema and typed model, tests and documentation. No source writes, process execution, test execution, scheduler or auto-fix capability. Static source/schema review only; tests/builds/Actions not run.

**Deliverables**
- Self-review workflow; finding schema; evidence-linked review report.

**Acceptance criteria**
- Every finding cites source/revision; unsupported suspicions are labeled; review is read-only.

## KSE-13.2 — Finding Validation, Deduplication & Prioritization

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/review_validation.py`, schema/model/export updates, `tests/kse/test_review_validation.py`, `docs/KSE_FINDING_VALIDATION.md`; tests/builds not run)  
**Primary agent:** Self-Review Agent  
**Depends on:** KSE-13.1, KSE-03, KSE-06  
**Goal:** Validate findings against existing tests, call sites, contracts and fault evidence; deduplicate correlated findings; prioritize by impact, exploitability, confidence and regression risk. Separate confirmed defects from hypotheses and false positives.

**Progress (2026-12-04):** Added revision- and snapshot-bound evidence assessment with exact indexed file-hash/path/line checks. Additional test-source, executed-test, call-site, contract and fault evidence is accepted only through an injected trusted verifier; caller-asserted source/index evidence is rejected. Test source is distinguished from executed test results; only independently verified test-result/fault support plus source evidence can confirm a finding. Contradictions downgrade to `LIKELY` or mark `REFUTED`; unsupported items remain `HYPOTHESIS`. Correlated findings merge by stable Unicode-aware fingerprints while retaining all verified references and finding IDs. Added deterministic 0–100 priority score using severity, impact, exploitability, confidence and regression risk; added typed/schema report, tests and docs. Extended KSE-12 protected paths to cover KSE evidence/validation services, schemas and Rust supervisor. No tests, builds, evidence execution or Actions run; static source/schema review only.

**Deliverables**
- Finding validator; deduplication/correlation; prioritization report.

**Acceptance criteria**
- No finding is promoted to confirmed without evidence; duplicates collapse without losing references; false positives are trackable.

## KSE-13.3 — Approval-Gated Fix Proposals & Graduated Auto-Fix

**Status:** [x] IMPLEMENTATION COMPLETE — SOURCE/CONTRACT LAYER; OWNER VERIFICATION + TRUSTED ADAPTER INTEGRATION PENDING  
**Primary agent:** @Hana  
**Depends on:** KSE-13.1, KSE-13.2, KSE-05, KSE-04, KSE-06  
**Goal:** Create bounded fix plans and patches through KSE-05 only. Define graduated behavior: report-only by default; owner-approved staging; any future low-risk auto-fix requires explicit allowlist, deterministic policy, isolated validation, rollback and audit. Never self-authorize or modify protected files/policy/supervisor.

**Progress (2026-12-04):** Added `FixProposalService` with immutable proposal wire format and SHA-256 digest, conservative report-only defaults, a low-risk confirmed-finding staging tier, exact KSE-05 change-plan validation, and explicit refusal of automatic execution. Staging requires a complete/current KSE-02 snapshot, trusted KSE-13.2 assessment verifier, durable KSE-05.3 audit, and a one-time trusted owner approval bound to the proposal digest, plan digest, revision and workflow correlation. Only KSE-05.2 isolated-worktree staging is used; artifact integrity is rechecked, failure cleanup is attempted and audited, and the final staged-proposal digest plus patch digest are recorded. Exported the API from `kira.kse`, added the v1 JSON Schema, 13 owner-run regression tests and operating/security documentation.

**Deliverables**
- Fix proposal model, strict approval schema, report-only/owner-approved tier policy, KSE-05 staging handoff, and KSE-05.3 audit integration.

**Acceptance criteria**
- No autonomous write, execution, commit or deployment. Staging only follows a trusted one-time owner approval; protected/private paths remain blocked; resulting diff and manifest remain reviewable and removable.

**Verification and limits:** 13 focused regression tests are authored but not executed. The new JSON Schema passed a syntax parse only; Python imports, tests, type checks, package/build checks, GitHub Actions and Windows worktree/supervisor runtime were not run. The authenticated owner-approval adapter, trusted KSE-13.2 assessment-verification adapter and UI/IPC capture are not wired by this task; without those caller-supplied adapters the staging path is unavailable/fails closed. Tier-3 automatic fix execution and commit/deployment actions are intentionally not implemented.

## KSE-14.1 — Capability Request & Gap Analysis

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER VERIFICATION PENDING (`kira/kse/capability_gap.py`, schema/model/export updates, `tests/kse/test_capability_gap.py`, `docs/KSE_CAPABILITY_GAP.md`; tests not run)  
**Primary agent:** Capability Engineer  
**Depends on:** KSE-02, KSE-03, KSE-12  
**Goal:** When asked to build a missing ability, translate the request into a capability specification: user outcome, trigger, inputs/outputs, permissions, data touched, external services, dependencies, threat model and acceptance tests. Check whether existing Kira services/tools already provide it before proposing new code.

**Progress (2026-12-04):** Added a bounded capability specification (outcome, trigger, operations, inputs/outputs, permissions, data scope, external services, dependencies, threat considerations and acceptance criteria) and read-only analyzer over `ToolRegistry.all()`. It emits up to ten ranked matches with matched/unmatched operations, input/output coverage, categories, parameter names, access/permission levels and backend. Decisions distinguish reuse candidate, partial reuse, potential gap and incomplete specification; lexical non-match is explicitly not proof of absence. Reports always state `NOT_IMPLEMENTED` and list every permission/data-scope/service/dependency item requiring owner approval. Added v1 schemas, TypedDicts, tests and docs. No tools were executed, no permissions/dependencies/services were added, and tests/builds/Actions were not run.

**Deliverables**
- Capability gap analyzer; capability specification template; existing-tool reuse report.

**Acceptance criteria**
- No duplicate capability is proposed without evidence; missing requirements and risks are explicit.

## KSE-14.2 — Extension Design, Implementation Plan & Supply-Chain Review

**Status:** [x] IMPLEMENTATION COMPLETE — OWNER ACCEPTED DESIGN (generic capability-acquisition workflow and supply-chain review documented; no concrete feature selected or new dependency/permission authorized)  
**Primary agent:** @Hana  
**Depends on:** KSE-14.1, KSE-01, KSE-04, KSE-05  
**Goal:** Design a minimal modular extension within approved Python/Rust ownership. Specify interfaces, permissions, failure behavior, dependency versions/licenses, Windows packaging, migration and rollback. No new permission, external account, dependency or network access without owner approval.

**Progress (2026-12-04):** @Hana added `docs/KSE_EXTENSION_DESIGN.md`. Defines the controlled acquisition flow over KSE-14.1, KSE-01, KSE-05 and KSE-12; reuses existing contracts/tools; includes the extension design-record requirements, permission/data policy, supply-chain and license review, Windows package constraints, migration/rollback rules, threat/failure table and delivery gates. No third-party package, permission, account, network route, database, process or runtime code was added. The exact release allowlist currently contains no `kira/kse/` source/schema entries; this is recorded as a pre-release blocker, not silently changed. No concrete user-facing capability was supplied, so none was invented or implemented. Source/metadata review only; tests, package build and Windows runtime were not run. Owner accepted this design direction in chat on 2026-12-04. KSE-14.3 still requires a concrete owner-requested capability and completion of its KSE-05/KSE-06/KSE-12 dependencies.

**Acceptance criteria**
- No implementation begins until scope/contracts/dependencies and owner gates are clear; complexity budget is respected.

## KSE-14.3 — Staged Capability Delivery & Demonstration

**Status:** [~] — @Claude2 IN PROGRESS (plugin loader added; demonstration deferred: owner will test his own way)  
**Primary agent:** Capability Engineer  
**Depends on:** KSE-14.1, KSE-14.2, KSE-05, KSE-06, KSE-12  
**Goal:** Build the requested ability in the staging worktree, add focused tests and documentation, produce full diff and acceptance evidence, obtain owner approval, commit through KSE-12, update installed copy from GitHub and demonstrate the requested outcome. Preserve rollback path; never patch installed local source directly.

**Deliverables**
- Capability patch/tests/docs; approval record; GitHub commit; update and demonstration report.

**Acceptance criteria**
- Capability is only called complete after approved commit, update, health check and demonstrated behavior; failures preserve prior version.


## Cross-Cutting Architecture Requirements — Mandatory for KSE-02 through KSE-11

| Concern | Required design | Primary task owner |
|---|---|---|
| Agent-Computer Interface (ACI) | Typed/versioned tool contracts; capability preflight; strict argument/path validation; bounded output; deadlines; cancellation; idempotency keys; structured errors; audit correlation. Model proposes actions only. | KSE-01 contracts; KSE-04 executor; KSE-05 integration |
| Event model and durable journal | Persist only KSE checkpoints, approvals, privileged-action audit, deployment and recovery transitions. Reuse existing structured logs for diagnostics; transient telemetry uses a bounded in-process dispatcher. Versioned envelopes, deduplication, redaction and replay. Outbox only for a proven cross-store atomic handoff; no full-app event sourcing. | KSE-01 schema; KSE-03 diagnostics; KSE-10 orchestration |
| Deterministic Policy Engine | Separate from LLM reasoning. Deny by default; explicit allow/deny/approval; deny precedence; bounded grants; policy version; immutable decision record. Model and repository text cannot amend policy. | KSE-01 contract; KSE-04 enforcement; KSE-10 workflow |
| Repair Knowledge Base | Versioned records with fault signature, applicability scope, evidence, preconditions, patch hash, validation/rollback evidence, confidence and candidate/approved/deprecated/revoked lifecycle. No promotion from one success. | KSE-07 |
| Windows isolation profiles | Threat-tiered execution: AppContainer if compatible; otherwise restricted-token worker + ACL-protected staging + Job Objects + scrubbed environment + network denied by default. High-risk untrusted execution requires Windows Sandbox/Hyper-V or stronger disposable VM. Document weaker fallback and compatibility gaps. | KSE-04; KSE-11 acceptance |
| Network and secrets | Egress denied by default and opened only to approved destinations/protocols. No ambient credentials. Secret broker issues short-lived scoped leases after owner authorization; secrets never enter prompts, command lines, event payloads or ordinary logs. | KSE-04; KSE-08; KSE-11 |
| Crash/power-loss-safe deployment | Immutable version directories, durable journal, verified snapshot, Windows-appropriate atomic activation, ordered flush/recovery, supervisor reconciliation after reboot, health-gated commit and rollback that never overwrites user data. | KSE-06; KSE-04 supervisor |
| Evaluation and replay | Golden incident corpus, deterministic replay, adversarial/prompt-injection cases, fault injection, shadow/report-only mode, false-positive/false-repair metrics and regression gates. Autonomy tier requires explicit evidence threshold. | KSE-06; KSE-07; KSE-09; KSE-11 |
| End-to-end observability | Correlate existing logs and durable KSE audit using shared IDs. Keep transient metrics in bounded in-process queues; telemetry failure must not block conversation. Durable audit failure blocks only protected privileged actions. | KSE-03; KSE-10 |
| Single-writer and resumability | One active writer per worktree/repository; durable checkpoints, idempotency and leases; stale-worker fencing; no duplicate external side effects after restart. | KSE-05; KSE-10 |
| Supply-chain provenance | Signed release metadata, pinned dependency graph/lockfiles, artifact hashes, provenance/SBOM where supported, revocation and downgrade policy; separate model assets from executable code. | KSE-08 |

### Autonomy tiers

1. **Tier 0 — Observe:** read-only inventory, metrics and diagnostics.
2. **Tier 1 — Recommend:** evidence-backed plans; no writes or process execution.
3. **Tier 2 — Owner-approved staging:** scoped edits and commands in isolation after explicit approval; no live activation.
4. **Tier 3 — Approved low-risk automation:** individually allowlisted, reversible repairs with replay evidence, strict budgets, circuit breakers and post-action verification.
5. **Tier 4 — Deployment automation:** only after Windows acceptance of supervisor, sandbox, transactional activation, rollback and recovery. High-impact actions remain owner-gated.

Promotion is explicit, capability-specific and reversible. A global autonomous-mode switch must never bypass individual policy decisions. Default posture is Tier 0/1.

### Required end-to-end operation

Observe → correlate evidence → diagnose → plan → persist approval and action intent → validate (isolated, from phase 4) → commit to `new-main` through ACI → update the installed copy → health gate → keep or revert → persist outcome → report.

Only state transitions with external side effects, approvals, privileged actions or deployment/recovery need durable checkpoints. Other telemetry may be dropped with a degraded-health signal. Missing durable audit blocks the protected action; it does not stop normal read-only conversation.

### Complexity budget and default topology

- Modular monolith in the existing Python Kira process for intelligence, planning, deterministic policy evaluation, ACI dispatch and orchestration.
- One minimal independent Rust Recovery Supervisor; isolated worker processes are created on demand per approved execution job.
- No mandatory microservices, broker, vector database, external database server, service mesh, duplicate scheduler/logger/provider gateway or full-app event sourcing.
- ACI is in-process for Python tools. Only worker and supervisor calls cross process boundaries; batch related operations without weakening per-action controls.
- Existing structured logs remain diagnostic truth. Durable journal is limited to approvals, policy decisions, privileged actions, checkpoints and deployment/recovery transitions.
- Any exception requires measured benefit or explicit security need, owner approval, Windows packaging and rollback plan.

## Language & Runtime Allocation — Mandatory Agent Baseline

**Approved architectural baseline:** KSE uses a **hybrid Python + Rust architecture**. This is the default implementation direction for every agent. It is not permission to rewrite existing subsystems or to add Rust/Python boundaries without evidence.

### Python ownership — application intelligence and orchestration
Use Python for:
- AI/model-provider integration, prompt/context assembly, reasoning and task planning.
- Coding-agent workflows, repository intelligence, change planning and patch generation.
- Maintenance orchestration, scheduling, task/checkpoint state and human-approval workflows.
- Diagnostic interpretation, repair planning, policy orchestration and operator-facing reports.
- Integration with existing Kira application services and existing Python packages.

Python owns application-level policy and workflows unless KSE-00 demonstrates a concrete reason to place a narrowly scoped primitive elsewhere.

### Rust ownership — independent, security-sensitive runtime primitives
Use Rust for:
- The independent Recovery Supervisor and its minimal trusted core.
- Sandboxed process execution, capability enforcement and bounded OS/process controls.
- Deployment activation/rollback primitives and integrity-sensitive manifest verification where process isolation or memory safety materially helps.
- Low-level health/process monitoring or resource-control components only when profiling and platform evidence justify them.

Rust components must expose narrow, versioned interfaces. They must not become a second application-policy layer or duplicate Python orchestration.

### Shared and boundary rules
- **Existing UI and Voice implementations:** preserve their current language/framework and integration contracts. They are closed workstreams; do not migrate or redesign them as part of KSE.
- **Repository indexing, repair, update and optimization:** default to Python orchestration; use Rust only for a demonstrated performance, isolation or OS-control requirement.
- **Persistence:** use the repository's existing storage layer when suitable. SQLite is the proposed store for KSE operational metadata (task state, checkpoints, indexes/metadata and audit references), not a replacement for character memory, conversation history or user data. KSE-00/KSE-01 must verify existing storage choices before introducing it.
- **Contracts:** use explicit, typed, versioned JSON-compatible schemas at process boundaries. Prefer existing PyO3 integration for justified in-process Python↔Rust calls; use authenticated local IPC for the independent supervisor. Do not introduce both mechanisms for the same boundary without a documented need.
- **Platform:** Windows is the primary owner-acceptance target. Keep OS-specific code behind narrow adapters and do not infer Windows correctness from Linux/container behavior.
- **Models/providers:** remain provider-agnostic; no model vendor or local model is hard-coded into the architecture.

### Validation responsibility
KSE-00 must audit the actual repository, current dependencies, runtime ownership, existing PyO3/IPC facilities and storage layer. It may propose a narrowly scoped exception with evidence, but must not silently change this allocation. KSE-01 records final contracts and any approved exceptions. No wholesale language migration, new framework, database or IPC stack may be introduced merely because it appears architecturally attractive.

**Agent instruction:** Before implementation, identify which side of this allocation owns each changed module and explain any cross-language boundary in the task report. If a proposed change violates this baseline, stop and document the evidence and required owner decision.

## Global Definition of Done

A KSE task is complete only when its code/docs are committed to `new-main`, static review is complete, interfaces and failure modes are documented, relevant test cases are authored, no unrelated changes are included, and unrun owner checks are listed explicitly. KSE as a whole is not complete until KSE-11 owner acceptance passes. No task may bypass KSE-04 or KSE-06 to enable self-editing, repair or update.

