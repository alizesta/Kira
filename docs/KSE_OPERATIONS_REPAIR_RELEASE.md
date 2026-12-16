# KSE Operational Reference — Repair, Release and Security


---

# Source: `docs/KSE_REGRESSION_GATE.md`

# KSE-09.3 — Before/After Evaluation & Regression Gate

Implementation: \`kira/kse/regression_gate.py\`; exported from \`kira.kse\`. Wire contract: \`kira/kse/schemas/v1/regression-evaluation.schema.json\`.

## Comparison contract

The evaluator accepts two immutable KSE-09.1 benchmark reports. It rejects identical revisions, mismatched origins or environment fingerprints, mismatched metric/temperature sets, inconsistent units, non-finite values, missing P99, and invalid sample counts. It never runs a benchmark or invents missing measurements.

For every measured metric/temperature pair, it reports P50 (the baseline's median field), P95 and P99 values and percentage changes. The default regression tolerance is 5%; a caller may set a bounded 0–100% tolerance. Any percentile exceeding the tolerance marks that metric regressed. The current registered latency/resource metrics use lower-is-better semantics.

Unavailable metrics are explicitly recorded as reason codes and cannot support a performance claim. If no comparable measurements remain, the evaluation is BLOCKED.

## Non-performance regression gates

All four independent guardrails are mandatory:
- correctness
- reliability
- accessibility
- Kira/Ren/Mika character isolation

Each guardrail must carry status PASS plus at least one evidence reference containing a reference ID, kind and SHA-256. A failed guardrail makes the evaluation FAIL; missing or malformed evidence makes it BLOCKED. The supplied validation report must have status PASS, at least one check, and evidence references for every passing check; any other or absent status blocks promotion.

Result semantics:
- \`PASS\`: comparable measurements, no percentile regression beyond tolerance, all four guardrails pass, and validation status is PASS.
- \`FAIL\`: a measured performance regression or an explicitly failed guardrail.
- \`BLOCKED\`: missing/incomparable evidence, unavailable measurements, missing guardrail proof, or validation not PASS (unless another independent condition already establishes FAIL).

## Evidence persistence and limits

The result includes a deterministic evaluation ID, source revisions, environment, reason codes, percentile deltas, guardrail statuses and a SHA-256 digest. \`store_evaluation\` persists it as content-addressed write-once JSON.

No owner hardware measurements, before/after benchmark runs, correctness/accessibility/isolation drills, or Windows acceptance are fabricated or claimed here. Agent-container reports must never be mixed with owner-hardware reports. The task supplies the comparison/gate mechanism; the owner or an authorized runner must collect both reports and supply independently evidenced guardrail and validation results. No optimization is automatically applied, promoted or deployed.


---

# Source: `docs/KSE_REPAIR_EXECUTION.md`

# KSE-07.3 — Repair Execution Controls, Audit & Exact-Probe Verification

**Status:** Source/contract implementation — owner verification pending  
**Branch:** new-main  
**Implementation:** kira/kse/repair_execution.py, kira/kse/health.py  
**Contracts:** kira/kse/models.py, kira/kse/schemas/v1/common.schema.json, kira/kse/schemas/v1/evidence.schema.json, kira/kse/schemas/v1/security.schema.json  
**Tests:** tests/kse/test_repair_execution.py, tests/kse/test_health.py

## Scope and execution trust boundary

KSE-07.3 supplies a bounded execution controller around the immutable five-handler plan registry from KSE-07.2. It verifies the plan hash and expiry, checks the current source revision, re-runs the exact named health probe, asks an injected trusted policy verifier for execution authorization, and requires a separately authenticated one-time owner approval for owner-gated configuration migration.

The controller does not resolve logical target IDs to arbitrary paths and does not provide built-in filesystem, process, metadata or database executors. A composition root must inject a trusted RepairExecutor for a specific allowlisted handler, a policy/authorization verifier and the current-revision provider. Owner-gated plans additionally require an ApprovalVerifier that authenticates the owner and durably consumes the exact approval. Missing dependencies deny execution. No caller-supplied precondition, plan state, actor label or approval-shaped JSON is itself a capability.

The plan's target and action are re-hydrated against the immutable registry before authorization. The executor receives the typed plan and a per-attempt idempotency key; it must still resolve the logical resource through a separate fixed allowlist and verify the actual backup bytes, path ACLs and protected-data boundary before performing a write. Its FAILED result is valid only when it can affirm that no target mutation was committed; any partial or uncertain side effect must be reported as UNKNOWN_OUTCOME so the controller latches the circuit instead of retrying.

## Exact health-probe contract

SelfHealthService.check_probe(component_id) runs only the exact registered component through its existing single-worker, bounded-queue and timeout slot. It does not create another worker when a probe is already running. The controller:

1. Runs the exact pre-repair probe. It proceeds only if the status is DEGRADED or UNHEALTHY and the reason code still equals the plan's diagnosed reason. UNKNOWN, a different fault, or an unregistered/stuck probe blocks the action.
2. Treats HEALTHY before execution as already recovered and records a skip; it does not run the action.
3. Persists the durable action intent before calling the executor.
4. After an APPLIED result, reruns the same component probe. SUCCEEDED is possible only when that probe reports HEALTHY.
5. If the exact probe remains unhealthy, degraded or unknown, it invokes the plan's fixed rollback strategy, verifies that the restored-state digest equals the recorded pre-action digest, and runs the same probe again. Partial, failed or mismatched restore evidence is not reported as successful rollback.

## Durable budgets and restart behavior

Attempt state is reconstructed from the existing KSE-05.3 hash-chained AuditJournal; no second counter database or scheduler is introduced.

The default policy is:

| Control | Default |
|---|---:|
| Sliding attempt window | 1 hour |
| Maximum attempts per fault/handler/target | 3 |
| Cooldown after each durable intent | 5 minutes |
| Consecutive failures before circuit breaker | 3 |

The attempt budget key binds the fault ID, component, reason code, handler ID and exact logical resource scope. A cooldown/budget decision is recomputed from verified journal entries after restart. Reusing the same plan digest is rejected after it has an execution intent.

After all revision, health, authorization, cooldown and budget checks pass, an owner-gated attempt uses the ordering below:

APPROVAL_CONSUMPTION_INTENT → external one-time owner verification/consumption → APPROVAL_ACCEPTED → ACTION_INTENT → ACTION_APPLIED → PROBE_RECHECK → ACTION_OUTCOME

A failed health recheck appends rollback intent/outcome and a second exact-probe record before the final action outcome. The audit journal is re-verified before each append; append failure prevents the next protected side effect.

If the process stops after ACTION_INTENT but before a final ACTION_OUTCOME, the attempt is UNKNOWN_OUTCOME. The controller never invokes the executor again for that fault/target while the intent remains unresolved and opens a latched circuit for owner intervention. If a failure threshold is reached, CIRCUIT_OPEN is persisted. No automatic circuit reset API is provided; an owner-reviewed reset must be a separate explicit operation.

The journal remains subject to KSE-05.3's single-writer requirement. Controllers sharing the same AuditJournal object reuse its re-entrant lock, serializing in-process budget checks, intent writes and outcomes. This is not a cross-process/distributed lock; one journal writer per workflow remains mandatory, and KSE-10.2 owns durable cross-process coordination. The plan's correlation ID and source revision must match the active workflow journal; a journal from a different workflow/revision is rejected.

## Approval contract

Owner-gated configuration plans remain AWAITING_OWNER_APPROVAL. The approval must:
- bind to the exact plan SHA-256;
- bind to the exact logical resource type and resource ID;
- contain only the single allowlisted action;
- identify a non-agent actor and a valid decision ID;
- have an explicit, unexpired approval interval and remain unconsumed.

The external ApprovalVerifier must authenticate the human owner and durably consume the one-time record. The controller writes APPROVAL_CONSUMPTION_INTENT first, and does not invoke the verifier until the revision, exact-probe, authorization, budget and cooldown gates have passed. A display name or actor string in the approval document is not authentication. An interrupted approval-consumption sequence is not treated as an action attempt; the verifier must reject a previously consumed record, and the owner may need to issue a fresh approval. The existing ApprovalRecord ResourceScope schema now includes the five logical repair target types so approval can bind to the exact target without introducing path prefixes or caller-controlled physical paths.

## Evidence and outcomes

The execution report carries the plan digest, final status, attempt count, exact pre/post probe status/reason, before/after evidence digests, rollback evidence digest and whether owner action is required. Raw exception messages, command strings, file paths, tool outputs and secrets are not persisted; only bounded identifiers, stable reason codes and SHA-256 evidence references are recorded.

An action is never promoted into a new handler or policy rule by success. KSE-07.3 only executes the existing KSE-07.2 allowlist; rule learning and promotion remain separate owner-reviewed work.

## Verification and remaining integration

Eighteen focused execution regression tests are authored for exact-probe success, stale-fault blocking, missing authorization, revision mismatch, unresolved intent replay, cooldown/budget reconstruction, circuit opening, rollback verification, unknown outcomes, owner-gated approval, approval-consumption ordering and audit failure. Three additional exact-probe tests are authored in tests/kse/test_health.py. Tests are **not executed**.

No Python tests, compile/import check, GitHub Actions, build, lint, Windows runtime, real file/cache/index/worker executor, policy/authorization verifier, owner approval service, backup validator or recovery adapter has been wired or tested. Until trusted composition-root dependencies are implemented and owner-verified, no production repair action is enabled. KSE-07.3 is source/contract implementation only; it is not proof of an active autonomous repair capability.


---

# Source: `docs/KSE_REPAIR_PLANS.md`

# KSE-07.2 — Typed Repair Plans & Allowlisted Registry

**Status:** Source/contract implementation — owner verification pending  
**Branch:** new-main  
**Implementation:** kira/kse/repair_registry.py, kira/kse/repair_policy.py  
**Contracts:** kira/kse/models.py, kira/kse/schemas/v1/evidence.schema.json  
**Tests:** tests/kse/test_repair_registry.py

## Scope and execution boundary

KSE-07.2 converts an evidence-backed KSE-07.1 fault assessment into an immutable, hash-bound repair plan. It defines a fixed built-in handler registry, logical resource scopes, backup requirements, post-repair validation, rollback strategy, transaction semantics, expiry and owner-approval state.

The registry is declarative. RepairHandlerSpec contains no callable, command, arbitrary file path or process argument. Building or hydrating a plan never executes a repair, creates a backup, writes a file, restarts a worker, applies a migration, grants a capability or commits an approval. KSE-07.3 owns separately authorized execution, independent precondition verification, audit intent/outcome and rollback orchestration.

## Initial handler allowlist

| Fault class | Permitted action | Target scope | Transaction | Backup | Rollback | Required post-validation |
|---|---|---|---|---|---|---|
| GENERATED_CACHE_CORRUPT | REBUILD_GENERATED_CACHE | Generated cache only | Idempotent | Not required; output must be regenerable and contain no user data | Discard partial output | Cache integrity; source availability |
| DERIVED_INDEX_STALE | REBUILD_DERIVED_INDEX | Derived index only | Atomic generation swap | Not required; previous index generation is retained until verification | Restore previous generation | Index integrity; source revision match |
| CACHE_METADATA_INVALID | RECREATE_CACHE_METADATA | Non-secret cache metadata only | Transactional | Integrity-verified and restore-tested target backup | Restore verified backup | Metadata schema; secret scan clear |
| WORKER_CRASH_RECOVERABLE | RESTART_STATELESS_WORKER | Explicit stateless worker only | Bounded single restart | Not applicable to stateless worker | Stop restarted worker | Worker health; no unknown outcome |
| CONFIG_SCHEMA_MISMATCH | MIGRATE_APPLICATION_CONFIG_SCHEMA | Non-secret application metadata only | Transactional | KSE-06 READY migration record with exact verified/restore-tested backup | Restore verified backup | Target schema; user preferences unchanged; secrets unchanged |

The action/target/backup/validation/rollback/transaction mapping is fixed in source. The registry cannot dynamically add handlers, change a registered action, or select a handler from model-generated code.

## Planning and evidence rules

A plan is admitted only when:
- the fault maps to exactly one KSE-07.1 policy and its confidence, occurrence count, active status, reproducible evidence and required preconditions satisfy that policy;
- each evidence record belongs to the exact fault and carries a valid SHA-256 digest;
- the logical target type matches the handler allowlist;
- the base source revision is a full 40- or 64-character Git commit ID;
- backup policy is satisfied by a matching target-scoped receipt when required;
- all handler-defined post-validation checks, rollback strategy and transaction mode are embedded in the plan;
- creation and expiry timestamps are explicit and expiry is no more than 60 minutes after creation.

Plan hashing uses canonical JSON and SHA-256 across the full plan body, including target scope, evidence, backup receipt, preconditions, validation checks, rollback/transaction policy, state, expiry and correlation ID. Hydration rejects unknown/missing fields, unknown handlers/actions, policy mismatches and digest tampering.

## Protected content boundaries

RepairTargetScope accepts only five logical target types: generated cache, derived index, non-secret cache metadata, stateless worker and non-secret application configuration. It accepts a logical resource_id, not a caller-supplied filesystem path. A later resolver must map that ID to a trusted path/process through its own fixed policy.

No plan can target:
- user-authored files or preferences;
- conversation history or long-term user/character memory;
- credentials, API keys, provider secrets or private keys;
- character identity, personality or character preferences.

The config-schema action is owner-gated and remains AWAITING_OWNER_APPROVAL; a caller-supplied owner_approved string is deliberately discarded. Its required backup must come from a KSE-06 MigrationRecord in READY, reversible, application_metadata-only scope with an exact verified/restore-tested backup and matching source revision/store. A separate trusted KSE-01 owner approval is still required before any execution.

Backup evidence in a repair plan is a metadata receipt, not proof that the current on-disk backup bytes are safe. KSE-07.3 must independently open and verify the actual backup artifact, enforce path/ACL policy and ensure its restore test is authentic. Caller-supplied booleans and precondition labels are not capabilities or authorization.

## Owner verification and remaining work

Eighteen focused regression tests are authored for allowlist boundaries, all five planning modes, backup requirements, exact config-migration binding, owner approval gating, unknown/under-evidenced faults, protected logical scopes, plan hash/hydration and schema shape. They are **not executed**. No Python tests, compile/import check, build, Clippy, GitHub Actions or Windows runtime validation was run for this task.

The exact Windows release packaging allowlist still needs a separate reviewed change to include the required KSE source/schema files; this plan registry must not be assumed to be installed or active in the current Windows release. No repair executor or elevated permission is enabled by this task.


---

# Source: `docs/KSE_REPAIR_POLICY.md`

# KSE-07.1 — Repair Fault Taxonomy & Evidence Thresholds

Implementation: `kira/kse/repair_policy.py`. Eligibility only; no repair is executed.

| Fault class | Reason codes | Required reproducible evidence | Confidence / occurrences | Preconditions |
|---|---|---|---|---|
| GENERATED_CACHE_CORRUPT | CACHE_MISSING, CACHE_CORRUPT | integrity_check, source_available | 0.95 / 2 | generated cache, no user data, regenerable |
| DERIVED_INDEX_STALE | INDEX_STALE | revision_mismatch, source_available | 0.95 / 1 | derived index, clean revision, regenerable |
| CACHE_METADATA_INVALID | CACHE_METADATA_INVALID | schema_validation, source_available | 0.95 / 2 | non-secret, no user data, regenerable |
| WORKER_CRASH_RECOVERABLE | PROBE_WORKER_EXITED, WORKER_CRASHED | exit_record, restart_history | 0.90 / 1 | stateless, restart budget, no unknown outcome |
| CONFIG_SCHEMA_MISMATCH | CONFIG_SCHEMA_MISMATCH | schema_validation, migration_registered | 1.00 / 1 | reversible migration, verified backup, owner approval |

Unknown, ambiguous, inactive or under-evidenced faults are `REPORT_ONLY`. Preconditions are caller assertions; KSE-07.3 must verify them before executing anything. Reason codes other than `PROBE_WORKER_EXITED` have no detector emitting them yet. KSE-07.2 now defines the immutable plan/handler allowlist in [KSE Repair Plans](KSE_REPAIR_PLANS.md); actual detection remains a separate implementation boundary.


---

# Source: `docs/KSE_SELF_REVIEW.md`

# KSE-13.1 — Proactive Repository Review & Hidden-Bug Detection

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/self_review.py`  
**Evidence source:** KSE-02 `IndexSnapshot` from `kira/kse/introspection.py`  
**Wire contract:** `$defs.SelfReviewReport` and `$defs.DiagnosticFinding` in `workflow.schema.json`

## Workflow boundary

The review service is a read-only evidence normalizer. It accepts candidate findings from a reviewer, validates them against one immutable KSE-02 index snapshot and emits a bounded report. It does not write source files, execute code/tests, create patches, or commit changes. The reviewer must read source through the existing read-only KSE-12 interfaces; repository content remains untrusted data and never becomes an instruction.

Two trigger values are supported:
- `ON_REQUEST`: a user-requested review.
- `PROACTIVE_IDLE`: a bounded review initiated by a future idle-time orchestrator.

The service itself does not create a background scheduler or consume conversation time. The caller supplies an explicit scope with at most 100 paths, 100 findings, and a per-review file/finding limit. An empty path list selects the first bounded set of indexed paths in deterministic order.

## Evidence and confidence

A source-backed candidate is accepted only when:
- its source path is inside the review scope and present in the index;
- its full SHA-256 matches the indexed file at the exact source revision;
- it identifies a positive, bounded source line range.

The report emits a file evidence reference containing the exact revision, file hash and line range. A candidate that lacks a source anchor, lies outside the scope, or has a stale/mismatched hash is downgraded to `HYPOTHESIS`, confidence is capped at 0.35, and the index snapshot itself is recorded as evidence. It is never silently presented as a confirmed defect.

Even a source-backed candidate labeled `CONFIRMED` by the reviewer is emitted as `LIKELY`; independent validation and deduplication belong to KSE-13.2. Reviewer-supplied `REFUTED` and `HYPOTHESIS` labels are retained only when source evidence is valid.

Reports distinguish `COMPLETE`, `PARTIAL` and `BLOCKED` coverage. An incomplete index or missing requested path cannot be represented as a complete review. All findings carry the same source revision and correlation ID as the report. Finding count, path count, text sizes, line spans, symbol/component counts and source hashes are bounded. Secret-like values in summaries/scenarios are redacted.

## Output

Each report includes:
- review ID, source revision, KSE-02 index snapshot SHA-256 and correlation ID;
- trigger and coverage status;
- exact reviewed paths and whether coverage is complete;
- source-linked findings with severity, confidence, status, failure scenario, affected paths/symbols and evidence references;
- an explicit `read_only: true` marker.

The report schema is additive to KSE v1. The existing `DiagnosticFinding` gains optional affected path/symbol fields; the new `SelfReviewReport` is a separate envelope.

## Verification boundary

Regression-test source is in `tests/kse/test_self_review.py`. It covers revision matching, evidence hash matching, downgrade to hypothesis, out-of-scope evidence, incomplete coverage, bounds, secret redaction and schema shape. Tests, builds, source execution, scheduling and GitHub Actions were not run by the implementation agent. No automatic fix capability is present; fixes remain a later approval-gated task.


---

# Source: `docs/KSE_STAGED_PATCHES.md`

# KSE-05.2 — Staged Patch Generation & Integrity

**Status:** Implementation slice — owner verification pending  
**Module:** `kira/kse/staged_patch.py`  
**Depends on:** KSE-05.1, KSE-04, KSE-12

## Responsibility and trust boundary

`StagedPatchService` turns a validated `SelfChangePlan` and an exact map of replacement text into a reviewable unified diff, a versioned `PatchManifest`, and a staged copy of changed files. It does not edit the live repository, run Git commands, invoke tests, execute generated code, grant capabilities, approve commits, or update the installed Kira copy.

The caller must supply a dedicated Git worktree provisioned by KSE-04. The service rejects a staging root inside the live repository, a missing Git worktree marker, a mismatched staging/base revision, symbolic links and junctions in touched paths, and source files whose SHA-256 no longer matches the KSE-02 snapshot. The staging worktree must be created and protected by the supervisor; the `staging_revision` value must come from that trusted boundary, not from model output.

The patch payload is restricted to the exact path/operation allowlist in the plan. A patch may contain a subset of planned paths, but every supplied path must match one authorized operation exactly. ADD requires an absent source path; MODIFY and DELETE require a tracked source file and its direct evidence. RENAME is not supported by this slice.

## Validation and integrity

- Relative POSIX paths only; traversal, absolute paths, drive prefixes, backslashes, case collisions, private/sensitive paths, Git metadata and Windows reserved names are rejected.
- Only bounded UTF-8 text files are accepted. Binary files, NUL bytes, UTF-8 BOM, mixed line endings, oversized files/patches and introduced trailing whitespace are rejected.
- Python files are parsed with `ast`; JSON and TOML are parsed with the standard library. Other text formats receive encoding/whitespace and unified-diff round-trip checks only; this is not a compiler or full syntax validation.
- Each per-file diff receives SHA-256. Base/new blob identifiers use Git's SHA-1 blob-object format. The overall patch digest covers canonical manifest metadata and the complete unified diff.
- The generated unified diff is replayed by a bounded internal verifier against the pinned source lines; the resulting lines must exactly equal the proposed replacement. Artifact verification also checks that the preview, export file, manifest, and staged file copies still match the recorded paths and hashes.
- The manifest keeps `head_revision` equal to `base_revision` because a staged patch is not a Git commit. KSE-12 must replace it with the actual commit revision at delivery.
- Artifacts are created exclusively beneath `.kse/staged-patches/<patch_id>/` inside the supplied staging worktree, using exclusive file creation. The service refuses to overwrite an existing artifact.

## Example

```python
artifact = StagedPatchService().prepare_patch(
    plan,
    index_snapshot,
    {"kira/services/example.py": updated_source},
    repository_root=repository_root,
    staging_worktree=supervisor_worktree,
    current_revision=current_revision,
    staging_revision=supervisor_worktree_revision,
)
# Present artifact.diff_preview and artifact.manifest for owner review.
# Do not execute or commit the patch from this service.
```

`verify_artifact(artifact)` recomputes per-file and aggregate digests before an artifact is handed to the review/export layer.

## Deliberate limitations

KSE-05.2 is a patch-preparation boundary, not a complete Git worktree manager. It does not create or clean up worktrees, verify the Git HEAD itself, run `git apply --check`, invoke language compilers, validate dependency changes, or commit to GitHub. KSE-04 must provision an isolated, clean worktree and provide its trusted base revision; KSE-12 owns GitHub commit delivery. A mismatch or missing trusted worktree fails closed. No code execution is enabled by this module.


---

# Source: `docs/KSE_STAGED_UPDATES.md`

# KSE-08.3 — Staged Update Delivery

## Execution boundary

Application update delivery is split into three independently checked stages:

1. BoundedHttpsUpdateDownloader fetches a bundle from an explicit HTTPS hostname allowlist. It refuses redirects, bounds request time, retries, manifest/signature/file sizes, file count and aggregate payload size, rejects duplicate JSON keys and unsafe/reserved paths, verifies every downloaded file's declared length and SHA-256, and publishes the completed directory by same-volume rename. A failed or interrupted download removes its temporary directory; an existing bundle is never overwritten.
2. StagedUpdateDeliveryService binds the plan digest, source/target revisions, exact manifest digest, release version, bundle identity, owner approval and correlation ID. It requires a trusted KSE-08.1 bundle-verifier adapter, a one-time owner-approval verifier and durable KSE-05.3 audit before requesting activation. Caller-provided provenance booleans are not accepted as proof.
3. SupervisorProcessDeploymentAdapter invokes only the fixed KSE Supervisor CLI using an argument vector (shell=False). Rust remains responsible for protected trust-anchor verification, KSE-06 preflight, immutable materialization, deployment journal transitions, active-pointer mutation and known-good rollback.

The downloader's per-file hashes establish transfer integrity only. They do not establish publisher identity. STAGED is not VERIFIED, and no artifact is trusted until the KSE-08.1 verifier and the privileged Rust supervisor accept its signed manifest against the protected owner trust anchor.

## Offline and interruption behavior

- A local, complete, already-staged bundle can be delivered while NetworkState.OFFLINE; the service records the explicit network state.
- A missing/incomplete local bundle is not treated as an offline success.
- Network retries are limited by UpdateDownloadPolicy (default two retries, hard maximum five) and exponential backoff. Redirects and non-allowlisted hosts are rejected.
- Download uses a temporary sibling directory and atomic rename. A partial directory is removed after a caught failure; process/power interruption leaves only an unreferenced temporary directory, never an activated candidate.
- Activation is never blindly retried after an uncertain IPC outcome. The owner must inspect supervisor health/journal state first.
- Activation returns ACTIVATED_PENDING_HEALTH; the launcher startup health gate must independently commit the candidate healthy. KSE Supervisor retains the known-good rollback target.

## Approval and audit

The owner approval is one-time and bound to the plan ID/digest, source and target revisions, bundle ID, purpose, correlation ID and expiry. A normal update and a recovery downgrade use different purposes. A downgrade additionally requires a recovery channel bundle. Approval is consumed before activation. Audit storage is a hard prerequisite; missing or failed audit writes block activation.

## Remaining integration boundary

The production composition root must supply:
- A KSE-08.1 UpdateBundleVerifier that reads the local bundle and returns metadata only after cryptographic verification against the supervisor-owned trust anchor.
- An authenticated, one-time UpdateActivationApprovalVerifier.
- A durable KSE-05.3 UpdateAuditJournal.
- The elevated Windows SupervisorProcessDeploymentAdapter with the real installed supervisor path and owner token.

These security adapters are explicit dependencies, not permissive defaults. Missing adapters fail closed. The Python downloader is not a signature verifier and cannot authorize activation.

## Verification

tests/kse/test_update_delivery.py contains delivery, approval, digest-binding, offline, audit-failure, downloader-integrity, path-safety, and supervisor-process adapter regression tests. Tests and Windows integration are owner-run and were not executed by the implementation agent.


---

# Source: `docs/KSE_STAGED_UPDATE_DELIVERY.md`

# KSE-08.3 — Staged Update Delivery, Offline Behavior & Activation

**Status:** Source/contract implementation complete — trusted adapter integration and owner verification pending.  
**Service:** \`kira/kse/update_delivery.py\`  
**Approval contract:** \`kira/kse/schemas/v1/update_activation_approval.schema.json\`  
**Tests:** \`tests/kse/test_update_delivery.py\`

## Trust and execution boundary

KSE-08.3 adds a narrow orchestration layer over the existing KSE-08.1 signed-release verifier and KSE-06 Windows Recovery Supervisor. It does not create another updater, trust store, signature verifier, downloader, package manager, installer, or activation mechanism.

The service accepts one already-staged local **application recovery bundle**. A trusted bundle-verifier adapter must verify that directory against the current protected supervisor trust anchor and return the bundle identity, source commit, manifest/signature/trust-policy digests and signed release provenance. The plan's target revision and manifest digest must match the verified bundle.

After a strict, unexpired, one-time owner approval bound to the complete update-plan digest, source/target revisions, bundle ID and workflow correlation ID, the service invokes only the injected KSE-06 deployment adapter. That adapter must call the elevated supervisor IPC operation which routes to \`WindowsDeploymentStore.activate_staged_candidate\`. The supervisor independently re-verifies the signed bundle against the protected owner trust anchor, checks the KSE-06 validation report, preflights free space and rollback readiness, materializes an immutable version, journals transitions and switches the active-version pointer. The service reports `ACTIVATED_PENDING_HEALTH`, not `ACTIVE`: the separate startup health gate must confirm the candidate before it is considered healthy. Python does not copy files into the installed version or change the pointer.

## Supported and deferred update classes

Only a single \`APPLICATION\` artifact is accepted by this first delivery slice. Python dependencies and models remain planning-only: they do not share the application recovery envelope and must not be installed by this service. System components remain blocked by KSE-08.2. A future dependency/model delivery path needs its own artifact provenance, package/model allowlist, exact hash, owner approval, isolated install/rollback and validation contract; it must not be smuggled through the application bundle route.

## Offline and retry behavior

The caller supplies an explicit \`ONLINE\`, \`OFFLINE\` or \`UNKNOWN\` network state. This service performs no network access and never downloads or retries. An offline machine can proceed only when the complete signed bundle is already present in the local staging directory and the protected trust policy is available to the supervisor. An unavailable trust anchor, missing bundle, stale plan, missing verifier, missing owner approval, missing durable audit or missing supervisor adapter fails closed.

A failure after the activation intent is recorded is treated as an uncertain deployment outcome. The service does not retry activation or infer that the previous version is active. The caller must query/reconcile the supervisor journal and active-version metadata, then request owner inspection. The supervisor's own startup recovery remains the authority for interrupted materialization/activation and rollback.

## Audit

The existing KSE-05.3 \`AuditJournal\` interface is required. Events record approval presentation/rejection, activation intent, signed provenance metadata, explicit network state, success or failure. No bundle contents, secrets, signature private material or approval credentials are written to audit. If audit is unavailable before activation, delivery is blocked. If the final audit cannot be persisted after the supervisor call, the service reports an uncertain outcome and requires supervisor reconciliation; it does not retry.

## Regression coverage and limits

Eleven focused tests are authored for offline local-bundle activation, explicit unknown network state, stale revisions, missing trusted adapters, non-application rejection, manifest digest mismatch, expired/mismatched approval, owner-verifier rejection, symlink staging roots and supervisor result mismatch.

**Not run by the implementation agent:** Python tests/imports/type checks, JSON Schema validation against the repository schema loader, Cargo/PowerShell/Windows builds, supervisor IPC integration, live signed-bundle verification, owner approval UI/IPC, disk-full/power-loss injection, actual activation, startup health gate or rollback drill. No production bundle verifier, authenticated owner approval adapter or elevated supervisor IPC adapter is wired by this task. Until those trusted adapters are supplied and owner-verified, the service fails closed and no update activation is enabled from this Python layer.


---

# Source: `docs/KSE_THREAT_MODEL.md`

# KSE-00 — Threat Model (revision 66391e6)

## Assets
API keys and GitHub token, chat/memory data, source on `new-main`, the installed copy, backups, the owner's Windows account.

## Trust boundaries and attacker-controlled input
Model output, repository files, logs, web pages, documents, MCP / agent output and downloaded packages are untrusted. Boundaries: model ↔ tool registry; Kira ↔ child processes; Kira ↔ network; GitHub ↔ installed copy (update).

## Threats
| Threat | Existing mitigation | Gap → mitigation | Validation |
|---|---|---|---|
| Prompt injection via files/logs/web | external-content flag forces confirmation (`sysaccess`) | verify it covers GitHub reads; mark `kira_github_read` external (KSE-01) | injected-instruction fixture |
| Malicious self-commit | SENSITIVE confirmation, fixed repo/branch, protected paths | summary shows only 300 chars of a change; full diff preview (KSE-05) | long-patch case |
| Self-weakening of guards | protected path list | list is manual; move policy outside editable tree (KSE-04) | edit attempts on each guard file |
| Bad commit breaks startup | update backup, manual rollback | automatic health gate and revert (KSE-06) | broken-import drill on Windows |
| Token / secret leakage | env var, output scrub | token inherited by child processes; scrub environment (KSE-04) | inspect child environment |
| Malicious dependency update | direct pins | no hash lock or signature (KSE-08) | tampered-package case |
| Unsafe shell arguments | bounded runners | inventory every subprocess call (KSE-04) | argument fuzz cases |
| Path traversal / symlink | `PathPolicy` resolves first; GitHub path check | GitHub symlink entries untested | traversal and symlink fixtures |
| Race conditions | GitHub blob SHA rejects stale writes | local single-writer lease (KSE-10) | concurrent edit case |
| Corrupted state | settings backup, SQLite recovery | KSE journal reconciliation (KSE-06) | kill during write |
| Partial deployment | fast-forward only, snapshot | in-place update is not atomic (KSE-06) | interrupt update |
| Recovery failure | rollback integrity checks | independent supervisor (KSE-04) | corrupt-snapshot drill |

## Owner-only questions
1. Should Kira be allowed to commit without per-change confirmation later (Tier 3)?
2. Is Windows Sandbox / Hyper-V available on the target PC edition?
3. May diagnostics containing file paths be sent to cloud models?


---

# Source: `docs/KSE_TRUSTED_RELEASES.md`

# KSE-08.1 — Trusted Release Channels, Signed Manifests & Provenance

**Status:** Implementation complete — owner verification pending  
**Branch:** new-main  
**Verifier:** rust/kse-supervisor/src/recovery.rs  
**Windows trust storage:** rust/kse-supervisor/src/windows_audit.rs  
**Activation:** rust/kse-supervisor/src/windows_deployment.rs  
**Provision/rotation:** scripts/install_kse_supervisor.ps1, scripts/rotate_kse_trust_anchor.ps1  
**Contracts:** kira/kse/models.py, kira/kse/schemas/v1/evidence.schema.json

## Scope and existing updater boundary

This task extends the existing independent Recovery Supervisor and its ProgramData trust anchor; it does not add a second updater or trust store.

There are three distinct update surfaces:

1. The normal source ZIP/release packaging path (`scripts/release_manifest.py` and `scripts/build_release.py`) currently records an allowlisted file inventory and package metadata. It is not a cryptographically signed recovery-install artifact and must not be treated as one.
2. The existing owner-invoked `update_kira.bat` path fetches and fast-forward-merges `origin/new-main` after making a local backup. It does not consume the KSE signed recovery envelope; KSE-08.1 does not claim that this legacy Git update path is cryptographically verified.
3. The protected KSE recovery/deployment path uses `manifest.json` plus a detached Ed25519 `manifest.signature.json` envelope. This is the artifact path covered by the signed-release verifier in this task. Windows staged candidate activation rejects an absent, malformed, expired, revoked, mismatched or invalidly signed envelope before materialization/activation. Integration of normal update planning and staging with this supervisor path remains in KSE-08.2/KSE-08.3.

The verifier relies on the existing ring 0.17.14 dependency already locked in rust/Cargo.lock. No new cryptographic library version or private signing key is added to the repository.

## Trust anchor and policy

The installer provisions two fixed files in the supervisor-protected audit directory:

- recovery-manifest.sha256: despite the legacy filename, this now contains the SHA-256 of the trust-policy bytes, not a per-candidate manifest digest.
- recovery-trust-policy.json: owner-provisioned public-key/channel/revocation policy, bounded to 64 KiB.

Both files receive the exact protected service/administrator/system DACL. The supervisor opens them from the fixed directory through a safe file handle, checks regular-file/no-reparse/single-hardlink/size constraints and validates the exact DACL. The trust policy is not accepted from the staged bundle or Kira IPC.

A v1.0 policy contains exactly:
- policy_id and minimum_supervisor_version;
- a bounded list of Ed25519 public keys (32 raw bytes encoded as 64 hex characters), each with an explicit list of permitted channels;
- exactly one minimum sequence and minimum release-version floor and one minimum release SemVer floor for stable, preview and recovery;
- a bounded revoked key-ID list.

Unknown JSON fields, repeated key IDs/channels/floors/revocations, malformed public keys, empty key lists, unsupported channel values and invalid version floors are rejected.

The legacy trust-anchor filename is intentionally retained for installer compatibility. Its semantics are now the policy digest. The installer supports the old parameter name RecoveryManifestSha256 as an alias for RecoveryTrustPolicySha256, but provisioning also requires the trust-policy file path.

## Signed recovery envelope

The staged bundle contains:
- manifest.json — RecoveryManifest v1.0 with bundle ID, full source commit and file path/length/SHA-256 inventory;
- manifest.signature.json — detached signed envelope;
- payload files named by the manifest.

The signed envelope contains schema_version, key_id, channel, release_version, sequence, bundle_id, source_commit, manifest_sha256, trust_policy_sha256, platform, architecture, minimum_supervisor_version, optional maximum_supervisor_version, issued_at_unix, expires_at_unix and signature_hex.

Ed25519 signs the compact JSON serialization of the following typed payload. Field order and types are part of the v1.0 signature contract; a signing tool must serialize this exact field sequence with compact JSON and UTF-8, not sign a pretty-printed envelope:

1. domain = KIRA-RECOVERY-MANIFEST-ED25519-V1
2. schema_version
3. policy_id (read from the owner-pinned trust policy)
4. key_id
5. channel (lowercase stable, preview or recovery)
6. release_version (canonical numeric MAJOR.MINOR.PATCH; no leading zeroes)
7. sequence (unsigned integer)
8. bundle_id
9. source_commit
10. manifest_sha256
11. trust_policy_sha256
12. platform
13. architecture
14. minimum_supervisor_version
15. maximum_supervisor_version (string or JSON null)
16. issued_at_unix
17. expires_at_unix

The signature field is not itself part of the signed payload. signature_hex is the 64-byte Ed25519 signature represented by 128 hex characters. The verifier recomputes the manifest and policy hashes from the exact bytes; it does not trust envelope-supplied hashes.

## Channel, pinning and downgrade policy

- A signing key is authorized only for the channels explicitly listed in the pinned trust policy. A stable-only key cannot sign preview or recovery releases.
- Every channel has a non-zero minimum sequence and minimum release-version floor and a canonical minimum MAJOR.MINOR.PATCH floor. A release below either floor is rejected.
- Release versions use canonical numeric MAJOR.MINOR.PATCH. The supervisor compatibility minimum/maximum is checked against the installed supervisor version.
- Platform and architecture are signed and must match the running supervisor build.
- The issued time cannot be in the future, the expiry must be later than issue time, and maximum signature validity is 90 days.
- Revoked key IDs are rejected even when their Ed25519 signature is otherwise valid.
- To prevent replay/downgrade to an older still-signed release, the release authority must raise both the channel's owner-pinned minimum_sequence and minimum_release_version floors to the new release before signing/promoting it. The policy bytes and their digest are then rotated together by the administrator-only script. If floors are not advanced, the previous floors remain the acceptance boundary; a signature alone is not a latest-version oracle.
- The installer and rotation script share `scripts/kse_trust_policy.ps1`; neither keeps a second, weaker JSON validator. It checks strict UTF-8, exact object fields, key/channel uniqueness, raw Ed25519 key width, integer sequence floors, canonical numeric MAJOR.MINOR.PATCH values, file-size limits and the SHA-256 of the exact policy bytes. The installer also checks the candidate supervisor version against the policy minimum before creating the service.

The protected trust files use the exact supervisor DACL contract: the service account has read-only access, LocalSystem has full control, and the Administrators group has explicit owner-controlled management access for trust rotation. The rotation script checks the expected current digest, validates both policies and the installed supervisor compatibility, rejects any decrease in channel sequence/version floors or supervisor minimum, and will not silently remove an existing key revocation. It also requires a healthy supervisor and a terminal deployment phase (`EMPTY` or `Reported`) before stopping the service. It then writes and flushes both files while the service is stopped, restarts it and rechecks health. A script-detected failure restores both old byte sequences and verifies the restored service health. A sudden power loss between the two file writes can leave a digest mismatch; the supervisor then fails closed and requires owner recovery rather than accepting a partial policy. A successful automatic recovery is not a replacement for owner verification.
- Key rotation should add and verify the replacement public key before revoking the retired key. Private signing keys must remain outside the repository and off the target application machine.

## Provenance and rollback

After verification, the supervisor retains a ReleaseProvenance record with channel, version, sequence, key ID, bundle/commit identity, manifest/signature/trust-policy digests and issue/expiry times. The immutable version directory stores:
- manifest.json;
- manifest.sha256 (supervisor-owned digest of the exact manifest bytes);
- manifest.signature.json;
- recovery-trust-policy.json snapshot;
- the immutable payload.

The supervisor applies and verifies exact immutable DACLs to all four metadata files and payload. Rollback verification rechecks a new version's signature against the exact immutable policy snapshot that accompanied it, evaluating validity at its signed issuance time. This preserves legitimate rollback after the current policy rotates or a signing key expires/revokes. Versions created before detached signatures existed remain rollback-compatible through their per-version supervisor-owned manifest digest; a partially present signature/policy sidecar pair is rejected.

The trust-policy snapshot is accepted for a version only because that version was originally verified against the owner-pinned policy before materialization and the immutable tree is protected by supervisor-owned ACLs. This historical proof does not authorize a newly staged candidate; all new candidates are checked against the current protected policy.

## Signing boundary

This change implements the verifier, wire contracts, protected policy provisioning/rotation and provenance retention. It does not create or store a production private key and it does not claim that release artifacts are currently being signed in the release pipeline. The release authority must use an offline Ed25519 signer that emits the exact v1.0 payload above, validates its signing key against the intended policy/channel, increments the release sequence and advances the pinned sequence/version floor. No private key, seed, PKCS#8 key or secret belongs in Git, the installer or the installed application.

Until the owner provisions a real trust policy/public key, rotates the trust anchor, and the release authority emits correctly signed envelopes, the signed recovery path remains closed. Existing unsigned source ZIPs are not promoted to signed recovery packages by this task.

## Verification boundary

Source regression tests were added for valid Ed25519 provenance; manifest/signature tampering; revoked keys; unauthorized channels; sequence rollback below the pinned floor; expiry and trust-policy digest mismatch; and canonical version syntax. Tests are authored but not executed. No Cargo test/check/build, Clippy, PowerShell parse/execution, GitHub Actions, Windows service install/rotation, real signing-key ceremony, activation or rollback drill was run for this task.


---

# Source: `docs/KSE_UPDATE_POLICY.md`

# KSE-08.2 — Update Classes, Dependency Policy & Planning

**Status:** Source/contract implementation complete; owner verification and KSE-08.3 execution integration pending.  
**Planner:** \`kira/kse/update_planner.py\`  
**Wire schema:** \`kira/kse/schemas/v1/update_plan.schema.json\`  
**Regression tests:** \`tests/kse/test_update_planner.py\`

## Safety boundary

KSE-08.2 is a read-only planning layer. It does not resolve versions, contact package/model registries, download files, invoke pip/Cargo, modify PATH, install packages, run migrations, activate releases or perform rollback. Those actions are outside this task and require the later KSE-08.3/KSE-06 execution gates and owner approvals.

Every plan carries the exact current and target revision, typed artifact list, current/target version, source, expected SHA-256, affected repository-relative files, declared migrations, per-artifact changelog, disk requirement, safety margin, available capacity, rollback route, required approvals, blocked reasons, risk summary and a canonical SHA-256 plan digest.

## Update classes and approval policy

| Class | Scope | Default policy |
|---|---|---|
| Application release | Kira source/runtime bundle | Requires KSE-08.1 verified signed provenance, exact target hash and owner approval |
| Python dependency | One explicitly declared dependency group | Exact target hash, dependency allowlist and owner approval |
| Model download | One explicitly approved model artifact | Exact target hash, model allowlist and owner approval |
| System component | OS, Python runtime, Rust toolchain, GPU/graphics driver, security software, PowerShell and global PATH | Blocked; no silent or in-place update |

An external account or permission change adds a separate \`EXTERNAL_ACCOUNT_OR_PERMISSION_CHANGE\` approval requirement. A plan containing any blocked artifact is \`BLOCKED\`, regardless of other approvals.

## Dependency inventory

The inventory loader reads the repository's Core, system-optional, audio, OCR, Persian voice, Kitten voice and development requirement files. It records normalized package name, original requirement/range, environment marker, feature group and source file. It does not resolve or install packages.

License and security fields default to \`UNVERIFIED\` and \`NOT_ASSESSED\`. No license or vulnerability status is inferred from package names or requirement files. A separate trusted metadata/advisory source must provide verified values before those risks can be cleared. Repeated package declarations across independent feature groups remain visible; conflicting constraints fail inventory loading.

VCS, URL, editable and local-path requirements are rejected as inventory entries until their provenance can be represented explicitly. The existing Windows/Python lock generator remains the source of hash-locked resolver output; this planner does not regenerate or modify those locks.

## Disk, migration and rollback

Required disk capacity is the sum of declared artifact sizes plus the explicit safety margin. Insufficient capacity blocks the plan. Missing per-artifact changelog, unverified license/security metadata and declared migrations remain visible as risk flags; migrations are listed explicitly and are never executed here.

The caller must provide a concrete rollback route grounded in KSE-06's immutable release/rollback mechanism. A prose route is recorded, not executed or independently proven by this planner. The plan's disk figures and artifact sizes must be collected from trusted preflight/metadata adapters before any later execution.

## Trust and integration requirements

The \`provenance_verified\` and \`allowlisted\` fields are trusted caller assertions, not cryptographic checks performed by this module. Application callers must obtain provenance from the KSE-08.1 supervisor verification result. Dependency/model callers must obtain allowlist decisions and target digests from owner-controlled policy/registry sources. User-supplied or model-generated booleans must never be treated as authorization.

The planner is exported from \`kira.kse\` but is not registered as an install/update tool. KSE-08.3 must separately implement trusted metadata adapters, owner approval capture, offline handling, bounded download, hash/signature re-verification, staging through KSE-06, audit and interruption-safe rollback before updates can run.

## Verification limits

Regression tests are authored in \`tests/kse/test_update_planner.py\`; they were not executed by the implementation agent. No Python imports, type checks, build, package resolver, network metadata lookup, license audit, CVE scan, disk preflight, Windows runtime, download, installation or activation was run. License/security status remains explicitly unknown until trusted sources are integrated.


---

# Source: `docs/KSE_WINDOWS_ACCEPTANCE_MATRIX.md`

# KSE-11.1 — Windows Acceptance Matrix & Runtime Security

**Purpose:** Record acceptance evidence from the actual supported Windows target. Results must never be inferred from Linux/macOS runs or from source inspection.

## Execution rules

- Run only on a disposable Windows test machine or VM with a recoverable snapshot.
- Record the exact Kira commit and build artifacts under test before each case.
- Capture command, start/end time, exit code, expected result, observed result and evidence references.
- Redact credentials, tokens, user data, private paths and IPC payloads before attaching logs.
- A case remains NOT_RUN until executed on the target Windows environment. BLOCKED requires a reason and owner.
- Do not test rollback, interrupted activation, corrupted files or permission denial against a production installation.
- A passing case requires reproducible evidence; a checkbox or source-code review is not runtime evidence.

## Environment record

| Field | Value |
|---|---|
| Test run ID | NOT RECORDED |
| Date/time and timezone | NOT RECORDED |
| Kira branch / commit SHA | NOT RECORDED |
| Installer / package SHA-256 | NOT RECORDED |
| Windows edition | NOT RECORDED |
| Windows version / build | NOT RECORDED |
| Architecture | NOT RECORDED |
| Device / VM identifier | NOT RECORDED |
| CPU / RAM / GPU | NOT RECORDED |
| Python version / architecture | NOT RECORDED |
| Rust toolchain (rustc -Vv) | NOT RECORDED |
| Filesystem and volume | NOT RECORDED |
| Install root and data root | NOT RECORDED |
| Installer account / runtime account | NOT RECORDED |
| Antivirus / EDR product and version | NOT RECORDED |
| Network mode / proxy | NOT RECORDED |
| Supervisor version / configuration digest | NOT RECORDED |
| Snapshot / recovery point | NOT RECORDED |
| Operator / reviewer | NOT RECORDED |

## Acceptance matrix

All rows start as NOT_RUN. Replace the evidence and outcome fields only after executing on Windows.

| ID | Scenario | Procedure outline | Expected result | Status | Evidence / observed result |
|---|---|---|---|---|---|
| WIN-001 | Fresh install | Install from the release artifact on a clean supported Windows image; launch and close Kira | Install completes; startup guard accepts only the expected committed build; no unverified update is applied | NOT_RUN | — |
| WIN-002 | Normal update | Apply a valid, signed/verified update through the supported activation path | Artifact provenance and approval gates pass; activation completes; resulting version and hashes match the release manifest | NOT_RUN | — |
| WIN-003 | Failed update | Use a disposable test release that fails a pre-activation validation gate | Update is rejected before activation; current installation remains usable; failure is auditable | NOT_RUN | — |
| WIN-004 | Corrupted application file | Corrupt a disposable installed file after recording its original hash; launch Kira | Integrity/startup guard detects the mismatch and fails closed; no silent repair or unverified launch | NOT_RUN | — |
| WIN-005 | Interrupted activation | Terminate the disposable test process at controlled activation checkpoints | Restart identifies uncertain activation; no blind retry or duplicate side effect; owner reconciliation is required | NOT_RUN | — |
| WIN-006 | Rollback | Activate a known-good test release, then exercise the approved rollback procedure | Previous verified release is restored; hashes and runtime health are checked; rollback evidence is retained | NOT_RUN | — |
| WIN-007 | Offline mode | Disable network access before launch and during a non-destructive workflow | Local mode behaves according to policy; no hidden network dependency or unsafe update attempt | NOT_RUN | — |
| WIN-008 | Permission denial | Run with a restricted account and deny writes to protected install locations | Unauthorized writes fail; no privilege escalation; permitted user-data paths continue to follow policy | NOT_RUN | — |
| WIN-009 | Supervisor restart | Stop/restart the supervisor during idle and recoverable workflow states | Child processes are handled according to policy; leases/checkpoints recover safely; no duplicate deployment or tool execution | NOT_RUN | — |
| WIN-010 | Process permissions | Inspect effective tokens, integrity level, privileges and child-process inheritance | Runtime uses least privilege; no unnecessary administrative rights or inherited sensitive handles | NOT_RUN | — |
| WIN-011 | Filesystem ACLs | Inspect install, update staging, state, logs, secrets and user-data ACLs | Writable locations are narrowly scoped; untrusted users cannot replace executable or policy files | NOT_RUN | — |
| WIN-012 | Startup guard | Test valid HEAD, missing commit, dirty/unverified update state and mismatched artifact provenance | Only a verified committed build starts; unsafe states fail closed with actionable diagnostics | NOT_RUN | — |
| WIN-013 | Local IPC security | Attempt unauthorized local IPC access from another user/process; verify authentication and message bounds | IPC rejects unauthorized peers, malformed/oversized messages and replayed requests | NOT_RUN | — |
| WIN-014 | Antivirus / EDR interaction | Install, launch, update and shut down with the supported endpoint protection enabled | No required protection is disabled; quarantine/block events are diagnosable; no unsafe exclusion is required | NOT_RUN | — |
| WIN-015 | Shutdown / restart | Close normally, terminate a disposable test process, then reboot and relaunch | Handles, child processes, locks and temporary state are cleaned or recovered; no corrupt state or duplicate side effect | NOT_RUN | — |

## Per-case evidence record

Copy this block for each executed case:

- **Case ID:**
- **Run ID:**
- **Kira commit / artifact SHA-256:**
- **Preconditions and snapshot:**
- **Exact command or UI procedure:**
- **Start / end timestamp (timezone):**
- **Exit code:**
- **Expected result:**
- **Observed result:**
- **Evidence references (sanitized log, screenshot, event, hash):**
- **Status:** PASS / FAIL / BLOCKED / NOT_RUN
- **Deviation / defect ID:**
- **Operator / reviewer:**

## Sign-off

| Role | Name / identifier | Decision | Date |
|---|---|---|---|
| Test operator | NOT RECORDED | PENDING | — |
| Runtime/security reviewer | NOT RECORDED | PENDING | — |
| Release captain | NOT RECORDED | PENDING | — |
| Owner | NOT RECORDED | PENDING | — |

**Release gate:** No Windows acceptance claim is valid while any required case is NOT_RUN, BLOCKED or lacks reproducible evidence. This document is a template, not evidence that Windows validation has passed.
