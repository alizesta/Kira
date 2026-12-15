# KIRA ARCHITECTURE MASTER ROADMAP

**Historical snapshot — not the current as-built source.** Use [the current Rust/Tauri architecture](ARCHITECTURE.md) and the [active root tracker](../PROJECT_TRACKER.md). The following material is retained as a dated Python/PySide6 migration baseline.\n\n> **Migration-baseline notice (2026-12-08):** This document describes the former Python/PySide6 implementation and remains useful as a map of existing behavior during migration. It is not the final architecture. The approved target is [one Rust application core + one React Web UI + Tauri/WebView2](PLATFORM_REBUILD_ARCHITECTURE.md), tracked in [the active platform rebuild tracker](../PROJECT_TRACKER.md). The final product contains no Qt/PySide6 UI, legacy widget screen or required Python application runtime.


**Historical snapshot date:** 2026-11-19  
**Current synchronization:** 2026-12-01; reviewed `new-main` HEAD `33d17f440385ce6f3ab9e80b33606d4759abe6ab`. Historical audit dates, counts and branch-specific notes below remain unchanged.  
**Merged application-architecture deltas (2026-11-24 snapshot):** PRs #239 (startup deferral), #240 (topic-scoped tool schemas), #243 (inactive Session/service deferral), and #246 (Chat/UI import boundaries, history facade and SQLite schema manager) were recorded as merged at that snapshot.  
**Historical pending-acceptance note (2026-11-24):** PR #248 (idle avatar/render and worker-import optimization) and PR #250 (lazy voice settings toggle guard) were open at that snapshot. This is not a statement of their current PR status. Their tests and Windows runtime/CPU/memory measurements were not accepted in that historical record. Workflow jobs with empty step lists are infrastructure failures, not test passes.
**Repository:** `alizesta/Kira`  
**Base branch:** `new-main`  
**Historical source baseline SHA:** `0a84bbdc3d47afb1728ff314a056b49e6e56848b`  
**Historical evidence:** TASK 015 static audit; TASK 013+014 integration PR #48; TASK 017–020 source work and handoff; source at the historical baseline SHA; and PR #98 (merge commit `0a84bbdc3d47afb1728ff314a056b49e6e56848b`) correcting stale Chat event test contracts and CI path filters.  
**Verification boundary:** Source and documentation were statically inspected. PR #98 merged the stale Chat event test-path/assertion fixes and added the test file to the lifecycle workflow path filter. Its GitHub Actions jobs still completed without an assigned runner (`runner_id=0`, `steps=[]`) and logs were unavailable (`BlobNotFound`). No Python test, import, compile or desktop runtime pass is claimed from those jobs.

> This is the canonical detailed architecture reference, linked from the root `ARCHITECTURE.md` index. It distinguishes the repository state observed at this snapshot from the desired migration direction. A planned boundary is not evidence that the boundary is already implemented.

## 1. Executive architecture summary

Kira is a modular-monolith PySide6 desktop application. The Python entry point (`kira/main.py`) delegates to the single production Composition Root (`kira/ui/bootstrap.py`), which constructs the dependency container, shared EventBus, typed Chat event publisher and ModuleManager, registers the application service/factory graph through `kira/app/feature_modules.py`, and injects those services into the desktop composition. The application and Chat layers remain toolkit-independent; Qt worker/signal/device translation lives in `kira/ui/application_adapters.py`, behind explicit ports. The production window is a thin `QMainWindow` shell composed with eight window-scoped Feature Controllers. `FeatureControllerRegistry` owns controller membership and Qt event routing, while `WindowPresentationContext` exposes allowlisted state, services, adapters and views; arbitrary MainWindow attribute forwarding has been removed. The 5,634-line legacy `kira/oldmain.py` and its 322 MainWindow methods have been removed from the runtime. Chat and Voice application composition receives typed ports rather than a concrete MainWindow. Qt orchestration, worker/resource lifecycle, dialogs and rendering stay in the owning UI controllers; application policy stays in injected services.

The Chat domain is the most clearly separated feature area. All fourteen Chat task modules are present on `new-main` after PR #48 merged TASK 013 and TASK 014 together. The Chat core services are designed to be Qt-free and communicate through injected contracts. Persistence remains the durable storage boundary. Runtime Session state is separate from durable Conversation state. The EventBus broadcasts notifications; it is not a general-purpose service-call router. ToolAgent's transient caches, permission taint/grants, confirmations, cancellation and task-control bookkeeping are isolated by character Session. WebIntel's resumable research data is persisted in a per-character namespace, and its process-wide worker cancellation facade is activated for only one serialized research owner at a time. Brain reply hints, turn counters and Reflection rate limits are also per character; the legacy Kira brain file remains backward-compatible, while the optional Memory Writer cursor remains global to the shared history stream.

The ModuleManager and DependencyContainer are used by Bootstrap to register the application-wide service/factory graph, including Memory, Mood, Character Profile, Chat History, Conversation Lifecycle/Organization/Search/Transfer, Web Search, Shared Skills, Game Mode, Provider, Coding Agent, Runtime Settings, Vision, Chat, Session and Voice. Concrete Chat/Session/Voice runtime instances and Qt-bound workers remain window-scoped where their callbacks and resource lifetimes require it; they are not converted into application-wide singletons.

## 2. Evidence and status interpretation

TASK 015 audited TASK 001–014 against `new-main` at `b5d386fac1423b1b0cd07199426aef4f214e4d97`. Its final recorded counts were **12 DONE / 2 PARTIAL / 0 NOT DONE / 0 BLOCKED / 0 UNVERIFIED**, with a decision of **NOT READY FOR TESTING**. TASK 010 was corrected to DONE after its production wiring was traced through `MainWindow.__init__ → _install_chat_commands() → ChatApplicationService.set_command_registry()`.

At the audit snapshot, TASK 013 and TASK 014 were PARTIAL because their branches had not yet reached `new-main`. They were subsequently integrated together by merged PR #48. The current `new-main` HEAD is the merge commit above, and the two modules and their shared event/public exports are present in the current tree. This is a post-audit integration delta; it does **not** rewrite the historical TASK 015 counts or constitute runtime acceptance.

The original NOT READY FOR TESTING decision is retained as the historical audit result. The PR merge resolves its stated integration blocker. The subsequent source delta implements the missing Session application orchestration and the main Provider/Vision/Coding Agent/Runtime Settings/Character policy boundaries on `new-main`; this updates source status only, not runtime acceptance. No test or compile pass is claimed because GitHub Actions did not assign a runner.

Status labels in this document:
- **Implemented / statically present:** source and contracts exist in the inspected branch.
- **Partial:** an implementation exists, but a stated integration or architecture boundary is incomplete.
- **Not established:** no implementation was confirmed in the inspected source; do not infer it from a roadmap item.
- **Runtime unverified:** static evidence is insufficient to claim behavior under real execution.

### 2.1 Current synchronization delta — 2026-11-19

- The current `new-main` baseline for this document is `0a84bbdc3d47afb1728ff314a056b49e6e56848b`.
- PR #98 is merged. It updates `tests/test_chat_events.py` to inspect the current `ChatApplicationService.submit_message()` event publication contract and points the composition-root source assertion at `kira/ui/bootstrap.py`. It also includes that test file in the Chat Session Lifecycle workflow path filter.
- The PR's follow-up workflow executions still produced failed jobs with empty step lists and no retrievable logs. This is an infrastructure/runner execution failure signal, not evidence that the test assertions passed or failed at runtime.
- `kira/ui/bootstrap.py` is the only production Qt Composition Root. Older statements in historical documents that name `kira/app/bootstrap.py` are superseded and must not be used as current architecture facts.

### 2.2 Historical startup deferral implementation snapshot — 2026-11-23 (subsequently merged as PR #239)

- Implementation branch: `codex/startup-lazy-loading-2026-11-23`, created directly from `new-main` at `3d69726aee718c2405d51bd1f4cf9785b44fe5ee`; this line records the pre-merge state; the change was subsequently merged by PR #239.
- The tool package now exposes public components lazily. Importing `kira.tools.protocol` no longer imports `ToolAgent`, the built-in tool registry, Windows app catalog, or Hybrid AI provider implementation as package side effects. `ThinkFilter` is owned by provider-neutral `kira/think_filter.py`.
- Bootstrap supplies a `LazyToolAgent` facade instead of importing/constructing the agent before showing the window. ToolAgent/registry, app-catalog warm-up and MCP installation are deferred; explicit task-history clearing still realizes the owner so durable history is not skipped.
- Settings tabs retain stable indexes and navigation but replace eager page construction with first-visit builders. Piper warm-up, MusicWatcher and provider model-catalog refresh are also deferred until after initial display or until the relevant page/capability is requested.
- Focused tests are added in `tests/test_startup_deferred_loading.py`. No Python test, compile/import suite, Windows GUI run, startup timing or RAM measurement is claimed for this branch; acceptance remains pending runtime evidence.

### 2.3 Historical topic-scoped tool schema snapshot — 2026-11-23 (subsequently merged as PR #240)

- Implementation branch: `codex/tool-schema-pruning-2026-11-23`, stacked on `codex/startup-lazy-loading-2026-11-23`; this was the pre-merge status recorded when the implementation branch was inspected.
- `ToolPlan.categories` remains the wider runtime/safety availability set. The new `schema_categories` is the model-visible scope used for both native function schemas and the text tool catalog. Auto mode exposes the categories detected in the current request; tools tagged with multiple categories are included when any selected category matches. Explicit Always mode retains all categories.
- Unknown wording stays on the compact capability index regardless of native-function support. The local tool catalog is restored only after explicit model escalation; external MCP/Agent capability groups remain opt-in.
- Registry adds explicit selected-category projections where an empty selection returns no tools. ToolAgent enforces that per-session scope again before dispatch, so unexposed registered tools are denied before handlers run. Competitive Safe applies its web-only intersection to both scopes.
- Regression cases are added to `tests/test_task_triage.py`. Python tests, live provider calls, token/latency measurements and Windows runtime are not executed or claimed in this source review.

### 2.4 Current synchronization — 2026-11-23

The following source changes are now merged into `new-main` and supersede the pre-merge status in sections 2.2–2.3:

- **PR #239 — startup deferral:** lazy ToolAgent facade and tool exports, first-visit settings pages, delayed Piper/MusicWatcher/provider-catalog work, and deferred app-catalog/MCP setup.
- **PR #240 — topic-scoped tool schemas:** Auto mode projects request-relevant categories into native function schemas and text catalogs; selected scope is enforced centrally before a tool handler executes. Always mode and explicit MCP/Agent opt-in remain intact.
- **PR #243 — Session/service deferral:** inactive character Sessions and their routers/views/history are created on selection; optional Web Search, Skills, conversation services and ToolAgent are deferred; task status checks use a lightweight store.
- **PR #246 — architecture stabilization:** lazy Chat package exports and feature-controller factories; optional service imports remain cold; Chat history/conversation lifecycle delegates through `ChatHistoryFacade`; additive SQLite schema creation/backfill belongs to `SqliteSchemaManager`; startup phase/memory telemetry is recorded in `DATA_DIR/logs/startup-performance.jsonl`.

**Follow-up implementation status:** the idle-avatar and deferred-worker-import patch originally prepared as PR #248 was reapplied on the current `new-main` base in PR #252. It adds visibility-aware avatar cadence (60 FPS visible / 5 FPS hidden), shared avatar transform caching, mood-indicator caching and deferred worker imports. The lazy voice-toggle guard originally proposed in PR #250 is carried on the current base in PR #253. It updates the main voice button immediately and synchronizes the settings checkbox only after that page/control exists, restoring each widget's prior signal-blocking state. Regression tests cover unopened, initialized and partially initialized page states. Executable Qt/runtime acceptance is still pending; the avatar timer policy alone does not establish real CPU savings.

**Verification boundary:** source changes and regression tests are present, but the associated GitHub Actions jobs inspected for these changes completed without executable steps/logs. No full Python suite, Qt desktop smoke test, target-Windows startup/RAM baseline or measured CPU improvement is claimed. See `docs/STARTUP_PERFORMANCE.md` for the required measurement protocol.

### 2.5 Companion bubble and Tray shutdown synchronization — 2026-11-24

- CompanionBubble is a transient preview surface beside the avatar: passive mode renders only the newest chat item and expires after 10 seconds. The avatar's pencil control opens the composer; Escape closes the composer and restores the timed preview.
- Tray Exit follows a two-stage Qt lifecycle. The initial close request starts cancellation and worker draining while retaining the Tray entry point. _exit_application hides Tray and ends the event loop only after closeEvent accepts the close. An ignored close must leave the process recoverable.
- The bubble's session marker prefers the Session's native session_id, with a legacy fallback to (cid, conversation_id). Lifecycle checks and history restoration share this helper.
- tests/test_companion_tray_shutdown_contracts.py guards shutdown ordering, the Escape shortcut, preview expiry and legacy identity without importing Qt. These are source-level regression checks; real PySide6 and Windows Tray interaction remains runtime-unverified.

## 3. High-level architecture

```mermaid
flowchart TD
    Entry["kira/main.py<br/>entry point"] --> Boot["kira/ui/bootstrap.py<br/>composition root"]
    Boot --> DI["DependencyContainer"]
    Boot --> Bus["EventBus"]
    Bus --> Publisher["ChatEventPublisher"]
    Boot --> Modules["ModuleManager"]
    Modules --> Services["Memory / Mood / Character / Chat History services"]
    Boot --> Sessions["SessionManager"]
    Boot --> Factory["Chat service factory"]
    Factory --> ChatApp["ChatApplicationService"]
    Boot --> Window["Thin MainWindow + 8 Feature Controllers"]
    Window --> ChatApp
    Window --> UI["kira/ui pages, components, dialogs, workers"]
    ChatApp --> ChatCore["Coordinator / Context / Response / Attachments / Commands"]
    ChatApp --> Persistence["ChatPersistence / SQLite repository"]
    ChatCore --> Search["Search & Retrieval"]
    ChatCore --> Transfer["Export & Import"]
    ChatCore --> Lifecycle["Conversation Lifecycle"]
    ChatCore --> Organization["Conversation Organization"]
    Publisher -. "notifications" .-> Bus
```

The diagram is a bounded view of the production startup and Chat composition. It does not imply that every capability in the repository is registered with ModuleManager or that all MainWindow policy has moved into services.

### 3.1 Application entry and composition

| Element | Current responsibility | Status / boundary |
|---|---|---|
| `kira/main.py` | Exposes `main()`, imports and calls `run_application()`; retains a lazy compatibility export of `MainWindow` from `kira.ui.main_window`. | Implemented thin entry point; compatibility export remains. |
| `kira/ui/bootstrap.py` | Creates QApplication, dependency container, EventBus, ChatEventPublisher, ModuleManager, required services, SessionManager, Chat and Session factories, Provider/Vision/Coding Agent/Runtime Settings services, WebSearch/Voice/Game Mode services and MainWindow; connects shutdown. | Actual Composition Root. |
| `kira/app/dependency_container.py` | Instance/factory registration, lazy resolution and unregister. | Implemented; explicit DI container, not proof that every dependency uses it. |
| `kira/app/module_manager.py` | Module registration, dependency ordering, start/stop/enable/disable/unregister/dispose and failure isolation. | Implemented engine; production service/factory graph is registered through `kira/app/feature_modules.py`. |
| `kira/app/event_bus.py` | In-process publish/subscribe notifications and typed event delivery support. | One shared application bus. |
| `kira/ui/main_window.py` + `main_window_composition.py` + eight Feature Controllers + `window_presentation_context.py` | Thin QMainWindow shell, explicit controller registry, strict presentation namespaces, and Qt/widget composition. | Eight window-scoped controllers own presentation workflows; application policy stays in injected services; no generic host attribute forwarding. |

Bootstrap registers the complete application service/factory graph through `register_application_modules()` and `ModuleManager`, including Memory, Mood, Characters, Chat History, Conversation Lifecycle/Organization/Search/Transfer, Web Search, Shared Skills, Game Mode, Provider, Coding Agent, Runtime Settings, Vision, Chat, Session and Voice. It starts the registered modules before constructing the window, rejects any module that does not reach STARTED, injects the resolved services and retains the container, bus, publisher, SessionManager and ModuleManager on the window for application lifetime. The Chat factory receives the shared Chat History persistence adapter and ChatEventPublisher; the Session factory shares the publisher and is injected with SessionManager plus ChatApplicationService. `WebSearchApplicationService` is injected into MainWindow and owns search-provider/query/request/evidence policy. `VoiceApplicationService` is injected through a factory and owns microphone worker lifecycle, speech/stream/file-playback delegation and wake/sleep/stop transcript decisions. `GameModeApplicationService` owns capability permissions, command restrictions, and game-audio alert classification/cooldowns. Speaker and Listener remain injected device adapters; Qt signals and UI presentation remain at the UI boundary.

### 3.2 Capability inventory

| Capability | Current source/owner evidence | Current status |
|---|---|---|
| Chat | `kira/chat/*`, `kira/app/chat_composition.py` | Fourteen task boundaries statically present; see module matrix. Runtime not verified. |
| Persistence | `kira/chat/persistence.py`, Chat History service adapter, existing SQLite storage | Chat durable storage boundary exists. Other legacy stores still exist; do not assume all application data has migrated here. |
| Characters | `kira/services/character_service.py`, `kira/characters`, CharactersPage | CharacterProfileService owns profile create/update/delete, preference/resource normalization and personality mutation; UI renders forms and coordinates Qt pages/session changes. |
| Memory | `rust/memory_engine`, `kira/services/memory_service.py`, `kira/memory_migration.py`, `kira/evidence_memory_embeddings.py`, `kira/memory.py` | Rust is the sole long-term memory authority for per-character storage, extraction, evidence policy, retrieval, prompt blocks, lifecycle and recovery. The Python MemoryServiceAdapter is the only consumer-facing contract; migration is read-only, embeddings are provider-only, and `kira/memory.py` remains chat-history compatibility only. ModuleManager stops Memory after its consumers; shutdown drains workers and requests a verified per-character native checkpoint/backup. Owner runtime acceptance remains pending. |
| Voice | `kira/core/interfaces/voice_service.py`, `kira/app/voice_application.py`, `kira/app/voice_composition.py`, `kira/voice.py`, `kira/listener.py`, `kira/local_voice.py` | `VoiceApplicationService` implements the VoiceService contract; owns microphone lifecycle, speech/stream/file playback delegation and wake/sleep/stop transcript policy. Speaker/Listener are injected device adapters; Qt signal relay and presentation remain in MainWindow. |
| Avatar & emotion | `kira/face.py`, `kira/vrm_avatar.py`, `kira/companion.py`, `kira/emotion/*`, `kira/body.py`, `kira/rig.py` | Rendering/emotion capability exists; not an independently managed application module. |
| Tools & commands | `kira/tools/*`, `kira/actions.py`, `kira/chat/commands.py`, `kira/chat/command_adapters.py` | Chat command registry/adapter contracts exist and are installed by MainWindow; general tool execution remains in capability/legacy integration code. |
| Coding Agent | `kira/app/coding_agent_application.py`, `kira/chat_code.py`, `kira/auto_agent.py`, `kira/code_agent.py` | CodingAgentApplicationService owns eligible handoff, attachment bypass and stop delegation; the existing execution engine and its UI/worker adapters remain separate. It is not a ModuleManager feature module. |
| Game Mode & game audio | `kira/app/game_mode_application.py`, `kira/game_audio_policy.py`, `kira/game_mode_policy.py`, `kira/game_audio.py` | `GameModeApplicationService` owns profile permissions, command restrictions and game-audio alert/cooldown policy; the loopback worker remains a Qt/device adapter. |
| Web Research | `kira/app/web_search.py`, `kira/websearch.py`, `kira/webintel/*`, discovery/search adapters | `WebSearchApplicationService` owns provider credentials, follow-up rewriting, web/image options and evidence merging. SearchWorker lifecycle and result presentation remain in the UI adapter. |
| Vision | `kira/app/vision_application.py`, `kira/vision_pipeline.py`, `kira/vision_ocr.py` | VisionApplicationService owns capture eligibility, cadence/frame gating, duplicate-result suppression and result policy; Qt screen capture, timers and workers remain UI adapters. It is injected directly, not ModuleManager-managed. |
| UI | `kira/ui/pages`, `components`, `dialogs`, `workers.py`, `main_window.py`, `main_window_composition.py`, eight controller modules, `feature_controller_registry.py`, and `window_presentation_context.py` | MainWindow is a thin QMainWindow shell. Eight feature controllers have explicit registry ownership and share only allowlisted state/services/adapters/views; ChatSession carries per-session request/worker state. Qt widget state, worker/timer lifecycle, dialogs and response rendering remain at the UI boundary. |
| Shared Skills | `kira/skills/registry.py`, `kira/skills/service.py`, `kira/app/shared_skills_application.py`, `kira/ui/pages/skills_page.py`, `docs/SHARED_SKILLS.md` | Shared installable Skills registry/service and application/UI integration are present in this source baseline; installation and cross-character enablement have focused regression coverage, while runtime acceptance remains pending. |

## 4. Chat architecture

The fourteen Chat modules and their public contracts are indexed in [MODULE_OWNERSHIP.md](MODULE_OWNERSHIP.md). Their intended production flow is:

```mermaid
flowchart TD
    UI["MainWindow / UI intent"] --> App["ChatApplicationService"]
    App --> Session["SessionManager<br/>runtime Session identity"]
    App --> Coord["ChatCoordinator<br/>per-session FIFO"]
    Coord --> Adapter["Injected provider dispatch adapter"]
    Adapter --> Provider["Provider worker / callbacks"]
    Provider --> Handler["ResponseHandler"]
    App --> Context["ContextBuilder"]
    Context --> Provider
    App --> Persist["ChatPersistence"]
    Persist --> DB[("SQLite repository")]
    App --> Attach["AttachmentManager / content processor"]
    App --> Commands["CommandRegistry / adapters"]
    App --> Search["ChatSearchService"]
    App --> Transfer["ChatTransfer"]
    App --> Life["ConversationLifecycleService"]
    App --> Org["ChatOrganizationService"]
    App -. "typed notifications" .-> Events["ChatEventPublisher"]
    Events -.-> Bus["shared EventBus"]
```

The flow is conceptual at the public-contract level: MainWindow adapts provider callbacks and owns worker/UI presentation. Web Search eligibility, query planning, command parsing, diagnostics, provider/request/evidence formatting policy is delegated to `WebSearchApplicationService`; microphone lifecycle and transcript policy are delegated to `VoiceApplicationService`; Game Mode permission and alert policy are delegated to `GameModeApplicationService`. Device construction, Qt signal relay and presentation remain in the UI adapter. Each feature mixin imports its scoped dependency module; the shared support module contains only cross-feature relays and helpers. The direct request/response path uses service calls and injected callbacks. EventBus is for notification, not to invoke another module's business API.

### 3.1 Dependency direction contracts

The module lifecycle and event contracts now live in `kira/core/interfaces/application_module.py`: structural `DependencyRegistry`, `ModuleEventBus`, `PublishedEvent` and `EventPublicationReport` ports. Core no longer imports concrete `kira.app` implementations, even under `TYPE_CHECKING`. `ModuleManager` and `ServiceModule` use the Core lifecycle ports; `ChatEventPublisher` depends on `ModuleEventBus`; and the shared `EventBus` validates/publishes the generic event envelope without importing `kira.chat`. The Qt-free `tests/test_architecture_boundaries.py` suite checks these directions, including that Chat UI does not import the Web Search engine module, and is included in the portable test lists, but has not been run in this environment.

### 4.1 Identity and lifecycle boundaries

- **Request:** one logical user turn, identified by `request_id`.
- **Runtime Session:** live interaction state, owned by `SessionManager`; scoped to a character and independent of durable Conversation storage.
- **Conversation:** durable history identity and state, owned by persistence plus Conversation Lifecycle policy.
- **Character:** identity/profile scope carried into context construction and durable conversation records. Chat feature modules accept character/session/conversation identifiers rather than hard-coding Kira behavior.

```mermaid
sequenceDiagram
    participant UI as MainWindow
    participant App as ChatApplicationService
    participant SM as SessionManager
    participant DB as ChatPersistence
    participant CL as ConversationLifecycleService
    UI->>SM: resolve/create runtime Session
    SM-->>UI: session_id
    UI->>App: submit_message(session_id, ...)
    App->>DB: resolve durable conversation
    DB-->>App: conversation_id
    App->>App: queue / build context / dispatch provider
    App->>DB: persist final or partial message
    UI->>CL: archive / restore / trash request
    CL->>DB: atomic durable status update
    CL-->>UI: operation result + notification
```

SessionManager must not become a second owner of Conversation persistence. Conversation Lifecycle must not become a second owner of runtime Session state.

### 4.2 Persistence boundary

`ChatPersistence` / `SqliteChatRepository` owns Chat schema, transactions, recovery, conversation/message reads and writes. Chat services consume its facade/Protocol. Search reads through the injected message cursor; Transfer delegates import writes to the repository transaction boundary; Lifecycle delegates durable state transitions and guarded deletion to persistence; Organization updates the existing conversation metadata document through the persistence API. None of those feature services opens a second database or writes SQL directly.

The AD-03/AD-04 source-level limitations are now addressed: Organization applies mutations to the latest row inside a SQLite write transaction; character-scoped tag/folder bulk changes execute in one atomic transaction. `mutate_conversations` and `mutate_all_conversations` preserve unrelated metadata keys and leave lifecycle status under its dedicated transaction API. Focused tests cover concurrent repository instances and rollback after a mid-batch failure; those tests have not yet been executed.

## 5. Event and notification policy

Bootstrap creates one shared, feature-neutral `EventBus`. The bus accepts the Core `PublishedEvent` envelope and does not import any feature package. `ChatEventPublisher` implements the Chat notification contract over the Core `ModuleEventBus` port and creates immutable typed events for request/stream/session/command lifecycles, Conversation Lifecycle and Organization metadata updates. Session lifecycle orchestration now uses `SessionApplicationService` for initial activation, conversation binding, profile synchronization, pending-work checks, state-event translation and disposal; SessionManager remains the runtime state engine. Provider route/API settings, runtime route inspection/manual selection and router replacement use `ProviderApplicationService`; Vision capture policy uses `VisionApplicationService`; Coding Agent interception uses `CodingAgentApplicationService`; runtime-wide consumer updates use `RuntimeSettingsApplicationService`; Character profile mutations use `CharacterProfileService`. Chat UI interacts with `WebSearchApplicationService` for planning, command parsing, diagnostics and evidence formatting; it no longer imports `kira.websearch` directly. Qt resources, worker/timer objects, widget state and result rendering remain UI adapter responsibilities.

Use direct injected service methods for request/response and business operations. Publish events after state changes when observers need notification. Do not use EventBus as a universal dependency locator, RPC bus or substitute for a result-returning API.

## 6. Character independence

Static contracts support a character-neutral Chat core:
- ContextBuilder accepts character ID/profile and supplied context as request data; it does not select a persona itself.
- SessionManager maps character/session identity for runtime interactions.
- Chat request/event contracts retain request and session IDs.
- Persistence/history APIs carry character and conversation scope.
- The audited Chat core does not hard-code Kira persona behavior; `DEFAULT_CHARACTER = "kira"` is a compatibility default.

This is static architecture evidence, not proof of isolation across concurrent Kira/Ren/Mika sessions, restarts, search, transfer or memory. Those behaviors remain runtime acceptance items. A future shared Skills/Tools capability must be character-neutral; character-specific instructions and enablement preferences belong in character/profile configuration, not inside generic command handlers.

## 7. MainWindow and legacy migration

The actual production window is imported by `kira/ui/bootstrap.py` from `kira.ui.main_window.MainWindow`. The 5,634-line legacy module and its 322 MainWindow methods have been removed. The former eight mixins are now eight window-scoped feature controllers: Session, Voice Settings, Character Settings, Provider Settings, Lifecycle, Attachments/Vision, Chat and Runtime. `FeatureControllerRegistry` owns immutable controller membership and Qt event routing; `WindowPresentationContext` exposes allowlisted state, services, adapters, views and active-session state. `main_window.py` is a small QMainWindow shell that composes the controllers and does not proxy arbitrary host attributes. The UI composition module constructs widgets and binds injected services through typed `ChatApplicationPorts` / `VoiceApplicationPorts`; application factories do not receive the MainWindow object. `kira.main` remains a thin entry point with a lazy compatibility export. Application policy lives in injected services; Qt orchestration, worker/resource lifecycle, dialogs and rendering remain with the owning UI controllers.

Target boundary:
1. `kira/main.py` remains a small entry point.
2. `kira/ui/bootstrap.py` remains the only production Composition Root; `kira/app`, `kira/chat` and `kira/core/interfaces` must remain free of Qt and UI imports.
3. MainWindow hosts pages, translates UI intents and renders state.
4. Feature policy and orchestration move behind application services/controllers.
5. Compatibility exports/fallback construction are removed only after call sites migrate.

No code migration is part of TASK 016.

## 8. Technical debt and next steps

See [ARCHITECTURE_ROADMAP.md](ARCHITECTURE_ROADMAP.md) and [MODULE_OWNERSHIP.md](MODULE_OWNERSHIP.md) for the updated debt register and service contracts. Chat command dispatch, attachment lifecycle/content preparation and fallback payload composition are owned by ChatApplicationService, CommandRegistry and AttachmentManager. ToolAgent/AccessManager temporary state, WebIntel research/cancellation and Brain reply-hint/Reflection state are character-session scoped; Session close releases ephemeral caches and permissions without deleting resumable task/research files. Task history retention is per character. The optional Brain Memory Writer remains a single shared-history process. Remaining source work is UI request sequencing, Qt worker/widget lifecycle, dialogs and rendering; these remain UI adapter responsibilities. The application service/factory graph is registered through ModuleManager with explicit Chat History → Chat Application → Session Application and Game Mode → Vision dependencies. Qt-bound workers and per-window Chat/Session/Voice instances retain the window-owned graceful shutdown path. Runtime acceptance for the new services and existing Chat flows remains outstanding.

The implementation and verification evidence is summarized in [ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md](ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md).

## 9. Related documents

- [Module ownership and public contracts](MODULE_OWNERSHIP.md)
- [Architecture roadmap and debt register](ARCHITECTURE_ROADMAP.md)
- [TASK 015 audit report](https://github.com/alizesta/Kira/pull/47) (Draft PR; report remains on its audit branch)
- [Chat Application Service](CHAT_APPLICATION_SERVICE.md)
- [Chat Conversation Lifecycle](CHAT_CONVERSATION_LIFECYCLE.md)
- [Chat Organization](CHAT_ORGANIZATION.md)
- [Chat Search & Retrieval](CHAT_SEARCH_RETRIEVAL.md)
- [Chat Transfer](CHAT_TRANSFER.md)
- [Chat Events](CHAT_EVENTS.md)


## Architecture update — 2026-11-23 (startup and responsibility boundaries)

This section supersedes earlier descriptions above of package-wide eager imports and unconditional creation of every window controller.

- `kira.chat` exposes its historical package-level API through a PEP 562 lazy export map. Importing a leaf module such as `kira.chat.events` no longer imports the Chat application service, SQLite persistence, attachments, search, transfer and lifecycle modules as a package-initialization side effect.
- `MainWindow` registers controller factories rather than importing and constructing all eight feature controllers. The first composition pass realizes only controllers required by the chat shell and runtime. Vision/drag-drop, Provider Settings and Character Settings controllers are created on their first owning event or settings-page visit. Session switching and icon/glow updates use the focused `AppearanceRuntime` adapter rather than warming Settings controllers.
- `ChatApplicationService` retains request admission, provider dispatch, stream lifecycle and terminal request state. History and durable conversation operations delegate to `ChatHistoryFacade`; the original public service methods remain compatibility entry points.
- `SqliteChatRepository` retains connection, transaction, message-write, snapshot, recovery and backup ownership. Versioned DDL and legacy schema backfill are delegated to `SqliteSchemaManager` through repository callbacks. This is a migration-policy boundary, not a second database owner; transaction and recovery invariants remain in the repository.
- `OPTIONAL_APPLICATION_MODULES` is explicit. Conversation Organization, Chat Search, Chat Transfer, Web Search, Shared Skills, Coding Agent, Brain and Reflection service modules are lazy/optional; the bootstrap gate aborts only for `REQUIRED_APPLICATION_MODULES`. Optional service factory errors can still surface when that capability is first invoked and must be handled by its owning workflow.
- Startup diagnostics are append-only at `DATA_DIR/logs/startup-performance.jsonl`. Each interactive-startup record stores phase timings plus real per-phase process-memory snapshots: Windows working set, peak working set and private bytes; supported non-Windows systems record peak RSS. No fabricated baseline or speedup is claimed; the first target measurement must come from a real Windows launch of the updated build.

Focused regression coverage was added for lazy Chat imports, lazy controller factories and peer lookup, optional module registration, Chat history delegation, SQLite schema delegation and memory metric serialization. Runtime/Windows acceptance remains a separate verification step.

## Live Desktop Vision → Gemini Live video integration (Task 3, 2026-11-23)

- `DesktopCaptureService.capture_monitor_for_window()` binds full-output capture to a freshly verified foreground HWND/PID. The caller separately applies the current Desktop/Game Mode privacy policy before and after capture.
- `AttachmentsVisionController` owns manual source opt-in, selected-monitor resolution, privacy rechecks, visual-change sampling and JPEG encoding. It never writes captured image bytes to disk.
- `RuntimeVoiceMixin` exposes the narrow `is_gemini_live_ready/send_gemini_video_frame/clear_gemini_video_frames` bridge; it does not own capture policy or image construction.
- `GeminiLiveWorker` owns the existing bidirectional audio session and a one-slot latest-frame video queue. Audio and video writes share an asyncio lock; video sends use `send_realtime_input(video=Blob(..., mime_type='image/jpeg'))` and a thread-safe 1 FPS gate.
- The capture timer runs at up to 1 Hz only while a Live audio session and a manually enabled visual source coexist. Significant visual changes alone enter the video queue. Stop/source-disable/privacy-denial clears queued frames and the local change baseline.
- This is sampled full-monitor input, not continuous 30/60 FPS video. API support is model/account-dependent. Test sources are added; Windows capture, API compatibility, latency, and audio/video synchronization remain runtime-unverified.


## Eye Mode architecture update — 2026-11-24

Eye Mode consolidates the desktop-observation path across the selected monitor and the existing Gemini Live voice session:

- DesktopCaptureService owns monitor capture and binds capture to a freshly checked foreground HWND/PID. Privacy policy is applied before and after capture; raw frame bytes remain in memory.
- PerceptionEngine owns foreground normalization, change detection and perception events. Optional OCR is behind OcrEngine; it uses only installed dependencies and existing language data.
- DesktopContext owns the bounded RAM-only summary. The latest observation is labelled fresh (≤15 s), recent (15–60 s), stale (>60 s) or unknown; older observations are separately labelled historical. The model prompt must not present stale/historical data as the current screen.
- AttachmentsVisionController owns selected-monitor resolution, manual Eye Mode/source opt-in, privacy rechecks, change sampling and JPEG construction. Ordinary chat receives the compact text context; it does not receive an automatic raw screenshot attachment.
- GeminiLiveWorker owns the bounded latest-frame queue and serialized video/audio transport. Video is sampled at no more than 1 FPS and is available only while the visual source and a compatible Live session are both active.
- Disabling Eye Mode/source or a privacy denial stops capture and clears queued frames and current visual context. No raw screen image is persisted to disk.

This is periodic screen sampling, not a continuous 30/60 FPS video stream. Windows multi-monitor capture, OCR quality, runtime performance, latency and provider/model compatibility remain unverified until exercised on Windows with a real Gemini Live session.

## Rust emotional runtime ownership — 2026-12-01

The production emotion source of truth is the native Rust aggregate, isolated per character. Rust owns deterministic emotion/behavior decisions, emotional memory and learning policy, validated prompt-state composition, and emotional snapshot persistence/recovery/rollback. Python remains the application and presentation adapter for provider/audio calls, transport metadata, Qt/UI, prompt prose and avatar rendering. Startup recovery is performed before the character is exposed; state-changing events and emotional-memory writes are persisted at their mutation boundary, so durability does not depend on a shutdown-only save. Native failures propagate after cutover; no Python emotion-engine fallback is permitted.

See [Rust Emotion Migration Audit](RUST_EMOTION_MIGRATION_AUDIT.md), [Rust Architecture](../rust/ARCHITECTURE.md) and [Python ↔ Rust Bridge Contract](../rust/PYTHON_BRIDGE.md). The audit is source-level only; Windows build, tests, restart/recovery, concurrency/isolation and rollback remain owner-run acceptance gates.

## Rust Core and Runtime architecture — current state (2026-12-01)

**Reviewed branch:** `new-main`  
**Reviewed HEAD:** `33d17f440385ce6f3ab9e80b33606d4759abe6ab`  
**Evidence:** current Rust workspace manifests and architecture/bridge/contract documents, the Rust project tracker, and the current Python composition/lifecycle source inventory. This section records source presence only; it does not claim build or runtime acceptance.

### Implemented ownership today

| Area | Current implementation | Status boundary |
|---|---|---|
| Shared Rust foundation | `rust/kira-core`: validated `CharacterId`, shared errors/time validation, `PolicyVersion`, cross-domain DTOs, SQLite/recovery primitives and bounded native telemetry | Implemented shared foundation; not a full application Kernel |
| Rust domain modules | `emotional_engine` owns per-character emotion/self-awareness state; `memory_engine` owns per-character long-term memory and its bounded ingestion/retrieval lifecycle | Source implementation present; owner build/import/tests/real-data checks pending |
| Python application runtime | `kira/ui/bootstrap.py`, `kira/app/dependency_container.py`, `kira/app/module_manager.py`, feature factories and the Python EventBus own current application composition and module lifecycle | Existing production architecture; do not duplicate or remove during initial Rust Kernel work |
| Intelligence and decisions | Context assembly, provider routing, Initiative and response composition remain distributed across Python application/services and domain adapters | Partially consolidated; no single Rust Decision Coordinator is established |
| External integrations | LLM, TTS/STT, OCR/Vision, Search, Tools/MCP and platform/device adapters remain in Python | Intentional boundary; not a missing Rust port |
| Persistence | Emotion and long-term Memory domain stores are Rust-owned; chat history, application settings and UI/session integration remain Python-owned | Split by domain ownership; cross-domain writes use explicit contracts |
| UI/platform adapters | PySide6, desktop capture, audio/device integration and avatar presentation remain Python-owned; PyO3 is the native boundary | Current intended separation |

### Proposed seven-layer target and gap

1. **Core Kernel:** extend the shared Rust foundation with lifecycle contracts, module registry, capability registry, contract/version registry and core configuration. These application-Kernel capabilities are not yet implemented as a unified Rust subsystem.
2. **Runtime & Orchestration:** define bounded task execution, scheduler, cancellation, deadlines, event delivery and orchestration. The current Python ModuleManager/EventBus are real implementations, but they are not a unified Rust task runtime.
3. **Internal Modules:** keep Chat, Memory, Emotion, Personality, Voice, Vision, Agents and Learning as independently owned modules behind public contracts. Emotion and Memory already have Rust implementations; other application capabilities remain in Python.
4. **Intelligence & Decision Services:** consolidate context building, inference gateway, policy, decision coordination and response composition behind explicit service contracts. Current responsibilities are distributed; a single coordinator is not yet established.
5. **External Integration System:** retain provider/plugin adapters for LLM, speech, OCR/Vision, Search, storage and tools outside the Kernel. Standardize contracts and error/timeout/cancellation behavior rather than moving SDKs into Core.
6. **Persistence & State Infrastructure:** preserve domain-owned stores and character isolation. Do not create a universal store that erases domain transaction boundaries.
7. **Interface & Platform Adapters:** keep Qt, Windows, audio, capture, avatar and other platform-specific code at the outer Python boundary; use typed PyO3 contracts for native domains.

### Dependency and migration rules

- Dependency direction: platform/UI and provider adapters → application services/runtime contracts → domain public contracts → shared Core primitives. Core must not import domain implementations, UI, providers or platform APIs.
- Keep the existing Python composition root, ModuleManager, DependencyContainer and EventBus operational while Rust contracts are introduced. Cut over one boundary at a time only after parity and owner acceptance.
- Do not rewrite the Emotion or Memory engines to satisfy the Kernel proposal; integrate them through their existing typed contracts.
- Rust is the preferred implementation language for deterministic core/runtime work and latency-sensitive paths; Python remains the integration layer where its ecosystem and platform APIs are required.
- Reliability, observability, security, bounded resource use, character isolation and explicit error propagation are cross-cutting requirements.

### Next implementation sequence

The current ordered work is tracked in [Kira Platform Rebuild Tracker](../rust/PROJECT_TRACKER.md); the final target and retirement rules are in [Platform Rebuild Architecture](PLATFORM_REBUILD_ARCHITECTURE.md).

**Acceptance status:** the baseline audit is complete at source/documentation level. The four implementation tasks are not started. No Cargo build, PyO3 import, Python test, benchmark, CI run or Windows runtime acceptance is claimed here.
