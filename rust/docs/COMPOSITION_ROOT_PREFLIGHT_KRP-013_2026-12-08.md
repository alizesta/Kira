# Composition Root and Lifecycle Preflight — KRP-013

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-013 implementation is not started. KRP-005 executable baseline, KRP-011 Kernel and KRP-012 domain boundaries remain prerequisites.
**Execution:** Source inspection only; no code, manifest, dependency or lockfile changes; no tests, Cargo commands, Python imports or GitHub Actions.

## 1. Current ownership

The production entry point is kira/main.py, which imports and calls kira.ui.bootstrap.run_application. The bootstrap creates QApplication, crash hooks, settings, DependencyContainer, EventBus, ModuleManager, feature registrations, service instances, MainWindow, QWebChannel bridge, health probes and shutdown hooks. The composition root is therefore coupled to Qt and UI startup.

The current Python infrastructure has useful behavior to preserve, but it is not the final architecture:
- DependencyContainer stores factories/instances behind string keys. It has no compile-time dependency graph or typed application root.
- register_application_modules declares a dependency map and lazy feature factories. Its current map includes 24 feature services and marks some required capabilities as deferred.
- ModuleManager owns registration, dependency-aware start/activation, reverse-creation-order shutdown and disposal.
- ServiceModule and _LazyServiceProxy provide one-instance lazy lifecycle behavior. For lazy modules, registration/start can publish a proxy and mark the module started before the wrapped service is constructed or actually active.
- EventBus is a bounded in-process queue (256 pending publications) with typed and legacy publication paths. It is not the new Runtime composition root and must not be duplicated by another event bus.
- The Rust workspace has no product application binary/composition crate. kira-core is a shared domain-neutral contract crate, not the Runtime.

Source anchors: kira/main.py, kira/ui/bootstrap.py, kira/app/dependency_container.py, feature_modules.py, module_manager.py, service_module.py, event_bus.py, runtime_state.py, rust/Cargo.toml, rust/kira-core/src/lib.rs.

## 2. Target ownership

Implement exactly one Rust-owned application Runtime and composition root. The root is constructed by the Tauri host once per process and owns the application service graph, state recovery, module lifecycle, authorization, event/stream/cancellation coordination and graceful shutdown. Tauri is an outer host/adapter; React attaches to the Runtime through the versioned KRP-004 IPC contract.

The root must not be placed in kira-core if that would turn the Kernel into a service container or pull domain implementations inward. The exact crate placement follows KRP-010/011/012 dependency boundaries; do not introduce a speculative second workspace root or duplicate scheduler.

### Composition boundary
- A typed builder accepts explicit ports/adapters (configuration, stores, clock, secret vault, provider clients, OS/device adapters, Supervisor client and telemetry sink).
- Construction validates required dependencies and fails before advertising readiness if a required adapter or invariant is missing.
- Each stateful owner is instantiated once and injected into all use cases that need it. No UI, Tauri command handler, page, bridge or feature module creates another instance.
- Domain crates expose their own application-facing ports; concrete SQLite, network, OS, Python/PyO3 and Tauri adapters remain outside domain implementations.
- Tauri managed state holds a cloneable handle/reference to the one Runtime; it does not call domain constructors from individual commands.
- Character/session/conversation identity is explicit at command admission and validated by the owning use case.

## 3. Startup state machine

The following sequence is the proposed lifecycle contract, not yet implemented:
1. ProcessCreated — establish process identity/single-instance policy and minimal crash-safe diagnostics; do not expose commands yet.
2. ConfigurationLoaded — load typed configuration, validate schema and secrets references, apply versioned migrations without leaking secret values to React.
3. StoresOpened — open each store through its owning domain adapter; no generic shared database writer.
4. RecoveryRunning — recover durable Harness Runs, approvals/leases/checkpoints, Memory/Emotion journals and any required migration/reconciliation state. Preserve each domain's store ownership.
5. CoreConstructed — construct the typed Runtime graph once; validate dependency graph and required capabilities.
6. RequiredModulesReady — start only required startup services. Optional and deferred features report Registered/Deferred separately from Ready/Active. A lazy proxy must never be presented as a materialized service.
7. HostAttached — register allowlisted Tauri commands, events and streams over KRP-004; attach the WebView without constructing another service graph.
8. FrontendReady — wait for a bounded frontend-ready handshake after initial React hydration and IPC subscription registration.
9. Ready — publish health/readiness only after recovery, required services and host attachment have succeeded.

Any startup failure unwinds the successfully constructed resources in reverse dependency order using a single rollback stack. Rollback errors are aggregated and retained as diagnostics; they must not be swallowed or mask the primary failure. The app must not enter Ready after a best-effort failure of a required capability.

## 4. Shutdown state machine

1. Quiescing — reject new command/run admissions and mark readiness false.
2. Cancelling — signal cancellation to active requests, streams, Harness runs and background work; wait only within a bounded monotonic deadline.
3. StoppingModules — stop active optional/background modules in reverse dependency order; no dependent service may outlive its dependency.
4. ReleasingResources — stop and join workers, close Vision capture, release the single Voice microphone/speaker owner, close native host processes and unsubscribe event consumers.
5. Persisting — checkpoint/flush each domain store through its owner; preserve idempotent recovery state for work that did not stop cleanly.
6. ClosingAdapters — close database/network/OS/Supervisor adapters after their dependents have drained.
7. Stopped — emit final redacted diagnostics and release process locks.

Shutdown must be idempotent. Every stage has a shared deadline/cancellation context; a timeout or cleanup error is surfaced in a structured shutdown report. No catch-all empty handler may convert a failed required cleanup into success.

## 5. Existing lifecycle risks to carry into implementation

- Qt owns composition: current root cannot survive Qt retirement as-is. Move composition before the Tauri host is promoted.
- Lazy readiness ambiguity: ServiceModule can report a lazy proxy started before the service factory has run. The new Runtime needs distinct Registered, Constructed, Starting, Ready, Active, Failed, Stopping and Stopped semantics (or a smaller justified state model) with explicit readiness predicates.
- Three lifecycle registries: Python ModuleManager, Qt FeatureControllerRegistry and Web PageRegistry have different responsibilities. Do not port all three as competing Runtime managers; Rust owns capability/service lifecycle, React owns route visibility, and Tauri owns native window lifetime.
- Harness shutdown callback ordering: KRP-002 identified that ModuleManager shutdown is connected before the later explicit Harness shutdown callback. ModuleManager may dispose/unregister the Harness service before that callback resolves it, while the callback silently catches exceptions. Add a focused lifecycle regression before changing shutdown order.
- Duplicate service construction risk: KRP-002 identified a possible duplicate MoodStateService instance between container registration and shutdown wiring. The new builder must prove single-instance ownership by construction.
- Partial startup rollback: NewsFeedService is started separately from ModuleManager; the current startup exception path does not visibly stop it if a later bootstrap stage fails. Use one rollback stack for every started resource.
- Workers/devices: existing Qt and Python workers have mixed join/drain semantics. Voice, Vision and Game Audio must keep one device/capture owner and bounded stop/cancel behavior.
- Supervisor boundary: keep kse-supervisor independent as the trusted recovery/activation boundary. The application Runtime may use its port but must not absorb or bypass Supervisor authority.

## 6. Implementation acceptance gates

After KRP-005, KRP-011 and KRP-012 are complete:
- Implement one typed Rust composition root in the crate selected by the approved dependency graph.
- Add deterministic builder tests for missing dependencies, invalid graph, duplicate registration, construction failure and reverse-order rollback.
- Add startup failure-injection tests at every phase and assert all previously acquired resources are released exactly once.
- Add shutdown tests for active Runs, pending approvals, model/provider requests, streams, Voice devices, Vision capture, worker panics and store flush failures.
- Verify required/deferred/optional readiness semantics and ensure Tauri cannot publish Ready before Runtime recovery and frontend handshake.
- Prove each stateful resource has exactly one owner; assert no second EventBus, RunStore, scheduler, Voice device owner, settings writer or service graph.
- Run cargo fmt --check, cargo check --workspace --locked, cargo test --workspace --locked and cargo clippy --workspace --all-targets --locked after the owner-run baseline is available.
- Keep the existing Python/Qt host active until the replacement reaches parity; then retire each migrated slice in its own task/commit. This preflight authorizes no premature Qt deletion.

## 7. Verification boundary

This document is a source-derived implementation preflight only. It does not claim that the current Python lifecycle passes or fails runtime tests, that the proposed Rust Runtime exists, or that Tauri starts the product. KRP-005 remains blocked because the owner's Windows toolchain/worktree is unavailable in this session and Actions were not authorized. No source code was changed.