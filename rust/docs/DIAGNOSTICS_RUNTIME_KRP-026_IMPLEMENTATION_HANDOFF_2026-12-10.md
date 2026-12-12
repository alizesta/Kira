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
4. **Completed (source-only, 2026-12-11):** the default production Piper path now passes its child-exit observer into `PiperProcessBackend::with_exit_observer`; remaining native worker/supervised child call sites still need integration.
5. Add the narrow authenticated KSE Supervisor client and route maintenance/repair transitions through KRP-019 authorization; the independent Supervisor remains the only privileged activation authority.
6. Run format, host/app/workspace tests, Clippy, Tauri compilation and launcher/WebView shutdown acceptance. Per user instruction (2026-12-12), Windows availability/ACL behavior is treated as an available target rather than a blocker; automated Windows execution is still not claimed.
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
- Commits: dependency `54a5eee2038f73cd2f564d0e75e8d1994399af3b`; secure file helper `041464e476f61bad8097682d21f9457cc42f2bbf`; Tauri sink wiring `19f1e8c438c83ac2f991de65106455913a002c1b`; append/link tests `4b956689da23a0b43b9058905fbcecf602c2dc20`; existing-file ACL and parent-reparse hardening `7cffc80a3bf60b42d01eb3dd90614254ebc553f9`.
- Verification: source readback only. Cargo/rustc are absent in this execution environment, so no Rust compile, tests, Clippy, Tauri build or Windows runner execution is claimed. No Actions were triggered.
