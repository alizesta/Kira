# Runtime Logging

Kira's in-app **Logs** page and the weekly plain-text archive are fed by the same
best-effort diagnostic capture. The logger is observational only: it does not
participate in routing, policy, tool execution, retries, or any other decision.

## Location and rotation

Files are written beneath `DATA_DIR/logs`:

`runtime-YYYY-Www.log`

The filename uses the local ISO week-year and week number. Records are appended
for the current week; the first record in a new week automatically starts a new
file. Previous weekly files are retained as an archive and are not overwritten.

## Sources currently captured

- Python `stdout` and `stderr` (tee'd to their original streams).
- Python records propagated to the root logging handler.
- Qt diagnostics, while preserving the previously installed Qt message handler.
- Explicit structured events sent through `ConsoleLogCapture.record_event()`.
- Request lifecycle traces from `kira.request_trace`, including provider, Gemini and vision trace records. Their legacy JSONL files remain available; the same records are mirrored into the weekly text archive.
- Startup completion and phase timings, mirrored from the existing startup-performance measurement.

Each line includes a timezone-aware millisecond timestamp, source and thread ID.
Structured events can additionally carry a component, operation, status,
duration and trace ID. Do not pass prompts, chat bodies, credentials or other
private content as event details. Common credential formats are redacted before
display and persistence.

## Isolation and failure behavior

The file writer runs on a daemon thread behind a bounded 8,192-record queue.
Application threads use a non-blocking enqueue; if the queue fills, diagnostics
are dropped and a later line reports the count. Disk errors are swallowed by
the diagnostics worker and cannot fail startup or an application operation.
The UI backlog and visible text document are bounded independently.

The capture does not change logger levels, routing policy, provider behavior,
thread scheduling, or module lifecycle. Native Rust logging that bypasses
Python streams/logging must be explicitly forwarded to the Python logging
bridge or emitted through the structured-event adapter before it appears here.

## Verification status

Regression coverage has been added for Python stream/logging capture, weekly
filename boundaries, asynchronous file persistence, structured trace metadata
and credential redaction. Tests and Windows runtime behavior remain owner-run
and have not been claimed as verified by this change.
