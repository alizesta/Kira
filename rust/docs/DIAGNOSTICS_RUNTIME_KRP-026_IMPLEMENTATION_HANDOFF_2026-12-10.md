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
