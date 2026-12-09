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

## 9. KRP-026 implementation progress — updated 2026-12-09

Implemented:

- Added `kira_app::startup_health::StartupHealthRuntimeService` and `StartupHealthHandle`. The service reads the launch context (`KIRA_STARTUP_GUARD_DIR`, `KIRA_STARTUP_HEALTH_FILE`, `KIRA_STARTUP_NONCE`, `KIRA_STARTUP_REVISION`) during recovery and fails closed on partial/invalid context. No guard environment means an explicit disabled mode.
- The host must call `mark_healthy` only after its first event-loop health point and `mark_clean_shutdown` only after `Runtime::shutdown` has completed. Runtime stop records whether the service reached `Healthy`: a pre-healthy stop enters `RuntimeStopped`, while a healthy stop enters `HealthyRuntimeStopped`; only the latter permits writing `CLOSED.txt`. The service deliberately does not mark the app healthy merely because Runtime services started. **This host call site is not wired yet.**
- `HEALTHY.json` contains the launcher's expected status/nonce/revision/PID/parent-PID/timestamp fields. Parent-PID lookup now fails closed when the OS query returns no value; the app no longer substitutes its own PID as a false parent identifier. The parent PID is queried from the OS; the timestamp is UTC RFC3339. The file is written through a create-new temporary file, flushed, atomically replaced and parent-synced where supported. `CLOSED.txt` contains only the nonce and is written after shutdown.
- Startup guard paths are constrained to the canonical guard directory and exact `HEALTHY.json` target; existing targets must be regular files, while symlink/reparse points, directories and other special files are rejected before a temporary file is created. Nonce/revision lengths and hexadecimal syntax are validated before any write. Atomic-write regressions verify stale temp collisions preserve both the stale temp and prior marker.
- Health probe configuration is validated at the boundary: component IDs must be safe identifiers of at most 128 bytes, timeouts must be between 50 ms and 60 s, reason codes must be uppercase identifiers of at most 64 bytes and confidence must be 0..=1000. External queue depth is capped at 1,000,000; external metric names use the same 128-byte identifier bound and metric units are limited to 32 safe ASCII bytes.
- Health probe unregister serializes with the health-check gate, so a probe captured by the current snapshot cannot be removed/replaced just before its worker begins.
- Health checks revalidate Runtime readiness before each probe dispatch; once shutdown enters `Stopping`, remaining callbacks in a captured snapshot are not started. Concurrent checks return a stale prior snapshot only while Runtime remains `Ready`; after shutdown starts they return `NotReady` instead of stale `Healthy`.
- Health probe threads now have an exit guard. Normal exit or unwind clears stale busy state; a later health check reports `PROBE_WORKER_EXITED` instead of reporting a dead worker as permanently busy.
- Health observations preserve timing evidence: a timeout reports its configured deadline duration, while invalid/panicked completions report the worker's measured elapsed duration rather than zero.
- Added `kira_app::CrashEvidenceRuntimeService`/`CrashEvidenceHandle`. One bounded worker consumes a bounded queue; panic-hook producers use non-blocking `try_send`, overflow is counted, sink panics are isolated, and the process-wide hook records only sequence/time, sanitized thread name, payload kind and a source-location-present bit—never panic text, source path or line contents. Runtime recovery is side-effect free; the queue worker and global hook are created during `Service::start`, so another service's recovery failure cannot orphan a worker or install a process-global hook prematurely. After queue shutdown, the panic hook forwards to the previously installed process hook rather than silently consuming later panics.
- `kira_voice_runtime::PiperProcessBackend` now has an optional non-blocking child-exit observer. Natural exits and startup/cancellation/explicit kill-and-wait paths report the optional exit code; panics inside the observer are isolated. This crate remains decoupled from `kira_app`. `VoiceRuntimeService` now supports an observer-aware TTS factory, injects a callback that records `piper_python_host` exits through `CrashEvidenceHandle`, and declares a Runtime dependency on `crash_evidence` so Voice tears down before the evidence queue. The concrete production TTS factory still needs to adopt this builder and pass the observer to `PiperProcessBackend::with_exit_observer`.
- `kira_host::Host::start` registers a Runtime-owned `CrashEvidenceRuntimeService` without installing the process-wide panic hook during recovery/startup. `kira-hostd` installs a fixed redacting fallback before `Host::start`, covering panics during host construction. After the Runtime-owned evidence queue is ready, it installs the Crash Evidence hook; panic payload text is never printed, the fallback uses best-effort stderr writes and cannot panic if stderr is unavailable, and post-shutdown panics are forwarded only to that fallback. The hook emits metadata-only JSON lines to stderr. The stdio host's event-drain worker observes stdin EOF, records a typed `NativeWorkerExit` with `worker_name=host_event_drainer`, and signals completion before Runtime shutdown. The main thread waits up to 250 ms; if the worker is blocked on stdout its JoinHandle is detached so host shutdown remains bounded. A stdio-daemon integration regression checks the emitted exit code and no-payload kind.
- Added typed `CrashEvidenceKind::NativeWorkerExit` and `CrashEvidenceKind::ChildProcessExit` events with optional integer exit codes. `CrashEvidenceQueue` and `CrashEvidenceHandle` expose non-blocking `try_record_worker_exit`/`try_record_process_exit` methods; handle-level producers use `try_lock` and return the typed `QueueBusy` envelope instead of waiting on Runtime state. Child-process identity is serialized in its own optional `process_name` field and native worker identity in optional `worker_name`; `thread_name` always remains the reporting thread. Path-like process and worker names are redacted. Credential-marker scanning builds only a 256-character lowercase prefix and emitted names remain capped at 64 characters, avoiding unbounded temporary allocations for oversized caller-supplied names. Both new identity fields default to `None` when reading older JSONL records. Tests cover both exit kinds/exit codes, process-name redaction and the `QueueBusy` safe error code/message. `DiagnosticsRuntimeService::with_crash_evidence` now wires Health Probe worker exits into the Runtime-owned queue. Diagnostics declares a dependency on `crash_evidence`, ensuring the queue starts first and stops last. During stop it sends an explicit command to each probe worker and waits up to 100 ms for normal exits; the exit record is offered before the worker is marked not alive. A callback stuck beyond the grace is not forcibly terminated, and its eventual exit evidence may be missed after Crash Evidence shutdown. The integration test verifies delivery on unregister and actual Runtime shutdown. `MemoryEmbeddingBinding::with_crash_evidence` optionally catches provider panics, returns only a generic error to the caller and records a typed `NativeWorkerExit` without forwarding panic text. A regression exercises this path through the Runtime-owned queue. `MemoryEmotionServices::with_crash_evidence` also injects the Runtime queue into the observation worker; a failed worker join records `memory_worker`, and the Memory service declares its dependency so it stops before Crash Evidence. A regression verifies the typed exit and dependency. Health Probe, Memory Embedding and Memory observation worker exits are now integrated; other native worker and child-process call sites still need integration.
- `kira_host::Host::start` now registers `DiagnosticsRuntimeService` with the Runtime-owned Crash Evidence handle and exposes `DiagnosticsHandle` to the host. A critical read-only `character_profiles` probe checks that the active profile can be read; unavailable storage reports `UNKNOWN/PROFILE_UNAVAILABLE`. Service registration order places Diagnostics after character profiles and before sessions, so shutdown stops Diagnostics before profile storage and Crash Evidence. An integration regression checks the host health snapshot and stopped phase.
- New `CrashEvidence` JSONL records add `kind`, optional `process_name`, optional `worker_name` and optional `exit_code` with serde defaults. Native worker/process exits use `PanicPayloadKind::None`, distinct from panic payloads. The canonicalization boundary keeps `process_name` exclusive to child-process exits and `worker_name` exclusive to native-worker exits, while the reporting `thread_name` remains separate. The JSONL persistence regression round-trips both a child-process record with distinct `process_name` and a native worker record with distinct `worker_name`; both preserve the reporting `thread_name` and exit code. A compatibility regression test verifies records written by the prior schema (without those fields) still deserialize as `Panic` with `process_name=None`, `worker_name=None` and no exit code.
- Added `JsonlCrashEvidenceFileSink` for durable metadata-only JSONL persistence to a caller-preopened ACL-restricted file. It enforces a hard configurable ceiling up to 16 MiB, rejects zero and over-16-MiB configured limits, already oversized files and incomplete trailing JSONL records on reopen, supports reopening and appending only when the previous JSONL ends at a newline boundary, deserializes every existing line as `CrashEvidence` before accepting the file, seeks to offset zero independent of the incoming handle cursor, syncs each record, checks the actual file size against its tracked size before every write, and latches a terminal failure after external modification or I/O errors. Caller-supplied evidence is sanitized and canonicalized by event kind at queue admission and before persistence: Panic records cannot carry process/worker identities or exit codes, while native/child-process exits always use no-payload/no-source-location fields. Path-like or credential-bearing names become the generic `worker` label. The host still must create the file securely with read/append access, choose its app-data path/ACL and wire this sink into the Runtime.
- Added `kira_core::JsonlTelemetryFileSink` and `install_jsonl_file_sink`. Each event is re-sanitized before JSON serialization, the JSONL file has a hard 16 MiB ceiling, each record is synced, incomplete trailing JSONL records are rejected on reopen, complete JSONL files can be reopened and appended safely after restart, every existing line must match the bounded `RuntimeEvent` shape (required text fields, finite nonnegative duration, bounded trace ID/details and two-string detail pairs); reopen validation starts from offset zero independent of the incoming handle cursor; cap/I/O/external file-size mismatch failures latch the sink closed and are exposed through a sink-failure counter. Callback panics are caught by the same dispatch helper, increment the counter, and do not stop delivery of subsequent events. `serde_json` is now a production dependency. Tests cover one-record capacity, redaction and rejection of zero, over-16-MiB and oversized-existing-file limits. The host still must securely create the file with read/append access and install the sink.
- Crash evidence shutdown now closes admission with a sequentially consistent in-flight producer gate, waits for already-admitted producers before enqueueing the ordered Stop marker, and is bounded by `CRASH_EVIDENCE_SHUTDOWN_TIMEOUT` (2 seconds by default). `shutdown_timeout` supports shorter fault tests; after a deadline, the worker handle is detached and queued evidence may be abandoned. Rust cannot forcibly terminate a permanently blocked sink callback.
- Shutdown timeout calculations for Crash Evidence and telemetry use elapsed-time subtraction rather than adding an arbitrary `Duration` to `Instant`, avoiding overflow/fallback-to-immediate-timeout behavior for very large durations.
- Telemetry sanitization now covers punctuation-wrapped paths from arbitrary absolute Unix roots, home/dot-relative paths, Windows paths, common provider-token prefixes, punctuation/quoted tokens, complete quoted Unix/Windows paths with spaces, compact JWTs, Basic/Bearer authorization credentials, URL userinfo credentials, camelCase API/private/signing keys, provider-specific `*_key` aliases, passphrases, cookies and complete PEM blocks; incomplete PEM blocks fail closed through the end of the field if no END marker is present. Secret-key values in quoted multi-word JSON/Bearer forms are consumed as a whole. Text limits are byte-accurate and preserve UTF-8 boundaries (including Persian text); details and queue length remain bounded.

**Seventy-one new regression tests are authored, 0 run**: 3 startup-handshake tests plus 1 parent-PID lookup failure test, 1 pre-healthy shutdown rejection test and 1 stale-temporary atomic-write collision test; 1 non-regular Startup Health marker target rejection test; 1 Startup Health safe-error-envelope mapping test; 1 probe configuration/result boundary test; 1 probe/unregister race test; 1 shutdown-during-health-check dispatch test; 1 concurrent-check stale-snapshot rejection test; 3 worker-exit/disconnected-channel tests; 6 crash-queue/hook regression cases including drain/idempotence, unresponsive-sink deadline, maximum-duration timeout, admitted-producer ordering, sink-panic isolation/continued processing and panic-payload privacy; 1 side-effect-free CrashEvidence recovery lifecycle test; 1 post-shutdown panic-hook fallback test; 1 Health Probe worker-exit/Crash Evidence Runtime integration test; 1 Memory Embedding provider-panic/typed worker-exit integration test; 1 Memory observation-worker join-panic/typed-exit dependency test; 1 bounded Diagnostics shutdown with an unresponsive probe callback test; 1 stdio host event-drainer bounded-shutdown/typed-exit integration test; 1 Host Diagnostics composition/character-profile health-probe lifecycle integration test; 1 CrashEvidenceHandle pre-start panic-hook-install rejection test; 1 fixed redacted panic-fallback output test; 1 non-panicking fallback I/O-error test; 1 Piper child-exit observer exit-code test; 1 Piper child-exit observer panic-isolation test; 1 Voice-to-Crash-Evidence Piper exit delivery/dependency-order test; 1 typed worker/child-process exit evidence test; 1 nonblocking handle lock-contention/`QueueBusy` contract test; 1 caller-supplied CrashEvidence kind/field canonicalization test; 2 private-path tests; 1 complete quoted path-with-spaces redaction test; 1 quoted provider-token test; 1 arbitrary-field provider-token test, 1 Google AI Studio API-key test; 1 Tavily API-key test; 1 URL userinfo credential test; 1 complete multiline PEM-key block test; 1 complete JSON/Bearer secret-value test; 1 Basic-authorization credential test; 1 bounded JSONL crash-evidence persistence/capacity test; 1 JSONL crash-evidence external-file-modification fail-closed test; 1 crash-evidence incomplete-trailing-record rejection test; 1 crash-evidence JSONL reopen/append recovery test; 1 crash-evidence malformed-existing-record rejection test; 1 bounded redacted JSONL telemetry persistence/capacity test; 1 telemetry JSONL invalid-limit/over-16-MiB/oversized-file rejection test; 1 telemetry JSONL external-file-modification fail-closed test; 1 telemetry incomplete-trailing-record rejection test; 1 telemetry JSONL reopen/append recovery test; 1 telemetry malformed-existing-record rejection test; 1 typed safe-envelope mapping test for CrashEvidence file-sink errors, including malformed-existing-record rejection; 1 legacy CrashEvidence JSONL compatibility test; 1 typed safe-envelope mapping test for telemetry sink errors; 1 telemetry sink-panic isolation/failure-counter/continued-dispatch test; 1 camelCase key test; 1 compact-JWT test; 1 passphrase/cookie/signing-key test; and 1 maximum-duration telemetry flush test. The existing payload-bound test was also extended with Persian UTF-8 assertions. The count and source commits are maintained in `rust/PROJECT_TRACKER.md`.

Rust build, formatting, clippy and test execution remain unavailable in this implementation environment (no local checkout or Cargo/rustc toolchain); GitHub Actions were not run. No Windows service, Supervisor trust anchor, audit journal, deployment state, log file or update bundle was accessed.

### Remaining KRP-026 acceptance

1. Wire `StartupHealthHandle` to the actual Tauri first-event-loop and final shutdown paths. The current `ui-spike/src-tauri/src/main.rs` still does not construct `kira_app::Runtime` or send launcher health/clean-shutdown signals.
2. Both bounded JSONL sinks are implemented, but neither is yet opened under the app-data ACL or wired into Runtime/Tauri. The host must securely create/open the files and install both sinks; fault-test disk-full, cap exhaustion, durable flush, restart/reopen and path/ACL behavior.
3. Health Probe, Memory Embedding, Memory observation, stdio host event-drainer and the Voice Runtime observer path are implemented. The concrete production TTS factory must still adopt the observer-aware Voice builder and supply `PiperProcessBackend::with_exit_observer`; wire remaining native-worker and supervised child-process teardown/completion paths and verify delivery/exit codes.
4. Implement the typed authenticated KSE Supervisor IPC client using the existing protocol; keep activation, trust-anchor and protected deployment authority in the independent Supervisor.
5. Port maintenance/repair state transitions with audit-before-transition semantics, evidence digests, approval and KRP-019 authorization; no executor means no action.
6. Add Tauri health/telemetry commands and migrate Python diagnostics/health/maintenance callers only after parity.
7. Execute Rust format, clippy, unit/integration/property/fault tests; then owner-run Windows path/reparse/atomic-write, Supervisor authentication/replay/ACL and service-install/recovery drills. None of these gates has run in this session.

No privileged operation or update was performed. The independent `kse-supervisor` remains the only privileged activation/recovery authority. KRP-026 remains in progress.
