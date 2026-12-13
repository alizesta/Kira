# Kira Optimization — Proposed Service-Level Indicators and Budgets

**Task:** OPT-005 — SLO / performance-budget proposal  
**Status:** Measurement contract drafted; numerical budgets require owner approval  
**Branch:** `new-main`  
**Source snapshot:** `8afd506478f08cb4bab023b5e30124c6e09fe920`

## Principles

Measure the current Rust/Tauri/React product, not the historical Qt/Python product. Keep the exact build commit, Windows build, CPU, GPU driver, RAM, WebView2, Rust, Node/npm versions, power profile, display refresh/DPI, provider route and workload with every result.

Capture raw records. Report p50/p95/p99 and maximum where meaningful. Never convert unavailable or unmeasured values to zero. Separate provider latency from Kira queue/UI latency. Do not use one blended average across local, cloud, Voice, and UI operations.

**No invented pass thresholds:** numeric performance budgets remain `OWNER_APPROVAL_REQUIRED` until the first current target-machine baseline has been collected and reviewed. The 16.7 ms and 33.3 ms values in PerformanceProbe are nominal 60 Hz frame markers only.

## SLI definitions and capture protocol

| ID | SLI | Measurement protocol | Budget / acceptance state |
|---|---|---|---|
| SLO-01 | Startup readiness: process start → Core Ready → first interactive frame | 10 cold and 10 warm launches of the same commit; preserve each sample and report p50/p95/p99. Record failed starts separately. | Numeric target owner-approved after baseline. No accepted current Tauri baseline. |
| SLO-02 | IPC responsiveness: UI invoke → correlated response | At least 30 repeats per representative read/write command at idle and concurrent load. Capture payload size, request type and Core vs transport timing. | Numeric targets owner-approved by command class. |
| SLO-03 | Chat TTFT and completion | At least 20 fixed-prompt requests per configured route. Record queue wait, provider, model, first visible token, completion, timeout/failover and cancellation. | Separate target by route/model class; owner approval required. |
| SLO-04 | Web Shell responsiveness | Capture visible frame intervals, interaction-to-next-frame, event timing, long tasks, navigation and stream chunk-to-frame for idle, scrolling, typing, page switch, streaming, glass tiers and DPI 100/125/150. | Owner-approved percentile budget. 16.7/33.3 ms markers are diagnostic only. |
| SLO-05 | Voice end-to-end | At least 20 controlled utterances per local and Gemini Live route; record capture, ASR final, TTS start and first audible sample, plus cancellation/failure. Keep device/model/character fixed. | Separate owner-approved targets for local and cloud routes. |
| SLO-06 | Resource use and stability | 5-minute idle visible/hidden, 30-minute idle soak and 60-minute mixed workload; 1-second process-tree CPU, working set, private bytes, GPU engine, threads, handles and child count. | Owner-approved CPU/memory budgets; no unexplained unbounded growth. |
| SLO-07 | Vision/capture | Measure one-shot capture latency, Eye frame rate, memory, cancellation and rejection reasons across allowed/blocked windows and monitor changes. | Privacy denial must fail closed; Eye rate remains within configured cap; numeric latency/memory limits owner-approved. |
| SLO-08 | Request lifecycle | Exercise completion, failure, timeout, cancellation, panic and spawn failure under concurrency. Count terminal outcomes, orphaned request/run entries, queue age and cancellation completion. | Exactly one terminal outcome; zero cross-scope cancellation; zero permanently stranded request/control entries. |
| SLO-09 | Persistence/recovery | On disposable data copies, inject kill, disk full, permission loss, corrupt backup and interrupted migration. Compare committed IDs and per-character ownership before/after recovery. | Zero silent data loss; every write is recovered or reported failed; zero cross-character visibility. |
| SLO-10 | Security/authorization | Run negative fixtures for forged identity, replayed grant, prompt injection, path traversal/symlink, secret canaries, child environment and unauthorized KSE IPC. | Zero unresolved critical/high findings at release; all unauthorized/out-of-scope actions fail closed. |

## Existing measurement tools

- `ui/src/performance/PerformanceProbe.jsx` captures browser frame intervals, event-to-next-frame latency, long tasks, navigation and stream activity.
- `ui-spike/Measure-WindowsHost.ps1` samples a process tree, including child processes and WebView2 renderers, for CPU, working set, private bytes, threads, handles and GPU engines. Validate it against the current `kira-desktop.exe` process tree before accepting results.
- `docs/STARTUP_PERFORMANCE.md` contains a historical startup methodology tied to Qt event-loop metrics. Replace its Qt-specific endpoints with Tauri process start, Host/Core readiness and first interactive frame. Do not reuse Qt timings as current Rust/Tauri measurements.

## Baseline evidence gaps

No current target-Windows SLO data was captured in this source audit. The 2026-12-08 regression record is historical: it reports a Python test process interrupted with 0xC0000409 after partial test output and a Rust workspace compile stop in KSE. The current `deployment.rs` now defines and uses `ACTIVE_VERSION_POINTER_MAGIC` consistently, suggesting that particular compile error may have been corrected; only a fresh current-commit build can confirm it.

## Approval record

| Item | Owner decision |
|---|---|
| Startup p50/p95/p99 budgets | PENDING |
| IPC command-class budgets | PENDING |
| Chat TTFT/completion budgets by route | PENDING |
| UI interaction/frame budgets | PENDING |
| Local/Gemini Voice budgets | PENDING |
| CPU/RAM/GPU budgets | PENDING |
| Vision capture budgets | PENDING |
| Severity definitions | PENDING |
| Supported Windows editions and reference hardware | PENDING |

**Disposition:** This document is a measurable proposal, not a claim that SLOs have been accepted or achieved.
