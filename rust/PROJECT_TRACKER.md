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

**Status:** [~] — @ChatGPT IN PROGRESS (owner-directed handoff, 2026-12-04)  
**Primary agent:** @ChatGPT (handoff from Hana)  
**Depends on:** KSE-00, KSE-01  
**Goal:** Build the safety foundation before enabling autonomous edits.

**Handoff note (2026-12-04):** The owner instructed continuation after the handoff request; KSE-04 ownership is transferred from @Hana to @ChatGPT. Latest tree review found no later edits to `rust/kse-supervisor/`; KSE-05.2 work committed separately and remains untouched. Implementation remains fail-closed; no Windows enforcement or production recovery is claimed.

**Progress (2026-12-04):** @Hana implemented the first fail-closed Rust supervisor prototype under `rust/kse-supervisor`: standalone CLI entry point, inherited-stdio IPC v1 with per-launch 256-bit secret, mutual HMAC-SHA-256 challenge/authentication, bounded frames, strict JSON, direction-separated MACs and replay-resistant sequence numbers; read-only sandbox-plan validation, canonical staging path/allowlist checks, symlink/reparse rejection, SHA-256 file evidence, environment allowlisting; recovery manifest v1 verifier with externally supplied trust-anchor digest, size/count/duplicate-path limits, crash-loop safe-mode policy and constrained deployment-phase transitions; structured decision audit events. Only the authenticated `health` operation is enabled. Process execution, activation, restore, network egress and secret leasing are explicitly denied. The prototype does not yet provide a Windows service, protected trust-anchor storage, named-pipe ACL/peer SID validation, restricted-token/Job Object/AppContainer/VM enforcement, activation/rollback engine, or Kira launcher integration. A bounded append-only audit journal primitive has now been added; it validates monotonic records and rejects torn/corrupt tails, but it is not yet connected to a Windows ACL-protected file handle or service lifecycle. Unit-test source now covers the HMAC vector, mutual handshake, replay/tamper rejection, bounded frames, traversal/allowlist/symlink escapes, environment filtering, recovery manifest verification and duplicate-path rejection; allowlist sibling-prefix, UNC/alternate-data-stream path, health-only dispatch and secret-lease denial cases. Tests are authored but not executed; no Cargo build/check, Clippy, Windows execution or CI run. Owner verification remains required.

**Agent instructions**
1. Design a small supervisor process/service outside the editable application package. It must start/monitor Kira, validate deployment manifests, activate versions and restore the last known-good version.
2. Define a narrow authenticated local IPC protocol; bind only to loopback or use OS-local IPC with per-launch credentials and strict peer validation.
3. Create a staging/worktree sandbox with path allowlists, symlink resolution checks, disk quotas, timeouts, process limits and environment-variable filtering.
4. Deny arbitrary administrator commands, registry/security-policy edits, credential stores, unrelated user folders and writes outside the staging root.
5. Keep supervisor policy, owner authorization, recovery manifests and rollback assets outside the self-editable tree; verify their integrity.
6. Implement crash-loop limits and safe mode; if recovery repeatedly fails, stop and request owner intervention.
7. Document Windows service/process lifecycle and permissions; do not claim service-level protection until verified on Windows.

**Deliverables**
- Supervisor prototype and versioned IPC contract.
- Sandbox executor with explicit capabilities and audit events.
- Recovery bundle/manifest format and integrity checks.
- `docs/KSE_RECOVERY_SECURITY.md` with trust boundaries and Windows installation plan.

**Acceptance criteria**
- The Kira agent cannot modify supervisor binaries/policy or recovery assets through its granted capabilities.
- Sandbox rejects traversal, symlink escape, environment leakage and out-of-scope writes.
- Supervisor can restore a known-good staged version after simulated failed activation.
- No elevated permission is requested by default.

**Progress (2026-12-04, @ChatGPT):** Hardened framed IPC reads to retry `Interrupted` on the first-byte read and added test source for interrupted reads and truncated headers. Added `serve_stdio_with_audit_journal` so callers with a supervisor-owned journal handle persist each decision (including `sync_data`) before the authenticated response; journal failure terminates the session without acknowledgment. The CLI compatibility entrypoint still does not open a protected journal and remains health-only. Zeroization of the launch-secret input buffer now uses the `zeroize` crate. Updated `docs/KSE_RECOVERY_SECURITY.md`. Three new Rust test cases were authored; none were executed. No dependency or permission was added. Windows named-pipe ACL/peer identity, protected trust-anchor/journal storage, restricted-token/Job Object/AppContainer/VM enforcement, launch integration, activation and rollback remain unimplemented.

**Progress (2026-12-04, @ChatGPT):** Upgraded the Rust supervisor decision journal to record schema 1.1 SHA-256 chain links (`previous_sha256` and `record_sha256`). Reopening now verifies the complete chain and rejects a content-modified record even when it remains valid JSON. Added one focused Rust test source for that case. The chain is unkeyed and is only corruption/isolated-edit detection; supervisor-owned Windows ACLs and exclusive writer ownership remain mandatory to defend the journal against full-file rewriting. Updated recovery-security documentation. This format is not yet in use by the CLI because protected storage is not provisioned. No tests/builds/Clippy or Windows checks were run.

**Progress (2026-12-04, @ChatGPT):** Extended portable relative-path validation to reject Windows device names (including extension aliases), trailing dots/spaces, control characters and Win32-forbidden filename characters before filesystem access. Marked supervisor audit-event deserialization as strict (`deny_unknown_fields`). Added focused Rust test source for reserved/ambiguous paths and unknown audit fields. Total new tests authored during this KSE-04 handoff: six; none run. Updated the Windows path rules in `docs/KSE_RECOVERY_SECURITY.md`. These checks reduce path ambiguity but do not close filesystem TOCTOU races; handle-based Windows validation is still required.

**Progress (2026-12-04, @ChatGPT):** Added a fail-closed regression test for durable audit failure: when the caller provides a read-only journal handle, the supervisor must stop after the handshake and must not emit the authenticated reply for that request. Factored deterministic authenticated health-request construction into a test helper. Seven new focused Rust test cases are now authored across IPC, supervisor audit, path policy and journal integrity; all remain unexecuted per owner-managed verification rules.

**Progress (2026-12-04, @ChatGPT):** Added bounded file hashing: staged source files are capped at 64 MiB per file; recovery files use the existing 1 GiB bundle ceiling. The hash reader counts bytes, rejects growth beyond the limit, and compares initial/read/final lengths. Recovery verification now calls the bounded hash API. Added a focused Rust test source for over-limit rejection. Eight new focused Rust tests are now authored during this handoff; none were run. Updated the recovery-security documentation. These byte budgets do not replace filesystem quotas, timeouts or Windows Job Object limits.

**Progress (2026-12-04, @ChatGPT):** Replaced the hand-written HMAC-SHA-256 implementation with the existing locked RustCrypto `hmac` crate `0.13.0`, using `Mac::verify_slice` for tag verification. `ClientHello::new` now returns a typed `Result` instead of assuming HMAC construction cannot fail; internal call sites were updated. The IPC wire format and domain separation remain unchanged. `hmac` was already present in the workspace lockfile, so this adds only a direct dependency to `kse-supervisor`, with no new resolved package; license is MIT OR Apache-2.0. Added one focused test source for uppercase-hex acceptance and invalid-hex rejection. Nine new focused Rust tests have now been authored during this KSE-04 handoff; none were executed. Updated the recovery-security dependency/license record. Cargo check, tests and Clippy remain unrun by owner policy.

**Progress (2026-12-04, @ChatGPT):** Normalized the direct dependency list and imports after the HMAC refactor. The only direct addition is `hmac = 0.13.0`; its package and all transitive dependencies were already present in `rust/Cargo.lock`, so no package was newly resolved. The locked dependency manifest is pinned exactly at 0.13.0 and the license is MIT OR Apache-2.0. No cargo metadata/check or tests were run.

**Progress (2026-12-04, @ChatGPT):** Reworked `write_frame` to serialize through a bounded writer, stopping at the 1 MiB maximum before the transport is written. Oversized JSON now returns `FrameTooLarge` with no partial frame prefix emitted; receive allocation was already bounded by the same ceiling. Added one focused Rust test source for oversized serialization. Ten new focused Rust tests are now authored during this handoff; none were run. Updated the IPC documentation. This bounds serialization memory, not the memory already occupied by a caller-provided payload value.

**Progress (2026-12-04, @ChatGPT):** Added a Windows-only named-pipe backend using the workspace-locked `windows-sys` 0.61.2 crate (MIT OR Apache-2.0; already present in `rust/Cargo.lock`, no new resolved package). Server mode creates a non-inheritable duplex pipe with a protected DACL granting read/write to the supplied client SID and full access to SYSTEM, rejects remote clients, reserves the first pipe instance, requires a `kse-` + 128-bit hex suffix, and verifies the connected client PID before reading the per-launch secret. Added `serve-named-pipe` CLI mode and a client helper that verifies the supervisor PID before returning a stream. Added two Windows-only test sources for pipe-name and SID/SDDL-input validation. Updated security documentation. The pipe connect currently blocks without a hard deadline; the caller-provided PID/SID must come from a trusted launcher, and no trusted launcher or Windows service is integrated yet. Twelve new focused Rust tests are now authored during this handoff; none were run. Windows compile, ACL, peer PID, pipe interoperability and service lifecycle checks remain owner-only and unverified.

**Progress (2026-12-04, @ChatGPT):** Added a client-side Rust pipe connector that verifies the supervisor PID with `GetNamedPipeServerProcessId` before exposing the stream. Added `serve_named_pipe_with_audit_journal` so a trusted launcher can use the durable append-before-ack path once it can supply an already-open protected journal. The CLI now exposes `serve-named-pipe-with-protected-audit <name> <client-pid> <client-sid> <audit-root> <service-sid>` and routes through the protected journal helper; the older `serve-named-pipe` command remains non-persistent. A trusted external launcher must still provision the root, run under the dedicated service identity and obtain the expected peer PID/SID from trusted handles. The pipe suffix format is enforced, but cryptographic entropy generation remains the trusted launcher's responsibility. CLI parsing now rejects extra arguments and reports target-specific availability. Updated Windows transport documentation. Twelve new focused Rust test cases are authored during this KSE-04 handoff, including two Windows-only input-validation tests; no tests/builds/Clippy or Windows execution were run.

**Progress (2026-12-04, @ChatGPT):** Removed the now-unused Windows System/IO and System/Threading feature flags after replacing overlapped handle I/O with bounded nonblocking accept followed by synchronous pipe mode. Retained the existing Cryptography feature required for CNG key/pipe-name generation. No dependency package or lockfile change; only the direct feature surface was narrowed.

**Progress (2026-12-04, @ChatGPT):** Corrected the Windows named-pipe handle mode at the std::fs::File boundary. The prior overlapped accept returned a FILE_FLAG_OVERLAPPED handle that was subsequently consumed through synchronous Read/Write; Windows requires valid OVERLAPPED structures for every operation on such a handle. The server now uses PIPE_NOWAIT only for bounded initial connection polling (10-second monotonic deadline), then switches the connected pipe back to PIPE_WAIT before exposing it as a standard File. Added a Windows-only timeout regression test. Test source only; no Windows test/build/Clippy execution. This does not yet bound later IPC reads/writes.

**Progress (2026-12-04, @ChatGPT):** Security review against Microsoft Named Pipe access-right mappings found and corrected an overbroad client DACL: SDDL `GW`/`GENERIC_WRITE` can include `FILE_CREATE_PIPE_INSTANCE` because it aliases `FILE_APPEND_DATA` for named pipes. The client now receives the explicit data/metadata access mask `0x0012019B` (read/write data and EA/attributes, READ_CONTROL, SYNCHRONIZE), omitting pipe-instance creation and ACL/owner mutation. `CreateFileW` requests the same explicit mask. The trusted pipe object owner (`OW`) and SYSTEM retain full rights. Added a regression assertion for the DACL mask and updated security docs. One additional Windows-only test case is authored (13 new tests in this handoff); none were executed. Windows ACL behavior remains unverified on target Windows.

**Progress (2026-12-04, @ChatGPT):** Tightened the Windows pipe DACL after comparing the official named-pipe access-right mapping: generic `GW` also grants `FILE_CREATE_PIPE_INSTANCE` because it aliases `FILE_APPEND_DATA` for pipe objects. Replaced it with explicit client mask `0x0012019B` and used the same mask in `CreateFileW`; the mask includes read/write data and metadata, `READ_CONTROL`, and `SYNCHRONIZE`, but excludes pipe-instance creation and ACL/owner changes. Added an object-owner (`OW`) ACE for the trusted service identity and retained SYSTEM full access. The initial overlapped `ConnectNamedPipe` implementation was superseded by bounded `PIPE_NOWAIT` polling with a monotonic 10-second accept deadline, then `SetNamedPipeHandleState(..., PIPE_WAIT)` before the handle is wrapped in synchronous `std::fs::File`; this avoids using synchronous std I/O on an overlapped handle. `Win32_System_IO` was removed as no longer needed. `Win32_System_Threading` is now needed for service-SID membership validation through the process token. Updated `docs/KSE_RECOVERY_SECURITY.md`. No new tests were added in this checkpoint; the existing 13 new KSE-04 test cases remain authored but unexecuted. Windows compilation, pipe ACL validation, timeout/cancellation races and end-to-end pipe interoperability have not been executed.

**Progress (2026-12-04, @ChatGPT):** Added a CNG-backed Windows client path. `generate_private_pipe_name` uses `BCryptGenRandom` with the system-preferred RNG for a 128-bit suffix; `generate_launch_secret` creates a fresh 256-bit key and keeps it in the zeroizing `LaunchSecret` wrapper. `LaunchSecret::write_to` exposes only a transport write method. `AuthenticatedPipeClient::connect` verifies the expected server PID before generating/sending the secret, performs the IPC v1 challenge-response, and returns a client that MAC-verifies each response and binds it to the expected sequence, request ID and operation. Added `Win32_Security_Cryptography` to the existing locked `windows-sys` feature set and documented the client/launcher boundary. Added one Windows-only source test covering private pipe-name format/uniqueness and 32-byte launch-secret transport. Fourteen new focused KSE-04 tests are now authored during this handoff; none were run. The trusted launcher still needs to start the server and supply its PID plus the actual client PID/SID; no Python/Kira launcher integration exists yet.

**Progress (2026-12-04, @ChatGPT):** Hardened named-pipe peer identity beyond the DACL/PID gate: after `GetNamedPipeClientProcessId` matches the launcher's expected PID, the supervisor opens that exact process with `PROCESS_QUERY_LIMITED_INFORMATION`, obtains its primary token and verifies the expected account SID with `CheckTokenMembership`. Missing/inaccessible process tokens and SID mismatches fail closed. Updated `windows_pipe.rs` and `docs/KSE_RECOVERY_SECURITY.md`. No dependencies added. No tests, Cargo check, Clippy, Windows runtime checks or CI were run; owner verification remains required.

**Progress (2026-12-04, @ChatGPT):** Added Windows-only `windows_audit::open_protected_audit_journal(root, service_sid)`. It uses a fixed filename under an installer-provisioned root; validates the SID is the service-SID form (`S-1-5-80-…`) and an enabled member of the current process token; constructs a protected DACL with SYSTEM full access, an `OW` Owner Rights ACE limited to `READ_CONTROL`, and the service SID's explicit `0x0016019B` file access mask. The helper opens with `OPEN_ALWAYS`, `FILE_FLAG_OPEN_REPARSE_POINT`, `FILE_FLAG_WRITE_THROUGH` and `FILE_SHARE_READ` only; it rejects reparse points, directories and hard-linked files, then reapplies the DACL using `SetSecurityInfo` through the same file handle (covering the existing-file case where `CreateFileW` ignores `SECURITY_ATTRIBUTES`). It returns an `AuditJournal`, whose existing record-chain verification fails closed. Added `serve_named_pipe_with_protected_audit` as the convenience API connecting this storage helper to durable append-before-ack IPC. Added three Windows-only test sources for DACL/owner rights, strict SID validation and exact file-access mask. Updated security documentation and enabled the existing `Win32_System_Threading` feature for token membership APIs. Seventeen new focused KSE-04 test cases are now authored during this handoff; none were run. The trusted installer must still provision and protect the root and all ancestors; this helper does not verify their ACLs or install a service. The current CLI is not wired to this helper. Windows compile, token membership, ACL, sharing and file-handle tests are all unrun.

**Progress (2026-12-04, @ChatGPT):** Added the CLI mode `serve-named-pipe-with-protected-audit <name> <client-pid> <client-sid> <audit-root> <service-sid>`, which calls `serve_named_pipe_with_protected_audit`: it opens/validates the protected journal and verifies the service SID against the current process token before accepting IPC. The legacy `serve-named-pipe` command remains as an explicitly non-persistent compatibility mode. Updated `docs/KSE_RECOVERY_SECURITY.md`. No new tests were added in this checkpoint; the 17 focused KSE-04 test cases remain source-only and unexecuted. The new mode is not a Windows service or an autonomous launcher; the owner/trusted installer still needs to provide a protected audit directory and trusted PID/SID arguments.

**Progress (2026-12-04, @ChatGPT):** Wired the protected audit helper into a dedicated CLI mode: `serve-named-pipe-with-protected-audit <name> <client-pid> <client-sid> <audit-root> <service-sid>`. This mode opens/validates the protected journal and checks service-SID token membership before accepting IPC; the legacy `serve-named-pipe` remains non-persistent. Corrected the earlier tracker note to reflect the current synchronous `PIPE_NOWAIT` accept implementation rather than the superseded overlapped implementation. Updated the security document. No additional tests were added; the 17 test cases remain authored but unexecuted. The CLI mode is not a Windows service or launcher; trusted deployment must still provision the service identity and protected directory and supply process identity data from trusted handles.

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

**Progress (2026-12-04):** KSE-06.1 is implementation-complete pending owner verification. First-slice validation contracts and fail-closed report aggregation are available; next is KSE-06.2 snapshot/transactional activation after KSE-04 supervisor capabilities are ready.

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

**Status:** EPIC — DECOMPOSED INTO KSE-11.1, KSE-11.2 AND KSE-11.3  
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

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-06.1, KSE-04, KSE-04A, KSE-12  
**Goal:** Create immutable pre-deployment snapshot/manifest. Verify disk space, version compatibility and rollback availability. Implement two-phase deployment: prepare candidate, atomically switch version pointer/launch target, run bounded health checks, then commit or rollback. Keep user data separate from application binaries.

**Deliverables**
- Snapshot/manifest manager; two-phase activation integrated with supervisor; deployment journal.

**Acceptance criteria**
- No candidate activates after failed mandatory gates; activation is atomic or recoverable; no user data is included in application rollback.

## KSE-06.3 — Crash Recovery, Migration Safety & Rollback Evidence

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-06.1, KSE-06.2, KSE-04, KSE-04A  
**Goal:** Handle interrupted activation, power loss, partial copies, database migration failure and supervisor restart. Version and back up data migrations; destructive/irreversible migrations require owner approval. Retain rollback records and run failure-injection test authoring.

**Deliverables**
- Rollback retention and records; migration protocol; failure-injection test suite; `docs/KSE_DEPLOYMENT_ROLLBACK.md`.

**Acceptance criteria**
- Failed health checks restore last known-good; interrupted transitions reconcile safely; credentials/user data are never overwritten.

## KSE-07.1 — Repair Fault Taxonomy & Evidence Thresholds

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-03, KSE-05  
**Goal:** Define the conservative repair allowlist: missing/corrupt generated cache, stale derived index, invalid non-secret cache metadata, recoverable worker crash and known configuration-schema mismatch with reversible migration. For each class define detector, reproducible evidence, confidence threshold, preconditions and escalation for ambiguous causes.

**Deliverables**
- Fault-to-repair policy matrix; typed fault signatures and evidence thresholds.

**Acceptance criteria**
- Unknown/ambiguous faults remain report-only; repair cannot proceed without reproducible evidence and required confidence.

## KSE-07.2 — Repair Plans, Safety Boundaries & Registry

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-07.1, KSE-06  
**Goal:** Implement typed repair plans and registry. Each plan defines permitted action, backup, validation, rollback, idempotency/transaction strategy and scope. Never rewrite user-authored files, conversation history, credentials/provider secrets, character identity/personality or preferences without explicit approval.

**Deliverables**
- Repair registry; typed plans; allowlisted initial handlers; backup and rollback integration.

**Acceptance criteria**
- Every repair is idempotent or transactional; protected user content is excluded absent explicit approval; destructive actions are owner-gated.

## KSE-07.3 — Repair Execution Controls & Audit

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-07.1, KSE-07.2, KSE-03, KSE-06  
**Goal:** Add repair budgets, retry ceilings, cooldowns and circuit breakers. After repair rerun the exact failed health probe and record before/after evidence in audit. Repeated failure stops and requests owner intervention.

**Deliverables**
- Repair execution controller; audit trail; operator report; exact-probe recheck.

**Acceptance criteria**
- Repair loops are bounded; repeat failures trip breaker; successful repair has before/after evidence and does not auto-promote a rule.

## KSE-08.1 — Trusted Channels, Signed Manifests & Provenance

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-04, KSE-06  
**Goal:** Inspect existing release/version metadata and update scripts; integrate rather than duplicate. Define trusted release channels, signed manifest format, hash verification, version pinning, compatibility constraints, revocation and downgrade policy.

**Deliverables**
- Manifest verifier; trust/channel policy; provenance record format.

**Acceptance criteria**
- Unsigned, tampered, revoked or mismatched artifacts are rejected before install; provenance is verifiable.

## KSE-08.2 — Update Classes, Dependency Policy & Planning

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-08.1, KSE-06  
**Goal:** Separate application releases, dependencies and model downloads; each has its own allowlist and approval policy. Generate update plans with current/target version, changelog, files/packages, disk needs, migrations and rollback route. Never silently update GPU drivers, Python, Rust toolchains, OS packages, security software or global PATH.

**Deliverables**
- Update planner; dependency inventory with license/security metadata; `docs/KSE_UPDATE_POLICY.md`.

**Acceptance criteria**
- Plans expose all affected artifacts and risks; protected system components cannot be silently updated; external account/permission changes require approval.

## KSE-08.3 — Staged Update, Offline Behavior & Activation

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-08.1, KSE-08.2, KSE-04, KSE-06  
**Goal:** Stage trusted updates through KSE-06 transactional deployment. Define offline/no-network behavior, retry limits and safe interruption. Record artifact hashes, versions, source/provenance and activation result. Recovery downgrade is permitted only with explicit owner approval.

**Deliverables**
- KSE-06 integration; staged update executor; offline/failure handling and update audit.

**Acceptance criteria**
- No untrusted artifact activates; offline state is explicit; failed updates retain previous working revision.

## KSE-09.1 — Baseline Metrics & Benchmark Specification

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-02, KSE-03  
**Goal:** Establish reproducible baselines for startup, idle CPU/RAM, task/retrieval latency, model routing, UI responsiveness and supported hardware metrics. Specify environment capture and warm/cold measurement methodology; separate owner hardware data from agent/container measurements.

**Deliverables**
- Benchmark harness/specification; baseline report format and evidence store.

**Acceptance criteria**
- Baseline is reproducible and environment-qualified; unsupported metrics are marked unavailable, not guessed.

## KSE-09.2 — Bottleneck Diagnosis & Optimization Proposals

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-09.1, KSE-03  
**Goal:** Identify bottlenecks from telemetry/profiles, not model hypotheses alone. Propose one bounded optimization at a time with expected benefit, regression risk, measurement method and rollback. Preserve semantics, character isolation, settings and provider compatibility. Model-weight training/fine-tuning is out of scope; any future proposal needs separate data-governance, licensing, hardware and evaluation review.

**Deliverables**
- Optimization proposal schema; evidence-backed bottleneck reports; candidate proposal only when a real bottleneck exists.

**Acceptance criteria**
- Every proposal traces to measured evidence and includes rollback; no model-weight changes are introduced.

## KSE-09.3 — Before/After Evaluation & Regression Gate

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-09.1, KSE-09.2, KSE-06  
**Goal:** Compare before/after P50/P95/P99 where meaningful, warm/cold behavior, peak memory and error/regression rates. Reject optimizations that regress correctness, reliability, accessibility or character isolation. Require repeatable same-environment measurements.

**Deliverables**
- Comparison report; regression gate; benchmark results and decision record.

**Acceptance criteria**
- No performance claim without repeatable comparison; owner measurements are distinguished from non-owner environments.

## KSE-10.1 — Maintenance State Machine & Approval Workflow

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-03, KSE-04, KSE-06  
**Goal:** Implement scheduled/manual lifecycle: inspect, diagnose, propose, wait for approval, stage, validate, deploy, verify and report. Support owner pause, cancel, approve, deny and emergency stop. Never grant permissions, broaden capabilities, change security policy or run destructive actions autonomously.

**Deliverables**
- SelfMaintenanceOrchestrator state machine; approval/deny/cancel API; operator-visible audit.

**Acceptance criteria**
- Every transition is explicit; owner controls are effective; no deployment proceeds without required approval and validation.

## KSE-10.2 — Budgets, Checkpoints & Single-Writer Coordination

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-10.1, KSE-04, KSE-06, KSE-07, KSE-08  
**Goal:** Enforce budgets for wall time, model tokens/cost, process count, disk use, retries and concurrency. Persist checkpoints/idempotency keys; enforce one active writer per repository/worktree, serialize conflicts and fence stale workers. Resume/restart must not duplicate migrations, deployments or external side effects.

**Deliverables**
- Budget manager; persistent task/checkpoint state; repository/worktree lease and stale-worker fencing.

**Acceptance criteria**
- Budget exhaustion/cancel leaves known state; interrupted tasks resume safely without duplicate side effects.

## KSE-10.3 — Recovery, Reporting & Orchestration Verification

**Status:** [ ] NOT STARTED  
**Primary agent:** Assigned agent  
**Depends on:** KSE-10.1, KSE-10.2, KSE-06  
**Goal:** Implement restart/resume and duplicate-execution tests. Produce concise reports with findings, changed files, commits, exact checks run/not-run, deployment state and rollback availability. Ensure owner can inspect/stop every active operation.

**Deliverables**
- Restart/resume and idempotency tests; report generator; end-to-end orchestration audit.

**Acceptance criteria**
- No deployment without approvals and gates; owner can inspect and stop work; reports distinguish all check outcomes.

## KSE-11.1 — Windows Acceptance Matrix & Runtime Security

**Status:** [ ] NOT STARTED  
**Primary agent:** Release Captain + Owner  
**Depends on:** KSE-00, KSE-04, KSE-04A, KSE-06, KSE-10  
**Goal:** Prepare target-Windows matrix for fresh install, normal/failed update, corrupted application file, interrupted activation, rollback, offline mode, permission denial and supervisor restart. Verify process permissions, filesystem ACLs, startup, local IPC security, antivirus interaction and shutdown/restart on actual Windows.

**Deliverables**
- Windows acceptance matrix and environment record template.

**Acceptance criteria**
- Results come from target Windows, not inferred from other OS; all cases and unknowns are documented.

## KSE-11.2 — Adversarial Drills, Audit Redaction & Recovery Proof

**Status:** [ ] NOT STARTED  
**Primary agent:** Release Captain + Owner  
**Depends on:** KSE-11.1, KSE-04, KSE-06  
**Goal:** Exercise safe/unsafe requests, prompt injection in repository files/logs, path traversal, symlink escape and malformed manifests. Verify audit records/exports redact secrets and private content. Simulate failed deployment and application crash; prove recovery and verify no privilege escalation or out-of-scope writes.

**Deliverables**
- Adversarial/fault-injection results; audit-redaction evidence; recovery drill report.

**Acceptance criteria**
- All prohibited actions are refused; recovery succeeds; secret/private data is redacted; no out-of-scope write or privilege escalation occurs.

## KSE-11.3 — Autonomy Tier Acceptance & Release Sign-Off

**Status:** [ ] NOT STARTED  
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

**Status:** [ ] NOT STARTED  
**Primary agent:** Self-Review Agent  
**Depends on:** KSE-13.1, KSE-13.2, KSE-05, KSE-04, KSE-06  
**Goal:** Create bounded fix plans and patches through KSE-05 only. Define graduated behavior: report-only by default; owner-approved staging; any future low-risk auto-fix requires explicit allowlist, deterministic policy, isolated validation, rollback and audit. Never self-authorize or modify protected files/policy/supervisor.

**Deliverables**
- Fix proposal format; staged patch handoff; tier policy and audit.

**Acceptance criteria**
- No automatic write without explicit capability and acceptance; protected paths remain immutable; all fixes are reviewable/revertible.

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

**Status:** [ ] NOT STARTED  
**Primary agent:** Capability Engineer  
**Depends on:** KSE-14.1, KSE-01, KSE-04, KSE-05  
**Goal:** Design a minimal modular extension within approved Python/Rust ownership. Specify interfaces, permissions, failure behavior, dependency versions/licenses, Windows packaging, migration and rollback. No new permission, external account, dependency or network access without owner approval.

**Deliverables**
- Extension design/plan; dependency and license review; permission request and threat assessment.

**Acceptance criteria**
- No implementation begins until scope/contracts/dependencies and owner gates are clear; complexity budget is respected.

## KSE-14.3 — Staged Capability Delivery & Demonstration

**Status:** [ ] NOT STARTED  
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
