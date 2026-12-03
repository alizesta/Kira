# KSE-03 — Health Monitoring, Structured Diagnostics & Fault Detection

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/health.py`  
**Tests:** `tests/kse/test_health.py`  
**Depends on:** KSE-01; optional read-only evidence from KSE-02

## Design boundary

KSE-03 is an in-process, read-only observability service. It does not change model routing, permissions, tool execution, module lifecycle, recovery, or deployment decisions. Existing `kira/runtime_logging.py` remains the only log writer. KSE health history is bounded and transient in memory; no second log, issue database, scheduler, broker, dependency, or persistent KSE store is introduced.

`SelfHealthService` builds snapshots compatible with the KSE-01 `HealthSnapshot` contract. Probe output and metric samples are typed Python records. Health events are transient diagnostic events, not durable KSE workflow/security journal events.

## Probe registry and failure isolation

`HealthProbeRegistry` accepts at most 64 unique component IDs. Each probe declares a bounded timeout (50 ms to 60 s) and whether its component is critical. A probe must return `ProbeResult`; a bool, string, malformed value or exception is not interpreted as success.

Each registered component has one daemon worker and a one-entry request queue. A check submits work to all components before waiting. A slow probe is reported as `UNKNOWN / PROBE_TIMEOUT`; if it remains stuck, subsequent checks report `PROBE_STILL_RUNNING` rather than creating more workers or queues. Other components continue independently. Closing the service never joins a potentially stuck probe thread and therefore cannot block application shutdown.

The standard component IDs are:

| Component ID | Intended evidence | Default criticality |
|---|---|---|
| `startup` | Bootstrap reached its ready milestone | Critical |
| `core_services` | Required application modules are started | Critical |
| `python_runtime` | Supported Python interpreter is present | Critical |
| `python_extensions` | Required Python extension imports/entry points | Critical |
| `rust_extensions` | Expected PyO3/Rust extension entry points | Non-critical by default |
| `model_providers` | Configured route/provider readiness evidence | Non-critical |
| `storage` | User-data storage root is present and readable | Critical |
| `voice_bridge` | Voice host/bridge availability | Non-critical |
| `ui_bridge` | UI bridge availability | Non-critical |
| `background_workers` | Required background workers and queue state | Non-critical |

`register_standard_probe_suite` registers all ten IDs. An adapter that has not been supplied is deliberately registered as `UNKNOWN / PROBE_NOT_CONFIGURED`; absent data never becomes a healthy result. The application-specific adapters are callbacks so tests and later composition-root wiring can inspect the existing owners without importing providers, initializing Qt, calling models, probing external networks, or touching user content.

Two reusable read-only adapters are provided: `module_manager_probe` consumes `ModuleManager.snapshot()`, and `storage_directory_probe` checks directory presence/read/execute access without writing a marker or opening private files. `python_runtime_probe` verifies the Python 3.11+ baseline.

## Status and overall health

Each component is one of `HEALTHY`, `DEGRADED`, `UNHEALTHY`, or `UNKNOWN`.

- `HEALTHY`: a successful probe supplied positive evidence.
- `DEGRADED`: a known non-fatal failure or optional component is impaired.
- `UNHEALTHY`: a known failure. A failing critical component makes overall health unhealthy.
- `UNKNOWN`: probe missing, timed out, raised, returned an invalid type, or could not establish state.

Overall status is `UNHEALTHY` for a failed critical probe, `DEGRADED` for a known non-critical failure, `UNKNOWN` when no known failure exists but at least one result is unknown, and `HEALTHY` only when every registered probe is healthy. This prevents a partially observed installation from being reported fully healthy.

## Metrics

All samples include an explicit `AVAILABLE` or `UNAVAILABLE` status. Unavailable metrics have `value=null` and a stable reason code; they are never coerced to zero.

Built-in standard-library metrics include process uptime, process CPU time/percent where two samples exist, process memory (current working set/private bytes on Windows; peak RSS where exposed on POSIX), system RAM total/available, active child-process count, active thread count, health-probe pending/running counts and system load average where supported.

GPU utilization and GPU memory are `UNAVAILABLE / GPU_SOURCE_NOT_CONFIGURED` by default. Kira supports AMD and NVIDIA environments, and there is no reliable vendor-neutral standard-library GPU counter. A vendor-specific adapter may submit validated values through `set_external_metric`; no subprocess, driver, or third-party dependency is launched by the health service.

Callers can report bounded queue depth through `set_queue_depth`, operation latency/error samples through `observe_operation`, and worker restarts through `record_restart`. The service derives rolling error-rate and p95 latency values from a 300-second window. Component IDs, queue names, units and metric values are validated and bounded.

## Fault deduplication, rate limiting and correlation

A fault fingerprint is a stable hash of component ID and reason code; it excludes exception messages, prompts, transcripts, paths and other free-form content. The bounded `DiagnosticRecord` stores severity, confidence, first/last-seen UTC timestamps, occurrence count, suppressed count, active/recovered state and a correlation ID on each emitted `HealthEvent`.

The first occurrence emits `FAULT_DETECTED`. Repeated identical occurrences increment counts and update last-seen evidence, while emission is rate-limited (60 seconds by default). Recovery emits `FAULT_RECOVERED`; a later recurrence emits `FAULT_REOPENED`. Both fault records and event history have independent configurable ceilings (256 by default); oldest records are evicted when the ceiling is reached.

Events are sent as metadata-only structured records to the existing `RuntimeLogWriter` through its non-creating `peek_runtime_log_writer()` accessor. Logging failure is swallowed and cannot affect the health result or application operation. No exception message or probe payload is written. Diagnostic export includes stable IDs/codes, severity/confidence, counts and timestamps only.

## Privacy and operational limits

- No prompt, chat message, transcript, API key, credential, tool argument or provider response is accepted as probe evidence.
- Exception text is discarded; only the exception class is converted to a stable reason code.
- Paths are never placed in diagnostic records; the storage probe emits only a reason code.
- Resource collection is read-only and uses the Python standard library.
- Probe callbacks must themselves be read-only and should inspect their component owner through a narrow adapter.
- A stuck callback can occupy its own daemon worker until process exit, but cannot occupy more than one worker per registered component or block the check caller.
- The service has no autonomous timer. KSE-10 or the application lifecycle may schedule checks using existing facilities after owner review; no second scheduler is introduced here.

## Application integration

Bootstrap constructs the health service only after the required modules, MainWindow composition and UI bridge composition have succeeded. It registers the service as `self_health_service` in the existing dependency container and exposes the same instance as `window._self_health_service`. A single initial snapshot starts on a daemon thread after Qt's first event-loop tick; it does not add a periodic scheduler or delay the UI. The service is closed before application modules are shut down.

The application probe suite inspects only existing, read-only owners: the non-lazy core module states, Python/Rust extension availability via import specifications (no extension import), the composed Voice service ports, the UI bridge's closed/dispatcher/event state, and the existing runtime-log worker thread. Provider health reads a new metadata-only `ProviderRuntimeState.health_snapshot()` from active session routers. It never tests a route or sends a request. Before a route has real health evidence, provider readiness is `UNKNOWN`. Unconfigured, unobserved, or unavailable signals are not treated as healthy. The probe callbacks do not resolve or activate lazy services and do not touch Qt widgets.

## Verification status

Focused unittest source covers snapshot typing, failure isolation, timeouts, deduplication/rate limiting, recovery, bounded history, metric-unavailable semantics, standard probe registration and read-only adapters. This change is source-authored and statically reviewed only; no local tests, CI, Windows API calls, GPU driver queries or live application probes are claimed as executed. Owner verification remains pending.
