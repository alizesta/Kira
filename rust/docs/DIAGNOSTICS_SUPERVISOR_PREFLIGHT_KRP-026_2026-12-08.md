# Diagnostics, Health and Supervisor Preflight — KRP-026

**Date:** 2026-12-08
**Branch:** new-main
**Status:** IMPLEMENTATION IN PROGRESS (2026-12-08). The original preflight remains the trust-boundary baseline; implemented diagnostics and startup-handshake slices are appended in §9.
**Initial preflight:** Source inspection only. Subsequent source changes are recorded in §9; no logs, update bundles, trust anchors or installed service state were opened or modified. No Windows service, repair, update or GitHub Action was executed.

## 1. Keep three responsibilities distinct

The repository has three related but different systems. They must not be collapsed into one generic Supervisor:

1. **Application runtime diagnostics/health:** process logging, crash evidence, dependency probes, readiness and clean-shutdown signals.
2. **KSE maintenance/repair workflow:** inspect/diagnose, produce evidence-backed repair proposals, require owner approval, execute only through a separately trusted executor, verify post-state and rollback on failure.
3. **KSE trusted recovery Supervisor:** independent Rust Windows service that authenticates a local client and controls staged update activation, health report and rollback to a journaled known-good version.

The application Runtime may request a Supervisor operation through its authenticated IPC adapter; it cannot change the Supervisor trust anchor, bypass owner/admin approval or directly activate deployment state.

## 2. Application diagnostics and logging today

- kira/runtime_logging.py provides a process-wide non-blocking writer, weekly runtime log files, a bounded queue, redaction of sensitive text, dropped-record diagnostics and non-blocking listeners for live log views.
- kira/crash_diagnostics.py records Python exceptions, thread/native Rust/PyO3 crash evidence into crash_native.log using best-effort failure isolation so diagnostics cannot mask the original crash.
- kira/startup_health.py writes a bounded HEALTHY.json acknowledgement containing startup guard nonce/revision and signals clean shutdown. It validates the guard directory and writes through a temporary file/replace path.
- scripts/startup_guard.ps1 owns Windows launcher crash-window policy and waits for authenticated healthy/clean-shutdown signals.
- kira/kse/health.py implements SelfHealthService: bounded probe registry, one isolated worker/queued request per probe, timeout, HEALTHY/DEGRADED/UNHEALTHY/UNKNOWN status, fault deduplication, event history and privacy-safe resource metrics. Missing evidence is UNKNOWN, never HEALTHY.

Target diagnostics should be owned by Rust tracing/structured logs, typed health probes, redaction and a bounded telemetry pipeline. React may view redacted logs/health snapshots; it cannot own process health or mutate probe status.

## 3. KSE maintenance and repair workflow

kira/kse contains schemas, models, validation, introspection, health, repair policy/registry/execution, maintenance orchestration, regression gates, staged patch, review validation, update planning and delivery.

Important existing fail-closed behavior:
- RepairPolicy only marks a known fault REPAIR_ELIGIBLE when confidence, occurrence count, required evidence and preconditions meet explicit thresholds; unknown/ambiguous/under-evidenced faults remain REPORT_ONLY.
- RepairExecutionController requires a trusted executor, authorization verifier, owner-approval verifier, pre/post health probes, durable idempotency and before/action/after evidence digests.
- An applied action without verifiable post-state is not success; unknown outcome is distinct from failure; rollback has its own evidence/status.
- MaintenanceOrchestrator appends a correlated audit event before committing each lifecycle transition. Audit failure prevents the transition.
- AuditJournal is append-only, bounded, hash-chained, validates canonical JSON/sequence/source revision/correlation and redacts sensitive data.
- UpdateDelivery downloads only from explicitly allowlisted HTTPS hosts, rejects unsafe redirects/paths/duplicate manifest keys, checks file count/size/digests/signature metadata and delegates activation to the trusted Supervisor adapter. Python does not activate the update.

These are maintenance business policies, not the low-level Windows service implementation. Keep their policy/evidence contracts in the application Runtime and invoke the independent Supervisor only for trusted deployment operations.

## 4. Existing Rust KSE Supervisor

rust/kse-supervisor is an independent Rust crate/binary with modules for supervisor IPC, audit, deployment, recovery, path policy and Windows named pipe/service/sandbox/deployment.

Observed trust properties:
- versioned authenticated IPC v1 handshake with per-launch secret, request/response authentication and tamper-evident session sequencing;
- Windows named pipe rejects remote clients, reserves the first instance, validates expected client SID and PID, and uses bounded overlapped I/O deadlines;
- protected Windows audit/deployment state is ACL-bound to the service SID; audit journal is bounded, hash-chained and rejects malformed/truncated/tampered records;
- recovery bundles use an installer-pinned trust policy and Ed25519 detached signature, bounded manifest/file counts/bytes, canonical relative paths and per-file SHA-256 verification;
- only the Supervisor performs protected deployment activation; health/rollback operations use authenticated local IPC; activation requires elevated Administrators token and trusted verified bundle evidence;
- Windows worker sandbox materializes only verified files, applies restrictive DACLs, uses explicit environment/handle inheritance, bounded output and process lifecycle controls.

This Supervisor is not a general application service container and must remain independent from Chat/Harness/Voice/Memory/Settings. KRP-026 must integrate with it, not absorb its privileged authority into the app process.

## 5. Target Rust ownership

### Application Runtime
- one redacted structured logging pipeline with bounded non-blocking queue and explicit dropped-record counter;
- crash/panic hooks for Rust threads and native worker exits; crash evidence must never contain secrets or raw screen/audio data;
- one HealthService with typed probes, deadlines, UNKNOWN/degraded semantics, bounded probe workers and fault deduplication;
- startup/readiness and clean-shutdown handshake integrated with Tauri host and KSE Supervisor health;
- operation correlation IDs across IPC, Runtime, provider/tool workers and Supervisor calls;
- ordered shutdown diagnostics and recovery report.

### Maintenance workflow
- typed inspection/diagnosis/fix proposal/review/approval/repair/verification/rollback state machine;
- evidence digests and audit-before-transition semantics;
- one KRP-019 authorization path and owner approval; no hidden self-repair or model-issued activation;
- bounded idempotent execution through a trusted adapter.

### Independent Supervisor
- remain a separate privileged service and trust boundary;
- keep pinned trust anchors, protected audit/deployment state, authenticated named pipe, Windows ACLs and rollback authority out of React and ordinary Runtime settings;
- expose only the existing narrow health/activate/rollback/report-health operations through a typed adapter;
- app Runtime cannot pass a client-supplied service SID, trust policy, signature key or arbitrary filesystem path.

## 6. Migration order

1. KRP-011–013 establish shared clock/deadline/correlation/errors and one Runtime lifecycle.
2. Port runtime_logging and health probes into Rust; keep the non-blocking bounded/redacted behavior.
3. Integrate panic/crash diagnostics and startup healthy/clean-shutdown handshake with Tauri and Supervisor; do not make health probe failure appear healthy.
4. Port KSE maintenance lifecycle/audit/repair policies into Rust application services without moving the trusted Windows deployment code.
5. Route repair execution through KRP-019 capability authorization and the approved bounded worker broker.
6. Replace Python SupervisorProcessDeploymentAdapter with a typed Rust Supervisor IPC client using the existing authenticated protocol.
7. Keep Rust KSE Supervisor as a separately installed/updated privileged service; verify the app package cannot replace its trust anchor or protected state.
8. Remove Python diagnostics/health/maintenance adapters only after their callers and installer/startup guard handshake use the Rust owners.

## 7. Required verification

- logging redaction for API keys, bearer tokens, passwords, private paths, raw provider output and secret environment variables;
- queue saturation/drop count, non-blocking producers, listener panic isolation and shutdown flush deadline;
- crash/panic/native worker failure produces bounded evidence without masking the original exception or leaking secrets;
- health probe timeout/hang/panic/unknown result cannot block another probe or mark overall health healthy;
- startup nonce/revision mismatch, missing healthy ack, crash window and clean shutdown handshake;
- audit hash-chain tamper/truncation/duplicate sequence/correlation/revision mismatch and disk-full failure block state transition;
- repair confidence/evidence/precondition/approval/authorization/idempotency gates; no executor means no action;
- before/action/after evidence, unknown outcome, rollback success/partial/failure and post-health verification;
- signed update wrong key/host/path/size/hash/version/floor/replay/manifest duplicate and protected metadata overwrite attempts;
- named pipe wrong SID/PID, remote client, tampered frame, replayed sequence, expired launch secret, timeout and service unavailable;
- Supervisor admin-only activation, rollback only to journaled known-good version, worker DACL/environment/handle restrictions and process termination;
- owner Windows service install/upgrade/uninstall, protected ACL and crash recovery drills.

## 8. Verification boundary

Reviewed: crash_diagnostics, runtime_logging, startup_health, SelfHealthService, KSE maintenance/repair/audit/update-delivery modules and Rust KSE Supervisor IPC/recovery/audit/Windows sandbox/pipe/service surfaces.

No Windows service was queried or started; no trust anchor, audit journal, deployment store, log file or update bundle was opened. No repair, activation, rollback, health probe, Windows ACL test or test suite was executed. This report does not certify the owner's installed Supervisor/service ACLs or recovery image. KRP-026 implementation remains ordered after KRP-011–013 and gated by KRP-005.

**No privileged operation or update was performed.**

## 9. KRP-026 implementation progress — 2026-12-08

Implemented:

- Added `kira_app::startup_health::StartupHealthRuntimeService` and `StartupHealthHandle`. The service reads the launch context (`KIRA_STARTUP_GUARD_DIR`, `KIRA_STARTUP_HEALTH_FILE`, `KIRA_STARTUP_NONCE`, `KIRA_STARTUP_REVISION`) during recovery and fails closed on partial/invalid context. No guard environment means an explicit disabled mode.
- The host must call `mark_healthy` only after its first event-loop health point and `mark_clean_shutdown` only after `Runtime::shutdown` has completed. This preserves the launcher's one-use nonce and 40-hex source revision contract; the service deliberately does not mark the app healthy merely because Runtime services started.
- `HEALTHY.json` contains exactly the launcher's expected status/nonce/revision/PID/parent-PID/timestamp fields. The parent PID is queried from the OS; the timestamp is UTC RFC3339. The file is written to a create-new temporary file, flushed, atomically replaced and parent-synced where supported. `CLOSED.txt` contains only the nonce and is written after shutdown.
- Startup guard paths are constrained to the canonical guard directory and exact `HEALTHY.json` target; symlink/reparse targets are rejected. Nonce/revision lengths and hexadecimal syntax are validated before any write.
- Fixed a health-probe unregister race: unregister now serializes with the health-check gate, so a probe captured in the current snapshot cannot be removed/replaced just before its worker begins. Added a blocking-probe concurrency regression test.
- Added `kira_app::CrashEvidenceRuntimeService`/`CrashEvidenceHandle`. One bounded worker consumes a bounded queue; panic-hook producers use `try_send` only, overflow is counted, sink panics are isolated, and shutdown drains/joins the worker. The process-wide panic hook records only sequence/time, sanitized thread name, payload kind and a source-location-present bit—never panic text, source path or line contents. A single hook installation is enforced for the one-Runtime-per-process architecture.

Seven new regression tests are authored (three startup handshake, one probe/unregister race and three crash queue tests); they have not been executed because Cargo/rustc and the local checkout are unavailable. GitHub Actions were not run.

### Remaining KRP-026 acceptance

1. Integrate `StartupHealthHandle` with the actual Tauri first-event-loop and final shutdown paths; until that host integration exists, the new handshake is an available service/port, not an active launcher signal.
2. Add the bounded persistent redacted log sink and durable crash-evidence sink; wire native worker exit evidence and disk-full behavior. The process panic hook/queue is now present but has no concrete persistent sink.
3. Implement the authenticated typed KSE Supervisor IPC client using the existing protocol; never move activation, trust-anchor or protected deployment authority into the app process.
4. Port maintenance/repair state transitions with audit-before-transition semantics, evidence digests, approval and KRP-019 authorization; no executor means no action.
5. Add Tauri health/telemetry commands and migrate Python diagnostics/health/maintenance callers only after parity.
6. Run health/probe fault tests, telemetry privacy tests, startup nonce/revision/PID mismatch and clean-shutdown tests, Windows path/reparse/atomic-write tests, Supervisor authentication/replay/ACL tests and full Rust gates. None has run in this session.

No Windows service, Supervisor trust anchor, audit journal, deployment store, log file or update bundle was accessed. The independent `kse-supervisor` remains the only privileged activation/recovery authority. KRP-026 remains in progress.
