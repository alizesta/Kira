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
