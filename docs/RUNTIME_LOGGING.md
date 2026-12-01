# Runtime Logging

Kira uses a process-wide, UI-independent runtime log writer. The in-app **Logs**
page is only a viewer/adapter; it is not the owner of logging, file I/O, or event
collection.

## Location and weekly rotation

The shared archive is written beneath `DATA_DIR/logs`:

`runtime-YYYY-Www.log`

The filename uses the local ISO week-year and week number. Records append to
the current week's file; a new week automatically creates a new file. Previous
weekly files are retained and are not overwritten.

## Merged sources

- Python `stdout` and `stderr`, tee'd to their original streams.
- Python logging records propagated to the root handler.
- Qt diagnostics, while preserving the previous Qt message handler.
- Structured lifecycle events, including startup completion, module start/stop/activation, event-bus publication metadata, and chat request received/provider-attempt/first-chunk/finalized milestones. Event names, IDs and counts are recorded; chat message/response bodies and event payload contents are never serialized.
- Provider/request, Gemini and Vision traces. Their existing JSONL sidecars
  remain available for compatibility, but the same worker writes them and
  mirrors each event into the weekly archive.

Every central line includes a timezone-aware millisecond timestamp, source and
thread ID. Structured events can additionally carry a component, operation,
status, duration and trace ID. Request traces accept scalar diagnostic fields
only and exclude prompt/message bodies and credentials.

## Isolation and failure behavior

The writer lives in `kira/runtime_logging.py`, has no Qt dependency, and uses
a bounded 8,192-record queue plus one daemon file worker. Producers enqueue
without waiting for disk I/O. If the queue fills, diagnostics are dropped and
a later line reports the count. Disk errors are swallowed by the worker and
cannot fail startup or an application operation. The UI backlog and visible
text document are bounded independently.

The logger does not change routing, policy, retry, tool execution, thread
scheduling, or module lifecycle. It does not change the root logging level.
The existing request-trace logger is enabled at INFO only while the UI capture
is installed, so those already-defined request events also appear in the UI.

Native Rust diagnostics use a bounded 1,024-event channel in each extension.
Rust producers perform only a non-blocking enqueue; a dedicated
`KiraRustTelemetry` worker invokes the Python sink and forwards metadata to
the same process-wide writer. Emotion API calls and selected memory operations
record status, elapsed time, character scope and Rust callsite information.
Chat, prompt, message and provider payloads are not sent through this bridge.
Queue saturation increments a dropped-event counter, reported with the next
successfully queued Rust event. Graceful emotion/memory shutdown drains pending
native events before the shared file writer is flushed.

The in-app Logs page also includes a persistent Issues / Warnings sidebar. Distinct error and warning signatures are stored in `runtime_issues.json` beside the weekly archive; repeated occurrences update the count and last-seen time instead of creating duplicate entries. The registry is loaded on the next launch, so known issues remain visible across restarts. Clearing the live text view does not clear this issue history.

The shared writer notifies the in-app Logs page from its own worker thread.
Thus direct structured events, Python/Qt output, request traces, startup
performance records and Rust telemetry appear in the same live view and weekly
archive. The viewer remains a subscriber; it does not participate in the
application's decisions or own file persistence.

The in-app viewer colors error, critical, fatal, exception, traceback, panic, failure and bug records red, and warning records yellow. Traceback continuation lines are also red. This is presentation-only: the weekly archive and sidecar contents remain plain text and unchanged.

## Verification status

Regression coverage covers stream/logging capture, weekly file naming,
asynchronous central and sidecar persistence, request trace merging, trace
metadata and credential redaction. Tests and Windows runtime behavior remain
owner-run and have not been claimed as verified by this change.


## Native Rust telemetry

The Rust workspace uses a bounded 1,024-event channel per native extension. Rust producers use a non-blocking send only; a dedicated `KiraRustTelemetry` worker invokes the Python sink, which forwards safe metadata to the shared `RuntimeLogWriter`. The bridge does not serialize chat, memory, prompt, or provider payloads. Queue saturation drops diagnostic events and reports the count with a later event; it never blocks or changes a Rust decision. Emotion runtime API calls and MemoryEngine store/API operations include elapsed time, operation name and character scope. Character scope is stored as `character_id`, not as a request `trace_id`. Sink installation and shutdown-flush failures are deliberately non-fatal.
