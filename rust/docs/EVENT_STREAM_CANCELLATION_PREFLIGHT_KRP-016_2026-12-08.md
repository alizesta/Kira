# Runtime Events, Streams and Cancellation Preflight — KRP-016

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-016 implementation is not started. KRP-005 and the shared Kernel/domain/Runtime foundations (KRP-011–013) remain prerequisites.
**Execution:** Source inspection only; no code or schema changes, no tests, Cargo commands, Python imports or GitHub Actions.

## 1. Existing event owners

### Application EventBus

kira/app/event_bus.py currently provides one bounded Python EventBus with a maximum of 256 pending publications, FIFO sequence assignment, typed and legacy publication paths, subscriber isolation and re-entrant publication queuing. Subscriber callbacks run outside the queue lock. A full queue raises EventBusBackpressureError rather than growing without bound. close() marks the bus closed and releases subscribers/queued state.

The typed PublishedEvent protocol currently carries event_type, event_id, timestamp, session_id, request_id, payload and metadata. The Harness event contract in kira/harness/contracts/event.py is separate and carries Run-scoped sequence/status data. These are useful source contracts but are not yet one Rust Runtime event authority.

### Harness lifecycle events

kira/harness/runtime.py stores only a bounded deque of the last 256 (sequence, status) transition tuples on each RunState and invokes subscribed callbacks after each transition. It catches subscriber failures so a UI callback cannot fail the Run. This is a per-Run status projection, not a general event bus or stream.

### Legacy bridge event/stream hub

kira/ui_bridge/events.py adapts application publishers into versioned event and stream envelopes. It maintains stream sequence counters keyed by (stream_id, request_id), emits stream chunks with done state and clears sequence state on terminal completion/interruption. kira/ui_bridge/runtime.py attaches it to Chat, Settings, Vision, Kode and other Python service events. It is a transitional QWebChannel transport owner and must disappear as production callers move to Tauri IPC.

### Qt workers and cancellation

kira/ui/workers.py contains separate QThread workers for streamed requests, attachments, search, tasks, benchmarks, provider tests, Vision analysis and Ollama work. Cancellation differs by worker: some expose threading.Event, Vision cancels its router request, and some tasks are non-cancellable. These are presentation/adapter execution wrappers, not the target application scheduler.

## 2. Frozen wire contract

KRP-004 already defines the transport semantics in docs/PLATFORM_IPC_CONTRACT_V1.md:
- Events have protocol_version, event_id, event_type, timestamp and payload, with optional character/session/request scope.
- event_id is unique per published event and can support deduplication.
- Streams are correlated by stream_id and optional request_id; chunks have monotonic sequence numbers and exactly one terminal outcome. Failed/interrupted streams also close their lifecycle.
- Cancellation targets the original request_id. It is cooperative, race-safe and does not fabricate a successful stop. The original request produces one terminal outcome; if completion wins the race, it remains completed.
- Non-idempotent side effects are not automatically replayed after cancellation.

The existing bridge wraps event and stream payloads with delivery kind metadata. Tauri must preserve the frozen envelope semantics or explicitly version a transport change; do not silently flatten or rename fields.

## 3. Target single Runtime authority

Rust Runtime owns the authoritative request registry, event sequencing, stream lifecycle, cancellation tree and deadlines. Domain modules publish typed events through a single injected event port. Tauri subscribes/forwards; React renders. Neither the UI nor each domain creates its own global queue or cancellation registry.

Required responsibilities:
- typed event envelope with stable event ID/type/version, wall-clock timestamp, explicit character/session/request/run/turn scope and typed domain payload;
- one request lifecycle registry mapping request IDs to cancellation handles and terminal state;
- one stream lifecycle per stream ID, with monotonic per-stream sequence, bounded buffering, backpressure and exactly one terminal frame;
- bounded subscriber queues and isolation so a slow/disconnected UI cannot block model/tool/device owners or other subscribers;
- cancellation propagation to model providers, tools, process workers, Voice, Vision and background work, with bounded acknowledgement and explicit uncertain-side-effect outcomes;
- event deduplication/correlation without assuming global ordering across independent producers;
- redaction and payload-size limits before events enter persistent diagnostics or leave the Runtime;
- explicit character/session scope on every character-owned event; no inference from the active tab.

Use KRP-011's injected wall-clock and monotonic deadline abstractions. Persist wall-clock timestamps/expiry where required; never serialize monotonic instants. Reuse the same cancellation/deadline authority for Run execution and request/stream lifecycles rather than adding a second Run timer or scheduler.

## 4. Queue and backpressure policy

Define separate bounded limits for event notifications, stream chunks and large tool/model output based on measured workloads. The policy must be explicit:
- low-volume lifecycle events must not be silently dropped; when a subscriber is full, disconnect/resync or return an observable backpressure error;
- high-volume stream chunks may be coalesced only where the domain contract permits it; never reorder chunks or drop the sole terminal frame;
- each subscriber has independent buffering and sequence tracking; a slow React view cannot block other subscribers;
- producer queues have hard memory bounds and a deterministic overflow outcome;
- reconnect/resubscribe supports a cursor or bounded snapshot where the product requires continuity; do not promise replay if the producer does not persist events;
- terminal events are reserved/delivered even during cancellation and shutdown, and no data frame follows terminal.

## 5. Migration map

- kira/app/event_bus.py: one Rust Runtime event publisher/subscriber contract; remove legacy Python bus after all consumers migrate.
- kira/core/interfaces/application_module.py PublishedEvent: map to KRP-011 Kernel event metadata and KRP-004 IPC v1 envelope; keep domain payload types in owning crates.
- kira/harness/runtime.py RunState.events and callbacks: Rust Run transition/event stream, using the same Run authority from KRP-014.
- kira/ui_bridge/events.py and runtime.py: thin Tauri event/stream adapter; remove QWebChannel-specific hub and Python attachments.
- kira/ui/workers.py QThread workers: Rust task/process/device owners with typed progress streams; Qt thread wrappers deleted per feature slice.
- threading.Event, Timer, provider cancel and worker-specific stop methods: shared Kernel cancellation/deadline token propagated through model/tool/process/device ports.

Do not port Qt QThread classes one-for-one into Rust. Port the owning work/lifecycle contract into the appropriate domain/runtime service; Tauri and React should not own background scheduling.

## 6. Required correctness tests

- concurrent publishers produce stable per-producer/per-stream sequence with no duplicate terminal frame;
- full queue and slow subscriber produce bounded, observable backpressure without blocking unrelated subscribers;
- subscriber panic/error is isolated and does not terminate the Runtime or corrupt sequence;
- stream completion, failure, cancellation and timeout races yield exactly one terminal outcome;
- late provider/tool callbacks after terminal are ignored and audited, not delivered as post-terminal chunks;
- cancellation before admission, during model call, during tool execution, during process wait, during Voice/Vision work and during shutdown;
- completion wins race correctly when it reaches terminal before cancellation is admitted;
- uncertain non-idempotent side effects are marked for reconciliation and never blindly replayed;
- explicit character/session/run correlation prevents Kira/Ren/Mika cross-delivery;
- reconnect and subscriber removal release buffers/handles; no leaked stream registry entries;
- terminal delivery is preserved under backpressure and shutdown deadlines;
- secrets, credentials, raw audio/screen frames and unbounded provider/tool outputs are never exposed in ordinary event payloads.

## 7. Verification boundary

This is a source-derived preflight only. No queue stress, cancellation race, provider interruption, QThread shutdown, Rust test or Tauri/React integration was run. KRP-005 remains blocked and KRP-016 implementation must wait for the shared Kernel and Runtime boundaries. No code was changed.