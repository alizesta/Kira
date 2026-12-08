# Kira Platform Rebuild — Runtime Dependency and Lifecycle Map

**Snapshot date:** 2026-12-08  
**Branch:** `new-main`  
**Source snapshot:** `b19760f7dc49fe1e2b73965adc3535c2c597105e` (application sources; subsequent commits during this task only changed the tracker)  
**Task:** KRP-002 — Map every production runtime dependency and lifecycle  
**Evidence type:** Static source inspection of launchers, bootstrap/composition code, module graph, controllers, bridge, persistence adapters, Rust manifests and existing architecture tests. No Windows process trace, device trace, runtime profiler or test suite was executed for this source-only task.

## 1. Executive result

The production application is currently a **Python process hosted by PySide6/Qt**. It has a reasonably explicit Python composition root and dependency-aware service modules, but the root itself lives under `kira/ui/bootstrap.py`, creates the Qt application, owns service assembly and injects those services into a Qt MainWindow. The React/WebShell is an optional presentation path hosted inside Qt WebEngine, not a separate production host. Its QWebChannel bridge is constructed from the already-composed Python service graph.

The repository already has several substantial Rust owners (Harness state transitions/RunStore, Memory, Emotion, Voice device/audio runtime, and KSE Supervisor). They are exposed to the Python product through PyO3 or native process IPC. They are **not yet one Rust application runtime**: no root Rust crate composes the product's Chat, Session, Provider, Settings, Character, Voice, Vision, Skills, MCP, News, Kode and UI capabilities. The Tauri scaffold is independent of the Rust workspace and does not link to any Kira application crate.

This map identifies the current owners and the target replacement boundaries. It is not a migration or proof of runtime behavior. The most important migration constraint is to preserve one owner per resource: do not accidentally create a second microphone, database writer, scheduler, RunStore, settings writer or service graph while replacing the host.

## 2. Production launch and startup call chain

```text
Windows shortcut / start_kira.vbs
  └─ start_kira.bat
      ├─ resolve persistent KIRA_DATA_DIR
      ├─ require .venv/Scripts/pythonw.exe
      └─ scripts/startup_guard.ps1
          ├─ launch guarded Python process
          ├─ wait for first Qt event-loop health acknowledgement
          └─ recover previous source revision on failed startup
              └─ kira.main.main()
                  └─ kira.ui.bootstrap.run_application()
                      ├─ install Python/thread/native crash hooks
                      ├─ create QApplication + splash + log capture
                      ├─ load settings and create DI/EventBus/ModuleManager
                      ├─ register and start application feature modules
                      ├─ create SessionManager + LazyToolAgent
                      ├─ create Qt MainWindow and optional NewsFeedService
                      ├─ inject services into initialize_main_window()
                      ├─ create UIBridgeRuntime from presentation context
                      ├─ install optional Qt WebEngine WebShell/QWebChannel
                      ├─ register health probes and shutdown hooks
                      └─ show window → Qt event loop → startup health signal
```

### 2.1 Launcher and install/update ownership

| Entry | Observed responsibility | Runtime consequence / target owner |
|---|---|---|
| `install.bat` | Selects a persistent data directory, requires Python 3.11/3.12, creates/reuses `.venv`, installs Python dependencies and generates dependency locks; Rust extension setup is part of the install flow | Current install is Python/venv-centric. Final Tauri installer must own runtime prerequisites and data migration; Python must not be required by installed product |
| `start_kira.bat` | Reads `%LOCALAPPDATA%\\ProjectKira\\install_path.txt`, sets model/cache paths, requires `.venv\\Scripts\\pythonw.exe`, invokes `scripts/startup_guard.ps1` | Python interpreter and repository worktree are mandatory for current launch |
| `scripts/startup_guard.ps1` | Starts the guarded process, waits for `KIRA_STARTUP_HEALTH_FILE`, observes crash/timeout and coordinates recovery through KSE/rollback helper | Guard is an external lifecycle owner; its handshake and recovery semantics must be reimplemented/retained for Tauri releases |
| `kira/main.py` | Thin entry point that imports `kira.ui.bootstrap.run_application` | The application entry point currently points directly to UI/Qt composition |
| `update_kira.bat` | Fetches `origin/new-main`, makes a verified pre-update backup, preserves local tracked edits, performs fast-forward update, and flags dependency/Rust rebuild work from changed paths | Update is coupled to Git worktree, Python installer and Rust extension rebuild paths |
| `rollback.bat` / `scripts/rollback_update.ps1` | Verify snapshot manifest/hashes and restore the pre-update source and selected state | Preserve data-safe, verifiable rollback; final updater must roll back a prior Tauri release, not the Qt app |

### 2.2 Bootstrap phases (source order)

1. Install Python/thread/native crash diagnostics before Qt/provider threads are started.
2. Construct/reuse `QApplication`, set app icon/font, create splash, install `ConsoleLogCapture`.
3. Import Chat event/session types, configuration, MainWindow, DI container, EventBus, feature registrations and ModuleManager.
4. Resolve data paths and the default `LocalChatTransferFileAdapter`; load settings from `config.load_settings()`.
5. Construct exactly one Python `DependencyContainer`, `EventBus`, `ChatEventPublisher` and `ModuleManager`; register feature modules and call `start_all()`.
6. Fail startup if a module in `REQUIRED_APPLICATION_MODULES` failed; optional failures are logged and startup continues.
7. Construct `SessionManager(ChatSession)`, `LazyToolAgent`, and `MainWindow`.
8. Start `NewsFeedService` separately (optional); create a lazy `VisionRuntimeProvider` that constructs Qt frame codec and Perception worker on first vision runtime request.
9. Call `initialize_main_window()` with the service graph and ports; the UI composition builds widgets/adapters and application factories, not the service graph itself.
10. Create `UIBridgeRuntime.from_application_context(window.presentation_context)`; install WebShell if selected and available.
11. Build health probes for ModuleManager, data directory, bridge, Voice and sessions; attach Supervisor health integration.
12. Store runtime objects on the window; connect `QApplication.aboutToQuit` handlers; show the window and finish splash.
13. On first Qt event-loop tick, write startup metrics, asynchronously collect health snapshot and signal the startup guard healthy.
14. Exit through `app.exec()`; clean shutdown nonce is signalled only on zero exit code when startup guard is active.

The startup timing logger records phase elapsed time and process memory samples. The source defines labels including Qt ready, application imports, settings loaded, modules registered/started, Harness ready, window composed, window shown and first event-loop tick.

## 3. Python composition root and service dependency graph

### 3.1 Composition boundaries

| Component | Current responsibility | Lifetime / notes |
|---|---|---|
| `kira.ui.bootstrap.run_application` | Actual desktop composition root: creates platform app, DI, EventBus, modules, MainWindow, bridge, health and shutdown wiring | One per desktop process; currently Qt-dependent |
| `DependencyContainer` | Singleton instances and lazy factories keyed by string | Process-local DI; no type-safe compile-time graph |
| `ModuleManager` | Module dependency ordering, start/activate/deactivate/stop/dispose, reverse-creation shutdown and lifecycle telemetry | One manager per bootstrap |
| `ServiceModule` / `_LazyServiceProxy` | Wrap each feature service and register it in DI; can defer actual service creation until first method call | Lazy proxy is a second layer beyond module registration; a module can be STARTED while its real service is not materialized |
| `MainWindow` | Qt host, event dispatch and lazy feature-controller registry | Presentation/native host, not intended to construct application services |
| `initialize_main_window` | Compose Qt widgets and callback adapters around injected application services | UI adapter boundary; architecture tests prohibit constructing application services here |
| `WindowPresentationContext` | Typed views/adapters/services/runtime state for controllers | Window-lifetime presentation graph; state is process-local |
| `UIBridgeRuntime` | One bridge dispatcher + event hub built from existing presentation services | WebShell transport lifetime; does not create another application service graph |
| `SelfHealthService` | Runtime health probes and health snapshots | Closed during application shutdown |

The architecture test `tests/test_composition_root_contract.py` enforces the separation between bootstrap and MainWindow composition, the injection of application dependencies, and the absence of service construction inside the UI composition module. This is a useful existing boundary to preserve while moving the root to Rust.

### 3.2 Registered application modules and declared dependencies

The exact declared graph in `kira/app/feature_modules.py` is:

| Module ID | Declared dependencies | Module classification |
|---|---|---|
| `memory` | — | Required, eager service module |
| `mood` | — | Required, eager service module |
| `characters` | — | Required, eager service module |
| `chat_history` | — | Required, eager service module |
| `conversation_lifecycle` | `chat_history` | Required, eager service module |
| `conversation_organization` | `chat_history` | Optional + lazy |
| `chat_search` | `chat_history` | Optional + lazy |
| `chat_transfer` | `chat_history` | Optional + lazy |
| `web_search` | — | Optional + lazy |
| `shared_skills` | — | Optional + lazy |
| `game_mode` | — | Required, eager service module |
| `desktop_capture` | — | Required + lazy |
| `desktop_context` | — | Required + lazy |
| `provider` | — | Required, eager service module |
| `coding_agent` | — | Optional + lazy |
| `runtime_settings` | `memory` | Required, eager service module |
| `vision` | `game_mode`, `desktop_capture` | Required + lazy |
| `chat_application` | `chat_history`, `conversation_lifecycle` | Required, eager service module |
| `session_application` | `chat_application` | Required, eager service module |
| `initiative_application` | `memory`, `mood` | Required, eager service module |
| `brain_application` | — | Optional + lazy |
| `reflection_application` | `brain_application` | Optional + lazy |
| `voice_application` | — | Required, eager factory module |
| `harness_runtime` | `provider`, `memory` | Required, eager lifecycle module |

There are 24 registered modules. Eight are optional (`conversation_organization`, `chat_search`, `chat_transfer`, `web_search`, `shared_skills`, `coding_agent`, `brain_application`, `reflection_application`). The three required but deferred modules are `desktop_capture`, `desktop_context` and `vision`. The remaining 13 are not marked lazy.

**Important lifecycle nuance:** `start_all()` starts every registered module. For a lazy `ServiceModule`, startup publishes a `_LazyServiceProxy` without constructing the concrete service. The manager can therefore report the module as STARTED while the implementation has not been constructed or exercised. `REQUIRED_APPLICATION_MODULES` is computed by excluding only the optional set, so the three deferred required services are required at registration/start state but their actual factory/device dependencies are not validated until use. Future readiness checks must distinguish *registered*, *module started*, *service materialized*, *resource acquired* and *capability ready*.

The dependency graph is incomplete by design: it captures declared feature-service edges, not every dynamic import, callback reference, Qt object parent, worker/process edge, database writer, model route or operating-system handle. Those are mapped in the following sections.

## 4. UI host, controller and bridge graph

### 4.1 Qt production host

`kira/ui/main_window.py` creates a `QMainWindow` and registers lazy controller factories for:

- `runtime`
- `chat`
- `attachments_vision`
- `game_audio`
- `attachments`
- `lifecycle`
- `provider_settings`
- `character_settings`
- `voice_settings`
- `session`

The `FeatureControllerRegistry` materializes each controller on first access and routes Qt events to designated owners: show/hide/change → lifecycle; resize → session; close → runtime; drag-enter/drop → attachments/vision. These controllers are a second lazy graph distinct from the application `ModuleManager`. The MainWindow also owns a 25-second `QTimer` for rotating the input placeholder when the composer is empty.

The actual widget composition is in `kira/ui/main_window_composition.py`; it creates tabs/pages, tray/companion, shortcut installation, motion manager, lazy speaker/game monitor, Qt timers and callback adapters. The application services are injected from bootstrap. This remains a broad Qt composition module and is a key migration boundary for KRP-061 slices and KRP-032/034 host responsibilities.

### 4.2 WebShell bridge

```text
React/Vite bundle (ui-spike)
  └─ Qt WebEngine local-file view (kira.ui.web_shell.WebShell)
      ├─ QWebChannel: window.kiraBridge.dispatch(JSON)
      │   └─ UIBridgeRuntime
      │       ├─ BridgeDispatcher + service handlers
      │       └─ BridgeEventHub ← ChatEventPublisher / Settings / Vision / Kode signals
      └─ KiraShellApi: navigation, page lifecycle, tray/window/companion,
         clipboard and notifications via Qt objects
```

- `UIBridgeRuntime.from_application_context` maps already-composed Chat, Session, Character, Mood, Memory, Provider, Voice, Vision, Game Mode, Skills, News, MCP, Settings, Kode, ToolAgent, diagnostics and session-manager objects into bridge handlers.
- It reuses the already-composed RuntimeController and VoiceApplicationService; the bridge does not intentionally open a second microphone or speaker.
- `WebShell` registers the QWebChannel bridge and shell API in the Qt WebEngine page; local bundle navigation is constrained to its bundle directory and remote content access is disabled.
- `kira/ui_bridge/transports.py` also contains an authenticated loopback WebSocket transport, but bootstrap explicitly does **not** start a socket/listener. This is a dormant/optional transport, not evidence that Tauri already communicates with Core.
- WebShell installation is selected by `ui_engine` setting or `KIRA_UI_ENGINE`; unknown values fall back to legacy. The legacy Qt UI remains the production fallback.
- `ui-spike/src-tauri/src/main.rs` only runs `tauri::Builder::default()`; it registers no Kira commands, state, events or composition root. Its Cargo package is separate from the `rust/` workspace and does not depend on any Kira crate.

### 4.3 UI and service lifecycle are not interchangeable

There are at least three separate registries/lifecycles in the current process:

1. Application modules and lazy service proxies (`ModuleManager`).
2. Qt feature controllers (`FeatureControllerRegistry`).
3. Web page route/lifecycle registry (`PageRegistry` in the WebShell).

They manage different objects. A page being active does not prove its service is materialized; a service module being STARTED does not prove an audio/capture resource is acquired; a Qt controller being materialized does not imply the corresponding Web route is active. The target should expose one Rust-owned capability/lifecycle state model and keep React route visibility as presentation state only.

## 5. Runtime workers, timers and device/resource owners

| Resource / activity | Current owner / construction path | Stop / lifecycle path | Migration constraint |
|---|---|---|---|
| Qt GUI event loop, splash, UI timers, tray and windows | `QApplication`, `MainWindow`, `main_window_composition.py`, feature controllers | Qt close/aboutToQuit, lifecycle controller and window teardown | Tauri owns native window/event-loop resources; Rust owns application shutdown policy |
| Placeholder timer | `MainWindow._init_input_hint_rotation`, 25-second `QTimer` | Qt object/window lifetime | Replace with React presentation state/effect; no Rust domain timer needed |
| UI animation/motion and music watcher timers | MotionManager and timers created during Qt composition | Controller/window shutdown paths | React owns visual animation; native timers only if OS/device lifecycle needs them |
| Voice local microphone / ASR | `VoiceApplicationService` + listener factory; Rust `kira-voice-runtime`/CPAL path selected through `RustVoiceBackend` and NativeLocalVoiceListener | Voice service/controller stop and device release; Rust runtime owns actual CPAL handles on native path | Exactly one mic/device owner. Do not let Tauri and Rust independently open the same device |
| TTS / speaker playback | Voice service + lazy speaker adapter; Rust TTS bridge/runtime and CPAL playback on native path | Voice stop/speaker stop, wait for playback completion before route/backend switch | One playback queue/device owner, explicit drain and cancellation |
| Gemini Live voice | RuntimeController + Gemini worker/WebSocket adapter, reusing Voice service/backend | Controller stop, worker completion and device-release checks | Rust owns session/device policy; network transport is an adapter; typed cancellation and close acknowledgement required |
| Vision frame/capture worker | Lazy `VisionRuntimeProvider` constructs `QtVisionFrameCodec`, `GeminiLiveTransportAdapter`, `PerceptionWorkerController` on demand | Controller closes capture/worker; parented to MainWindow; close-state and Game Mode predicates | Tauri capture APIs are adapters only; Rust owns consent, foreground identity, frame freshness, queue bounds and policy |
| Game Mode/audio listener | GameMode service plus Qt lazy monitor/controller | Explicit monitor/feature stop and Qt lifecycle | One capture/audio owner shared with Vision; no duplicate game listener |
| Harness foreground Run | ToolAgent / Harness adapters construct per-turn `HarnessRuntime`; Rust `kira_harness_core` owns Run transitions and optional durable RunStore | Cancel/approval/resume; ToolAgent/RunStore shutdown path | Consolidate into one Rust application runtime; no second loop, scheduler or store |
| Harness background jobs | `BackgroundApplicationService` → `BackgroundQueue` → lazy runtime factory; ticked by initiative/timer owner | `stop_all`, queue cancel, active Run cancellation | One shared Rust Run admission/execution/cancellation authority |
| Harness worker process | `worker_main.py` is a protocol worker entry; broker starts it; it does not spawn children | Broker/process supervisor | Replace production Python worker with Rust/native isolated worker where required; preserve authenticated bounded protocol |
| Memory background workers | Rust Memory engine is wrapped by `MemoryServiceAdapter`; Python adapter tracks vector/backfill/warmup/query-embedding worker sets and queues | `stop()` waits up to 15 seconds for workers, drains native observation, checkpoints/backups each opened character DB | Rust becomes sole owner of scheduling, worker lifecycle and durable store; migration must preserve per-character stores |
| Emotion runtime | `RustEmotionRuntime` / `RustEmotionDirector` invoke PyO3 `kira_emotional_engine`; runtime opens/closes each character | Per-character Rust close/flush and UI lifecycle | Keep Rust as domain/persistence owner; remove Python facade only after Rust app contract replaces it |
| News feed | `NewsFeedService` constructed and started outside ModuleManager | Separate `aboutToQuit.connect(news_feed_service.stop)` | Move lifecycle into Rust application composition; include it in startup-failure cleanup |
| Health snapshot | Separate daemon thread `KiraInitialHealthCheck` after first event-loop tick | Best-effort; service closed on aboutToQuit | Rust health task needs cancellation/join/deadline and no untracked daemon lifetime |
| Initial startup guard acknowledgement | `QTimer.singleShot(0, record_interactive_startup)` after window show | Guard timeout/recovery if no acknowledgement | Tauri should acknowledge only after Rust recovery + WebView load + first interactive frame, not merely process creation |

The exact thread inventory is not exhaustive at source level: many worker classes are created dynamically from controllers or service adapters. Before any worker migration, use the task's listed owner paths to identify every constructor, parent, callback, queue and join/stop call in the concrete slice.

## 6. Persistence, configuration and external dependency owners

| Data / dependency | Current source of truth / path | Current writer or authority | Target |
|---|---|---|---|
| Persistent data root | `storage.default_data_dir(ROOT)`, override `KIRA_DATA_DIR`; Windows install path stored separately under LocalAppData | `kira/storage.py`, `kira/config.py` | Rust path policy + Tauri platform path adapter; preserve selected existing directory |
| Settings | `DATA_DIR/settings.json` | `config.load_settings/save_settings`, RuntimeSettingsApplicationService, settings UI adapters; secret protection via `secret_store` | Rust Settings domain/repository, typed versioned schema and secure secret port; React never writes file |
| Chat/conversations | `DATA_DIR/kira_memory.sqlite3` | `SqliteChatRepository`, schema/connection/recovery/snapshot/pending-queue collaborators | Rust Chat/Conversation repository; transactional migration and one writer |
| Long-term Memory | Native `kira_memory_engine`, per-character configuration/engine map; adapter is `MemoryServiceAdapter` | Rust Memory engine owns policy and durable memory; Python adapter currently owns worker scheduling and settings facade | Rust application owns complete lifecycle + store; preserve per-character identity and backup |
| Emotion / relationship state | Native `kira_emotional_engine`; Rust runtime opens each character using runtime-state and legacy mood paths | Rust owns transitions, learning and durable aggregate; Python adapter/director supplies platform facade and some lifecycle inputs | Rust application contract directly owns lifecycle; no Python runtime facade in final product |
| Harness Run state | `DATA_DIR/kira_harness_runs.db` through Rust `RunStore`; JSON `kira_harness_pending.json` fallback exists | Rust `kira_harness_core` owns transitions/RunStore when extension available; Python adapters still orchestrate runtime/model/tool loop | Rust one RunStore + one scheduler/admission/loop; remove JSON fallback only after verified migration |
| Skills | `DATA_DIR/skills` | SharedSkillsApplicationService + settings persistence | Rust shared capability catalogue/installer/authorization |
| Logs / crash evidence | `DATA_DIR/logs`, startup metrics, launcher log, native crash log | Python RuntimeLogWriter, ConsoleLogCapture and Rust telemetry sinks | Rust tracing/diagnostics with redaction and one ordered shutdown flush |
| Provider/model/network | Settings + ProviderApplicationService/route policy, provider runtime state and client adapters | Mostly Python application services and client adapters; secret store for credentials | Rust application policy/orchestration with isolated provider/network adapters |
| Voice models and binaries | Data/cache directories plus installed native host/extension artifacts | Install scripts, ASR manager, local voice setup and Rust host processes | Versioned Tauri installer/updater + Rust capability checks; no runtime Python |
| KSE Supervisor | Rust `kse-supervisor`, Windows service/pipe/sandbox/deployment modules; install/uninstall scripts | Independent trusted Supervisor boundary and external startup guard integration | Retain as the sole trusted recovery/activation authority; define typed Rust Core client contract |

**Do not conflate stores:** Chat history, Memory, Emotion, Harness Run state, Settings and logs have distinct schemas, retention, recovery and owners. KRP-015 must not merge them into one generic database. Rust Core may share validated IDs/clock/error contracts, but each bounded context retains its own repository and migration.

## 7. Rust workspace dependency and runtime inventory

The `rust/Cargo.toml` workspace currently has 13 members. The graph below reflects direct path dependencies visible in the manifests; it is not a complete crate-level API/import graph.

| Crate | Role observed in source/manifest | Direct internal dependency / bridge |
|---|---|---|
| `kira-core` | Shared IDs/validation/persistence primitives; optional SQLite feature | No internal dependency |
| `kira-harness-core` | Run state transition authority and durable RunStore; PyO3 feature optional | Standalone; no direct `kira-core` dependency in manifest |
| `kira-memory-engine` | Character-isolated durable Memory engine; PyO3 extension | `kira-core` with SQLite |
| `kira-emotional-engine` | Deterministic Emotion runtime, learning and persistence; PyO3 extension | `kira-core` with SQLite |
| `kira-voice-runtime` | Real-time audio/device contracts and bounded runtime (CPAL) | `kira-voice-text`, `kira-voice-asr-protocol` |
| `kira-voice-text` | Persian speech text/prosody/PCM helpers | Standalone |
| `kira-voice-asr-protocol` | Bounded JSON-line protocol for isolated ASR host | Standalone |
| `kira-voice-asr-host` | Process-isolated Sherpa-ONNX ASR executable | `kira-voice-asr-protocol` |
| `kira-voice-ezafe-host` | Process-isolated Persian ezafe classifier | Standalone executable dependency set |
| `kira-voice-asr-bridge` | Optional PyO3 bridge to native ASR runtime | `kira-voice-runtime` |
| `kira-voice-tts-bridge` | Optional PyO3 bridge to TTS scheduler/CPAL playback | `kira-voice-runtime` |
| `kira-voice-live-bridge` | Optional PyO3 bridge for Gemini Live PCM/WebSocket packets | `kira-voice-runtime` |
| `kse-supervisor` | Independent trusted supervisor, IPC, deployment, recovery, Windows service/sandbox | Standalone |

Findings:
- Most existing Rust crates use Rust 1.85; the separate Tauri scaffold declares Rust 1.77. This toolchain mismatch must be resolved before workspace/host consolidation.
- Memory, Emotion and Harness currently expose PyO3 extension surfaces; Voice has both native host/bridge processes and a Python-facing adapter path. These are integration seams, not a Rust app composition root.
- `kira-harness-core` does not yet depend on `kira-core` in its manifest, despite the intended shared Kernel direction. Audit before changing dependencies.
- Tauri's package is `kira-ui-platform-spike`, is outside `rust/`, has no Kira crate dependencies and registers no commands/events/state. Its bundle is inactive in the inspected config.
- Supervisor is intentionally a separate trust boundary; do not fold its privileged activation/recovery code into the ordinary UI command surface.

## 8. Network, provider and external-process boundaries

| Boundary | Current owner | Observed coupling |
|---|---|---|
| Model routing / failover | `ProviderApplicationService`, route policy, provider runtime state and client adapters | Chat and Harness obtain model calls through Python factories/callbacks |
| Ollama/local model | Python Ollama client/setup and provider adapter | Local process/network and model catalogue are not yet Rust application ports |
| Cloud model providers | Python provider adapters and secret/config access | Credential reads and retry/quota state are Python-owned |
| Web/research search | WebSearchApplicationService and ChatSearch | Called by Chat command/application handlers; optional lazy module |
| News/AIWU | NewsFeedService + NewsPostGenerator + provider router | Started outside ModuleManager; character profile used to create post prompts |
| MCP | Python MCP client/hub/registry/config | Integration lifecycle and dispatch are not yet consolidated into Rust authorization broker |
| Gemini Live | Python WebSocket/client adapter + Qt RuntimeController and Voice service; Rust bridge handles PCM packet support | One audio owner must be retained while moving session policy and lifecycle |
| Native ASR | Sherpa host executable + bounded JSON-line protocol | Separate process boundary; supervisor/process broker and cancellation must be explicit |
| Kode / tools | LazyToolAgent → ToolAgent, Harness broker/dispatcher/registry, optional worker processes | Python still coordinates model/action loop and OS tool access while Rust owns part of Run state and Supervisor trust |
| KSE | Rust Supervisor executable/service and authenticated local IPC | External trusted process; startup guard invokes rollback/recovery path |

Network calls, provider adapters and native worker processes must be treated as ports/adapters under the final Rust application owner. UI code must never own provider retry policy, secrets, process execution or device handles.

## 9. Lifecycle and ownership risks found

These are source-derived risks or migration constraints, not claims that a production failure was reproduced.

### R1 — Composition root is in the UI/platform layer

`kira.main` delegates directly to `kira.ui.bootstrap`, and the bootstrap imports Qt before building application services. This reverses the intended target architecture. KRP-013 should establish a Rust composition root independent of any UI; Tauri should attach to it rather than become a second service constructor.

### R2 — "Started" does not necessarily mean ready

Lazy ServiceModule registration can publish a proxy and mark it started without creating the service. In addition, VisionRuntimeProvider and Qt feature controllers defer their own construction. Health/readiness must expose distinct lifecycle states and actual resource readiness.

### R3 — Multiple independent lazy registries complicate teardown

Application ModuleManager, Qt FeatureControllerRegistry and Web PageRegistry have separate membership, activation and lifecycle. During migration, replace these with Rust capability/service lifecycle contracts; do not port all three registries as separate runtime managers.

### R4 — Harness shutdown callback ordering appears unsafe

Bootstrap connects `module_manager.shutdown` to `aboutToQuit` before connecting the later `_shutdown_harness` callback. ModuleManager shutdown disposes/unregisters the `harness_runtime_module` service. The later callback then attempts `container.resolve("harness_runtime_module")` and catches every exception silently. Given Qt's ordered direct signal delivery, the explicit `HarnessRuntimeModule.shutdown()` path appears unreachable in this connection order. Verify with a focused lifecycle test before changing it; ensure active Runs are drained/cancelled before RunStore closes.

### R5 — Mood service appears to have a second instance

The module graph creates/injects `mood_service` from the container, while after composition bootstrap separately constructs another `MoodStateService()` and only that second instance is connected to `aboutToQuit` for shutdown. Confirm whether the module instance has its own lifecycle/dispose behavior; avoid two independent mood owners or shutdown of the wrong instance.

### R6 — Startup exception cleanup omits separately started News service

NewsFeedService is started before the later Vision/UI/bridge/health composition steps. The enclosing startup exception path shuts down ModuleManager, closes EventBus, restores log capture and closes splash, but does not stop `news_feed_service` if a later step fails. Add failure-injection coverage and a single rollback stack in the future composition root.

### R7 — Some workers are daemon/best-effort rather than joined under one shutdown deadline

The initial health snapshot uses a daemon thread. Memory has an explicit 15-second drain and checkpoint contract; voice and vision have device-release checks; Qt timers/workers have controller/window lifetimes. The final Rust lifecycle needs a single deadline/cancellation tree, ordered drain, error aggregation and bounded shutdown—not scattered best-effort callbacks.

### R8 — Python and Rust both appear in critical domain paths

Memory/Emotion/Harness/Voice have Rust cores, but Python adapters still schedule workers, compose model/action turns, supply callbacks, choose runtime routes or manage platform lifecycle. The target must migrate the whole use case and its lifecycle, not merely call the existing extension from a new UI.

### R9 — Tauri toolchain and crate graph are not aligned

The Tauri scaffold uses Rust 1.77 and is a separate Cargo package, while the application Rust workspace declares 1.85. It cannot yet serve as a host for the existing Kira Rust domains without deliberate workspace/toolchain integration.

### R10 — Persistent state has multiple owners and backup semantics

Chat uses SQLite with schema migration/recovery/snapshots/pending queue; Memory and Emotion have native per-character persistence and backup behavior; Harness has a Rust RunStore plus a JSON fallback; Settings uses versioned JSON and protected secrets. Migrations must be context-specific, idempotent and rollback-tested. Do not replace them with a generic store or two active writers.

## 10. Migration dependency order and task implications

1. **KRP-003:** Freeze bounded contexts and ownership based on this graph; resolve the lifecycle risks above as architecture decisions or explicit follow-up tests.
2. **KRP-004:** Define versioned Rust↔Tauri↔TypeScript commands/events/streams/errors/cancellation and character/session scope. The current QWebChannel JSON dispatcher is only a legacy transport reference.
3. **KRP-005:** Capture real local test baselines and owner-only Windows/device gates before implementation.
4. **KRP-010–013:** Audit crate dependency edges, introduce the small Kernel, define ports and implement one Rust composition root/lifecycle.
5. **KRP-014–029:** Move domain/service owners and their workers/stores into Rust in dependency order. Do not let Tauri or React create services.
6. **KRP-030–035:** Attach Tauri to the existing Rust root; move native OS/device operations to narrow Tauri/platform adapters; retire QWebChannel per migrated slice.
7. **KRP-040–053:** Consolidate React and make it a client of typed IPC only.
8. **KRP-060–069:** Remove residual shared Qt/Python host/runtime only after each feature slice has deleted its old implementation in the same migration commit.
9. **KRP-080–085:** Validate all data migrations, authorization, crash recovery, clean install/update and Windows/WebView2 behavior.

## 11. Verification performed and remaining gates

**Inspected (source):**
- Launch/install/update/rollback: `start_kira.bat`, `install.bat`, `update_kira.bat`, `rollback.bat`, `scripts/startup_guard.ps1`, `scripts/rollback_update.ps1`.
- Composition/lifecycle: `kira/main.py`, `kira/ui/bootstrap.py`, `kira/app/{dependency_container,feature_modules,module_manager,service_module,event_bus,runtime_state}.py`, `kira/ui/{main_window,main_window_composition,feature_controller_registry,window_presentation_context,web_shell}.py`.
- Services/resource owners: `kira/app/{chat_composition,session_composition,voice_composition,vision_runtime}.py`, `kira/ui_bridge/{runtime,transports}.py`, `kira/harness/{runtime,harness_runtime_module,store,worker_main}.py`, `kira/services/memory_service.py`, `kira/voice_backend/rust.py`, `kira/chat/sqlite_repository.py`, Emotion adapters and config/storage.
- Rust manifests: all 13 workspace member manifests, plus `ui-spike/src-tauri/Cargo.toml`, entry point and Tauri config.
- Existing architecture/regression tests: `tests/test_composition_root_contract.py`, `tests/test_harness_runtime.py`, `tests/test_runtime_state.py`, `tests/test_runtime_settings_application.py`.

**Not run:** Python unit tests, Rust cargo tests/check/clippy, frontend install/build/typecheck, Windows launch, Qt/WebView2/Tauri runtime, microphone/speaker, screen capture, tray/overlay, clean install/update/rollback, process/thread inspection or performance measurements. No source code or runtime dependency was modified in this task.

**Source verification limitation:** GitHub source inspection can establish declarations, wiring and call sites; it cannot prove actual process/thread ordering, hardware exclusivity, runtime readiness, shutdown timing or installed-package contents. Those remain explicit test/acceptance gates.

## 12. KRP-002 completion boundary

This document provides the source-backed runtime dependency/lifecycle map and identifies the composition roots, declared dependency graph, transport boundaries, key resource owners, stores, launch/update paths and source-level lifecycle risks. It does not claim that runtime traces or behavior-level tests have passed.

Next task after KRP-002: **KRP-003 — Freeze the target architecture and ADR**, using the ownership/risk findings here and the target architecture document. KRP-005 must separately establish executable test baselines before implementation work.
