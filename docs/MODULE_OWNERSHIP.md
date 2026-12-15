# KIRA MODULE OWNERSHIP

**Historical ownership snapshot — not the current Rust/Tauri module register.** See [the as-built architecture](ARCHITECTURE.md) and [active tracker](../PROJECT_TRACKER.md).\n\n**Historical audit snapshot:** 2026-11-19  
**Current synchronization:** 2026-11-23; `new-main` source baseline `91d5cdad7359da1d8bb626064fa84d676c160c02`.  
**Source baseline:** `new-main` at `0a84bbdc3d47afb1728ff314a056b49e6e56848b`  
**Scope:** TASK 001–020 and adjacent application capabilities. This register describes observed ownership, not desired ownership where implementation is absent.

## 1. Ownership rules

1. A module owns its domain rules and public contract; callers coordinate through that contract.
2. Dependency Injection is the primary mechanism for supplying implementations and adapters.
3. EventBus/ChatEventPublisher is for notifications. It does not replace a direct API that returns a result.
4. Persistence owns durable storage, schema, transactions and recovery. Feature modules do not create parallel stores.
5. SessionManager owns runtime Session identity/state; SessionApplicationService coordinates application lifecycle, Conversation binding, profile synchronization and lifecycle notifications. Conversation Lifecycle owns durable Conversation state transitions.
6. Search owns message matching/ranking/pagination; Organization owns conversation metadata/filtering; Transfer owns serialization/import/export.
7. UI may adapt inputs, signals and rendering, but must not become a second owner of domain rules.
8. `kira/core` and `kira/domain` are inner layers: they must not import concrete application, UI, service, infrastructure or Qt modules.
9. Application services and lifecycle adapters must depend on structural contracts from Core. `kira/ui/bootstrap.py` is the only outer-layer composition point permitted to connect services to UI/Qt; `kira/app` remains toolkit-independent.
10. `ApplicationModule` receives the `DependencyRegistry` and `ModuleEventBus` ports; concrete `DependencyContainer` and `EventBus` implementations remain in the outer application layer.

## 2. TASK 001–014 module register

| Task | Module / canonical source | Public API / contract | Allowed dependencies | Must not own / forbidden coupling | Persistence ownership | Events |
|---|---|---|---|---|---|---|
| 001 | Architecture Foundation — `kira/main.py`, `kira/ui/bootstrap.py`, `dependency_container.py`, `module_manager.py`, `event_bus.py` | `main()`, `run_application()`, `DependencyContainer`, `ModuleManager`, `EventBus` | Startup infrastructure, factories, service interfaces, UI composition boundary | Domain logic in entry point; feature services constructing global dependencies; EventBus as service locator | None; registers/injects persistence adapters | Owns shared bus infrastructure |
| 002 | Chat Coordinator — `kira/domain/chat.py`, `kira/chat/coordinator.py` | Domain `ChatRequest` and `SubmissionResult`; `ChatCoordinator.submit/take_next/clear/start_provider_request`, `ChatProviderDispatcher` | Immutable Domain request values, injected dispatch/provider-worker adapter | Qt widgets, MainWindow, provider SDK clients, persistence, SessionManager state | None | No domain event ownership; dispatch callbacks injected |
| 003 | Context & Prompt Builder — `kira/chat/context_builder.py` | `ContextRequest`, `ContextResult`, `ContextBuilder.build()` | Standard library, injected system-prompt builder/enrichers, immutable context snapshots | UI objects, storage/database, provider routing, session queues, tools execution | None; caller supplies history/memory/context | None |
| 004 | Response Handler — `kira/domain/chat.py`, `kira/chat/response_handler.py` | Domain `ProviderEvent`, `ChatResponseResult`, `ResponseStreamEvent` and status/error values; `ResponseHandler.begin_request/handle` | Provider-neutral Domain event data and request/session IDs | Qt, provider SDKs, UI, persistence, prompt construction, queue ownership | None; caller persists outcomes | Normalizes response lifecycle; publication is delegated to application layer |
| 005 | Persistence & History — `kira/chat/persistence.py`, Chat History adapter | `ChatRepository`, `SqliteChatRepository`, `ChatPersistence` and repository/facade operations | SQLite/infrastructure, repository contracts, transaction/recovery code | Search ranking, lifecycle policy, organization rules, UI widgets, second database | **Sole Chat durable-storage owner** | No business notification ownership |
| 006 | Chat Application Service — `kira/domain/chat.py`, `kira/chat/application_service.py`, `kira/app/chat_composition.py` | Domain `ChatApplicationRequest`, `ChatApplicationEvent`, `RequestStatus`, `ApplicationEventKind`, `Submission`, `PersistenceOutcome`; `ChatApplicationService` submit/start/handle/complete/cancel/status/dispatch/session-close/dispose/history APIs | Injected Persistence, Coordinator/Context/Response/Attachment/Command contracts, worker factory, callback/scheduler ports, event publisher | Qt widgets, direct provider SDK ownership, SQL/schema, duplicated domain rules from other services | Uses Persistence; does not own schema/transactions | Coordinates application events via injected publisher/callback |
| 007 | Session Lifecycle — `kira/chat/session_manager.py`, `kira/chat_sessions.py` | `SessionManager`, runtime Session records and character/session lookup | Session factory/type, character/session identifiers | Durable Conversation status, message history, SQL, archive/trash rules | None | Session notifications may be published by application event layer |
| 008 | Events & Notifications — `kira/app/event_bus.py`, `kira/chat/events.py`, `kira/core/interfaces/application_module.py` | `EventBus`, Core `PublishedEvent` / `EventPublicationReport` / `ModuleEventBus`, `ChatEvent`, `ChatEventPublisher` | Feature-neutral Core event envelope and in-process notification bus | Business API routing, persistence ownership, request/session state transitions, direct dependency from the shared EventBus to Chat | None | **Sole shared notification transport**; Chat publisher owns typed event construction and terminal de-duplication |
| 009 | Attachments & Content Processing — `kira/chat/attachments.py`, `attachment_content.py` | `AttachmentManager` records, validation, managed storage, bounded extraction and legacy payload composition | Injected storage/path adapters, parser adapters and immutable content data; ChatApplicationService exposes preparation, per-message limits and fallback composition to UI callers | Qt widgets, Chat request queue, prompt policy, durable Conversation lifecycle | Owns attachment records/content processing boundary; not Chat history database | ChatApplicationService is the UI-facing application boundary for attachment composition and preparation |
| 010 | Commands & Actions — `kira/chat/commands.py`, `command_adapters.py` | `CommandRegistry`, `CommandDefinition`, `CommandRequest`, `CommandResult`, adapters | Injected handlers, permission checker, immutable request/session context | Hard-coded Kira persona policy, persistence, UI rendering, unrestricted direct system execution | None | Command results/events are relayed by application layer |
| 011 | Search & Retrieval — `kira/domain/search.py`, `kira/app/chat_search_application.py`, `kira/core/interfaces/search.py` | Domain `ChatSearchRequest`, `ChatSearchHit`, `ChatSearchPage`; Application `ChatSearchService.search()` | Read-only `ChatSearchRepositoryPort`; optional `ConversationStatusReaderPort` | SQL ownership, persistence writes, conversation organization policy, UI widgets | Read-only through Persistence | None |
| 012 | Export & Import — `kira/domain/transfer.py`, `kira/app/chat_transfer_application.py`, `kira/core/interfaces/transfer.py` | Domain transfer schema/value contracts; Application `ChatTransfer.export_data/preview_import/import_data` | `ChatTransferRepositoryPort`, bounded JSON data contracts | Direct SQL, search ranking, lifecycle transition policy, UI widgets | Persistence owns import transactions and durable writes; Domain owns transfer invariants | Outcomes returned to caller; notifications via application layer |
| 013 | Conversation Lifecycle — `kira/domain/conversations.py`, `kira/chat/conversation_lifecycle.py`, `kira/core/interfaces/conversation_lifecycle.py` | Domain lifecycle rules; Application `ConversationLifecycleService`: list/archive/archive_many/restore/trash/trash_many/restore_trashed/permanent_delete | Core repository, event publisher and authorization ports | Runtime Session state, message search, organization metadata, direct SQL, automatic purge | Persistence performs atomic status writes and guarded deletion; Lifecycle owns transition policy | Registered as the application-wide `conversation_lifecycle` ModuleManager service; shared with Chat Application; five lifecycle notifications published after durable commit |
| 014 | Metadata & Organization — `kira/domain/organization.py`, `kira/app/organization_application.py`, `kira/core/interfaces/organization.py` | Domain organization values/validation; Application `ChatOrganizationService`: rename/tag/folder/favorite/metadata/filter APIs | `ConversationOrganizationRepositoryPort`, `ConversationMetadataEventPublisherPort` | Session lifecycle, Conversation archive/trash/delete, message search, SQL, UI widgets | Persistence stores namespaced `metadata.organization`; Domain owns metadata rules | `conversation_metadata_updated` through shared publisher |

### 2.1 Status on current `new-main`

| Task | TASK 015 audit status | Current static integration status |
|---|---|---|
| 001–012 | DONE (TASK 010 was corrected to DONE in the final audit update) | Present on the audited base; public contracts remain documented |
| 013 | PARTIAL at audit time | Integrated by merged PR #48; source and docs are present on current `new-main` |
| 014 | PARTIAL at audit time | Integrated by merged PR #48; source and docs are present on current `new-main` |

The historical audit counts remain 12 DONE / 2 PARTIAL. The post-audit merge is recorded separately; no runtime status is inferred.

### 2.1.1 Current synchronization note — 2026-11-19

PR #98 is merged into `new-main`. It updates the Chat event regression test to assert the current `ChatApplicationService.submit_message()` publication contract and the actual production composition-root path, and adds the test file to the Chat Session Lifecycle workflow path filter. This is a test/CI ownership correction; it does not change runtime module ownership or establish test execution. The workflow jobs still reported empty step lists and unavailable logs, so execution remains unverified.

### 2.2 TASK 017 — Session application orchestration

| Task | Module / canonical source | Public API / ownership | Allowed dependencies | Must not own / forbidden coupling |
|---|---|---|---|---|
| 017 | Session application — `kira/app/session_application.py`, `kira/app/session_composition.py` | `SessionApplicationService`: create/activate/list/dispose runtime Sessions, bind durable Conversation IDs through ChatApplicationService, translate SessionManager state changes, synchronize Sessions with Character profiles, restore history, check pending work and close removed/failed Sessions | SessionManager, ChatApplicationService, optional ChatEventPublisher, callback ports supplied by UI | PySide6, widgets, timers, worker construction, direct SQLite/persistence access, duplicate ownership of SessionManager's state machine |

Bootstrap injects a factory; MainWindow supplies a Qt-resource callback for views, timers and tab buttons. SessionManager remains the canonical runtime identity/state engine, while ChatApplicationService remains responsible for Chat request and persistence operations. Focused unit and wiring tests are included but runtime execution has not yet been verified.


### 2.3 TASK 018 — Web Search application policy

| Task | Module / canonical source | Public API / ownership | Allowed dependencies | Must not own / forbidden coupling |
|---|---|---|---|---|
| 018 | Web Search application — `kira/app/web_search.py` | `WebSearchApplicationService`: automatic/forced search eligibility and query planning (`plan_request`), Web/Image command parsing, diagnostics, engine labels, evidence/failure formatting, Gemini credential selection, follow-up query rewriting, request options and prepared-content merging | Settings snapshots, active Chat client, `kira.websearch` engine contracts, optional tool-plan summary | Qt, widgets, SearchWorker lifecycle, result presentation, direct provider/device construction, search policy duplicated in MainWindow |

The service is injected by Bootstrap into MainWindow. `plan_request` owns the automatic/forced one-shot search decision and suppresses duplicate web search when a local/tool plan takes precedence. Chat UI uses only the application service for command parsing, diagnostics and evidence formatting; it does not import `kira.websearch`. SearchWorker creation, signals and rendering remain UI responsibilities. Focused Qt-free tests cover normal, disabled, slash-command, forced and tool-plan precedence cases; execution/runtime acceptance is pending.


### 2.4 TASK 019 — Voice application lifecycle

| Task | Module / canonical source | Public API / ownership | Allowed dependencies | Must not own / forbidden coupling |
|---|---|---|---|---|
| 019 | Voice application — `kira/app/voice_application.py`, `voice_composition.py`, `kira/core/interfaces/voice_service.py` | `VoiceApplicationService`: microphone lifecycle, speech/stream/file playback delegation, wake/sleep/stop transcript decisions and speaking/mute coordination | Injected Speaker, Listener factory, callback ports and GUI signal relay | Qt imports, widgets, direct device construction, direct provider/device SDK ownership |

Bootstrap injects the Voice factory into MainWindow. Speaker and Listener remain device/Qt adapters; MainWindow relays Qt signals and renders state. Local STT settings-page test listeners remain a separate, explicitly scoped UI test workflow.

| 019 | Game Mode application — `kira/app/game_mode_application.py`, `kira/game_audio_policy.py` | `GameModeApplicationService`: profile permission decisions, input automation restrictions, game-audio importance/category/cooldown policy | Pure `game_mode_policy` and `game_audio_policy` functions | Qt, capture/device APIs, UI presentation |



### 2.5 Extended application policy boundaries

| Capability | Module / canonical source | Public API / ownership | Allowed dependencies | Must not own / forbidden coupling |
|---|---|---|---|---|
| Provider / routes | `kira/app/provider_application.py` | `ProviderApplicationService`: provider and API registry operations, route mutation/selection, Ollama settings validation/client creation, router creation and per-session router replacement | Existing route/API registry contracts, provider/router factories | Qt widgets, UI dialogs, direct MainWindow references |
| Vision | `kira/app/vision_application.py` | `VisionApplicationService`: capture permission, policy/cadence, busy-state admission, frame deduplication, result deduplication and latency statistics | Vision pipeline and GameModeApplicationService | Qt screen capture, timers, worker threads, UI presentation |
| Coding Agent | `kira/app/coding_agent_application.py` | `CodingAgentApplicationService`: attachment-free turn handoff, local request completion and session stop delegation | Existing CodeChat execution adapter and completion callback | Agent runtime implementation, widgets, persistence |
| Runtime settings | `kira/app/runtime_settings_application.py` | `RuntimeSettingsApplicationService`: initial configuration and propagation of shared settings to evidence memory, usage and optional ToolAgent | Existing shared capability contracts | Settings widgets/dialogs, UI rendering |
| Shared Skills | `kira/skills/registry.py`, `kira/skills/service.py`, `kira/app/shared_skills_application.py` | `SharedSkillsApplicationService`: install/list/uninstall, global and per-character enablement, settings persistence, lifecycle and bounded prompt contribution | Skill domain service, settings mapping, injected persistence callback | Qt, MainWindow, direct settings mutation from UI, bundled code execution, tool permission grants |
| Character profile | `kira/services/character_service.py` | `CharacterProfileService`: create/update/delete, profile validation, per-character preferences/resources, personality traits/notes and active profile resolution | `kira.characters` data contracts, settings mapping | Qt page construction, SessionManager runtime lifecycle, UI presentation |

These services are directly injected by Bootstrap/Composition; they are not automatically registered as ModuleManager lifecycle modules. UI-owned widget, signal and worker lifecycle remains at the outer adapter boundary.

### 2.6 TASK 020 — MainWindow feature dependency boundaries

| Task | Module / canonical source | Public API / ownership | Allowed dependencies | Must not own / forbidden coupling |
|---|---|---|---|---|
| 020 | MainWindow feature dependencies — `kira/ui/main_window_*_support.py` | One scoped dependency module for each of the eight feature controllers (attachments/vision, character settings, chat, lifecycle, provider settings, runtime, session and voice settings), plus a separate root-composition support module | Feature-owned application/domain modules, Qt adapters, workers and the shared support helpers | Imports from another feature controller; a global wildcard dependency barrel |

`main_window_support.py` is limited to SessionRelay, the front-only decorator, reaction loading and shared Qt signal/helper code. Feature support modules may import only this shared helper module, never another feature controller or feature support module.

## 3. Cross-module API and dependency policy

### 3.1 Allowed high-level calls

- Bootstrap constructs the graph and injects the shared services and Session/Provider/Vision/Coding Agent/Runtime Settings application services.
- MainWindow calls ChatApplicationService for Chat submission, SessionApplicationService for Session lifecycle, ProviderApplicationService for provider/route/API policy, VisionApplicationService for capture policy, CodingAgentApplicationService for Coding Agent handoff, RuntimeSettingsApplicationService for shared settings propagation, SharedSkillsApplicationService for Skill use cases, CharacterProfileService for profile mutations, WebSearchApplicationService for search planning, VoiceApplicationService for voice lifecycle and GameModeApplicationService for permission/audio policy.
- ChatApplicationService calls its injected Coordinator, ContextBuilder, ResponseHandler, AttachmentManager, command port and persistence/history contract.
- ChatSearchService (now `kira/app/chat_search_application.py`) receives a read-only Persistence reader and returns Domain request/result/page contracts.
- Transfer validates and maps the transfer format, then delegates durable import to Persistence.
- ConversationLifecycleService delegates atomic durable writes to Persistence and publishes lifecycle notifications after commit.
- ChatOrganizationService (now `kira/app/organization_application.py`) delegates metadata reads/writes through Core ports to Persistence and publishes metadata notifications after committed mutations.
- Observers subscribe to EventBus/ChatEventPublisher; they do not use events to synchronously request domain operations.

### 3.2 Forbidden ownership overlap

| Concern | Sole policy owner | Other modules may |
|---|---|---|
| Durable Chat records, schema and transactions | Persistence | Call facade/repository contracts |
| Runtime Session identity/state | SessionManager + SessionApplicationService | SessionManager owns the state machine; SessionApplicationService coordinates profile lifecycle, Conversation binding and notifications |
| Durable Conversation status transitions | ConversationLifecycleService | Request transitions and consume results |
| Message text matching and result ranking | Search | Supply filters and display results |
| Conversation tags/folders/favorites/category/order | Organization | Request updates and display metadata |
| Transfer schema/preview/validation | Transfer | Supply export/import requests |
| Chat request orchestration | ChatApplicationService | Submit intents and consume events |
| Request FIFO admission | Coordinator | Submit immutable ChatRequest |
| Prompt assembly | ContextBuilder | Supply snapshots/enrichers |
| Provider stream normalization | ResponseHandler | Send provider-neutral events |
| Broadcast notification transport | EventBus / ChatEventPublisher | Publish/subscribe through injected instance |
| Provider/route/API settings | ProviderApplicationService | UI form input, confirmation and status display |
| Vision capture/cadence/result dedupe | VisionApplicationService | Capture images, start workers and render results |
| Coding Agent handoff policy | CodingAgentApplicationService | Render progress and own the existing agent adapter |
| Shared runtime settings propagation | RuntimeSettingsApplicationService | Collect and validate settings form values |
| Character profile/preferences/personality mutation | CharacterProfileService | Render profile forms and request mutations |

### 3.3 Dependency direction

The Chat core modules should depend on Python data contracts and narrow Protocol/callback ports, not on `MainWindow`, PySide6, provider SDKs or one another's private implementation. Where a module needs another module's capability, the application composition layer supplies the public contract. EventBus is not a workaround for an otherwise missing API.

## 4. Persistence boundaries in detail

- ChatPersistence/SqliteChatRepository owns Chat storage and transactions.
- SessionManager owns no durable rows and must remain independent of SQLite.
- Lifecycle policy is separate from repository transaction mechanics: Lifecycle validates transitions; Persistence atomically commits them.
- Organization Domain owns the `organization` metadata namespace and its pure validation rules; the Application use case coordinates updates but does not own metadata document storage.
- Organization writes use `ChatPersistence.mutate_conversations` and `mutate_all_conversations`: callbacks receive the latest row under a SQLite write transaction; bulk character-scoped updates commit or roll back as one unit.
- These transaction APIs preserve the complete metadata document and only persist the returned title/metadata fields; lifecycle status remains owned by the lifecycle transaction API.
- Search reads message pages and, when needed, conversation status through the injected Core repository ports. The DTOs live in Domain and the query/ranking/pagination use case lives in Application.
- Transfer Domain owns schema/value invariants and secret filtering; the Transfer Application use case owns parsing/export orchestration, Persistence owns durable import transactions, and Core defines `ChatTransferFilePort`. Flow 3 supplies the file adapter; a stdlib fallback remains temporarily for compatibility.
- AttachmentManager owns attachment processing/storage contracts and must not become a second Chat history store.

## 5. Application and non-Chat capability ownership

| Capability | Current source candidates / owners | Current integration boundary |
|---|---|---|
| Bootstrap & DI | `kira/ui/bootstrap.py`, `dependency_container.py`, `module_manager.py` | `bootstrap.py` registers the complete feature graph and owns construction of application-level/runtime dependencies; the Qt window composition accepts injected dependencies and creates only UI/device adapters. |
| Character profiles | `kira/services/character_service.py`, `kira/characters`, CharactersPage | CharacterProfileService owns profile create/update/delete, preference/resource normalization and personality mutation; UI owns forms and Qt page coordination. |
| Memory | `rust/memory_engine`, `kira/services/memory_service.py`, `kira/memory_migration.py`, `kira/evidence_memory_embeddings.py`, `kira/memory.py` | Rust owns all long-term memory policy and per-character persistence. MemoryServiceAdapter is the only application contract; migration is read-only, embeddings are provider-only, and `kira/memory.py` is chat-history compatibility only. ModuleManager shutdown drains workers and checkpoints/backups opened character stores. |
| Voice | `kira/core/interfaces/voice_service.py`, `kira/app/voice_application.py`, `voice_composition.py`, `voice.py`, `listener.py`, `local_voice.py` | VoiceApplicationService implements VoiceService and owns microphone lifecycle, speech/stream/file delegation and wake/sleep/stop transcript policy; Speaker/Listener remain injected adapters. |
| Mood / emotional state | `kira/core/interfaces/mood_service.py`, `kira/services/mood_service.py`, legacy backend `kira/mood.py` | The lifecycle-managed `MoodStateService` exposes the complete character-scoped Mood API. It is the only production adapter allowed to import the legacy backend; UI consumers resolve it through `WindowPresentationContext.services`. |
| Avatar presentation | `face.py`, `vrm_avatar.py`, `companion.py`, `emotion/*`, `body.py`, `rig.py` | Avatar rendering and animation remain presentation capabilities; they consume mood/avatar hints and do not own persistent emotional state. |
| Tools/coding agent | `kira/app/coding_agent_application.py`, `tools/*`, `auto_agent.py`, `code_agent.py`, `chat_code.py` | CodingAgentApplicationService owns eligible handoff, attachment bypass and stop delegation; the current execution engine and UI worker adapters remain separate. |
| Web Research | `kira/app/web_search.py`, `webintel/*`, `websearch.py`, discovery adapters | WebSearchApplicationService owns credential/query/request/evidence policy; SearchWorker and result presentation remain UI adapters. |
| Vision | `kira/app/vision_application.py`, `vision_pipeline.py`, `vision_ocr.py` | VisionApplicationService owns capture eligibility, cadence/frame gating and duplicate-result suppression; Qt capture/timers/workers remain UI adapters. |
| UI | `ui/main_window.py`, `ui/main_window_composition.py`, feature controllers/support modules, pages/components/dialogs/workers | MainWindow is a compact Qt shell with no feature-mixin inheritance. Eight window-scoped feature controllers own UI workflows; Session, Provider, Vision, Coding Agent, Runtime Settings and Character profile policies are delegated to application services. Qt widget state, worker/timer lifetime, dialog flows and result rendering remain UI adapter responsibilities. |

Implementation and reviewer checklist for the current source delta: [ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md](ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md).

## 6. Character scope

Character-specific identity/profile data is input to otherwise generic Chat contracts. Request/session identity must be captured at submission and preserved through provider callbacks and persistence. Durable history must be filtered by character/conversation scope. Shared capabilities must not encode a Kira-only default as business policy; legacy `DEFAULT_CHARACTER = "kira"` is a compatibility fallback, not a general capability owner.

Static code supports this design. Runtime isolation across concurrent sessions, restart, search, transfer and memory remains unverified.

## 7. Legacy and compatibility owners

- `kira.main.MainWindow` is a lazy compatibility export to `kira.ui.main_window.MainWindow`.
- `kira.ui.main_window.MainWindow` is the production Qt shell; its feature behavior is composed from window-scoped controllers in `kira/ui/main_window_*.py` and initialized by the outer UI Composition Root.
- `kira/oldmain.py` has been removed; new production code must not reintroduce imports from that path.
- `kira/services/chat_history_service.py` is an adapter over the persistence facade; it is not a second database owner.
- `kira/attachments.py` is a compatibility facade; canonical Chat attachment/content processing is under `kira/chat/`.
- `kira/memory.py` remains only a compatibility shim for `kira/chat/persistence.py` chat-history access; it is not a long-term memory implementation.

The legacy imports `kira/chat/organization.py`, `kira/chat/search.py` and `kira/chat/transfer.py` are compatibility facades over the new Application/Domain modules. Remove them only after static call-site review, integration wiring and an approved migration; TASK 016 does not remove them.


## 8. Application feature lifecycle

The desktop Composition Root registers the application service/factory graph
through `kira/app/feature_modules.py` and `ServiceModule`. Managed registrations
cover Memory, Mood, Character Profile, Chat History, Conversation Lifecycle,
Conversation Organization, Chat Search, Chat Transfer, Web Search, Shared Skills,
Game Mode, Provider,
Coding Agent, Runtime Settings, Vision, and the Chat/Session/Voice composition
factories.

The graph declares the dependencies that affect startup and shutdown ordering:
Conversation Lifecycle, Conversation Organization, Chat Search and Chat Transfer
depend on Chat History; Chat Application depends on both Chat History and
Conversation Lifecycle; Session Application depends on Chat Application;
Vision depends on Game Mode. Chat Transfer receives the Core-owned
`ChatTransferFilePort`; Bootstrap creates `LocalChatTransferFileAdapter` by
default and accepts an explicit adapter override. The manager starts dependencies first
and disposes created modules in reverse creation order. A service that is stopped
can be restarted using the same instance; disable/re-enable creates a fresh one.
Partial start failures receive stop/dispose cleanup and do not leave a DI key
registered. Disabling a dependency is rejected while a dependent remains enabled.

Chat History initializes storage at module start and flushes pending writes at
module stop. Vision and Game Mode clear transient policy state when stopped.
The concrete ChatApplicationService, SessionApplicationService and
VoiceApplicationService instances are constructed with window-scoped callback
ports implemented by UI adapters and are therefore window-scoped, not
application singletons. ConversationLifecycleService is application-scoped and
injected into the Chat factory so multiple windows share the same persistence
and notification boundary. Organization, Search and Transfer are now application-wide, lifecycle-managed
services registered by `feature_modules.py` and resolved by Bootstrap. Each
shares the Chat History persistence adapter; Organization also receives the
shared Chat event publisher, and Search receives the explicit Conversation
status reader. Transfer receives the concrete file adapter through the
`transfer_file_port` registration argument. The original Chat modules remain
compatibility facades. The concrete Chat/Session/Voice instances still use
window-scoped callback ports. Their contracts (`ProviderWorkerPort`,
`SpeakerPort`, and `VoiceListenerPort`) live in Core and contain no Qt types.
The window owns their two-phase graceful shutdown. It first rejects new Chat work
and cancels pending/running requests without closing the command registry or
AttachmentManager. It then drains provider/search/attachment/vision/game-audio
workers, stops wake/game/mood/session timers, and disposes the Voice instance
only after the listener thread exits. SessionManager next closes each Session
and runs its resource-release callback while the Chat attachment/command
adapters are still alive. Only after every Session is closed does Chat
ApplicationService dispose the command registry and AttachmentManager; the
QApplication shutdown signal then releases the global module graph.


## 9. Composition Root boundary

`kira/ui/bootstrap.py` is the desktop Composition Root and the only outer layer that binds Application to Qt. It loads settings,
creates the shared container/EventBus/ModuleManager, registers and starts the
application feature graph, constructs the SessionManager and ToolAgent, resolves
the registered services/factories, and injects them into MainWindow.

`kira/ui/main_window_composition.py` is an outer Qt adapter assembler, not a
fallback service locator. It rejects missing Bootstrap dependencies before
building the window, does not import or instantiate application/service-layer
implementations, and creates presentation/device objects plus typed, toolkit-neutral Chat/Voice callback ports. Qt signal and worker translation stays in `kira/ui/application_adapters.py`.
It invokes only the Chat/Session/Voice factories supplied by Bootstrap to create
window-scoped application services that require those live Qt callback ports;
it does not import or directly construct their implementations.

The architecture regression suite `tests/test_composition_root_contract.py`
guards the injection contract and prevents direct application-service construction
from returning to the UI composition module.


### MainWindow UI Shell delta — 2026-11-18

`MainWindow` now inherits only `QMainWindow`; it no longer inherits the
eight feature mixins or accepts application-service dependencies in its
constructor. The outer UI Composition Root creates the shell and then invokes
`initialize_main_window` to assemble widgets and injected adapters.

The former mixins are now window-scoped feature controllers. They are composed
in an explicit registry and receive the owning window as their host. The shell
forwards feature lookup through that registry and forwards Qt virtual events
(`showEvent`, `hideEvent`, `changeEvent`, `resizeEvent`, `closeEvent`,
`dragEnterEvent`, `dropEvent`) to the owning controller. Qt base-event
handling remains explicit. Compatibility aliases preserve older imports while
call sites migrate.

Static regression coverage now asserts the shell inheritance boundary, service-
free constructor, controller registry, and event forwarding. Runtime GUI
acceptance remains pending.


### Feature Controller boundary follow-up — 2026-11-18

The compatibility lookup and Qt event dispatch are centralized in
`FeatureControllerRegistry`. The registry preserves the established controller
order while exposing ownership inspection for legacy method collisions.
`MainWindow` no longer implements its own controller scan or event-owner
lookup.

The Chat controller now receives the independent `ChatAttachmentController`
explicitly from `main_window_composition.py`. Sending a message reads and
clears attachment state through that controller; attachment errors are also
reported through its presentation contract. This removes Chat's former
cross-feature calls to `attach_loading`, `clear_attachments`,
`show_attach_error`, and direct reads of the legacy `_tiles` collection.

All eight feature controllers now name cross-controller UI workflow calls
through `feature_controller(...)`, rather than relying on MainWindow's
compatibility attribute lookup to discover peer methods. A static AST
regression test rejects new direct `self.peer_method(...)` calls when that
method is owned by another feature controller. The registry provides the
peer lookup target; application services remain the owner of non-presentation
policy.

This paragraph records the intermediate state before the explicit presentation
context migration. It is superseded by the completed ownership contract in the
"Explicit presentation context ownership" section below. The Python regression
tests remain unexecuted in this environment.


### Controller registry contract

- `FeatureControllerRegistry` owns a defensive, read-only snapshot of feature-controller membership.
- Required peer dependencies must use `WindowFeatureController.feature_controller()` and fail with `LookupError` when the feature is not registered.
- Optional lookup is reserved for composition/dispatch paths that explicitly support an absent controller.
- The registry contract is now paired with WindowPresentationContext; the former window-backed attribute proxy and MainWindow feature-method forwarding have been removed.


### Explicit presentation context ownership — 2026-11-18

WindowPresentationContext is now the only shared presentation contract provided to the window-scoped feature controllers. Its strict buckets own window-level UI state, injected application services, platform/presentation adapters, and shared widget references. Each bucket rejects undeclared fields; there is no fallback to arbitrary MainWindow attributes.

Per-session state is stored on the active ChatSession and exposed through context.session. This includes Vision worker/session handles and the pending voice-input flag. Context front-only buckets preserve the existing Kira/Ren/Mika presentation isolation by returning NOOP or Muted resources when a background session is processing an event.

The eight feature controllers use explicit context.state, context.services, context.adapters and context.views references. Peer workflow calls use feature_controller(owner), which resolves a required dependency through the immutable FeatureControllerRegistry. Chat/Voice application callback adapters receive the context and retrieve callbacks from their owning controllers.

WindowFeatureController no longer forwards arbitrary attribute reads or writes to the host, and MainWindow no longer forwards feature methods or session/front-only properties. The host reference remains available only as the explicit Qt parent and native-window API boundary. The shell owns no feature policy or shared presentation state.

Source-level contracts are documented and regression tests were updated, but Python tests have not been executed. Windows/GUI and GitHub Actions validation remain outside this development stream.


### Initiative — proactive check-in application boundary

| Element | Owner / contract | Allowed dependencies | Must not own |
|---|---|---|---|
| Initiative policy | `kira/character/initiative.py` — deterministic `InitiativeEngine`, candidate eligibility, history normalization and message construction | Standard library and immutable memory/history values | Qt, settings persistence, provider calls, UI visibility or worker lifecycle |
| Initiative application | `kira/app/initiative_application.py` — `InitiativeApplicationService.run_checkin()` | Injected Memory, Mood and Chat application services; Initiative policy values | Qt widgets, MainWindow, microphone/device state, UI rendering |
| Initiative composition | `kira/app/initiative_composition.py` and `feature_modules.py` — factory registered after Memory and Mood | DependencyContainer-resolved Memory/Mood services and a window-scoped Chat service instance | Constructing or retaining Qt resources |
| Session presentation | `kira/ui/main_window_session.py` — desktop eligibility gates, settings save and rendering of a successfully persisted check-in | WindowPresentationContext, injected Initiative service and UI/voice adapters | Memory selection, history recovery, duplicate policy or direct imports of `kira.mood` or the Rust-owned long-term memory backend |

The application service writes the assistant message before marking the Mood initiative timestamp. A failed durable write returns no result and does not advance the Mood marker or settings history. The Initiative service is window-scoped because it uses the corresponding ChatApplicationService instance; Memory and Mood remain application-wide services.


### Mood — character-scoped emotional state boundary

| Element | Owner / contract | Allowed dependencies | Must not own |
|---|---|---|---|
| Mood contract | `kira/core/interfaces/mood_service.py` — complete `MoodService` Protocol for snapshots, prompt contribution, user/reply/event observation, avatar hints and character-scoped state operations | Core typing contracts and immutable input values | Legacy module imports, Qt, UI/controller references or persistence details |
| Mood application adapter | `kira/services/mood_service.py` — `MoodStateService` | The legacy pure-Python Mood backend; injected by the feature graph | Qt, widgets, UI state or duplicated emotion/behavior rules |
| Mood backend | `kira/mood.py` — compatibility implementation for emotion scoring, character runtime context, persistence and prompt construction | EmotionalRuntime and character-domain helpers | Direct imports from feature controllers or other production consumers |

`MoodStateService` is the sole production import boundary for `kira.mood`. Chat, Runtime and Character/Session UI controllers receive the service through the window presentation context. Every stateful facade operation accepts an optional character ID and executes inside that character's ContextVar scope when supplied; background Session observations, prompts and avatar hints therefore cannot read or mutate the visible character's Mood state. The service forwards the existing backend behavior without changing its persistence format, timestamp handling or avatar output. `tests/test_mood_service.py` guards API forwarding, character scoping and the repository-wide prohibition on direct production imports of the legacy module.


### Brain and Reflection — application ownership boundary

| Element | Owner / contract | Allowed dependencies | Must not own |
|---|---|---|---|
| Brain application | `kira/app/brain_application.py` — `BrainApplicationService`: turn-depth decision, role/route selection, prompt extension, per-character hint-state reset and diagnostics | The private legacy Brain engine adapter; immutable turn inputs and settings snapshots | Qt, widgets, controller/session objects, provider execution, UI lifecycle or direct persistence ownership |
| Reflection application | `kira/app/reflection_application.py` — `ReflectionApplicationService.after_turn()`: post-response review, bounded hint creation and optional background reflection/memory passes | The private legacy Brain engine adapter, active router/settings and immutable completed-turn data | Rewriting an already displayed response, initiating another user-facing turn, Qt, UI/controller state or owning the Chat request lifecycle |
| Brain engine backend | `kira/brain.py` — compatibility implementation of deterministic decisions, hint-state mechanics and reflection algorithms | Standard library, existing mode normalization, configured data directory and provider-neutral router contracts | Direct production imports from UI controllers; owning Chat request completion or presentation |
| Chat presentation | `kira/ui/main_window_chat.py` — calls `BrainApplicationService.decide()` and supplies the returned stage/route to ChatApplicationService | WindowPresentationContext, immutable turn data, Chat/Tool services | Importing `kira.brain`, deciding reflection policy, reading/writing Brain state directly |
| Runtime presentation | `kira/ui/main_window_runtime.py` — calls `ReflectionApplicationService.after_turn()` only after a normally completed non-empty reply; delegates character reset to BrainApplicationService | WindowPresentationContext and completed response metadata | Importing `kira.brain`, reflection algorithms, Brain state-file operations or reflection worker management |

Brain and Reflection are separate application capabilities with distinct entry points and lifecycle triggers. The current `kira.brain` implementation remains a private compatibility backend during this boundary migration; only the two application adapters may import it. Brain owns turn planning and prompt contribution. Reflection owns the post-response second-look and optional background passes. A cancelled, interrupted, failed or empty response must never enter Reflection. The already displayed assistant response is immutable: reflection can only produce a bounded hint for a later turn.

Both services are lifecycle-registered by `ModuleManager` and injected through Bootstrap into `WindowPresentationContext`. UI controllers do not import the backend. The service contracts live in `kira/core/interfaces/brain.py`; focused regression coverage verifies delegation, registration, injection and the UI import boundary. Runtime and full-suite acceptance remain pending.


### Presentation Context — per-controller capability ownership

`WindowPresentationContext` is the composition-root context. Bootstrap/MainWindow composition may use its complete declared buckets to assemble the UI, but feature controllers must receive only the cached `for_controller(controller)` view. The context resolves controller identity through the immutable `FeatureControllerRegistry`; an unregistered controller or a controller without an explicit policy fails closed.

| Controller | Capability boundary |
|---|---|
| `chat` | Chat/session submission state, Chat/Brain/Mood/Memory/Tool/Vision/Voice services, chat composer widgets and explicitly listed Session/Runtime/Attachments peers |
| `runtime` | Stream/runtime state, response/Brain/Reflection/Voice and runtime services, animation/audio adapters, runtime views and explicitly listed peers/resources |
| `session` | Active-session lifecycle, history/session/character/mood/initiative services, session views and explicitly listed peers |
| `lifecycle` | Window lifecycle state, settings/provider/runtime-settings services, configuration views and only Session/Provider/Runtime/Character peers |
| `attachments_vision` | Attachment/upload/game-capture state, Vision/Game Mode/Voice services, attachment/game adapters, related controls and only Session/Chat/Runtime peers |
| `provider_settings` | Provider worker state, Provider service and provider/local-model settings views; only its declared worker resources and peers |
| `character_settings` | Character/Mood/Shared Skills/Voice services, avatar/speaker adapters, character/settings views and its declared MCP worker resource |
| `voice_settings` | Voice/Provider/Game Mode services, animator adapter, voice/model/chat-composer views and only its declared local-STT listener resource and peers |

Each scoped namespace is a live write-through bucket: reads observe current root values, and permitted assignments update the shared composition state rather than a detached snapshot. Undeclared field reads/writes raise `AttributeError`; peer-controller access outside the allowlist and resource access outside the controller's explicit resource list raise `PermissionError`. The scope does not expose the root `host` or global `controllers` registry.

The ChatComposer/CodeChat compatibility facades receive the Chat controller's scoped context and an explicit Qt widget parent. They resolve callbacks only through the Chat scope's peer allowlist; they no longer require a global registry or the root host from Presentation Context. New controller fields, peer calls and resource access must be added deliberately to the owning controller's `CONTROLLER_ACCESS` policy and covered by the AST capability-matrix regression test. Root bucket additions alone never widen controller access.

## 5. Architecture synchronization delta — 2026-11-23

The current `new-main` source includes the following merged ownership boundaries in addition to the task register above:

| Capability / boundary | Canonical owner | Responsibility |
|---|---|---|
| Tool schema projection | `ToolPlan.schema_categories` + `ToolRegistry` execution guard | Projects request-relevant model-visible schemas separately from the runtime/security category allowance; denies hidden tool names before handler execution. |
| Lazy ToolAgent | `LazyToolAgent` facade / Bootstrap | Defers ToolAgent and registry import/construction until actual tool-agent use; task-state inspection remains lightweight. |
| Character Session activation | Session application factory / Session manager | Creates inactive character Session, router, view and history only when selected; preserves active in-flight work during character removal. |
| Optional feature services | `kira/app/feature_modules.py` and lazy service proxies | Defers optional Web Search, Skills and conversation capability construction/import until first use. |
| Chat history lifecycle | `kira/chat/history_facade.py` (`ChatHistoryFacade`) | Owns history/conversation lifecycle delegation; ChatApplicationService continues request dispatch and streaming orchestration. |
| SQLite schema evolution | `kira/chat/sqlite_schema.py` (`SqliteSchemaManager`) | Owns additive DDL, schema versioning and backfill; SqliteChatRepository retains connection, transaction, snapshot, recovery and durable write ownership. |
| UI feature controller creation | `kira/ui/feature_controller_registry.py` | Registers factories and materializes feature controllers on first owning interaction/page, while retaining explicit controller and host lifecycles. |
| Startup instrumentation | `kira/ui/bootstrap.py` and startup metrics helper | Records phase timings and process-memory samples in `DATA_DIR/logs/startup-performance.jsonl`; the presence of instrumentation is not evidence of a speedup. |

The merged implementation references are PRs #239, #240, #243 and #246. The avatar idle/cache and worker-import optimization originally proposed in PR #248 has been rebased onto the current `new-main` in PR #252. It changes the existing `FaceAnimator` and UI worker import boundaries; it does not add a new application-wide service. Its executable/runtime acceptance remains pending. The lazy Voice settings guard originally proposed in PR #250 is carried in PR #253 with regression tests for the unopened and initialized page cases; runtime/Qt acceptance remains pending.

**Verification status:** these entries describe merged source ownership. Automated execution, real Windows GUI/voice acceptance and measured performance remain separate acceptance requirements; a workflow job with no runner or steps is not a passing test.


### Live Desktop Perception — local facts and transient context ownership

| Element | Owner / contract | Allowed dependencies | Must not own |
|---|---|---|---|
| Foreground identity | \`kira/perception/active_window.py\` — \`ActiveWindowProbe\` normalizes Win32 identity supplied by \`DesktopCaptureService\` | Bounded foreground-window metadata | Win32 handles, Qt objects, provider calls or persistence |
| Visual change detection | \`kira/perception/change_detector.py\` — \`ChangeDetector\` compares a small grayscale sample and rate-limits changed-screen events | In-memory byte samples and a monotonic clock | Full frames, screenshots on disk or model routing |
| Perception event | \`kira/perception/events.py\` — immutable \`PerceptionEvent\` records a bounded fact, timestamp and deduplication key | Standard library | OCR payloads, raw image data or durable event storage |
| OCR adapter | \`kira/vision_ocr.py\` — \`OcrEngine\` protocol, \`OcrResult\` and optional \`TesseractOcrEngine\` | Already-installed Pillow, pytesseract, Tesseract and available language data | Dependency installation, network access, UI/Qt or persistence |
| DesktopContext | \`kira/app/desktop_context.py\` — \`DesktopContext\` owns current allowed foreground facts, bounded OCR text and a short recent-event ring in RAM | Perception events and primitive window/OCR values | Disk persistence, screenshots, provider calls or interpretation of user intent |
| UI orchestration | \`kira/ui/main_window_attachments_vision.py\` — source-aware permission recheck, cancellable OCR worker and prompt-context adapter | DesktopCaptureApplicationService, DesktopContext, existing Worker and FrameGate | Raw frame persistence, OCR on blocked windows or unrestricted desktop capture |

DesktopContext is lifecycle-managed through \`feature_modules.py\` and injected through Bootstrap/WindowPresentationContext. Its provider-facing summary is capped at 2,000 characters. Unknown or blocked foreground identity purges current window/OCR state before it can enter a model prompt. Trace records timing/counters and safe diagnostics only. Desktop OCR is separately switchable; Game Mode OCR defaults off. Tests cover context bounds, duplicate events, privacy clearing, change detection and optional OCR; Windows/OCR-quality/performance acceptance remains separate.

## Gemini Live visual companion boundary (Task 3, 2026-11-23)

| Element | Owner / contract | Allowed dependencies | Must not own |
|---|---|---|---|
| Monitor identity/capture | `kira/desktop_capture.py` — `DesktopCaptureService.capture_monitor_for_window()` | Current foreground HWND/PID, Qt display enumeration, selected monitor ID | Privacy decisions, API calls, disk persistence |
| Live visual policy | `AttachmentsVisionController` — source opt-in, foreground identity recheck, blocklist enforcement, visual-change sampling, bounded JPEG encoding | DesktopCapture service, Vision/DesktopCapture application services, Runtime peer bridge | Gemini credentials/session internals, storing frames |
| Session bridge | `RuntimeVoiceMixin` — active-session readiness, send/clear delegation, voice/session lifecycle | Current GeminiLiveWorker and declared AttachmentsVision peer | Capturing screens, deciding whether a window is safe |
| Live transport | `GeminiLiveWorker` — same Live WebSocket, serialized audio/video sends, one-slot latest JPEG queue, 1 FPS validation | Google GenAI Live session, local sounddevice streams, immutable JPEG bytes | Qt widgets, monitor discovery, privacy allowlists or durable image storage |

Frames are sent only while a connected Gemini Live session and a manually enabled Game Mode/Live Desktop Vision source coexist. Full-monitor capture is bound to the current foreground HWND/PID and blocked if that identity or privacy decision changes before transfer. The worker's bounded queue and capture controller's change detector avoid accumulating stale frames. This is 1 FPS sampling, not a high-frame-rate video recorder.


## Rust emotional runtime ownership — 2026-12-01

- **Rust owner:** deterministic emotion state and policy, classification, behavior decisions, relationship/energy/decay, emotional memory, learning/self-model policy, prompt-state composition, snapshot persistence, recovery and rollback.
- **Python owner:** application composition/lifecycle, LLM/provider/audio calls, raw tool-result collection, transport metadata cleanup, Qt/UI, prompt prose outside the emotional block, and avatar rendering.
- **Boundary:** Python supplies validated character scope, timestamps and application inputs. Rust validates and mutates the character aggregate and persists it. Kira, Ren and Mika have independent aggregate and persistence namespaces.
- **Failure rule:** after source cutover, native errors propagate; there is no silent Python emotion fallback.
- **Verification:** source implementation is not runtime acceptance. The repository owner runs Windows build/import, parity, persistence/restart, concurrent isolation and rollback checks.

See [Rust Emotion Migration Audit](RUST_EMOTION_MIGRATION_AUDIT.md) and the [bridge contract](../rust/PYTHON_BRIDGE.md).
