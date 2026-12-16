# Rust Migration Archive — Execution, Diagnostics and Acceptance

> Consolidated KRP-025 through KRP-029 preflight and implementation records. The records are historical evidence and do not replace current acceptance testing.


---

# Source: `rust/docs/KODE_EXECUTION_PREFLIGHT_KRP-025_2026-12-08.md`

# Kode Execution Migration Preflight — KRP-025

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-025 implementation is not started. KRP-005 and KRP-011–019 Runtime/RunStore/ACI/identity prerequisites remain open.
**Execution:** Source inspection only; no project workspace, source file, process, command, checkpoint, dependency or lockfile was changed; no tool/process/test/Cargo command or Action was executed.

## 1. Current execution owner

Kode is currently a Python autonomous coding engine coordinated by the Harness:
- kira/auto_agent.py owns the project-copy workspace, mission checkpoint, file tools, AST map, plan/check/review gates, diff/fingerprint tracking, action history, model messages and tool-error handling.
- kira/harness/kode_loop.py owns the actual model/action/finish-gate loop. It selects allowed tools, executes actions, records each turn/action through the mission recorder, enforces plan/check/review gates and checkpoints after every step.
- kira/harness/kode_profile.py instruments AutoAgent so RunStore records mission start, model turns, actions, approvals and outcome. This is currently an adapter around a Python loop, not Rust-owned execution.
- kira/auto_agent_workspace.py defines the workspace safety, plan/review parsers, file bounds, run/shell policy and tool schemas.
- kira/auto_agent_process.py runs bounded subprocesses, drains bounded output, enforces timeout and terminates the process group on stop.
- kira/auto_agent_workspace.py and kira/auto_agent.py maintain snapshots, before hashes, changed paths, review fingerprints and checkpoint restore.
- kira/code_agent.py is a separate read-only project analysis/edit-proposal assistant. It has no filesystem write or shell capability and must not be conflated with autonomous Kode execution.

## 2. Current Kode safety contract

### Workspace boundary
- Autonomous work is performed in a mission workspace copy, not by directly mutating the selected original project.
- Paths are resolved under the workspace root; traversal, symlinks and sensitive files/directories are rejected or skipped.
- The project tree/AST map is bounded; reads and search results are bounded and redacted.
- Writes/replacements require a prior evidence-based plan and the target file to have been read; path and content bounds are enforced.
- The mission records a pre-change snapshot and detects changes made outside the controlled file tools.

### Tools and process execution

The current tool set includes plan, list, map, diff, git, lint, review, memory, read, search, write, replace, delete, run, shell and finish. The exact tool surface is declared in AutoAgent; it is not an unrestricted command executor.

- Read-only mode exposes discovery tools only and cannot mutate project state.
- run accepts only a restricted Python-check command argument list (unittest, pytest, compileall and py_compile), never an arbitrary shell string.
- shell invokes the bounded PowerShell path and requires the user's explicit approval every time.
- deleting an entire folder also requires explicit approval.
- all Kode execution paths, including pre-plan AST mapping, pass through the app-level ToolRegistry execution guard; tools_mode=off and restricted modes must apply equally to run, shell and file edits.
- process execution uses a scrubbed environment, bounded output, timeout and process-group termination; it must not orphan children.

### Evidence and finish gates

Kode does not treat tool success as task success:
- A plan records observable success criteria and per-step postconditions.
- Dependencies prevent later steps from running before earlier prerequisites are done.
- Every tool result is marked for semantic review; a step is satisfied only when evidence quotes are present in the real tool output.
- A dirty workspace cannot finish until it has an evidence-based plan, successful checks and a review of the current diff/fingerprint.
- If external commands modify the workspace, plan/check/review gates are invalidated.
- On resume, the workspace is re-snapshotted; any changed files invalidate stale plan evidence, and every resumed mission must rerun checks and review even when no file changed.
- Final goal review is separate from step review; the agent cannot claim completion if final criteria are not proven.

Budgets currently include a maximum of 40 steps, a 120-second process timeout and bounded finish-gate retries. These are product semantics and must become explicit typed Runtime budgets, not scattered Python constants.

## 3. Current persistence

AutoAgent writes checkpoint.json in its mission session directory. The checkpoint stores bounded mission messages, step count/log/run history, workspace path and baseline/current fingerprints, plan/check/review flags, read evidence/ranges, action history, stats and related resumable state. Writes are atomic.

On restore, Kode validates the workspace path, compares the current workspace snapshot to the checkpoint, captures external baselines for changed paths, invalidates the plan when workspace drift is detected and always clears check/review success so they must run again.

RunStore records coarse Run lifecycle/turn/action/approval transitions through kode_profile, while detailed workspace/checkpoint metadata remains in the session directory. KRP-015 owns durable metadata migration. Project files, generated artifacts and diffs must remain in the project workspace/artifact owner, not be copied wholesale into RunStore.

## 4. Target Rust Runtime boundary

Rust Runtime owns the Kode mission state machine and model/action loop through the same Harness Run engine from KRP-014. Kode is a profile/strategy over the one Run lifecycle, not a second scheduler or agent runtime.

Required Rust-owned responsibilities:
- mission admission and explicit character/session/workspace/revision scope;
- plan validation, dependency graph, step status/attempt/review state and final-goal verification;
- tool/capability dispatch through KRP-019's single catalogue and broker;
- workspace root policy, path canonicalization, sensitive-file exclusion and snapshot/fingerprint lifecycle;
- bounded file reads/search/AST map and controlled write/replace/delete use cases;
- process execution request construction, allowed command grammar, worker isolation, budgets, cancellation and result collection;
- explicit approval for shell and destructive operations, with one-shot tickets bound to exact command/args/workspace fingerprint/policy version;
- checkpoint/restore/recovery through the existing RunStore/Run document APIs from KRP-015;
- diff/review/check evidence, gate invalidation on external mutation and verified final outcome;
- typed progress, cancellation and terminal events through KRP-016.

Language-specific tools (Python checks, Rust cargo, Node/TypeScript, build/test adapters) are explicit typed capabilities with their own command schemas, allowed working directories, environment, timeout, output limits and verification contract. Do not expose a generic arbitrary shell string to React or the model.

## 5. Migration sequence

1. KRP-011–019 establish shared IDs, clock/deadline/cancellation/events, one Harness Runtime, durable RunStore, identity and ACI broker.
2. Move workspace canonicalization/snapshot/path policy to a Rust domain service; keep Windows filesystem operations behind Tauri/native adapters.
3. Port plan/step/dependency/review/final-goal state into the single Rust Run engine. Reuse the current validated plan and evidence rules.
4. Port Kode's model/action loop into the one Rust Harness Runtime; use ModelGateway and CapabilityRegistry ports rather than a second Python router/ToolRegistry.
5. Port bounded file and AST tools as explicit workspace capabilities. Preserve the workspace-copy boundary and never write directly to the original project by default.
6. Port run/shell/delete as typed process capabilities with strict command allowlists and approval. Keep the existing worker isolation/process broker as the only process owner.
7. Move checkpoint metadata into the RunStore/Run documents using KRP-015 versioned atomic APIs; retain workspace files/artifacts and backup/restore semantics.
8. Integrate check/review/final-goal gates and invalidation on external changes; ensure resume always re-runs checks and review.
9. Adapt the UI to submit a Kode Run and render typed progress; remove Python AutoAgent/kode_loop only after parity and recovery tests pass.
10. Keep read-only CodeAgent as a separate user-facing use case only if explicitly in scope; do not silently give it write/shell powers as part of this migration.

## 6. Required correctness/security tests

- workspace copy is isolated from original; no path traversal, symlink escape, junction/UNC/device path or sensitive file read/write;
- read-only mode has no mutation capabilities; all tool paths pass the same ACI guard;
- write/replace requires plan and read evidence; delete folder/shell require explicit user approval each time;
- command parser rejects shell metacharacter/string bypass, unlisted executable/args, unsafe cwd and environment leakage;
- process timeout/cancellation kills full child tree, drains bounded output and does not report success for a terminated process;
- plan schema, step dependency, attempt count, duplicate tool call and no-blind-repeat behavior;
- review requires exact evidence from real output; model-invented or missing quotes cannot mark a step complete;
- workspace mutation outside file tools invalidates plan/check/review fingerprints;
- resumed mission always re-runs checks and review; no stale success survives crash/restart;
- checkpoint bounds, atomic write, corrupt checkpoint preservation, workspace mismatch and interrupted restore;
- RunStore sequence/idempotency/approval consistency and no second scheduler/RunStore/loop;
- per-character/session isolation for Kira/Ren/Mika and cross-workspace denial;
- final success is impossible until all final criteria are proven by a separate goal review.

## 7. Verification boundary

Reviewed: Harness Kode loop/profile, AutoAgent, AutoAgent process runner, workspace safety/parser module, CodeAgent, TaskStore plan/step semantics and existing RunStore integration.

No workspace was copied or modified, no command was executed, no review/test was run and no checkpoint was opened from the owner's machine. This preflight does not certify the current Windows process isolation or restore behavior. KRP-025 implementation remains ordered after KRP-011–019 and gated by KRP-005.

**No project files or user workspaces were modified.**


---

# Source: `rust/docs/DIAGNOSTICS_SUPERVISOR_PREFLIGHT_KRP-026_2026-12-08.md`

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

### Remaining KRP-026 acceptance — refreshed 2026-12-12

1. **Startup Health/Tauri lifecycle is implemented in source.** Tauri starts the real Host and Runtime from its resolved app-data directory; on `RunEvent::Ready` it performs a full Diagnostics health check and writes the nonce/revision-bound healthy acknowledgement only for an overall HEALTHY result. On exit it stops/joins the event drainer, closes Host, shuts down Runtime, then writes the clean-shutdown acknowledgement. Both hosts refuse the clean acknowledgement if event-drainer teardown fails. The Host startup lifecycle regression is authored but unrun.
2. **Durable sinks are wired in source.** Tauri securely opens both Crash Evidence and telemetry JSONL files and calls `Host::start_with_file_sinks` with the 16 MiB ceiling. Windows uses an atomic owner-restricted DACL for new files, no-reparse pinned handles, token-owner verification and existing-file DACL hardening; Unix uses `O_NOFOLLOW`, regular/single-link checks and mode 0600. Append/reopen, link and ACL tests are authored but unrun.
3. **Known active native worker/child-process paths are wired in source.** This includes Health Probe, Memory Embedding, Memory observation, stdio Host event drainer, Piper, Sherpa ASR worker/IPC reader/child, Kode command child/stdout/stderr workers and Kode run worker, Chat request worker, Brain reflection worker, Voice event poller, device inventory, capture, microphone test, voice route-open, file-ASR worker/reader/child and model installer. The MCP stdio transport remains a library-only surface with no active Host call site. ASR/Kode/Voice/Host durable-sink regressions are authored but unrun.
4. **Typed KSE Supervisor integration is implemented in source.** Windows health uses SCM PID lookup plus the existing authenticated named-pipe client, validates the protocol/health profile and persisted audit envelope, and exposes allowlisted fields via `supervisor.status`. Rollback and activation are fixed-operation adapters in the same KRP-019 Catalogue/Authorizer/ExecutionBroker as Kode; both require Protected permission, explicit current-message intent and one-shot owner approval bound to exact arguments. Activation retains the Supervisor's own Administrators-token check. Candidate `report-health` remains launcher-only; no raw pipe or direct Tauri mutation command exists.
5. **Python caller cutover audit (2026-12-12):** scanned all 55 Python files and the KSE path inventory. No Python KSE health/maintenance/crash-diagnostics/startup-health runtime module or import callsite remains; `kira/kse` contains only JSON schemas. `dependency_health.py` is a package checker, `runtime_logging.py` is the Rust emotion-event logging bridge, and `rust/memory_engine/src/python/maintenance.rs` is Rust-backed. The current source-tree caller cutover is complete; no Python KSE authority remains to remove. Preserve the independent Supervisor as the sole privileged deployment authority.
6. **Tauri diagnostics commands are implemented in source:** `diagnostics.snapshot`, `telemetry.status`, bounded `telemetry.flush` and `supervisor.status`; Help/Diagnostics displays aggregate telemetry and authenticated Supervisor health. Python diagnostics/health/maintenance caller cutover is complete at the current source-tree level; no active Python KSE callers remain.
7. **Execution gates remain outstanding:** Rust formatting, Cargo unit/integration/property/fault tests, Clippy, frontend typecheck/build, Tauri compile and Windows path/reparse/ACL/Supervisor authentication/replay/service-install/recovery drills have not run in this implementation environment. Per user instruction, Windows is assumed available and is not treated as a planning blocker; no test or build success is claimed.

No privileged operation or update was performed. The independent `kse-supervisor` remains the only privileged activation/recovery authority. KRP-026 remains in progress.


---

# Source: `rust/docs/DIAGNOSTICS_RUNTIME_KRP-026_IMPLEMENTATION_HANDOFF_2026-12-10.md`

# KRP-026 — Diagnostics, Telemetry and Crash Evidence Handoff

**Status:** implementation in progress; production file creation, Windows ACLs, Tauri wiring and target-Windows verification remain open.  
**Branch:** `new-main`  
**Owner:** `@ChatGPT`

## Existing Runtime owners

- `kira_app::DiagnosticsRuntimeService` owns bounded health probes, snapshots, fault/event/metric histories and metadata-only telemetry.
- `kira_app::CrashEvidenceRuntimeService` owns one bounded queue/worker and the optional process panic hook. Worker and child-process exit evidence carries sanitized names and optional exit codes only.
- `kira_app::StartupHealthRuntimeService` owns the nonce/revision-bound launcher handshake. A clean-shutdown marker is written only after a successful healthy acknowledgement and orderly teardown.
- `kira_core::telemetry::JsonlTelemetryFileSink` and `kira_app::crash_evidence::JsonlCrashEvidenceFileSink` validate existing JSONL records, cap file size, sync each append, reject incomplete/malformed tails and latch closed on external file modification or write failure.

## This continuation

- `rust/kira_host/src/bootstrap.rs` now exposes `Host::start_with_crash_evidence_sink` so the desktop shell can supply a durable, host-created sink instead of writing crash evidence to stderr.
- `Host::start_with_file_sinks` accepts pre-opened Crash Evidence and telemetry file handles, validates/installs the bounded JSONL sinks and starts the same single Runtime. The caller must open those handles with restrictive platform ACLs before passing them; the host does not silently create permissive files.
- `rust/kira_host/tests/bootstrap.rs` adds `host_wires_a_bounded_jsonl_crash_evidence_file_sink`, verifying a typed native-worker exit is persisted as a valid JSONL record during orderly Runtime shutdown.

Source commits for this continuation:
- `be2869f040f6d88fc3f399e9fbedf25d75f21715` — injectable Crash Evidence sink and file-backed host startup.
- `069b2a2412328cc5db86f4c623909d8ae93518d0` — host file-sink persistence regression.

## Verification status

The new host regression is authored but not executed. No Rust/Tauri build, Clippy, formatting, Windows ACL, WebView or desktop lifecycle result is claimed. The local environment still has no Cargo/rustc checkout; GitHub Actions have not been dispatched for this task.

## Remaining acceptance

1. **Implemented (source, 2026-12-12):** `ui-spike/src-tauri/src/data_dir.rs::open_diagnostics_file` creates/opens append-only diagnostics handles. Windows uses `CreateFileW` with `FILE_FLAG_OPEN_REPARSE_POINT`, atomically applies a protected owner/SYSTEM/Administrators DACL on creation, validates the opened handle is a regular single-link non-reparse file, verifies ownership before re-locking an existing file's DACL, and checks every parent component for reparse points. Unix uses `O_NOFOLLOW`, rejects non-regular/multi-link targets and enforces mode `0600`. Unsupported targets fail closed.
2. **Implemented (source, 2026-12-12):** Tauri startup now opens `diagnostics/crash-evidence.jsonl` and `diagnostics/telemetry.jsonl` through the secure helper and starts the actual Host using `Host::start_with_file_sinks` with a 16 MiB cap. Startup errors still use the fixed redacted failure notice; no permissive fallback sink is selected.
3. **Partially completed (source-only, 2026-12-12):** Host now exposes `telemetry.status` through the existing Tauri generic dispatcher; it returns only aggregate dropped-event and sink-failure counters, never raw records. The Help/Diagnostics Settings panel displays those counters and includes them in the redacted export. Host regression authored; no compile/runtime check. The health snapshot remains `diagnostics.snapshot`.
4. **Completed in source (2026-12-12):** production Piper, Sherpa ASR worker/IPC reader/child, Kode run worker/command/stdout/stderr, Chat request, Brain reflection, Voice event poller, device inventory, capture, microphone test, voice route-open, file-ASR worker/reader/child and model-installer exits now feed the bounded Crash Evidence queue. Existing Diagnostics, Memory, stdio Host event-drainer and Piper observers remain wired. Tests were added for ASR child/worker exit, Kode child/reader exits, Voice worker evidence and Host durable worker-exit persistence.
5. **Implemented in source (2026-12-12):** added a typed read-only KSE Supervisor health client. On Windows it queries SCM for the service PID, connects through the existing authenticated named-pipe client, validates the fail-closed health profile and persisted `SUPERVISOR_DECISION` audit event, and exposes only allowlisted health fields through `supervisor.status`/Settings. `supervisor.rollback` and `supervisor.activate` are now registered in the same Catalogue, Authorizer and ExecutionBroker used by Kode; both are `Protected`, intent-gated, one-shot owner-confirmed and marked as verified side effects. Their fixed-operation adapters validate the Supervisor's persisted-before-ack audit event and allowlisted result status. Activation additionally retains the Supervisor's independent Windows Administrators-token check. Candidate `report_health` deliberately remains launcher-only because it may be sent only after the launcher's authenticated startup handshake/crash-window policy; it is not exposed to Kode or UI. No raw IPC or arbitrary pipe operation is exposed.
6. Run format, host/app/workspace tests, Clippy, Tauri compilation and launcher/WebView shutdown acceptance. Per user instruction (2026-12-12), Windows availability/ACL behavior is assumed available and is not a planning blocker; automated Windows execution is still not claimed.
7. Only then mark KRP-026 complete and cut over the Python diagnostics/health/maintenance callers after parity.

## Rollback

Revert only the KRP-026-owned sink injection and host tests together. The new API accepts already-open handles and does not change user data or create log files by itself. Do not revert concurrent KRP-014/015/017 or KRP-019 work.

## Implemented slice — aggregate telemetry status IPC (2026-12-12)

- Added read-only `telemetry.status` to the existing Host diagnostics dispatcher. The response contains only `dropped_events` and `sink_failures` counters from `kira_core::telemetry`; it exposes no event records, payloads, paths or credentials.
- Added the empty v1 payload schema and typed Settings domain command. The existing generic `kira_host_dispatch` Tauri command carries it, so no new native privilege or Tauri shim was required.
- Help/Diagnostics Settings now loads and displays the two aggregate counters and includes the snapshot in its redacted diagnostics export.
- Added Host regression `host_exposes_only_aggregate_telemetry_counters`, asserting both counters are numeric and raw event/record collections are absent.
- Commits: Host command `cc77e30b17bf1516c010b696c5c11d1629dfd6f7`; IPC schema `bf83c9b55425cbad4b8dd3222699f5ac518a9d6c`; domain type `3fe526f37e3cc8b4da601290ad7b4f366687ad5b`; Settings panel `0d804b4e79dce53f808533f722d92c809a711616`; Host test `cc38276ab78b867aecab114bbe03d4f2f265b1d9`.
- Verification: schema JSON parsed and source readback confirmed command, schema, UI and test wiring. Cargo tests, frontend typecheck/build and Tauri/Windows execution were not run; no Actions were triggered.

## Implemented slice — secure durable diagnostics file creation and Tauri wiring (2026-12-12)

- Added Windows-only `windows-sys = 0.61.2` APIs to the Tauri host and `libc` for Unix no-follow opens.
- The file creator applies the protected `D:P(A;;FA;;;OW)(A;;FA;;;SY)(A;;FA;;;BA)` DACL atomically for newly created Windows logs. Existing logs are opened without following the final reparse point, rejected if a reparse point, directory or hard-linked file, checked against the current process token owner, then re-ACL'd through the pinned handle before any append.
- Parent directories are checked component-by-component; Windows opens each directory with `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS` and rejects reparse components. Unix uses `O_NOFOLLOW`, single-link regular-file checks and mode `0600`.
- The Tauri process now creates/opens both durable JSONL files and passes them to `Host::start_with_file_sinks` with the existing 16 MiB ceiling. There is no stderr or permissive file fallback for durable sinks.
- Added append/reopen, symlink, hard-link and Windows DACL regression coverage, including re-locking an existing file.
- Verified latest source commits: secure file helper and Windows ACL hardening `1eb54c7b6457daaf51fb5d591f6c97dfaf4a0230`; Tauri dependency and startup wiring `54a5eee2038f73cd2f564d0e75e8d1994399af3b`, `19f1e8c438c83ac2f991de65106455913a002c1b`; Host composition `3696fce57016fa0372399b5714037234c6a1f9cb`.
- Verification: source readback only. Cargo/rustc are absent in this execution environment, so no Rust compile, tests, Clippy, Tauri build or Windows runner execution is claimed. No Actions were triggered.

## Implemented slice — native worker and supervised child exit coverage (2026-12-12)

- Sherpa ASR now reports its worker, stdout IPC reader and child-host exit. Child exit codes are captured after wait/reap; observer panics are isolated. `LocalVoiceRuntime` propagates the observer from `VoiceHandle` into the production ASR path.
- Kode process execution now has an observer-aware runner. It reports the command child exit code and both stdout/stderr drain worker exits; the Host wires it to Crash Evidence. The Kode run worker itself has an exit guard.
- Host/app workers now report exits: Chat request worker, Brain model reflection worker, Voice event poller, device inventory, screen capture, microphone test, voice route open, file-ASR orchestration and reader/child process, and model installer. Guards report on normal shutdown and unwind; busy state for file ASR is reset by RAII.
- Host durable-sink regression now checks that device inventory and Voice poller worker exits persist in the Crash Evidence JSONL file. Additional ASR and Kode unit regressions assert typed worker/child records and exit codes.
- Verified latest source commits by file: ASR `b06163f23c59ca036eb62aa5173b92ffc7d045d3`; Kode process runner `31991d6ef991e94da25eed1e599081cd9bc7a312`; Kode adapter `26a0ef27f934fed72a8de1302bbd7789a836ede8`; Host Kode wiring `424e1ce341d0943989effa3d28487882ca11358a`; Voice poller `89c8e259df39fdbc02aabf98ccab2ae8eb484f44`; device inventory `6814730df777dbaa17931fb183b7dda5451c1d1e`; capture `8d70f32bb88c1ce90862bcefdd9736df7576acb5`; microphone test `b66155a1d77043f11a9dea242a5b34a768a4203a`; device/route/file-ASR wiring `13440116823111bca759c14888fe04dc447ae033`; model installer/file-ASR host `69302ea3245bccd83597a47c28e0f2b199a4f5d1`; Chat worker `5c8c3e4013293544355cbfef181edb5564aa3f1f`; Brain reflection worker `12adfb96b949f3bb0e98c2a4ad075c2c49481dfa`.

## Implemented slice — typed authenticated KSE Supervisor health (2026-12-12)

- Added a Windows-only `kse-supervisor` dependency to `kira-host` and a typed, read-only health adapter. It uses the existing SCM PID lookup + `AuthenticatedPipeClient`; the host does not accept a pipe name/PID from an untrusted environment variable.
- The adapter validates protocol/version, READY status, `process_execution=DISABLED`, `deployment_activation=OWNER_ADMIN_ONLY`, `health` capability and the authenticated `SUPERVISOR_DECISION` audit envelope before returning allowlisted fields.
- Added `supervisor.status` to the canonical IPC schema, Help/Diagnostics refresh and redacted export. No raw pipe operation or direct Tauri mutation command is exposed. Fixed rollback/activation operations are reachable only through the shared KRP-019 Kode Catalogue/Authorizer/ExecutionBroker with Protected one-shot owner approval; candidate health reporting remains launcher-only.
- Added `telemetry.flush` with a 2-second bound, typed empty-payload schema, Settings action and Host regression. Help/Diagnostics now has aggregate status, bounded flush and authenticated Supervisor health.
- Verified latest source commits: typed Supervisor module `fc856626a0156afd88c45062ad090f78fe6660f9`; Host module `4d114e29f22f67d76c9d9cfd25464cdc6213d460`; Host diagnostics commands `1a826677758e83be8573fc10b2b444e7abd4203d`; IPC schema `302efbcbf1fc97127f378788aeed27b2c6b142f7`; Settings domain types `c053635eaf1d40b5a616243d32645d98a8c037b0`; Settings UI `0ae809d0fbb482450d4d28a23f44bac04724fea7`; Host integration tests `3696fce57016fa0372399b5714037234c6a1f9cb`.
- Verification remains source readback only. Cargo/rustc are not installed in this execution environment; Rust/Clippy/Tauri/Windows tests have not been run. No Actions were triggered.

## Implemented slice — KSE maintenance transitions through KRP-019 (2026-12-12)

- Registered `supervisor.health`, `supervisor.rollback` and `supervisor.activate` in the existing Kode Catalogue. Rollback and activation use `Permission::Protected`, explicit current-message intent keywords, bounded arguments/output/timeouts and `verifies=true`.
- `KodeService` registers the KSE adapter in the same `ExecutionBroker` as the Kode adapter and shares the same `Authorizer`; Kode's existing paused/confirm/resume flow supplies the one-shot owner approval bound to the exact argument digest. There is no second authorizer and no direct Tauri mutation command.
- The adapter exposes only fixed operations backed by `kse-supervisor::windows_service`; it validates the `SUPERVISOR_DECISION` audit envelope and expected result status before returning. Activation still requires the Supervisor's own Windows Administrators token check.
- `deployment.report-health` remains launcher-only; Kira must not self-assert its own candidate healthy outside the launcher's authenticated startup handshake and crash-window policy.
- Tests authored for Protected/intention-gated capabilities, one-shot approval, strict bundle IDs and audit/result validation. Verified latest source commits: Supervisor capability catalogue/adapter/approval/audit tests `fc856626a0156afd88c45062ad090f78fe6660f9`; shared Kode Authorizer/ExecutionBroker and allowed tool surface `424e1ce341d0943989effa3d28487882ca11358a`.
- Verification: source readback only. No Rust tests, Clippy, Kode approval-flow runtime, or Windows Supervisor service call was executed. No Actions were triggered.

## Python KSE caller audit — no remaining runtime callers (2026-12-12)

- Enumerated the current repository tree: 55 Python files; scanned application Python modules for KSE, health, diagnostics, maintenance, crash-diagnostics and startup-health imports/calls. No Python KSE runtime module or caller exists.
- `kira/kse/` contains versioned JSON schemas only. `kira/dependency_health.py` checks Python package dependencies; `kira/runtime_logging.py` forwards Rust emotion-runtime events into Python logging and is not a KSE Supervisor authority. `rust/memory_engine/src/python/maintenance.rs` is a Rust-backed PyO3 bridge.
- No Python KSE authority was deleted or bypassed as part of this audit. The caller cutover is already satisfied in the current source tree; no further Python removal is warranted.


---

# Source: `rust/docs/PYTHON_APP_AUTHORITY_PREFLIGHT_KRP-027_2026-12-10.md`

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


---

# Source: `rust/docs/DOMAIN_PARITY_KRP-028_IMPLEMENTATION_HANDOFF_2026-12-10.md`

# KRP-028 Domain Parity — Implementation Handoff

**Date:** 2026-12-10  
**Branch:** `new-main`  
**Status:** IN PROGRESS — Research/Skills, Session and Brain behavior contracts authored; no test execution or acceptance claim.  
**Latest source commit:** `96838a292b2ed4ca140d0f06ea6f08af1abf55b0`

## Scope delivered

Extended `rust/kira_app/tests/domain_parity.rs` to six behavior-level integration tests (63 assertion macro invocations in source):

1. `research_success_failure_and_character_session_isolation_cover_kira_ren_mika`
   - Creates separate durable Research sessions for Kira, Ren and Mika using the same session identifier, plus a second Kira session.
   - Records independent source evidence and verifies each scope can open only its own source URLs.
   - Supplies a `file://` result and verifies the invalid provider result is rejected before the Ren session is mutated.
   - Checks topic/status and persisted search evidence per scope.

2. `shared_skills_keep_character_enablement_and_prompt_content_isolated`
   - Installs three instruction-only Skills into one shared library.
   - Applies global enablement, per-character additions and a per-character exclusion.
   - Verifies the resulting Kira/Ren/Mika enablement sets and the actual prompt text, not merely settings metadata.
   - Confirms all three Skills remain in one shared install library.

3. `timeout_cancellation_and_restart_recovery_preserve_research_outcomes`
   - Forces the bounded monotonic-time budget to expire without sleeping and verifies the session pauses with `time_budget`.
   - Cancels a Ren session and verifies the `cancelled` pause state.
   - Drops/reopens the SQLite repository and verifies those states survive; a previously Running Mika session is recovered as Paused because the process-local monotonic instant is not persisted.
   - Resumes and completes the cancelled session, then verifies a late cancellation/begin operation cannot reopen a terminal Done session.

4. `session_authority_keeps_character_conversation_and_request_ownership_isolated`
   - Opens independent Kira, Ren and Mika sessions through the real SessionManager.
   - Binds a conversation to Kira and verifies Ren/Mika cannot read or mutate it.
   - Attempts a character/session scope spoof and confirms indistinguishable NotFound.
   - Verifies one-live-session-per-character and that changing presentation focus does not change request ownership.

5. `brain_runtime_review_reset_and_restart_are_character_scoped`
   - Starts the real BrainRuntimeService in a Runtime and commits one review turn for Kira, Ren and Mika.
   - Verifies each character's durable turn counter advances independently.
   - Resets only Ren and confirms Kira/Mika state remains unchanged.
   - Recreates the Runtime over the same data directory and verifies all three character states survive restart.

6. `emotion_state_is_character_scoped_and_survives_runtime_restart`
   - Starts the real MemoryEmotionServices composition with Kira, Ren and Mika profiles and a deterministic clock.
   - Applies a typed "thank you" user signal only to Kira and checks the relationship projection changes only for Kira.
   - Verifies Ren and Mika retain their independent baselines.
   - Shuts down and recreates the Runtime over the same Emotion/Memory directories, then verifies all three projections recover their expected per-character values.

The file reuses the existing public Research SQLite repository/store, Skills service, SessionManager and BrainRuntimeService APIs. No production code, Python caller, Tauri/Host wiring or other agent's files were changed for KRP-028.

## Verification actually performed

- GitHub branch/file read confirmed the new file exists at the source commit and contains five integration tests with 52 assertion macro invocations.
- Existing Skills unit tests already cover per-character enablement precedence; this new file adds end-to-end shared-library/prompt checks alongside durable Research scopes and lifecycle.
- **No Cargo test, formatter, Clippy or workspace build was run.** This environment has no local Kira checkout or `cargo`/`rustc`. GitHub Actions were not dispatched. The tests are authored, not passed.

Required verification in a Rust environment:
```sh
cargo fmt --all --check
cargo test --locked -p kira-app --test domain_parity
cargo test --locked -p kira-app
cargo clippy --locked -p kira-app --all-targets -- -D warnings
```

## Remaining KRP-028 scope

- Extend behavior contracts across the remaining domains (Chat/Memory/Emotion/Settings/Voice/Vision/Diagnostics/Capabilities/MCP/Host IPC), using each domain owner's existing ports rather than adding duplicate services.
- Add failure/timeout/cancellation/recovery contracts for providers, Chat streams, Runtime shutdown and native worker faults where the real adapters are available.
- Prove cross-session and cross-character isolation through the actual Host/IPC composition, including user data persistence and migration. Current Research/Skills/Session/Brain/Emotion tests are library-level integrations, not full desktop acceptance.
- Run deterministic property/fault tests and the supported workspace suite; include Windows-specific path, SQLite and lifecycle acceptance.
- Coordinate remaining domain slices with their current owners. Do not modify another agent's in-progress implementation or claim parity based only on the six new tests.

## Rollback

Reverting `3a65384b45df782b352351fcba2952911b3265fa`, `c904d8a6aaecdd5211f40ce0ce90943cad99c729` and `b02825980b39183644e76425deafc757c24a0a1e` removes the Emotion test; reverting `96838a292b2ed4ca140d0f06ea6f08af1abf55b0` removes the Session/Brain additions; reverting the original `e71c2408588dd9726eb6d28ca675679065e5b2eb` removes the isolated integration test file. No user data, application state, production routing or legacy implementation was changed.


## Host/IPC Memory isolation slice (ChatGPT, 2026-12-12)

Added `rust/kira_host/tests/domain_parity.rs` with one Host-level integration test. It exercises `memory.add_note`, `memory.list` and `memory.delete_item` through the real Host dispatcher for Kira, Ren and Mika; checks private-note visibility, foreign item-ID deletion refusal, preservation of the owning character's note, and envelope/payload scope-mismatch rejection before write. The test uses an offline News configuration and a temporary Host data directory. Source-only review; Cargo/rustc unavailable, so no test/build/fmt/Clippy result is claimed. Commit: `eafeeab68fc63ee23a0b6efe8d33864f6cf35fc8`.


## Host/IPC Chat history isolation slice (ChatGPT, 2026-12-12)

Extended `rust/kira_host/tests/domain_parity.rs` with a second Host-level integration test. It creates a separate conversation for each built-in character, checks that `chat.list_conversations` exposes only the current character's entries, attempts cross-character `chat.update_conversation` using a known foreign conversation ID, and verifies the owner's title remains unchanged. Follow-up source review corrected the lookup to the actual `id` field emitted by `SqliteChatStore::list_conversations`. Source-reviewed only; Cargo/rustc are unavailable here, so no test/build/fmt/Clippy result is claimed.


## Host/IPC Session ownership slice (ChatGPT, 2026-12-12)

Added `host_session_ownership_rejects_cross_character_close_for_kira_ren_and_mika` to `rust/kira_host/tests/domain_parity.rs`. It creates live Host sessions for Kira, Ren and Mika; attempts to close foreign sessions using each real session ID under the wrong character scope; confirms all remain live; then closes Ren through its owner and verifies Kira and Mika remain. This is source-reviewed only; Cargo/rustc are unavailable here, so no execution/build/fmt/Clippy result is claimed.


## Host/IPC persistence and restart extension (ChatGPT, 2026-12-12)

Extended the Host-level Memory and Chat isolation tests to fully shut down the Host and Runtime, restart against the same temporary data directory, and verify that each character recovers its own durable memory item and conversation title without seeing either other character's records. Commit: `08b6a9c0c1f9c88472077fab6837db020cc38a31`. Source-reviewed only; Cargo/rustc/rustfmt are unavailable in this environment, so no test execution, formatting, Clippy or build result is claimed.


## Host/IPC Settings character-isolation slice (ChatGPT, 2026-12-12)

Added `host_settings_character_scope_isolated_and_persists_for_kira_ren_and_mika` to `rust/kira_host/tests/domain_parity.rs`. The test writes distinct `character_notes` values through the actual Settings IPC handler for Kira, Ren and Mika; verifies scoped reads return only the selected character's value; rejects a request whose envelope scope disagrees with the payload character; then closes/restarts Host and Runtime against the same data directory and verifies all three values persist without cross-character leakage. Commit: `d9fc6b95b3df6755eef0e551d04f37163b24d75b`. Source-reviewed only; no Cargo/rustc/rustfmt in this environment, so test execution, formatting, Clippy and build remain unverified.


## Host/IPC Chat submission ownership and Settings event contract (ChatGPT, 2026-12-12)

Extended `host_chat_history_isolation_holds_for_kira_ren_and_mika` to create live Kira/Ren/Mika sessions and attempt Chat submission with Kira's valid session and conversation IDs while claiming Ren or Mika ownership. The dispatcher must reject both before admitting a request. Commit: `8600b01ad44a66f6883f3a20a955fbab229d9deb`.

Extended the Settings character-scope test to inspect emitted `settings_changed` events: each event must carry the correct character scope, key, apply mode and revision, while never including the setting value. Commit: `52baab30dcbe3219c16bf7d6d8ed3427a7e5c6d4`.

Both additions are source-reviewed only; no Cargo/rustc/rustfmt in this environment, so test execution, formatting, Clippy and build remain unverified.


## Current Host parity suite inventory (2026-12-12)

`rust/kira_host/tests/domain_parity.rs` now contains four Host/IPC integration tests:

- `host_memory_isolation_holds_for_kira_ren_and_mika`: private Memory records, foreign-ID delete refusal, scope mismatch rejection, restart recovery and character isolation.
- `host_chat_history_isolation_holds_for_kira_ren_and_mika`: private conversation listings/titles, foreign update refusal, cross-character `chat.submit_message` rejection using real foreign session/conversation IDs, and restart recovery/isolation.
- `host_settings_character_scope_isolated_and_persists_for_kira_ren_and_mika`: character-scoped Settings writes/reads, envelope/payload mismatch rejection, metadata-only correctly scoped SettingsChanged events, and restart recovery/isolation.
- `host_session_ownership_rejects_cross_character_close_for_kira_ren_and_mika`: foreign session-close refusal and valid owner close behavior.

The existing Host suite also has adjacent contract coverage for Diagnostics health/readiness and shutdown (`tests/bootstrap.rs`), Voice call/mic-test lifecycle and fake-device failure (`tests/device.rs`), Vision protected settings and fail-closed capture defaults (`tests/device.rs`), MCP secret redaction (`tests/device.rs`), and Chat successful end-to-end turn/terminal event (`tests/bootstrap.rs`). These existing tests are referenced as coverage, not claimed as executed in this session. The KRP-028 acceptance scope still requires remaining failure/timeout/cancellation/recovery and cross-session cases to be mapped against every real domain adapter, and all relevant tests must execute in a Rust environment. No Cargo/rustc/rustfmt are installed in this execution environment; no tests/build/fmt/Clippy or Windows acceptance is claimed.


## Host/IPC live Chat turn isolation (ChatGPT, 2026-12-12)

Added `host_chat_turns_are_isolated_across_kira_ren_and_mika_sessions` to `rust/kira_host/tests/domain_parity.rs`. A local fake Ollama NDJSON endpoint serves deterministic responses through the real Host composition. The test creates and activates independent Kira/Ren/Mika sessions and conversations, submits one turn per character, waits for all terminal completion events, verifies each event carries the matching character/session scope, and checks persisted user/assistant transcript messages remain private to the owning character. Source changes: `c5578953fafd6f3c296e6ec090ea309d2d026244`; follow-up assertion formatting correction: `ee3aba975f18c02efec14349a926a9e276e55eb2`. Source-reviewed only; Cargo/rustc/rustfmt are unavailable in this environment, so no execution/build/fmt/Clippy result is claimed.


## Host/IPC Chat cancellation and partial persistence (ChatGPT, 2026-12-12)

Added `host_chat_cancellation_is_scoped_and_persists_only_the_user_turn`. A delayed local fake Ollama endpoint exposes an atomic request-received signal; the test waits for both the Host `request_started` event and actual provider socket acceptance before issuing `chat.cancel_request` under Ren's authenticated envelope/session. It then verifies the `request_cancelled` terminal event retains Ren/session scope, the user message remains durable, and the late assistant reply is not appended. Commits: initial test `166c4db10d9dc17366a8512922402ea46f31b017`; wait-for-in-flight synchronization `d7a3fc9e020c90f8a694af1647765494b01c5f93`; atomic provider-received gate `3e3013e8ab84acbbb5f168f139f4cd884716571f`; polling efficiency cleanup `65a374fc048e02b08a46934ee4033c5034a1170a`. Source-reviewed only; no Cargo/rustc/rustfmt in this environment, so test execution/build/fmt/Clippy are unverified.


## Host/IPC Chat provider failure and durable user message (ChatGPT, 2026-12-12)

Added `host_chat_provider_failure_keeps_user_message_and_emits_scoped_failure`. A local fake Ollama endpoint returns malformed NDJSON; the real Host Chat path must emit a terminal `request_failed` event correlated to the submitted request and scoped to Mika's session. The test verifies the user message remains persisted and no assistant reply is written. Commit: `44b3f331fa181165c9d9db75c1953511a8a5bab1`. Source-reviewed only; Cargo/rustc/rustfmt are unavailable here, so no test execution/build/fmt/Clippy result is claimed.


## Host/IPC completed Chat turn restart recovery (ChatGPT, 2026-12-12)

Extended `host_chat_turns_are_isolated_across_kira_ren_and_mika_sessions` to close the original Host and Runtime, restart against the same temporary data directory, and verify each character's completed user/assistant transcript is durable and still excludes the other characters' private turn markers. Commit: `2a344564db0a6001cb8c880f607cd9fa260bb892`. Source-reviewed only; Cargo/rustc/rustfmt are unavailable in this environment, so test execution/build/fmt/Clippy remain unverified.


## Additional owner-suite coverage mapped to KRP-028 (2026-12-12)

The remaining domain-owner suites provide behavior contracts consumed by the parity inventory (no files in those owner slices were modified):

- `rust/kira_capability/tests/capability.rs` has 13 tests covering invalid/duplicate capability declarations, deny-by-default and argument validation, scope/intent gates, exact-argument one-shot approval, external-content taint, broker execution/journaling, secret-safe parameter logging, output clipping, no blind repeat, backend fallback, missing adapter/cancellation, and adapter timeout.
- `rust/kira_host/tests/device.rs` includes Voice call/backend/mute lifecycle, microphone fake-device level/failure/device-loss behavior, Vision default-deny/protected settings, and MCP configured-server listing without environment secrets.
- `rust/kira_host/tests/bootstrap.rs` includes Diagnostics readiness/health/shutdown and a full Chat turn through the Host composition root.

These are source inventory references only. The new KRP-028 tests and the owner suites must be executed under KRP-029 before runtime parity is treated as verified.


---

# Source: `rust/docs/RELIABILITY_PERFORMANCE_KRP-029_IMPLEMENTATION_HANDOFF_2026-12-12.md`

# KRP-029 Reliability and Performance — Implementation Handoff

**Date:** 2026-12-12  
**Branch:** `new-main`  
**Status:** IN PROGRESS — 3 Host reliability tests authored (streaming/soak, provider-fault queue recovery, bounded FIFO admission); not executed.  
**Latest source commit:** `4b36d8088a2d4f413cca0b8ca41394c10c651ab9`

## Existing recorded evidence

The tracker records Claude 2's Linux CI-box measurements: Host cold start 57 ms and average `session.list` call 33 µs, with budgets of 5 s and 50 ms respectively. These are not measurements on the supported Windows target hardware and do not establish memory, streaming throughput or long-session stability.

## Added executable harness

New file: `rust/kira_host/tests/reliability.rs`.

1. `host_streaming_latency_and_long_session_soak_stay_bounded`
   - Starts the real Host with a deterministic local fake Ollama NDJSON endpoint and records cold-start duration.
   - Samples 200 `session.list` calls and records p50/p95 (50 ms p95 budget).
   - Runs 50 sequential Chat turns through one long-lived Kira session.
   - Measures first-stream-chunk and total-turn latency per turn and prints p50/p95.
   - Checks a generous local-fixture budget (first-chunk p95 < 3 s, total-turn p95 < 5 s).
   - Verifies all 100 user/assistant transcript messages remain present.
   - Requires successful non-zero Linux/Windows resident and private/anonymous memory samples and checks peak ≥ current resident memory.

2. `host_provider_fault_releases_the_session_queue_for_the_next_request`
   - Injects a malformed provider stream for the active request while a second request is queued.
   - Verifies the first request emits `request_failed` and the queued request subsequently completes, proving provider failure does not wedge the session lane.

3. `host_chat_queue_admission_is_bounded_per_session`
   - Uses `max_pending=2` and a deliberately delayed local fake provider.
   - Holds one request active, admits exactly two queued requests, and verifies the next submission fails with `rate_limited`.
   - Waits for the three admitted requests to finish and verifies FIFO completion order.

Source commits: harness `64aedcb2d5abbe50fec8042ae11511216832fd65`; comparison cleanup `853b9fb28f9c3f795ffc1bf98133c2c28e807e66`; soak extension to 50 turns `c0af33e7a4c3b3b4c1110ed7886d8f43af380e48`.

## Verification status

No Cargo, rustc or rustfmt is installed in this execution environment, and no local repository checkout is available. The new tests are source-authored and reviewed only; they have **not** been executed. No GitHub Actions were dispatched.

Required commands in a Rust environment:

```powershell
cargo fmt --all --check
cargo test --locked -p kira-host --test reliability -- --nocapture
cargo test --locked -p kira-host
cargo clippy --locked -p kira-host --all-targets -- -D warnings
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

## Remaining acceptance

- Execute the new reliability tests and the Host/workspace suites; fix any compile, runtime or flaky-test failures.
- Run formatting and Clippy; triage every warning/failure without silently accepting unrelated regressions.
- Capture startup, command, first-token/streaming and full-turn p50/p95 on supported Windows hardware.
- Capture process working-set/private-bytes baseline and peak during the soak; current harness instruments process-memory sampling, but no values are available until execution.
- Run a longer sustained session/queue soak on the target Windows hardware and record environment/build/commit identity.
- Reconcile the earlier Linux CI-box results with the supported Windows target; do not treat Linux timings as Windows acceptance.

## Constraints

No Actions were dispatched. No Windows acceptance is claimed. No task owned by Tina/Hana/another active agent was modified.


## Process memory instrumentation (ChatGPT, 2026-12-12)

The streaming soak samples process memory before and after the 50-turn session. Linux uses `/proc/self/status` (`VmRSS`, `VmHWM`, `RssAnon`); Windows uses `Get-Process` to capture working set, peak working set and private bytes. This is measurement instrumentation only; no memory values are claimed until the test is actually executed. Commit: `d2f308e7bad782966baae09ff98b6398ca2f032c`.


The soak length was increased from 20 to 50 consecutive turns to make long-lived context, transcript growth and memory observations more meaningful. Commit: `c0af33e7a4c3b3b4c1110ed7886d8f43af380e48`.
