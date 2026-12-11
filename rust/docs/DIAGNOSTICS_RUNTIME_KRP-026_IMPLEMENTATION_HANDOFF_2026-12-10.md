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

1. Implement secure app-data file creation on Windows with an owner-only DACL; reject reparse points and non-regular targets before opening existing logs. Keep Unix mode restrictive as well.
2. Wire Tauri startup to create/open bounded Crash Evidence and telemetry JSONL files through that secure helper, call `Host::start_with_file_sinks`, and surface only safe startup failures.
3. **Partially completed (source-only, 2026-12-12):** Host now exposes `telemetry.status` through the existing Tauri generic dispatcher; it returns only aggregate dropped-event and sink-failure counters, never raw records. The Help/Diagnostics Settings panel displays those counters and includes them in the redacted export. Host regression authored; no compile/runtime check. The health snapshot remains `diagnostics.snapshot`.
4. **Completed (source-only, 2026-12-11):** the default production Piper path now passes its child-exit observer into `PiperProcessBackend::with_exit_observer`; remaining native worker/supervised child call sites still need integration.
5. Add the narrow authenticated KSE Supervisor client and route maintenance/repair transitions through KRP-019 authorization; the independent Supervisor remains the only privileged activation authority.
6. Run format, host/app/workspace tests, Clippy, Tauri compilation and Windows ACL/launcher/WebView shutdown acceptance.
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
