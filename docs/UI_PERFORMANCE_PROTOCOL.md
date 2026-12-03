# Kira UI Task 8 — Windows Performance Capture Protocol

**State:** Capture tooling is implemented. No reference-machine measurement has been run or accepted by the agent.

This protocol is for owner-run captures on the reference Windows machine. It deliberately separates browser-rendering metrics from operating-system process metrics. Browser measurements alone cannot report process CPU, GPU-engine use or native window behavior.

## Reference environment to record

Known reference hardware from the UI tracker:
- Intel Core i5-12100F
- AMD Radeon RX 6600 XT (8 GB)
- 32 GB DDR5 RAM
- Windows build, GPU driver, Qt/QtWebEngine and WebView2 versions must be recorded from the actual test machine.

Use the same power plan, display, active apps and Kira workload for every comparison. Close unrelated GPU-heavy applications. Do not change hardware drivers or app settings between paired runs.

## Capture tools

### 1. Browser/UI report

Open the Web UI and use the **Performance** control in the top bar. Shortcut: **Ctrl + Alt + Shift + P**.

Choose a phase and glass tier, add concise workload notes, then press **Start capture**. The panel closes so its own layout is not part of the recorded workload. Run the intended workload and use the floating **Stop** control to finish. Download the JSON report.

The report records:
- requestAnimationFrame intervals: P50/P95/P99/max and counts above nominal 16.7 ms / 33.3 ms frame budgets;
- Long Task durations and Event Timing durations when the WebView supports those observers;
- event-to-next-frame latency for typing, chat scrolling, navigation and real Core stream chunks;
- stream chunk count/rate, document visibility changes, document navigation/paint timing;
- browser/viewport/screen metadata, devicePixelRatio, locale/direction, glass tier, reduced-effect preferences and JS heap when the engine exposes it.

It records no message content or attachments. A browser metric marked unsupported or null is unavailable, not zero.

### 2. Windows process report

Run **Windows PowerShell** from the repository root. Find the Kira window process:

    Get-Process | Where-Object { $_.MainWindowTitle -match 'Kira' } |
      Format-Table Id,ProcessName,MainWindowTitle

Then run a capture against that PID. Example for a 120-second visible-idle sample:

    powershell -ExecutionPolicy Bypass -File .\ui-spike\Measure-WindowsHost.ps1 -ProcessId 1234 -Phase idle-visible -DurationSeconds 120 -IntervalMilliseconds 1000

Replace 1234 with the actual PID. The sampler follows descendants of the root PID using the Windows process parent/child inventory, so separate QtWebEngine renderer/GPU and WebView2 subprocesses are included while they remain parented to the selected UI process. The script writes three local files under ui-performance-results:
- CSV: per-sample aggregated UI-process-tree CPU, working set, private bytes, threads, handles, process age, member PIDs and GPU-engine utilization;
- environment JSON: OS/build, CPU/RAM, GPU/driver, system DPI, executable, Python/PySide6/Qt/QtWebEngine versions when the target is Python, WebView2 and Node versions when found, plus tool/sampling metadata;
- summary JSON: P50/P95/P99/max/mean CPU, working set, private bytes and GPU-engine sum.

CPU is normalized to total machine capacity (0–100% means all logical processors fully occupied). GPU Engine values are summed across engines for the selected process; they can exceed 100% and are **not** whole-adapter utilization. A missing GPU counter is recorded as unavailable, never as zero. Keep the CSV and environment file with every summary.

Start the browser capture first, then the PowerShell sampler, and perform the workload during both windows. Add the PowerShell capture start/end times and the workload details to the browser report notes or run log.

## Required workload matrix

Run each capture at least twice after one warm-up pass. Use 90–120 seconds for short captures and 30 minutes for the soak test. Record the exact app version/commit and whether the host is legacy Qt or Web UI.

| Phase | Host / action | Duration | Required record |
|---|---|---:|---|
| Startup | Cold launch from process start until Chat is usable; separately record the browser navigation/paint report | 3 launches | Manual launch-to-usable duration, process start time, loadEventMs, paint entries |
| Idle visible | Leave Chat visible and untouched | 120 s | CPU, GPU-engine sum, working set/private bytes, frame intervals |
| Idle hidden | Minimize the Kira window; restore only after sampling completes | 120 s | CPU, GPU-engine sum, memory; note visibility and minimized state |
| Scroll | Scroll a long chat history continuously at a steady pace | 120 s | Frame P50/P95/P99, >16.7 / >33.3 ms, scroll-to-frame latency |
| Typing | Type continuously in the composer without sending | 120 s | Frame metrics, typing-to-frame latency, CPU and memory |
| Page switch | Alternate Chat / Settings / Preview routes at a steady pace | 120 s | Navigation-to-frame latency, frame metrics |
| Streaming | Use a real Core-backed response with streaming; do not use synthetic fixtures | 120 s | Chunk rate, chunk-to-frame latency, frame metrics, CPU/GPU/memory |
| Glass tiers | Repeat identical visible-idle and scroll workloads for Flat, Frost and Refraction | 120 s each | Tier value in browser report and OS metrics; visually confirm Refraction is actually active |
| DPI 100/125/150 | Set Windows display scaling to each value, relaunch Kira and repeat idle + scroll | 120 s each | System DPI, browser devicePixelRatio, viewport, clipping/overflow observations |
| Long session | Keep the same workload mix active, alternating idle/chat/scroll/streaming | 30 min | CPU/GPU/memory trend, maximum private bytes, any stutter/freeze/recovery |

For the legacy Qt baseline, use the Windows sampler with phase labels such as legacy-idle-visible, legacy-scroll and legacy-streaming. The browser probe is available only in the Web UI. For the Web UI use matching web-* phase labels. Do not compare unlike workloads.

For DPI runs, change Windows display scaling before launching the app. Do not infer DPI from the selected Windows setting alone: retain both systemDpi and browser devicePixelRatio.

For the hidden/minimized run, requestAnimationFrame is commonly throttled while hidden. Treat browser frame statistics during that phase as diagnostic only; use Windows CPU/GPU/memory samples for hidden-idle acceptance.

## Results ledger

Append actual observations here only after the owner runs the captures. Do not fill missing data with estimates.

| Date/time | Commit | Host | Phase / tier / DPI | Workload | Samples | CPU P95 | Working set P95 | Private bytes P95 | GPU-engine P95 | Frame P95 | Notes |
|---|---|---|---|---|---:|---:|---:|---:|---:|---:|---|
| OWNER PENDING | — | — | — | — | — | — | — | — | — | — | No owner capture supplied |

## Acceptance and interpretation

- Preserve raw browser JSON, Windows CSV, environment JSON and summary JSON. A summary without its raw samples/environment file is incomplete.
- Compare the Web UI against the legacy baseline using the same workload, duration, display, process state and sampling interval.
- Keep P50/P95/P99 and max; averages alone can conceal intermittent stutter.
- Record the actual screen refresh rate separately. The browser's 16.7 ms and 33.3 ms thresholds are nominal 60 Hz markers, not refresh-rate detection.
- A Refraction selection is not proof of live refraction. Inspect the surface over the marked backdrop in the actual host. If it falls back to blur/frost, record that as a failed refraction probe.
- Record visible flicker, black/white artifacts, missed clicks/hit-testing, Persian shaping, mixed-direction text, clipping at each font scale and resizing behavior.
- No performance target or host choice is declared passed until the owner supplies the measurements and visual observations.

## Current limitations

- Agents do not run npm install, frontend builds, tests, the Qt app or GitHub Actions for this UI track (UR-10 and PROJECT_TRACKER rule 6). The scripts are source-reviewed only.
- The Windows sampler must be run on Windows with process access. GPU Engine performance counters may be unavailable on some drivers; the script records that condition.
- Cold-launch-to-usable timing needs a stopwatch/video or an owner startup trace. Browser navigation/paint timing measures the WebView document load, not the entire OS process startup.
- The system-DPI probe is system-level. Browser devicePixelRatio is separately recorded to detect per-window scaling behavior.
