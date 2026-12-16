# KSE Operations Reference

This is the single operational reference for KSE diagnostics, planning, repair, release, migration and acceptance. It describes required controls; it does not certify that every adapter or Windows workflow is currently integrated.

## 1. Health, introspection and findings

### Health and diagnostics
- Health probes are registered capabilities with bounded timeout, resource use and output. A failing probe must not block unrelated probes.
- Report component state separately from overall health. Preserve readiness, degraded/unavailable state, timestamps, failure class and correlation identifiers.
- Deduplicate repeated faults by stable signature; rate-limit noisy reports without losing the underlying evidence.
- Diagnostics must redact credentials, private user data and untrusted payloads. Retention and export limits are explicit.

### Repository introspection
- Use bounded snapshots of repository structure, module ownership, entry points, dependencies, configuration and tool contracts.
- Treat repository files, logs, model output, websites and external tool results as untrusted input.
- Respect path boundaries, file-size limits, time budgets and exclusion rules. Do not expose secrets or unrestricted file contents to the model.
- Introspection output is evidence for a review, not proof of runtime behavior.

### Finding validation
Each finding records source evidence, affected component/version/platform, confidence, reproducibility, severity, duplicate signature, impact and next action. Prioritize by impact and confidence; merge duplicates without erasing distinct evidence. Unsupported hypotheses remain hypotheses.

## 2. Change planning and staged patches

A change plan must identify:
- Exact repository HEAD and target files.
- Problem statement, source evidence and expected behavior.
- Dependencies, compatibility impact, migration/data risk and rollback.
- Required tests, platform gates, resource limits and owner approvals.

A staged patch is immutable after approval. Validate its manifest, file paths, hashes, size and diff before presenting it. The patch-generation service only stages and previews changes; it does not independently execute or commit them. A changed HEAD or patch hash invalidates the prior approval.

## 3. Repair policy and execution

### Eligibility
Repairs are classified by fault type, evidence threshold, confidence, impact and reversibility. Unknown or ambiguous faults are recommendations only. No repair is eligible merely because the model proposed it.

### Typed repair plan
- Use a finite, versioned handler registry; no dynamic import or arbitrary callable from model data.
- Every plan declares preconditions, exact targets, capability, side effects, time/output budget, idempotency and rollback.
- Restrict paths to approved roots; protect agent instructions, active trackers, user data, credentials and audit records.
- Require explicit owner approval for destructive, security-sensitive, cross-account or externally visible actions.

### Execution controls
- Re-check the evidence and exact target immediately before execution.
- Execute through bounded adapters with cancellation, deadlines, concurrency limits and durable audit.
- Run the exact health probe associated with the repair; do not infer success from process exit alone.
- Persist outcome, changed paths, before/after evidence and rollback information.
- On timeout, panic, changed precondition or failed probe: stop, preserve evidence and report; do not chain speculative fixes.

## 4. Evaluation and regression gate

Before/after evaluation includes functional behavior, security policy, data integrity, resource bounds and performance where relevant. A performance improvement cannot compensate for a functional or security regression.

Use a golden incident corpus and deterministic replay adapters for known failures. Record test definitions separately from executed results. Keep p50/p95/p99 and raw measurements only when the same workload and environment make the comparison meaningful. Never invent numerical SLO thresholds before a target baseline exists.

## 5. Update, release and rollback

### Release trust
- Verify signed manifest/provenance against a pinned trust anchor.
- Enforce channel, version, compatibility and downgrade policy.
- Reject unsigned, malformed, mismatched or untrusted artifacts.
- Keep signing keys outside the application and model-accessible environment.

### Update classes
Classify updates by risk and side effect. Dependency, schema, credential, privileged OS and system-wide changes require stronger validation and explicit approval. Offline retries are bounded and apply only to transient failures.

### Transactional activation
1. Confirm clean target state, exact candidate hash, compatibility, disk space and a verified rollback point.
2. Create and verify required backups before migration or activation.
3. Persist a durable journal before changing the active version.
4. Stage immutable artifacts and atomically switch the active-version pointer.
5. Run exact startup/health probes; commit the new version only after success.
6. On failure, restore the previous version and report the failed gate.

Do not delete the previous known-good version until the new version is accepted.

## 6. Data migration and recovery

Migrations are ordered, idempotent and forward-only. Preserve the original bytes until the new state has been verified. Use a durable marker/journal to resume or roll back after interruption. Never silently replace unreadable or corrupt user data with defaults.

Backup retention must be bounded by count, size and age while preserving the newest verified recovery point and any backup required by an incomplete migration. Pruning pauses when recovery state is ambiguous.

Credential migrations are a separate cross-store saga: stage, write to the target vault, read back and verify, commit metadata, then retire the legacy value. Failure at any step preserves a recoverable state.

## 7. GitHub self-maintenance

- Use a repository-scoped credential that is never exposed to model context, logs or child processes.
- Read/search is separate from write permission.
- Bind owner approval to the exact diff and expected branch HEAD.
- Re-read and re-plan if the branch moves; never force-push or silently create a new branch.
- Reverts are new commits; do not reset or rewrite shared history.
- Protected files and paths are denied by policy unless the owner explicitly changes that policy outside the model workflow.

## 8. Autonomy policy

Default mode is observe and recommend. Owner-approved staging is the normal path for code changes. Any future automatic repair must be individually allowlisted, low-risk, reversible, time/resource-bounded and covered by deterministic regression tests. Deployment automation is not enabled merely because patch generation works; it requires independent recovery, security and Windows acceptance.

## 9. Acceptance matrix

The Windows acceptance runbook must record:
- Exact OS/build, application commit, toolchain and package versions.
- Startup, shutdown, restart, crash recovery and rollback.
- Credential and filesystem boundaries, reparse/symlink attacks and path traversal.
- Network egress, redirects, DNS rebinding and secret redaction.
- Approval binding, stale HEAD rejection and protected-path denial.
- Timeouts, cancellation, panic containment and worker cleanup.
- Backup/migration interruption and restore.
- Resource limits, long-running stability and regression outcomes.

Adversarial drills require explicit evidence and disposition for each scenario. Linux or source inspection cannot substitute for Windows-specific acceptance.

## 10. Current-status rule

This reference consolidates former KSE acceptance, diagnostics and repair/release documents. Their embedded statuses were recorded at different dates and may conflict. Use the root PROJECT_TRACKER.md, current source and actual test output for present status. The historical release disposition was not accepted until the required owner and Windows evidence was recorded.

## 11. خلاصهٔ فارسی

عملیات KSE از پایش و تشخیص شروع می‌شود و از مسیر طرح تغییر، Diff، تأیید، اجرای محدود، ارزیابی و در صورت نیاز Rollback ادامه می‌یابد. یافته‌ها باید مدرک و میزان اطمینان داشته باشند. Repair فقط از Handlerهای مجاز و با پیش‌شرط، سقف منابع و Probe دقیق اجرا می‌شود. انتشار باید امضا، Journal پایدار، Backup معتبر، Health Check و Rollback داشته باشد. تست نوشته‌شده یا بررسی سورس به‌تنهایی پذیرش نیست؛ برای قابلیت‌های وابسته به ویندوز، مدرک واقعی Windows لازم است.