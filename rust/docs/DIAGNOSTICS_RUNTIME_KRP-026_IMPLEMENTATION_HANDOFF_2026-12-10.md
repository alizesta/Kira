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
3. Add Tauri health/telemetry commands that return typed snapshots and counters only; never expose raw panic data, paths, credentials or file contents.
4. **Completed (source-only, 2026-12-11):** the default production Piper path now passes its child-exit observer into `PiperProcessBackend::with_exit_observer`; remaining native worker/supervised child call sites still need integration.
5. Add the narrow authenticated KSE Supervisor client and route maintenance/repair transitions through KRP-019 authorization; the independent Supervisor remains the only privileged activation authority.
6. Run format, host/app/workspace tests, Clippy, Tauri compilation and Windows ACL/launcher/WebView shutdown acceptance.
7. Only then mark KRP-026 complete and cut over the Python diagnostics/health/maintenance callers after parity.

## Rollback

Revert only the KRP-026-owned sink injection and host tests together. The new API accepts already-open handles and does not change user data or create log files by itself. Do not revert concurrent KRP-014/015/017 or KRP-019 work.
