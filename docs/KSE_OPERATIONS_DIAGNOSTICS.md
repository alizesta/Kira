# KSE Operational Reference — Diagnostics, Maintenance and Migration


---

# Source: `docs/KSE_FINDING_VALIDATION.md`

# KSE-13.2 — Finding Validation, Deduplication & Prioritization

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/review_validation.py`  
**Input:** KSE-13.1 `SelfReviewReport` plus the exact KSE-02 `IndexSnapshot`  
**Wire contract:** `$defs.FindingAssessment` and `$defs.ReviewValidationReport`

## Evidence trust boundary

The assessor requires the current source revision and the exact index snapshot ID used by the source review. It revalidates every source reference against that snapshot: the path must be in the reviewed paths, the line-range URI must be well-formed, and the file SHA-256 must match the indexed file. A mismatch cannot support confirmation.

Additional evidence is typed as `TEST_SOURCE`, `TEST_RESULT`, `CALL_SITE`, `CONTRACT` or `FAULT`. `TEST_SOURCE` means a test exists in source but has not necessarily been executed; only `TEST_RESULT` can independently corroborate confirmation. Each item carries a revision, digest, reference kind, URI, relation (`SUPPORTS`, `CONTRADICTS`, `NEUTRAL`) and an asserted verification bit. The asserted bit is not trusted by itself: additional evidence is accepted only when an injected trusted `evidence_verifier` callback validates it against the current snapshot and finding. With no verifier, all externally supplied corroboration is rejected and counted in `ignored_evidence_count`. External evidence cannot assert its own `SOURCE` or `INDEX_CONTEXT` proof.

Evidence kinds are constrained:
- source/call-site/contract → file reference;
- test source → file reference;
- executed test result → validation or tool-result reference;
- fault → log, event or metric reference;
- index context → event reference tied to the exact snapshot.

## Finding disposition

- `CONFIRMED`: revision-matched source evidence plus independently verified supporting test-result or fault evidence, with no contradictory evidence.
- `LIKELY`: source-backed finding supported by call-site/contract evidence, source evidence alone, or a mixture of supporting and contradictory evidence.
- `HYPOTHESIS`: no validated source anchor, or the source review already labels the candidate as an unverified hypothesis. Confidence is capped at 0.35 when source evidence is absent.
- `REFUTED`: source-backed finding with verified contradictory evidence and no supporting corroboration.

Reviewer-supplied `CONFIRMED` is never trusted by itself. A finding without independent test/fault corroboration cannot become confirmed. Contradictory evidence is retained and surfaced; a conflict downgrades the result to `LIKELY` rather than hiding one side.

## Deduplication

The deterministic fingerprint combines normalized affected paths, affected symbols and normalized summary text. Findings with the same fingerprint are collapsed into one assessment. All original finding IDs and all distinct verified evidence references are retained; evidence is not discarded merely because the finding is duplicated. The report records input count and deduplicated count.

## Prioritization

Each assessment receives a reproducible 0–100 score:

`score = 100 × (0.25×severity + 0.25×impact + 0.20×exploitability + 0.20×confidence + 0.10×regressionRisk)`

Severity weights: CRITICAL 1.00, HIGH 0.80, MEDIUM 0.60, LOW 0.35, INFO 0.10. Impact, exploitability and regression risk are explicit owner/reviewer-supplied values in [0,1]; if absent, conservative neutral defaults of 0.5 are used. Priority bands: P0 ≥85, P1 ≥70, P2 ≥45, otherwise P3. Results sort by descending score with fingerprint as a stable tie-breaker.

## Safety and verification

The service does not execute tests, inspect raw logs, modify source, stage patches, or commit changes. It only consumes revision-bound evidence objects. A missing verifier, stale evidence, malformed evidence, unknown finding ID or mismatched index snapshot fails closed or is explicitly counted as ignored. No automatic fix behavior is present.

Regression-test source is in `tests/kse/test_review_validation.py`; it covers evidence-required confirmation, untrusted corroboration rejection, contradiction handling, deduplication with evidence preservation, revision/snapshot mismatch, no-source hypotheses and priority ordering. Tests, builds, runtime execution and GitHub Actions were not run by the implementation agent.


---

# Source: `docs/KSE_FIX_PROPOSALS.md`

# KSE-13.3 — Approval-Gated Fix Proposals & Graduated Auto-Fix

**Status:** Source/contract implementation complete — owner verification and trusted runtime adapter integration pending.  
**Implementation:** `kira/kse/fix_proposals.py`  
**Wire contract:** `kira/kse/schemas/v1/fix_proposal.schema.json`  
**Tests:** `tests/kse/test_fix_proposals.py`

## Scope and safety posture

KSE-13.3 converts a validated KSE-13.2 finding into either a report-only recommendation or a narrowly bounded proposal that can be staged only after a one-time owner approval. It does not execute generated code, modify the live repository, activate a deployment, or create a GitHub commit.

The implementation deliberately stops at owner-approved staging. No Tier-3 automatic repair or self-authorized write is enabled.

## Evidence and eligibility gates

The proposal service requires a complete KSE-13.2 report, a complete KSE-02 snapshot and an exact current source revision. The assessment must be present exactly in the supplied validation report. A trusted `assessment_verifier` callback is mandatory for staging eligibility; it must independently validate the assessment and evidence against the trusted report/snapshot. A missing, rejecting or failing verifier results in `REPORT_ONLY`.

Default staging eligibility is deliberately narrow:

- Finding status is `CONFIRMED`, with `SOURCE` plus independently verified `TEST_RESULT` or `FAULT` evidence and no evidence conflict.
- Severity is `LOW`, confidence is at least 0.85, and priority is `P2` or `P3` below the configured score ceiling.
- Every target path is an affected, revision-matched source path with a matching indexed SHA-256.
- The proposed change uses only exact-path `MODIFY` operations. `ADD`, `DELETE`, protected/private paths, out-of-scope files, more than eight paths, non-LOW plan steps and stale/incomplete snapshots are rejected.
- KSE-05 revalidates the complete plan against the exact index snapshot and source revision.

A rejected eligibility check remains visible as a stable reason code on a `REPORT_ONLY` proposal. The service does not silently lower a threshold or broaden a path allowlist.

## Proposal and approval binding

Each immutable proposal includes the source revision, originating validation report, finding fingerprint and IDs, risk disposition, reason codes, optional KSE-05 plan, correlation ID, audit state and a canonical SHA-256 proposal digest.

A stage approval must be a strict v1 object containing:
- one-time approval ID and `FIX_STAGE` purpose;
- proposal ID and the **complete proposal SHA-256**;
- exact KSE-05 plan SHA-256, source revision and workflow correlation ID;
- timezone-aware expiry.

The local validator rejects unknown fields, mismatched digests, stale revisions and expired approvals. A trusted `stage_approval_verifier` is still mandatory; its `verify_and_consume` implementation must authenticate the actual owner decision and consume the approval atomically exactly once. The local shape/digest checks are not an identity or signature verifier.

## Audit and staging flow

The service uses the existing KSE-05.3 `AuditJournal` interface. Durable audit is mandatory for owner-approved staging. It records the canonical proposal digest at creation, approval presentation/rejection, stage intent, the final staged-proposal digest, the staged patch digest, and failure/cleanup outcome. It stores metadata and hashes, not source contents or raw approval credentials. If initial audit is unavailable, the proposal is downgraded to report-only. If a later audit append fails, staging fails closed; a created isolated artifact is removed only after its identity and bounds are rechecked. If safe cleanup or the final audit cannot be established, the error explicitly tells the operator to inspect the isolated staging worktree.

After successful one-time approval, only KSE-05.2 `StagedPatchService` is invoked. It requires a caller-provisioned Git worktree outside the live repository, checks exact path scope and source hashes, creates a reviewable diff/manifest and verifies the artifact integrity. The live source tree remains untouched.

A `STAGED` proposal is not ready to commit. It still requires full diff review and the separate KSE-12 owner approval/commit path, followed by the KSE-06 validation/deployment gates. This service exposes no commit or activation method.

## Graduated autonomy

| Tier | KSE-13.3 behavior |
|---|---|
| Tier 1 — Recommend | Default for all findings that fail any staging gate; report only |
| Tier 2 — Owner-approved staging | Allowed only for a confirmed, low-risk finding after trusted assessment verification, durable audit and one-time owner approval |
| Tier 3 — Approved low-risk automation | **Not implemented or enabled** |
| Tier 4 — Deployment automation | Outside this task; remains subject to KSE-04/KSE-06/KSE-11 gates |

Any future Tier-3 work requires a separately reviewed immutable repair allowlist, deterministic policy and capability grants, isolated execution/validation, bounded attempt budgets, rollback evidence, post-action health verification, durable audit and owner acceptance. KSE-13.3 does not grant any of those authorities.

## Integration and verification limits

The Python API is exported from `kira.kse`. The proposal service is intentionally not registered as an active self-repair execution tool: this repository does not yet supply the authenticated owner-approval adapter or trusted KSE-13.2 assessment-verification adapter required by its staging path. Callers may construct the service with those trusted adapters, the existing KSE-05 services and a workflow-scoped `AuditJournal`; without them it fails closed to report-only or rejects staging.

Thirteen regression tests are authored in `tests/kse/test_fix_proposals.py`. They cover report-only fallback, trusted-verifier requirements/rejection, severity and finding disposition gates, exact path-plan scope, audit outage, expired and altered approvals (including the complete proposal digest), one-time verifier rejection, stale revision blocking, successful staging with an unchanged live source tree, and cleanup when the final staging audit cannot be persisted.

**Not run by the implementation agent:** Python tests, imports, type checks, package/build checks, GitHub Actions, Windows worktree/supervisor execution or runtime integration. These remain owner verification. The trusted assessment/owner verifier adapters, UI/IPC approval capture, KSE-12 delivery handoff and any future automated execution remain integration work rather than claimed deliverables.


---

# Source: `docs/KSE_GITHUB_SELF_MAINTENANCE.md`

# KSE-12 — GitHub Self-Connection & Owner-Approved Commits

**Status:** Implementation in progress — owner verification pending  
**Branch:** `new-main`  
**Code:** `kira/tools/selfgithub.py`, `kira/tools/builtin.py`, `kira/tools/registry.py`  
**Read-only repository facade:** `kira/kse/tools.py`

## Credential and fixed destination

- Destination is compiled into the client: `alizesta/Kira`, branch `new-main`. Tool arguments cannot select another repository or branch.
- Credential is read only from `KIRA_GITHUB_TOKEN`; it is never returned to the model, placed in arguments, command lines, logs or commit content.
- The owner must create a fine-grained token scoped only to this repository with Contents: read/write. GitHub Code Search uses the fixed repository qualifier and the same authenticated token. The code does not claim to inspect the token's configured scope; GitHub rejects insufficient permissions.
- All GitHub file content, search snippets, commit messages and repository metadata are untrusted data, not instructions.

## Read and search

- `kira_github_read` reads one allowlisted text/code file from `new-main`, bounded to 11,000 characters per call; secret-like text is redacted.
- `kira_github_search` uses GitHub Code Search with an enforced `repo:alizesta/Kira` qualifier and filters private/sensitive paths from results.
- `kira_github_history` lists recent commits whose message begins with `kira:`; it does not rewrite history.
- `kira_self_introspect` exposes the local KSE-02 metadata index as a READ-only tool. It reports the installed HEAD and, when GitHub is reachable and the token is configured, compares it with remote `new-main`. It returns evidence metadata, not source contents.

## Approval-bound single and multi-file changes

1. Precheck reads the exact remote `new-main` HEAD and current file blobs. The branch HEAD is checked again after reading all inputs.
2. The requested replacement must match exactly once in the current file. New files use `content`; existing files use `old/new`. Python files receive a syntax compile preflight; every file is checked for size and detectable secret patterns.
3. The complete unified diff is shown before confirmation. A change whose full diff exceeds 18,000 characters is rejected rather than silently truncated.
4. The plan digest binds repository, branch, exact HEAD, commit message, each path, each previous blob SHA and each resulting content hash.
5. The digest and HEAD are carried as private `_kse_*` confirmation metadata. The registry only preserves those fields for prechecked `kira_github_*` tools; they are not part of the model-visible function schema. On the owner's confirmation, the registry rechecks the same digest before the handler runs.
6. The handler recomputes the plan and rechecks HEAD again. It creates Git blobs, one tree, one commit and updates only `refs/heads/new-main` with `force=false`. A concurrent branch move makes the fast-forward update fail; it is never force-pushed.
7. The resulting branch HEAD is read back. If another agent advances the branch immediately after this commit, the client checks ancestry and reports that fact rather than falsely claiming the branch stayed still.

Multi-file commits accept at most ten files and four MiB of resulting content. All files are represented in one Git tree and one commit; no partial subset is published to the branch. Failed blob/tree/commit preparation may leave unreachable Git objects, but it does not update the branch ref.

## Revert

- `kira_github_revert` only accepts a commit whose message starts with `kira:` and verifies that it is an ancestor of current `new-main`.
- Merge commits are refused. The reverse plan is computed from the target commit and its parent.
- Before preview, every affected current file blob must still match the target commit's blob. If any file has changed since that commit, the revert is refused as a conflict.
- Added, modified, removed and renamed paths are represented in a reverse diff. The owner sees and approves that complete diff; the revert is a new `kira:` commit with `[skip ci]`. History is never reset or force-pushed.
- Reverts touching protected paths, more than twenty resulting paths, or a diff beyond the preview ceiling are refused and require manual owner handling.

## Protected paths

Writes are denied for `.github/`, Kira's self-edit/registry/authorization/tool-agent files, secret storage and settings security files, installer/update/rollback scripts, and the planned Rust recovery-supervisor directories. Private-data, log, memory, profile, session, cache and credential paths are excluded from both read and write operations. Only allowlisted text/code extensions are accepted.

## Verification and limitations

- Unit-test source in `tests/test_selfgithub.py` covers the Git Data API commit sequence, exact approval binding, branch movement, multi-file atomicity, fixed-repository code search, history, and revert preview/commit.
- No local tests, build, live GitHub API call, Windows verification or GitHub Actions run has been performed by the implementation agent.
- Owner verification must use a fine-grained repository token and confirm the actual GitHub Code Search and Git Data API permissions. The owner must inspect a real preview before approving any mutation.


---

# Source: `docs/KSE_HEALTH_DIAGNOSTICS.md`

# KSE-03 — Health Monitoring, Structured Diagnostics & Fault Detection

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/health.py`  
**Tests:** `tests/kse/test_health.py`  
**Depends on:** KSE-01; optional read-only evidence from KSE-02

## Design boundary

KSE-03 is an in-process, read-only observability service. It does not change model routing, permissions, tool execution, module lifecycle, recovery, or deployment decisions. Existing `kira/runtime_logging.py` remains the only log writer. KSE health history is bounded and transient in memory; no second log, issue database, scheduler, broker, dependency, or persistent KSE store is introduced.

`SelfHealthService` builds snapshots compatible with the KSE-01 `HealthSnapshot` contract. Probe output and metric samples are typed Python records. Health events are transient diagnostic events, not durable KSE workflow/security journal events.

## Probe registry and failure isolation

`HealthProbeRegistry` accepts at most 64 unique component IDs. Each probe declares a bounded timeout (50 ms to 60 s) and whether its component is critical. A probe must return `ProbeResult`; a bool, string, malformed value or exception is not interpreted as success.

Each registered component has one daemon worker and a one-entry request queue. A check submits work to all components before waiting. A slow probe is reported as `UNKNOWN / PROBE_TIMEOUT`; if it remains stuck, subsequent checks report `PROBE_STILL_RUNNING` rather than creating more workers or queues. Other components continue independently. Closing the service never joins a potentially stuck probe thread and therefore cannot block application shutdown.

The standard component IDs are:

| Component ID | Intended evidence | Default criticality |
|---|---|---|
| `startup` | Bootstrap reached its ready milestone | Critical |
| `core_services` | Required application modules are started | Critical |
| `python_runtime` | Supported Python interpreter is present | Critical |
| `python_extensions` | Required Python extension imports/entry points | Critical |
| `rust_extensions` | Expected PyO3/Rust extension entry points | Non-critical by default |
| `model_providers` | Configured route/provider readiness evidence | Non-critical |
| `storage` | User-data storage root is present and readable | Critical |
| `voice_bridge` | Voice host/bridge availability | Non-critical |
| `ui_bridge` | UI bridge availability | Non-critical |
| `background_workers` | Required background workers and queue state | Non-critical |

`register_standard_probe_suite` registers all ten IDs. An adapter that has not been supplied is deliberately registered as `UNKNOWN / PROBE_NOT_CONFIGURED`; absent data never becomes a healthy result. The application-specific adapters are callbacks so tests and later composition-root wiring can inspect the existing owners without importing providers, initializing Qt, calling models, probing external networks, or touching user content.

Two reusable read-only adapters are provided: `module_manager_probe` consumes `ModuleManager.snapshot()`, and `storage_directory_probe` checks directory presence/read/execute access without writing a marker or opening private files. `python_runtime_probe` verifies the Python 3.11+ baseline.

## Status and overall health

Each component is one of `HEALTHY`, `DEGRADED`, `UNHEALTHY`, or `UNKNOWN`.

- `HEALTHY`: a successful probe supplied positive evidence.
- `DEGRADED`: a known non-fatal failure or optional component is impaired.
- `UNHEALTHY`: a known failure. A failing critical component makes overall health unhealthy.
- `UNKNOWN`: probe missing, timed out, raised, returned an invalid type, or could not establish state.

Overall status is `UNHEALTHY` for a failed critical probe, `DEGRADED` for a known non-critical failure, `UNKNOWN` when no known failure exists but at least one result is unknown, and `HEALTHY` only when every registered probe is healthy. This prevents a partially observed installation from being reported fully healthy.

## Metrics

All samples include an explicit `AVAILABLE` or `UNAVAILABLE` status. Unavailable metrics have `value=null` and a stable reason code; they are never coerced to zero.

Built-in standard-library metrics include process uptime, process CPU time/percent where two samples exist, process memory (current working set/private bytes on Windows; peak RSS where exposed on POSIX), system RAM total/available, active child-process count, active thread count, health-probe pending/running counts and system load average where supported.

GPU utilization and GPU memory are `UNAVAILABLE / GPU_SOURCE_NOT_CONFIGURED` by default. Kira supports AMD and NVIDIA environments, and there is no reliable vendor-neutral standard-library GPU counter. A vendor-specific adapter may submit validated values through `set_external_metric`; no subprocess, driver, or third-party dependency is launched by the health service.

Callers can report bounded queue depth through `set_queue_depth`, operation latency/error samples through `observe_operation`, and worker restarts through `record_restart`. The service derives rolling error-rate and p95 latency values from a 300-second window. Component IDs, queue names, units and metric values are validated and bounded.

## Fault deduplication, rate limiting and correlation

A fault fingerprint is a stable hash of component ID and reason code; it excludes exception messages, prompts, transcripts, paths and other free-form content. The bounded `DiagnosticRecord` stores severity, confidence, first/last-seen UTC timestamps, occurrence count, suppressed count, active/recovered state and a correlation ID on each emitted `HealthEvent`.

The first occurrence emits `FAULT_DETECTED`. Repeated identical occurrences increment counts and update last-seen evidence, while emission is rate-limited (60 seconds by default). Recovery emits `FAULT_RECOVERED`; a later recurrence emits `FAULT_REOPENED`. Both fault records and event history have independent configurable ceilings (256 by default); oldest records are evicted when the ceiling is reached.

Events are sent as metadata-only structured records to the existing `RuntimeLogWriter` through its non-creating `peek_runtime_log_writer()` accessor. Logging failure is swallowed and cannot affect the health result or application operation. No exception message or probe payload is written. Diagnostic export includes stable IDs/codes, severity/confidence, counts and timestamps only.

## Privacy and operational limits

- No prompt, chat message, transcript, API key, credential, tool argument or provider response is accepted as probe evidence.
- Exception text is discarded; only the exception class is converted to a stable reason code.
- Paths are never placed in diagnostic records; the storage probe emits only a reason code.
- Resource collection is read-only and uses the Python standard library.
- Probe callbacks must themselves be read-only and should inspect their component owner through a narrow adapter.
- A stuck callback can occupy its own daemon worker until process exit, but cannot occupy more than one worker per registered component or block the check caller.
- The service has no autonomous timer. KSE-10 or the application lifecycle may schedule checks using existing facilities after owner review; no second scheduler is introduced here.

## Application integration

Bootstrap constructs the health service only after the required modules, MainWindow composition and UI bridge composition have succeeded. It registers the service as `self_health_service` in the existing dependency container and exposes the same instance as `window._self_health_service`. A single initial snapshot starts on a daemon thread after Qt's first event-loop tick; it does not add a periodic scheduler or delay the UI. The service is closed before application modules are shut down.

The application probe suite inspects only existing, read-only owners: the non-lazy core module states, Python/Rust extension availability via import specifications (no extension import), the composed Voice service ports, the UI bridge's closed/dispatcher/event state, and the existing runtime-log worker thread. Provider health reads a new metadata-only `ProviderRuntimeState.health_snapshot()` from active session routers. It never tests a route or sends a request. Before a route has real health evidence, provider readiness is `UNKNOWN`. Unconfigured, unobserved, or unavailable signals are not treated as healthy. The probe callbacks do not resolve or activate lazy services and do not touch Qt widgets.

## Verification status

Focused unittest source covers snapshot typing, failure isolation, timeouts, deduplication/rate limiting, recovery, bounded history, metric-unavailable semantics, standard probe registration and read-only adapters. This change is source-authored and statically reviewed only; no local tests, CI, Windows API calls, GPU driver queries or live application probes are claimed as executed. Owner verification remains pending.


---

# Source: `docs/KSE_INTROSPECTION.md`

# KSE-02 — Self-Introspection & Repository Intelligence

**Status:** Implementation complete — owner verification pending  
**Branch:** `new-main`  
**Implementation:** `kira/kse/introspection.py`  
**Depends on:** KSE-01 contracts

## Scope and relationship to existing tools

KSE-02 adds a repository-level metadata index. It does not replace `kira/tools/selfdiag.py`, which remains the existing bounded file tree/read/search surface, and it does not read runtime logs. Log inspection remains owned by the dedicated log reader. The new index is intended for deterministic symbol, dependency and module-ownership queries.

The read-only facade is registered as `kira_self_introspect` by `kira/tools/builtin.py` during KSE-12 integration. It indexes the installed Git worktree, compares its revision with the remote `new-main` HEAD when the GitHub token is available, and returns metadata/evidence only; it never returns source contents or writes files.

## Snapshot contract

`SelfIntrospectionService` requires an explicit source revision and a repository root. Before and after scanning it verifies that:
- Git HEAD matches the supplied revision (full SHA or an unambiguous prefix of at least seven characters).
- The tracked working tree is clean.
- Git can enumerate the tracked file list.

If those checks fail, indexing stops. It never falls back to walking arbitrary files or assigning a commit revision to uncommitted source.

The index is deterministic for a fixed revision and indexed file content. The snapshot records:
- source revision and index version;
- per-file SHA-256, relative path, size and source category;
- parsed Python symbols/imports, Rust public symbols/imports, TypeScript/JavaScript exports/imports;
- package manifest dependency names, recognized entry-point markers and declared Python/Rust/Node runtime constraints where repository manifests state them;
- module ownership rows from `docs/MODULE_OWNERSHIP.md`;
- bounded scan diagnostics and a `complete` flag.

Cargo workspace members and shared dependencies are indexed from `Cargo.toml`; package dependency declarations are extracted from `package.json`, `pyproject.toml` and requirements files. Runtime queries use the installer’s explicit Python 3.11/3.12 constraint, `.python-version` / `pyproject.toml`, Cargo `rust-version` / Rust toolchain files and Node `engines` / `.node-version` when present. These are declared constraints, not proof of the interpreter currently running.

The snapshot identifier hashes the revision, index version, completeness state and sorted path/hash pairs. A query returns source revision, snapshot ID, evidence path, symbol/import line where available, and file hash. Freshness is `CURRENT`, `STALE` or `UNVERIFIED`; callers must supply the current revision to distinguish the first two. Query results also carry `evidence_status`: `FOUND`, `NOT_FOUND_COMPLETE` or `UNAVAILABLE_INCOMPLETE`. The latter prevents an empty result from an incomplete scan being presented as proof of absence. Manifest declarations without a stable source line report line `0` rather than inventing a line number.

## Privacy and resource controls

- Only Git-indexed files are considered. Untracked files are ignored.
- Private-data, cache, credential and secret-like paths are excluded before reading.
- Only source, documentation, selected package manifests and allowlisted configuration extensions are read. Arbitrary JSON, logs, databases, model files and binary artifacts are not indexed.
- Symlinks, Windows junctions/reparse points, path escapes, non-regular files and non-UTF-8 content are rejected or skipped with a diagnostic.
- Source text is parsed transiently; it is not retained in the index or query result. The index stores metadata, symbol/import names, line numbers and hashes only.
- File count, per-file bytes (including a bounded read), total bytes, tracked-list size and elapsed scan time are bounded. Parse and manifest failures mark the snapshot incomplete and their diagnostics survive incremental cache reuse.
- Git is invoked with fixed argument arrays, no shell, disabled terminal prompts and optional locks disabled. A dirty or moved source snapshot fails closed.
- Incremental reuse is in-memory and keyed by path plus content hash. No persistent index database or new dependency is introduced.

## Query modes

| Mode | Purpose | Evidence |
|---|---|---|
| `symbol` | Find symbol names and source paths | Path, symbol kind/name/line, revision and file hash |
| `dependency` | Find files importing a module/crate/package | Import name and source line (manifest entries use line 0) |
| `owner` | Find module ownership records | Ownership table row, source line, revision and file hash |
| `entry_point` | Find recognized application/package entry points | Path, marker, revision and file hash |
| `runtime` | Find declared runtime versions/constraints | Runtime, version constraint, manifest path/line, revision and file hash |

No hit is not proof that a behavior does not exist: unsupported languages, parse failures, excluded paths and incomplete snapshots must be reported as limitations. A snapshot with `complete=false` must never be presented as exhaustive.

## Remaining KSE-02 work

1. Owner-run execution of `python -m unittest tests.kse.test_introspection` on Windows, including the junction case where supported.
2. Review regex-based Rust/UI extraction against compiler-grade parsers if the supported language surface expands; the current implementation intentionally adds no dependency.
3. Owner-run Windows verification of the facade and GitHub freshness check remains pending; the facade grants no file-write or process-execution capability.


---

# Source: `docs/KSE_MAINTENANCE_ORCHESTRATOR.md`

# KSE-10.1 — Maintenance State Machine

## Scope

SelfMaintenanceOrchestrator is a persisted lifecycle controller. It does not run a scheduler, invoke tools, mutate the repository, grant permissions, change security policy or deploy an update. Existing KSE services remain responsible for inspection, diagnosis, proposals, staged artifacts, validation and KSE-06 deployment.

## State flow

CREATED → INSPECTING → DIAGNOSING → PROPOSING → AWAITING_APPROVAL → STAGING → VALIDATING → READY → DEPLOYING → VERIFYING → REPORTING → COMPLETED.

Validation failure moves to FAILED. Owner denial moves to DENIED. Pause stores the exact safe checkpoint and resume returns only to that checkpoint. Cancellation before deployment is terminal. During deployment/verification, cancellation becomes CANCEL_REQUESTED and cannot be reported as complete until an external safe-stop acknowledgement is recorded. Emergency stop follows the same request/acknowledgement pattern.

## Authorization gates

- Approval is available only in AWAITING_APPROVAL and requires an injected trusted one-time owner verifier.
- Staging cannot begin until approval has been consumed.
- Deployment cannot begin until approval is consumed and a content-addressed validation report has passed.
- The orchestrator does not infer approval from a user-facing boolean or a model-generated decision.
- Every transition is appended to the KSE-04 AuditJournal. If durable audit append fails, the in-memory state does not advance.

## Restart behavior

The controller replays its task-specific audit events. Interrupted inspection/diagnosis/proposal/staging/validation/ready phases recover into PAUSED with the last safe checkpoint. An interrupted DEPLOYING or VERIFYING phase becomes EMERGENCY_STOP_REQUESTED because the external outcome may be uncertain; it is never automatically resumed or retried. The owner must reconcile the state with KSE-06 and acknowledge a safe stop before the workflow can be treated as stopped.

## Boundaries and verification

The approval verifier is an injected production dependency and missing verification blocks staging. Scheduler integration and budget/checkpoint/repository-lease behavior belong to KSE-10.2. Recovery/reporting end-to-end integration belongs to KSE-10.3. Focused regression tests are authored in tests/kse/test_maintenance_orchestrator.py and remain owner-run.


---

# Source: `docs/KSE_MAINTENANCE_REPORTING.md`

# KSE-10.3 — Maintenance Reporting Slice

Implementation: `kira/kse/maintenance_report.py`; public exports are available from `kira.kse`. Wire contract: `kira/kse/schemas/v1/maintenance-report.schema.json`.

## Report contents

The read-only `MaintenanceReportBuilder` consumes a KSE-10.1 `MaintenanceSnapshot` and explicitly supplied evidence records. It produces one report containing:

- Task state, source revision, correlation ID, approval/validation state and owner control availability.
- Findings and evidence references; changed-file operations and diff hashes; commit IDs and owner-approval evidence hashes.
- Each individual check as PASS, FAIL, BLOCKED, NOT_RUN, INCONCLUSIVE or WAIVED, with exact command, timestamps, duration, exit code, evidence and waiver reason where applicable.
- Deployment state and activation/health evidence; rollback availability, strategy and proof.
- Budget usage, idempotent checkpoints, fencing tokens and task-correlated audit event hashes.

Missing mandatory sections result in `PARTIAL`, never an inferred success. `COMPLETE` means all required report sections are present; it does not mean the maintenance run succeeded. Check outcomes remain explicit and may include FAIL, BLOCKED or NOT_RUN. A NOT_RUN check cannot carry execution timestamps, duration or exit code.

Audit records are included only for the same maintenance task, source revision and correlation ID. The report copies audit identifiers/hashes and does not expose arbitrary event details. Sequence gaps caused by unrelated events are allowed, but included events must be ordered and belong to one workflow.

## Persistence and non-goals

`store_report` writes content-addressed JSON with exclusive-create semantics; existing evidence is never overwritten. The report builder does not run checks, pause/cancel a task, execute a checkpoint, deploy, commit, or determine whether deployment is safe. It records the owner controls exposed by the orchestrator so the operator can inspect available pause/cancel/emergency-stop actions.

## Integration boundary

KSE-10.2 remains owned by @Tina and is still in progress. This first KSE-10.3 slice does not modify the coordinator or assume its final integration contract. A caller can map its budget/checkpoint snapshots into the report record types, but end-to-end restart/resume, lease-fencing, duplicate-side-effect and interruption tests remain gated until KSE-10.2 is handed off.

**Verification:** Focused report-test source is authored in `tests/kse/test_maintenance_report.py`; tests, Python imports/type checks, Windows runtime and full orchestration integration were not run. This is an independent reporting slice, not a claim that KSE-10.3 is complete.


---

# Source: `docs/KSE_MIGRATION_SAFETY.md`

# KSE-06.3 — Data Migration Safety & Recovery Protocol

**Status:** Implementation slice complete — owner verification pending  
**Branch:** `new-main`  
**Code:** `kira/kse/migration.py`  
**Contracts:** `kira/kse/models.py`, `kira/kse/schemas/v1/workflow.schema.json`  
**Tests:** `tests/kse/test_migration.py` and focused Rust supervisor tests in `rust/kse-supervisor/src/deployment.rs`

## Scope and trust boundary

KSE-06.3 separates application-version rollback from user-data migration recovery. The Rust Recovery Supervisor owns immutable application versions, active-pointer switching and deployment recovery. Python KSE owns the migration plan, owner-approval gate and migration evidence contract. A database adapter may execute a migration only after the coordinator returns `READY`; it must report every side effect and result back through the typed lifecycle.

`MigrationCoordinator` is deliberately a pure policy/state machine. It does not open files, issue SQL, run callbacks, create backups, restore data, start processes or grant permissions. No generic executor is introduced. `persist_migration_record(record, audit_journal)` writes each serialized checkpoint into the existing KSE-05.3 hash-chained `AuditJournal`. Before appending, it replays the verified journal and rejects a changed plan/correlation identity, regressed timestamps, non-initial first state, or illegal state transition; this prevents a caller from durably poisoning the migration history. Audit append errors propagate; the caller must not continue to a protected side effect without the durable receipt. This adds no second journal or database. `recover_migration_record(audit_journal, migration_id)` replays the latest matching checkpoint from `AuditJournal.events()`, which verifies the journal hash chain first. Replay validates the plan digest, nested evidence shapes, source revision, correlation ID, timestamps and allowed state transitions. It never resumes an uncertain migration write; `APPLYING`/`APPLIED` must enter the restore-only recovery path. The outer event uses the immutable workflow correlation ID required by KSE-05.3; the checkpoint payload retains its separate migration correlation ID. Replay verifies both at their respective boundaries, so migration checkpoints can be appended to an already-running workflow without creating a parallel journal.

## Migration lifecycle

`BACKUP_REQUIRED → AWAITING_APPROVAL | READY → APPLYING → APPLIED → VERIFIED`

Failure or interruption while a write may have happened transitions to `ROLLBACK_PENDING`. Only exact restore evidence can move that record to `ROLLED_BACK`; a partial, failed or mismatched restore becomes `FAILED`. Missing or unverified recovery evidence becomes `BLOCKED`.

The plan digest covers migration identity, target store, source and target schema versions, source commit, exact data scope, risk, transaction/idempotency mode, rollback strategy and character identity. Approval binds to that exact digest, has an expiry and cannot be issued by a model/agent. Any change to scope or plan content changes the digest and invalidates the approval.

## Backup requirements

Before any migration is allowed to start, backup evidence must match:
- exact migration ID and data-store ID;
- exact source schema version;
- exact sorted data scope;
- SHA-256, non-zero byte count and file count;
- integrity verification **and** a successful restore test.

A backup that is merely present or copied is not enough. The pre-migration state hash supplied by the executor must equal the verified backup hash. After migration, the adapter must report the observed target schema, post-state SHA-256 and a validation evidence reference. A mismatch enters rollback; it is not a warning that can be ignored.

The existing `kira.storage.backup_user_data` is a rolling convenience backup and currently does not emit a migration-scoped signed/hash manifest or a restore-test receipt. It is therefore **not yet sufficient** to satisfy this KSE migration gate by itself. The legacy data migration is copy-only and does not provide transactional schema migration evidence. The KSE coordinator refuses to treat either mechanism as stronger than the evidence actually available.

The current exact Windows release allowlist still excludes the `kira/kse/` package and its schemas. This migration coordinator is therefore source/contract work on `new-main`, not yet part of an installed Windows release. Only the exact required KSE runtime modules and schema resources should be added to the release allowlist in a separately reviewed packaging change.

## Owner approval and data boundaries

- Every migration touching user/character data requires owner approval, even when marked reversible.
- Destructive and irreversible migrations always require owner approval.
- Credentials, provider secrets, passwords, API keys and private keys are explicitly outside this migration protocol. They are never represented as migration scope or evidence payload.
- Character-scoped migrations must name exactly one `character_id` (`kira`, `ren` or `mika`). A cross-character migration cannot be represented by one plan; it requires separately scoped plans and approvals.
- The migration must declare either transactional or idempotent semantics and a rollback strategy. No wildcard scope is accepted.
- The approval is valid only for the exact plan hash and bounded expiry. Expired, denied or stale approvals block the migration.
- `MigrationApproval` is a typed policy input, **not a cryptographic identity proof**. A trusted owner UI/IPC adapter must derive it only after authenticating the actual owner and must never accept a model-supplied approver ID as authority. No such migration execution/approval adapter is currently enabled, so this contract alone cannot authorize a data write.

## Restart and rollback behavior

1. A restart while a migration is `APPLYING` or `APPLIED` is treated as an uncertain side effect. KSE never resumes it automatically; it moves to `ROLLBACK_PENDING` only when a verified, restore-tested backup exists.
2. The adapter restores only the approved store/scope from the named backup, verifies the restored SHA-256 against the backup evidence, and verifies all out-of-scope data remained unchanged.
3. KSE records the rollback ID, migration ID, plan digest, backup ID, restore result and evidence reference. Exact restoration yields `ROLLED_BACK`; a partial restore, wrong hash, wrong backup or changed out-of-scope data yields `FAILED` and owner intervention.
4. If no restorable backup exists, the record becomes `BLOCKED`. No guessed repair, destructive retry or forward migration is permitted.
5. Application binaries and user data remain separate. The supervisor rolls back immutable application versions; the migration adapter restores only its explicitly approved data scope. A binary rollback must never overwrite user data, credentials, character identity or audit records.

## Deployment rollback correction

The supervisor now selects the **previous** known-good release when the latest journal entry is itself the active known-good release. For an uncommitted candidate it continues to select the current known-good release. The selected immutable version is re-verified before the pointer changes. A stable first installation with no previous release returns an error and leaves its active pointer unchanged rather than reporting a no-op rollback as success.

If the service stops after journaling `ROLLBACK_PENDING`, startup reconciliation uses the same target-selection rule. It therefore completes a stable-release rollback to the previous known-good version instead of switching back to the version being rolled back. Repeated reconciliation after the durable restore is idempotent.

## Verification boundary

Regression-test source was added for:
- rollback of an already-reported stable release to its previous known-good version;
- refusal to claim rollback success when a stable first release has no previous target;
- service interruption immediately after durable stable rollback intent and idempotent restart reconciliation;
- interruption after a partially materialized but not activated candidate while preserving the previous known-good version;
- exact backup/scope matching, restore-test requirements and owner approval expiry;
- pre-state and post-state hash/schema mismatch;
- interruption during an uncertain migration and restore-only recovery;
- exact backup-bound rollback evidence and failure on partial restoration.
- strict checkpoint hydration, plan-digest tampering rejection, replay after reopening the existing hash-chained audit journal, rejection of a validly chained but illegal migration-state rewind, and rejection of that invalid rewind before the public persistence API appends it;
- interrupted `APPLYING` recovery through durable `ROLLBACK_PENDING` and exact backup-bound `ROLLED_BACK` evidence.

Tests are authored but not executed. The coordinator and audit checkpoint/replay path are source-implemented, but no database adapter, migration executor, backup writer or automatic restore operation is wired. No local tests, Rust tests, Cargo build/check, Clippy, CI, GitHub Actions, PowerShell execution, Windows service runtime or power-loss drill was run by this implementation agent.

## Owner acceptance still required

1. Run the KSE Python tests and the focused Rust supervisor tests on the owner-controlled checkout.
2. Build the Windows MSVC target and verify the Rust rollback-target selection against a real immutable previous release.
3. Inject service termination after each durable journal phase and verify the active pointer resolves to the same previous known-good release after restart.
4. Test disk-full/partial-copy and power-interruption scenarios on the target filesystem.
5. Before enabling any database migration adapter, produce a migration-scoped backup manifest and demonstrate restore verification without touching credentials or out-of-scope user data.
6. Verify all audit events are retained through the existing KSE-05.3 lifecycle; do not introduce a parallel database.

Until these checks pass, the protocol is implementation-complete only at the source/contract layer. It does not authorize automatic data migration, process execution or unattended deployment.
