# Platform and System Architecture Reference

> Consolidated design decisions, application lifecycle, domain boundaries, ownership and platform feature inventories. Source sections are retained for traceability; use the as-built architecture for current behavior.


---

# Source: `docs/ADR_STATUS_2026-12-14.md`

# ADR status — 2026-12-14

Companion to `ARCHITECTURE_DECISIONS_2026-12-14.md`. Records what is implemented, what is verified, and what is still open. Nothing here claims a Windows runtime result that was not observed.

| ADR | Decision | Status | Verified on | Remaining work |
|---|---|---|---|---|
| 001 | Data root: no silent fallback | Implemented (commit `0546be5`) | Linux unit tests: 7 selection tests + 2 diagnostics-file tests pass in scratch crate | Windows: run `cargo test` in `ui/src-tauri` (DACL and reparse-point tests are Windows-only and have not run). Settings page does not yet show the active root source. |
| 002 | API keys in Windows Credential Manager | Not implemented | — | Full scope: Credential Manager adapter (Windows-only), migration from `dpapi:` values, error codes, canary tests. Requires Windows toolchain and a test on the owner's real `settings.json`. |
| 003 | `mood.current` typed IPC contract | Not implemented | — | Schema entry, Rust Core producer, regenerate `contracts.ts`, replace guessed fields in `ChatWorkspace.jsx`. Blocked on confirming where the engine's intensity value comes from. |
| 004 | Split `ChatWorkspace.jsx`; buffer streaming | Not implemented | — | Needs a React Profiler capture from the owner's machine before any extraction (decision rule in the ADR). |
| 005 | Research and KSE | Owner decision: KSE is in product scope (Option B). `supervisor.status` wired (commits `db49321`, `3a401c9`, `ef6265c`, `eb0c760`). | Linux: `kira-host` `cargo check` passes; `kse-supervisor` 66 tests pass. | Windows: compile the `cfg(windows)` branch of `supervisor_status.rs`; run the service and confirm `CONNECTED`. `Cargo.lock` not updated in the repo (cargo adds the `kse-supervisor` edge on first build; `--locked` builds fail until committed). Research use case still not registered in Host. |

## Blocking constraints

- No Windows toolchain or Windows runtime is available in the build environment. Any `cfg(windows)` code is unverified until run on the owner's machine.
- `Cargo.lock` (about 80 KB) is not pushed through the GitHub API.

## Next actions

1. Implement ADR-002 on Windows-capable CI or the owner's machine, with the migration tested against a copy of `settings.json`.
2. Implement ADR-003 after the Core confirms the intensity source.
3. Run the ADR-004 Profiler capture before any extraction.


---

# Source: `docs/ARCHITECTURE_DECISIONS_2026-12-14.md`

# Architecture Decisions: Data Root, Secrets, Mood Contract, Chat Split, Research/KSE

Date: 2026-12-14
Status: Proposed (owner to accept each ADR before implementation)
Scope: decisions only. No runtime or test result is claimed by this document.

---

## ADR-001 Data root resolution has one owner and never switches silently

Context: The data root is chosen in `ui/src-tauri/src/data_dir.rs` from several sources (KIRA_DATA_DIR, install_path.txt, drive A, LocalAppData). When drive A is absent, Kira silently starts on an empty LocalAppData data directory. Settings, keys, and chat history appear lost.

Decision:
- One resolver module owns the data root. Its result is exposed to the UI and to diagnostics.
- Priority: explicit user choice (install_path.txt or the settings value) > KIRA_DATA_DIR > default drive path. Drive A is a default, not a special case.
- If the chosen root is unavailable or unwritable, Kira stops at a blocking error screen that names the path and offers "retry" or "choose folder". It must not fall back to another root.
- Fallback to LocalAppData is allowed only after the user confirms it, and the UI must show the active root at all times.
- Tauri `appDirectoriesOverride` is the platform mechanism for overriding app directories. Use it only for the explicit portable build flavor, not for the shared config.

Acceptance:
- Unit tests for each priority level and for the unavailable-root case (no silent fallback).
- Settings page shows the active data root.

Rollback: restore the previous resolver; no data is moved or deleted.

---

## ADR-002 Provider API keys live in the OS credential store, not in settings.json

Context: Keys are stored in settings.json as dpapi:<base64>, protected with DPAPI for the Windows user that wrote them. Another account or machine cannot decrypt them. The UI reports this as "key missing" or "auth", which is misleading.

Decision:
- Store each provider key in Windows Credential Manager (generic credential, target `kira:provider:<id>`), through a single Rust adapter. settings.json keeps only a provider id and a "configured" flag.
- Migration: on startup, if a dpapi value decrypts under the current user, move it to Credential Manager and clear it from settings.json. If it does not decrypt, mark the provider "needs re-entry". Never migrate by copying the encrypted blob.
- Distinct error codes: `key_missing`, `key_unreadable_for_this_user`, `key_rejected_by_provider` (HTTP 401/403). Each has a UI message that names the provider.
- Export/backup of keys, if needed, uses a passphrase-derived key (Argon2id + AES-GCM), not DPAPI.
- Keys are never sent to the WebView, never logged, and never placed in localStorage.

Acceptance:
- Canary test: no key material in settings reads, exports, events, errors, or logs (extend the existing canary tests).
- Migration test for: decryptable value, non-decryptable value, already-migrated value.

Rollback: keep the dpapi read path behind a flag until migration is verified on the owner machine.

---

## ADR-003 Mood state is a typed IPC contract owned by the Core

Context: MoodCard and ChatWorkspace guess the shape of the mood object (`label`, `mood`, `state`, `focus`, `intensity`, `behavior`). No schema defines it.

Decision:
- Add a `mood.current` query to `kira/ui_bridge/ui-bridge-v1.schema.json` with a fixed shape:
  - `character_id` (string)
  - `intensity` (number, 0..1, required)
  - `label` (string, short, localized by the Core or sent as a key)
  - `behavior` (string, optional)
  - `updated_at` (RFC 3339 string)
- The Core computes `intensity` from the emotional engine. The UI never derives it.
- UI reads only this shape. Remove the ad hoc fallbacks in ChatWorkspace (`focusValue`, `moodLevel` heuristics) after the contract lands.
- Regenerate `ui/src/bridge/contracts.ts` with `npm run contracts:generate`.

Acceptance:
- `npm run contracts:check` passes.
- Rust Registry test for the new command's payload shape and bounds.
- The wave responds to `intensity` values 0.0 and 1.0 on the owner machine (manual check).

Rollback: keep the old keys as a fallback in MoodCard for one release.

---

## ADR-004 Split the Chat workspace by responsibility; buffer streaming output

Context: `ChatWorkspace.jsx` is about 1800 lines with about 67 hooks. Streaming tokens update state high in the tree, so the whole workspace re-renders on each token.

Decision:
- Extract, in this order, without changing behavior:
  1. `ConversationRail` (list, rename, archive, character tabs)
  2. `MessageList` (memoized; virtualized when long)
  3. `Composer` (input, attachments, send/stop)
  4. `SidePanels` (mood, quote, news, activity)
- Keep one owner for chat state (a store with selectors, for example `useSyncExternalStore`). Components subscribe to slices.
- Streaming chunks go to a buffer; the store flushes at most once per animation frame.
- Each finished message is memoized; only the active streaming message re-renders.
- Start only after a React Profiler capture on the owner machine identifies the hot components (tracker rule: profile first).

Acceptance:
- Behavior unchanged: existing UI tests (50) pass; `npm run typecheck` and `npm run build` pass.
- Profiler: streaming a 600-token reply re-renders only the active message (before/after numbers recorded).

Rollback: each extraction is a separate commit; revert in reverse order.

---

## ADR-005 Research and KSE: explicit lifecycle, or out of product scope

Context: `ResearchStore` is built, but no Host use case registers it. `supervisor.status` always returns `DISCONNECTED`. KSE is documented as outside the product launcher.

Decision (owner must choose one):
- Option A (recommended now): KSE is out of the product. Remove the `supervisor.status` command from the Host and the schema, and keep `kse-supervisor/` as an independent prototype outside the default build.
- Option B: KSE is in scope. Then it needs an explicit state machine (`DISCONNECTED`, `CONNECTING`, `HEALTHY`, `FAILED`), a supervised start/stop path in the launcher, and a documented IPC contract.
- Research: register the Research use case in the Host composition root only when a UI feature consumes it. Until then, the store stays unregistered and the ADR records this.

Acceptance:
- Option A: schema and generated contracts no longer contain `supervisor.status`; the parity test is updated.
- Option B: state transitions covered by tests; launcher behavior documented.

Rollback: restore the command from git history.

---

## Summary

| ADR | Area | Priority | Owner decision needed |
|---|---|---|---|
| 001 | Data root | High | Accept no-silent-fallback rule |
| 002 | API keys | High | Accept Credential Manager; migration rules |
| 003 | Mood contract | Medium | Accept schema shape |
| 004 | Chat split | Medium | Accept extraction order after profiling |
| 005 | Research/KSE | Low | Choose Option A or B |


---

# Source: `docs/APPLICATION_FEATURE_LIFECYCLE.md`

# Flow 4 — Application Feature Lifecycle and Composition Wiring

**Parent:** Flow 2 — `architecture/domain-application-contracts` (PR #74)  
**Work branch:** `codex/flow4-application-lifecycle-wiring`  
**Target after parent integration:** `new-main`  
**Coordination:** Flow 1 owns controller consumption; Flow 3 owns the concrete Transfer file Infrastructure adapter.

## Implemented service registrations

The application feature registry now manages four shared Chat use cases through
`ServiceModule` and `ModuleManager`:

| Module ID | DI service key | Implementation |
|---|---|---|
| `conversation_lifecycle` | `conversation_lifecycle_service` | `kira.chat.conversation_lifecycle.ConversationLifecycleService` |
| `conversation_organization` | `conversation_organization_application_service` | `kira.app.organization_application.ChatOrganizationService` |
| `chat_search` | `chat_search_application_service` | `kira.app.chat_search_application.ChatSearchService` |
| `chat_transfer` | `chat_transfer_application_service` | `kira.app.chat_transfer_application.ChatTransfer` |

The Conversation Lifecycle, Organization, Search and Transfer modules all
depend on `chat_history`. The dependency graph therefore starts and registers
Persistence before any of these use cases. `chat_application` depends on both
`chat_history` and `conversation_lifecycle`, so its factory can close over the
single lifecycle service instance. ModuleManager
stops/disposes them in reverse creation order, before Chat History is flushed
and released.

The services are application-scoped and character-neutral. Character/conversation
scope is supplied by each use-case request; no Kira-only policy is hard-coded
into the registration factory.

## Persistence adapter capabilities

`ChatHistoryService` and `SqliteChatHistoryService` now expose the additional
capabilities required by the new use cases:

- Atomic `mutate_conversations` and `mutate_all_conversations` delegation for
  Organization metadata updates.
- Monotonically ordered `messages_after` pages for Search.
- Bounded `get_transfer_messages` reads and `import_transfer_records`
  delegation for Transfer.

These methods remain adapters over the existing `ChatPersistence`/
`SqliteChatRepository`. No SQL or transaction implementation was moved into
Application or Core.

## Dependency injection

- Conversation Lifecycle receives the shared Chat History adapter and the
  `ChatEventPublisher` for post-commit lifecycle notifications.
- Organization receives the shared Chat History adapter and the shared
  `ChatEventPublisher` for post-commit metadata notifications.
- Search receives the shared Chat History adapter as its message reader and
  explicitly as its Conversation status reader.
- Transfer receives the shared Chat History adapter and the optional
  `ChatTransferFilePort`.
- The `register_application_modules` factory override mechanism remains
  available for tests and alternate persistence/file adapters.
- Bootstrap resolves the Organization/Search/Transfer service keys and passes
  them through `initialize_main_window`. It resolves the Conversation Lifecycle
  dependency when constructing the Chat factory. MainWindow stores the three
  feature-service references; controllers may
  consume them through their explicit Flow 1 boundaries.
- Bootstrap exposes `run_application(transfer_file_port=...)` so Flow 3's
  concrete file adapter can be supplied without coupling Application to a
  filesystem implementation.

The current default is `transfer_file_port=None`, which preserves the
compatibility file-I/O fallback in ChatTransfer until Flow 3 implements and
injects the adapter. Flow 4 defines and wires the injection point, not the
concrete filesystem adapter.

## Lifecycle and failure semantics

The existing required-module policy is preserved. If Chat History fails to
start, its dependent Lifecycle/Organization/Search/Transfer module cannot start; the
desktop Composition Root sees the failed module state and shuts down the graph.
The new services have no independent worker/device lifecycle. ServiceModule
still owns their registration/unregistration, while Chat History remains
responsible for DB initialization and flushing.

## Verification added and wired

- `tests/test_feature_module_registration.py`: module registration, shared
  repository injection, real use-case calls, Transfer file-port injection,
  dependency ordering and reverse shutdown.
- `tests/test_chat_history_service_capabilities.py`: verifies that the
  `SqliteChatHistoryService` adapter delegates atomic Organization operations,
  Search paging and Transfer read/import calls to Persistence.
- `tests/test_composition_root_contract.py`: checks that Bootstrap resolves
  and injects all three services and exposes the Transfer file-port parameter.
- Chat Session Lifecycle and portable release workflows include the new tests.
- The Chat Session Lifecycle workflow also targets the Flow 2 parent branch so
  this nested Flow 4 PR receives the focused checks.

## Explicit remaining work

- Flow 3 must implement a concrete `ChatTransferFilePort` Infrastructure
  adapter and supply it to `run_application(transfer_file_port=...)`.
- Flow 1 must migrate the relevant feature controllers to consume the injected
  Organization/Search/Transfer application services rather than reaching into
  implementation modules.
- Flow 4 does not replace the existing Chat/Session/Voice window-scoped
  factories, move UI worker lifecycle into Application, or change Persistence
  ownership.

## Verification boundary

The changes and test wiring have been reviewed through GitHub source inspection.
Python tests, `py_compile`, GitHub Actions execution and Windows GUI/runtime
acceptance are not yet claimed. Results will be reported only from actual
execution evidence.


---

# Source: `docs/DOMAIN_APPLICATION_BOUNDARIES.md`

# Domain and Application Boundary — Flow 2

**Target:** `new-main`  
**Work branch:** `architecture/domain-application-contracts`  
**Scope:** Pure Domain rules and values, application use cases, and Core-owned
cross-layer ports.  
**Coordination:** UI/controller internals remain owned by Flow 1. Bootstrap,
FeatureModule registration and legacy-wide cleanup remain coordinated with Flow 4.

## Implemented extractions

### Conversation lifecycle

- `kira/domain/conversations.py` owns durable Conversation statuses,
  lifecycle operations, transition errors/results and allowed source states.
- `kira/chat/conversation_lifecycle.py` remains the application coordinator:
  it reads through a repository port, validates Domain rules, commits using
  Persistence's atomic lifecycle operation, then publishes notifications.
- The existing module re-exports the old public names to preserve callers.

### Conversation organization

- `kira/domain/organization.py` owns organization metadata constants, filter
  and value contracts (`OrganizationFilter`, `Tag`, `Folder`), label/key
  normalization and bounded metadata validation.
- `kira/app/organization_application.py` owns the organization use cases:
  rename, tag, folder, favorite, metadata update and conversation filtering.
- `kira/core/interfaces/organization.py` defines atomic repository mutation
  and metadata-event publisher ports.
- `kira/chat/organization.py` is now a compatibility facade. Existing imports
  continue to resolve to the application service and Domain contracts.
- Corrected a pre-existing `add_tag` defect: the method referenced an
  undefined `folder` variable after its persistence write, causing a committed
  operation to raise before returning. The invalid reference was removed.

### Chat Search & Retrieval

- `kira/domain/search.py` owns immutable request/result/reference/page
  contracts, timestamp normalization, and snippet construction.
- `kira/app/chat_search_application.py` owns query validation, read paging,
  role/character/session/date/status filtering, matching, ranking and
  pagination.
- `kira/core/interfaces/search.py` defines a read-only message page port and
  an optional durable-Conversation status reader port. The Application use case
  accepts the status reader separately; it defaults to the repository only when
  that object implements the optional reader contract.
- `kira/chat/search.py` remains a compatibility facade.

### Chat Transfer

- `kira/domain/transfer.py` owns transfer schema/version constants, bounded
  import preview/result contracts, secret-key filtering and metadata validation.
- `kira/app/chat_transfer_application.py` owns export, preview, parsing,
  validation orchestration, safe atomic file output and import delegation.
- `kira/core/interfaces/transfer.py` defines the Persistence port for
  paginated export reads and atomic validated imports, plus `ChatTransferFilePort`
  for bounded import file reads and atomic export writes. The Application use case
  accepts the file adapter as an optional injection.
- `kira/chat/transfer.py` remains a compatibility facade.

### Chat Request and Response contracts

- `kira/domain/chat.py` owns immutable Chat request, response, provider-event,
  stream-event, status, application-event and ContextRequest/ContextResult values.
  Domain data types are shared snapshots, not live UI objects.
- `ChatRequest` and `SubmissionResult` are shared by the Domain and the FIFO
  Coordinator; the Coordinator's queue/admission behavior remains in
  `kira/chat/coordinator.py`.
- `ProviderEvent`, `ChatResponseResult`, `ResponseStreamEvent` and their
  enums are consumed by `ResponseHandler`; stream aggregation, terminal
  de-duplication and cleanup remain in `kira/chat/response_handler.py`.
- `ChatApplicationRequest`, `ChatApplicationEvent`, `RequestStatus`,
  `ApplicationEventKind`, `Submission` and `PersistenceOutcome` are consumed
  by `ChatApplicationService`, which remains the request orchestration owner
  in `kira/chat/application_service.py`.
- `kira/domain/chat.py` also owns ContextRequest/ContextResult; Core defines
  `SystemPromptBuilderPort` and `PromptEnricherPort`, while `ContextBuilder`
  keeps prompt assembly and context-window trimming as its existing algorithm.
- The old modules import/re-export these Domain values for compatibility.
  This extraction does not move or duplicate queueing, streaming state, prompt
  assembly or request lifecycle algorithms.

## Core application contracts

The following structural ports now live under `kira/core/interfaces`:

- `SessionManagerPort` and `RuntimeSessionPort`: runtime Session lifecycle
  and data required by Session orchestration.
- `ChatApplicationPort`: Conversation binding and pending-work queries.
- `ApplicationEventPublisherPort`: notification-only application event
  publication.
- `ConversationLifecycleRepositoryPort`,
  `ConversationEventPublisherPort` and
  `PermanentDeleteAuthorizationPort`.
- `ConversationOrganizationRepositoryPort` and
  `ConversationMetadataEventPublisherPort`.
- `ChatSearchRepositoryPort` and `ConversationStatusReaderPort`.
- `ChatTransferRepositoryPort`.

`SessionApplicationService` now depends on Core-owned structural ports rather
than untyped `Any` collaborators. The Conversation lifecycle, Organization,
Search and Transfer application services also consume Core-owned persistence
and notification ports. No new service imports Qt or a concrete UI controller.

## Dependency and ownership rules

- Domain imports only the standard library and other Domain modules.
- Core contracts do not import Application, Chat implementations, UI, Qt or
  Infrastructure implementations.
- Application services orchestrate Domain rules through narrow ports.
- Persistence remains the sole owner of durable records, database schema and
  transactions.
- Search is read-only; Transfer delegates durable writes to Persistence.
- Organization writes use the existing atomic Persistence mutation APIs and
  preserve unrelated metadata namespaces.
- Event publication is a notification after a successful durable commit; it
  is not a synchronous service locator.
- Compatibility facades stay until call sites and tests prove they can be
  removed safely.
- Flow 1 may change controllers and UI adapters, but must consume these public
  contracts rather than reaching into Domain or Persistence internals.
- Flow 4 owns central service registration, Bootstrap wiring and lifecycle
  integration. This branch does not edit Bootstrap, FeatureModule registration
  or controller/composition files.

## Verification added and wired

- `tests/test_domain_conversation_rules.py`: legal Conversation transition
  source states.
- `tests/test_domain_organization.py`: label normalization, metadata safety
  and organization value contracts.
- `tests/test_domain_search.py`: immutable Search DTOs, time bounds and
  snippet behavior.
- `tests/test_domain_transfer.py`: secret filtering and bounded metadata.
- `tests/test_domain_chat_contracts.py`: request/session identity pairing, immutable Chat/context DTOs, provider events and application/response event contracts.
- Existing `tests/test_chat_context_builder.py` continues to exercise context assembly through the compatibility import.
- `tests/test_application_service_ports.py`: Session, Chat, Event and
  Conversation Lifecycle structural-port conformance.
- Existing `tests/test_chat_organization.py`, `tests/test_chat_search.py`
  and `tests/test_chat_transfer.py` continue to exercise the compatibility
  facades against the application use cases.
- `tests/test_architecture_boundaries.py` now requires an actual Domain
  package, checks Core/Domain dependency direction, and explicitly forbids
  Domain imports from Core or any outer Kira package.
- Both Chat Session Lifecycle and portable release workflows include the new
  test modules; the lifecycle workflow also compiles the extracted source
  modules.

## Remaining Flow 2 work

The next bounded target is reviewing remaining broad collaborator annotations
in application services and defining ports only where a stable cross-layer
capability exists. Avoid inventing contracts for transient implementation
details merely to remove every `Any`.

Flow 3 has implemented `LocalChatTransferFileAdapter` in
`kira/infrastructure/chat_transfer_file_adapter.py`. It performs bounded,
regular-file-only reads and same-directory atomic export writes. Focused tests
cover size limits, symlink/special-file rejection, safe destination names,
replacement failure and temporary-file cleanup.

Flow 4 registers Conversation Lifecycle, Organization, Search and Transfer
through `ServiceModule` / `ModuleManager`, injects their application services
from Bootstrap, and shares the application-scoped Conversation Lifecycle
service with Chat Application. Bootstrap creates `LocalChatTransferFileAdapter`
by default and passes it through the Core `ChatTransferFilePort`; callers may
override the adapter explicitly. The Application service retains its standard
library fallback only for direct compatibility callers that bypass the
production Composition Root.

The Organization, Search and Transfer services are injected into the strict
`WindowPresentationContext.services` namespace alongside the other
application-owned dependencies. Persistence remains the sole owner of durable
records and transactions.

## Verification boundary

Source and patch-level checks were performed through GitHub. Python tests,
`py_compile`, CI execution, Windows GUI acceptance and runtime startup/shutdown
have **not** been executed in this environment. No test pass or runtime
acceptance is claimed.


---

# Source: `docs/HYBRID_AI_ARCHITECTURE.md`

# Hybrid AI execution architecture

## Ownership boundaries

- `RoutePolicyEngine` is the deterministic policy boundary. It selects and orders candidates from network permission, role allowlists, vision constraints, and manual priority. It does not own provider health or transport.
- `HybridRouter` coordinates a logical turn and preserves the public chat, stream, tools, route-status, and benchmark APIs.
- `ProviderRuntimeState` is instantiated once per router by default. The application may explicitly share one complete Runtime State owner across a related set of session routers in `ProviderApplicationService.rebuild_session_routers`. This also shares one synchronization lock; only those related routers share the owner. Separate router groups do not inherit it. Rebuilding a group carries forward health and quota observations but intentionally resets transient cooldowns. Google quota blocks are keyed by configured project scope plus normalized model. Without an explicit project scope, they use a one-way API-key fingerprint plus normalized model, so rotating to an unrelated project key cannot inherit the previous key's quota block; credentials belonging to one shared project should set the same explicit `quota_scope`. No process-global or persisted cooldown/quota state is used.
- `ProviderRegistry` resolves adapter factories by stable provider ID. The `ChatProvider` protocol remains the minimum common transport contract; optional native tool calling is capability-detected rather than required of every adapter.

## Execution, retry and cancellation

- A logical chat turn never replays an identical endpoint/model/credential target. `ProviderRetryPolicy` distinguishes same-target replay eligibility from failover to a distinct configured target. This avoids silently treating a permanent key/model error as transient while still permitting an independent provider to serve the turn.
- Once streamed output has been emitted, the turn is not replayed on another route; it is reported as interrupted. Cancellation stops route advancement and suppresses a response that completes concurrently with Stop.
- The router passes one read-only cancellation token combining router-level Stop and caller-owned cancellation. HTTP adapters use lazy JSON bodies only when cancellation is wired and track the active response, so `abort()` can close both JSON and SSE requests. Ollama chat, native tool calls, streams, and benchmarks expose the active response to the same cancellation owner; a connect already blocked before response headers remains bounded by the configured transport timeout.
- Stream iteration is always closed in a `finally` path. Provider timeouts remain route-specific and are not replaced with global hardcoded values.

## Trace lifecycle

Normal chat and native tool-calling requests both establish a request-ID ContextVar before provider traffic and emit start, route, failure/decision, completion, and end events. HTTP and Gemini-native events inherit the same correlation ID. Trace records remain metadata-only; prompts, completions, and credentials are not added.

## Adding a provider

Register a factory in `PROVIDER_REGISTRY` under a stable lowercase provider ID. Implement `enabled()`, `abort()`, `chat()`, and `stream()` according to `ChatProvider`. Keep provider-specific HTTP/SSE/native protocol conversion inside the adapter. Do not add provider-specific branches to `RoutePolicyEngine`; route policy consumes provider metadata supplied by the existing route model. Providers that support native JSON-schema tools may expose `chat_with_tools()` as an optional capability.

## Gemini Native compatibility

Gemini Native remains the preferred transport for supported models. OpenAI-compatible fallback remains explicitly opt-in and only applies to a pre-response native request rejection; errors after stream content begins are never replayed through a different protocol.


---

# Source: `docs/MODULE_OWNERSHIP.md`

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


---

# Source: `docs/PLATFORM_ARCHITECTURE_DECISION_RECORD_2026-12-08.md`

# Kira Platform Architecture Decision Record — KRP-003

**Date:** 2026-12-08  
**Status:** ACCEPTED — target ownership and platform boundaries frozen by owner direction; implementation and runtime acceptance remain open.  
**Applies to:** the final Kira Windows desktop product and its supported development/runtime architecture.  
**Active implementation tracker:** [rust/PROJECT_TRACKER.md](../PROJECT_TRACKER.md)  
**Target architecture:** [PLATFORM_REBUILD_ARCHITECTURE.md](PLATFORM_REBUILD_ARCHITECTURE.md)  
**Related inventory:** [PLATFORM_FEATURE_UI_INVENTORY_2026-12-08.md](PLATFORM_FEATURE_UI_INVENTORY_2026-12-08.md)

## 1. Decision

Kira will be delivered as a **modular Rust application core, one React/TypeScript frontend, and one Tauri 2 + WebView2 desktop host**. The product is one desktop application, not a collection of independently deployed services.

Rust owns application policy, lifecycle, domain behavior, authorization, orchestration, persistence coordination, device ownership and recovery decisions. React owns presentation and interaction state. Tauri owns the native desktop boundary and transports typed requests/events between the UI and the Rust application. Infrastructure implementations sit behind explicit ports.

There is one application runtime and one authoritative owner for each stateful capability. Existing Rust domain engines are reused and integrated; the existing Python/Qt implementation is retired incrementally, not retained as a permanent alternate path.

This decision freezes architecture boundaries and ownership. It does **not** claim that the current repository already implements the target, that the final Cargo dependency graph has been audited, or that Windows/runtime acceptance has passed.

## 2. Context and current evidence

The 2026-12-08 `new-main` source snapshot contains:

- `ui/` shared React/TypeScript packages for tokens, glass, icons, localization and Settings.
- `ui-spike/` with the current Vite application and a minimal Tauri scaffold.
- `kira/ui/web_shell.py` and `kira/ui_bridge/` still hosting the web experience through QtWebEngine/QWebChannel.
- `kira/main.py` delegating to `kira/ui/bootstrap.py`; the Python bootstrap currently creates the Qt application, service container, feature modules, MainWindow, UI bridge and shutdown hooks.
- `kira/app/feature_modules.py`, `ServiceModule`, `ModuleManager` and `DependencyContainer` providing a Python feature-registration and lifecycle graph.
- Existing Rust crates for shared Core primitives, Harness Run state, Memory, Emotion, Voice and the trusted KSE Supervisor.

The Tauri scaffold is not yet a production composition root. The React application and shared `ui/` packages are not yet one canonical workspace. Python remains a production application/lifecycle owner. These facts define the migration baseline, not an exception to the target.

The repository's earlier Qt-vs-Tauri spike decision is superseded by the explicit owner direction dated 2026-12-08. Tauri 2 + WebView2 is selected; Qt is not a permanent fallback.

## 3. Product topology and bounded contexts

### 3.1 Presentation and desktop host

| Boundary | Authoritative responsibility | Explicitly excluded |
|---|---|---|
| React/TypeScript application | Rendering, navigation, local form/selection state, accessibility, localization, optimistic presentation and typed IPC client | Business policy, provider routing, persistence, secret access, device ownership, direct filesystem/DB access |
| Tauri 2 + WebView2 | Window lifecycle, tray, notifications, clipboard, shortcuts, file dialogs, drag/drop, DPI, native permission mediation and command/event transport | Domain decisions, direct feature-specific SQL, model/tool orchestration, authorization policy |
| Rust desktop composition root | Construct the one application runtime and infrastructure adapters once; register Tauri command/event adapters; coordinate startup and shutdown | A second service graph per window, UI-owned services, Python service discovery |

The final canonical frontend workspace is `ui/`. KRP-040 consolidates the current `ui-spike/` application and existing `ui/packages/` into that workspace; the Tauri host source belongs to the same canonical product workspace after consolidation. Until that work is complete, `ui-spike/src-tauri/` remains a scaffold only.

### 3.2 Rust application and domain ownership

| Bounded context | Target owner | Owns | Does not own |
|---|---|---|---|
| Shared Kernel | `kira-core` | Validated identity/value primitives, contract versions, clock/deadline abstractions, neutral error/telemetry metadata and genuinely reusable low-level primitives | Product policy, UI, provider SDKs, OS policy, domain schemas or a global application service locator |
| Application Runtime / Harness | Evolve `kira-harness-core` into the one application runtime and Run authority | Admission, Run/Plan/Step lifecycle, turn coordination, checkpoints, approval pauses, cancellation/deadlines, idempotency, recovery and finalization | A second agent loop, duplicate scheduler, duplicate RunStore, domain-private persistence or provider-specific business rules |
| Chat / Conversation | A Rust Chat bounded context, initially modules where appropriate | Message/conversation use cases, context assembly, streaming semantics, history/search/transfer contracts and Chat persistence ownership | Memory/Emotion internals, UI state or Run execution state |
| Character / Session | Rust Character and Session contexts | Character identity/profile rules, explicit session binding, conversation association and per-character isolation | Active-tab inference, global mutable character selection or UI-owned identity authority |
| Memory | Existing `kira-memory-engine` | Long-term memory domain behavior, indexing/retrieval, character-scoped records, schema/recovery and its store | Chat transcript ownership, Emotion's private state or RunStore ownership |
| Emotion / Relationship | Existing `kira-emotional-engine` | Emotional state, relationship/learning rules, snapshots, events and its durable state | Chat/Memory store ownership, UI rendering or provider routing |
| Voice | Existing `kira-voice-runtime` and its text/transport adapters | Audio device/session lifecycle, ASR/TTS execution contracts, bounded PCM/work queues, voice routing and per-character voice profile application | A second microphone/speaker owner, Chat persistence or UI-specific policy |
| Vision / Perception / Game Mode | Rust Vision/Perception contexts and platform capture adapters | Consent and eligibility policy, foreground identity checks, freshness, frame budgeting, OCR/action policy and cancellation | Unbounded capture, hidden recording, UI-owned capture policy or durable raw-frame storage by default |
| Providers / Models | Rust provider/application policy with replaceable external adapters | Provider/model catalogue contracts, route selection, quota/cooldown policy, normalized errors, request budgets and usage accounting | Provider SDK ownership in the domain layer or credentials exposed to the UI |
| Research / Search / News / Skills / MCP | Rust application contexts with external protocol/network adapters | Source provenance, query planning, freshness, pagination, cancellation, installation policy and per-character behavior | Network SDKs as policy owners or arbitrary remote script execution |
| Tools / Kode / Capability execution | The one Runtime execution broker and typed capability contracts | Registry, argument validation, authorization, approval, provenance/taint, bounded execution, idempotency and audit | A second shell/tool dispatcher, unrestricted UI commands or direct domain-store mutation |
| Settings / Configuration | Rust Settings context plus secure-store/filesystem adapters | Typed keys/scopes, validation, atomic writes, protected secret references, migration and redacted import/export | Raw secrets in UI state, duplicate settings writers or ad hoc reads by unrelated domains |
| Diagnostics / Health | Runtime-owned diagnostics contracts and adapters | Correlation, health, lifecycle evidence, redacted logs and bounded metrics | Transcript/credential leakage or authority to bypass feature owners |
| Trusted recovery / activation | Existing `kse-supervisor` boundary | Independent integrity checks, trusted activation/recovery, deployment state and authenticated local control-plane IPC | Product Chat/Memory/Emotion policy, a second user-facing app runtime or unrestricted application DB access |

The exact split between crates and modules is deliberately not multiplied to make the workspace look more modular. Stable domain/lifecycle boundaries justify a crate; cohesive implementation with one owner may remain a module. KRP-010 must inspect the complete Cargo graph and public APIs before any crate split, rename or dependency migration.

### 3.3 Existing crate allocation

The following allocation is approved as the starting ownership map:

- `kira-core`: shared, domain-neutral primitives and contracts. Its current optional SQLite feature is subject to the KRP-010 dependency audit; domain-specific schemas and store policy must never move into the shared kernel.
- `kira-harness-core`: the existing Run-state and path-policy foundation evolves into the sole Runtime authority. Extend it; do not create another Harness/runtime crate or parallel orchestration loop.
- `kira-memory-engine`: retained as the Memory domain owner.
- `kira-emotional-engine`: retained as the Emotion/Relationship domain owner.
- `kira-voice-runtime` and `kira-voice-text`: retained as the Voice/audio and voice-text implementation owners. ASR, TTS and Live bridge/host crates are adapters around the shared Voice owner, not additional device owners.
- `kse-supervisor`: retained as an independently trusted recovery/activation boundary. Its process and authenticated IPC boundary must remain separate from product feature policy.
- One Tauri desktop binary crate under the canonical `ui/` workspace: the only product entry point and the sole composition root. It composes the Runtime and adapters; it does not duplicate their state or policy.

New Chat, Character, Session, Provider, Vision, Settings, Research and Diagnostics code begins in cohesive Rust modules behind stable contracts. A new crate is introduced only where KRP-010 establishes a justified dependency/lifecycle boundary. Python/PyO3 bridge crates currently present in the workspace are transitional compatibility adapters; they are not the final product transport or a license to require Python at runtime.

## 4. Dependency direction and ports/adapters

The dependency rule is **inward toward contracts and domain rules**:

```text
React / TypeScript
       |
       | versioned Tauri commands, events and streams
       v
Tauri transport adapters
       |
       v
ONE Rust composition root
       |
       v
Application Runtime / use cases
       |
       +------> Domain contexts (Chat, Character, Memory, Emotion, Voice,
       |         Vision, Providers, Research, Tools, Settings, Diagnostics)
       |                     |
       |                     v
       |              Domain/Core contracts
       |
       +------> Ports <------ Infrastructure adapters
                              (SQLite, filesystem, secrets, HTTP/provider SDKs,
                               audio devices, capture, Windows APIs, processes)
```

Rules:

1. Domain modules do not import React, Tauri, Qt, UI controllers, provider SDKs, concrete filesystem/network APIs or another domain's private store.
2. Application use cases depend on domain values and narrow ports. Ports express capabilities and typed failure semantics, not implementation details.
3. Infrastructure adapters implement ports and are composed once at the outer boundary. Adapters may depend inward on contracts; domain/application code must not depend outward on concrete adapters.
4. Tauri commands are thin, allowlisted transport adapters. They validate/decode the request envelope, call one use case, translate typed errors and return a bounded response. They contain no business policy or direct SQL.
5. React calls only the typed Tauri client. It cannot reach the database, filesystem, shell, provider SDK, secret vault or native device API directly.
6. Cross-domain behavior uses explicit application contracts/events. No domain imports another domain's internal module or writes its database.
7. The dependency graph must be acyclic. A dependency cycle is corrected at the contract/ownership boundary, not hidden behind a service locator.
8. Compatibility facades are temporary migration tools. Remove each when all callers have moved and its public contract is no longer needed.

### 4.1 Persistence and data ownership

Each domain remains the authority for its own durable data and schema. Chat history, Run/Plan/Step state, Memory, Emotion/Relationship, Settings and Supervisor recovery records must not be collapsed into one generic store. Reuse shared low-level SQLite/backup primitives where appropriate, but keep domain schemas, transactions, retention and migrations inside the owning context or its infrastructure adapter.

There must be one writer per data set. Migrations are versioned, transactional, idempotent, backed up, interruption-safe and reversible. A migration must not start a parallel writer or delete the previous owner before compatibility and rollback evidence exists. RunStore is only for execution lifecycle state; it is not a transcript, Memory, Emotion or Settings store.

### 4.2 Identity and event contracts

Every cross-boundary operation carries explicit, validated identity where relevant: `character_id`, `session_id`, `conversation_id`, `run_id`, `turn_id` and `invocation_id`. The active tab or current UI profile is never inferred as authority. Kira, Ren and Mika state, context, tools, memory, emotion, voice profiles and UI session state remain isolated.

One Runtime event authority publishes versioned, typed events. Queues and stream buffers are bounded; ordering and terminal-event semantics are explicit; subscribers are isolated from one another; long-running operations accept cancellation/deadlines. UI windows subscribe to scoped projections and cannot create another event bus or scheduler.

## 5. One composition root and runtime lifecycle

The Tauri desktop process creates one `KiraRuntime` at startup. The Tauri-managed application state holds shared handles to that runtime; multiple windows and pages call the same owner. No window, page, command handler or feature adapter constructs a second runtime or its own authoritative service graph.

Startup order:

1. Resolve the application data/configuration paths and initialize redacted diagnostics.
2. Construct infrastructure adapters and the shared Runtime once.
3. Open and validate domain-owned stores; run safe, versioned migrations and recover durable state before readiness.
4. Register domain modules and capabilities with explicit dependency order; fail closed if a required owner cannot start.
5. Register the typed Tauri command/event surface and then mark the application ready.
6. Start optional/background work only through the owning module lifecycle, with bounded workers and explicit cancellation handles.

Shutdown order:

1. Stop admitting new commands and new Runs.
2. Cancel or drain active work according to bounded deadlines; preserve checkpoints and do not replay non-idempotent side effects blindly.
3. Stop Voice, Vision/capture, process and other device/resource owners through their explicit lifecycle APIs.
4. Flush each domain's pending durable writes and diagnostics.
5. Stop modules in reverse dependency order, release adapters and close stores.
6. Finish the Tauri process shutdown only after the Runtime reports a terminal shutdown result; failures are observable and do not silently claim a clean shutdown.

There is one production scheduler/Run authority, one capability dispatcher, one authorization/approval policy, one application event authority and one device owner per exclusive device/session. `kse-supervisor` remains a separate trusted control plane and does not become a second product application runtime.

## 6. IPC, security and trust model

### 6.1 Tauri IPC

- Commands and events are explicitly allowlisted and versioned. Request/response/event schemas have stable versions and typed errors.
- Each command is associated with a defined capability and identity scope. Unknown commands, unsupported versions, invalid identifiers and invalid arguments fail closed.
- Progress and event streams are bounded, cancellable and scoped to the originating operation/session. Terminal results are emitted once.
- Commands never expose unrestricted filesystem, process, network, registry or database access to JavaScript.
- Tauri window capabilities follow least privilege. The canonical frontend uses bundled local assets, a restrictive Content Security Policy and no remotely loaded executable scripts.

### 6.2 Authorization and external actions

The Runtime's one capability execution broker is the sole authority for built-in, native, filesystem, process, MCP, plugin and UI-triggered actions. It validates schemas and bounds, checks authorization, enforces approval, records provenance/taint and audit metadata, applies deadlines/cancellation/idempotency and caps output. Frontend visibility is not authorization.

External web, document, clipboard, UI Automation and tool output is untrusted input. Provenance/taint follows data into later model/action decisions; an untrusted result cannot silently authorize a sensitive side effect. Risky or irreversible operations require the defined approval path. Denied/unknown authorization never falls back to permissive execution.

### 6.3 Secrets, data and diagnostics

- A `SecretStore`/credential port is the only application path to credentials. The Windows implementation uses a protected OS-backed store; the concrete backend is selected during implementation review without changing the domain contract.
- The UI receives only masked metadata, secret-presence state or an opaque reference. Raw credentials do not enter React state, events, normal logs, crash reports, screenshots or export files.
- Filesystem and process adapters enforce canonical path/workspace policy, regular-file constraints, bounded reads/writes, process time/output limits and explicit approval for sensitive operations.
- Provider/network adapters enforce endpoint policy, timeouts, response size limits, redirect policy and cancellation. The UI cannot submit arbitrary URLs as privileged fetch instructions.
- Correlation IDs and audit events record operation, owner, outcome and safe metadata; they do not contain transcript text, raw screen/audio content, secrets or unrestricted tool output.
- Trusted Supervisor IPC is authenticated and scoped. Application commands cannot forge trusted recovery evidence or mutate Supervisor-owned deployment state.

The final target is offline-capable for local application behavior. Network access is performed by approved Rust adapters, not by remote executable frontend resources.

## 7. Qt and Python retirement boundary

Qt/PySide6/QWebEngine/QWebChannel/QML is not part of the final production architecture. Python is not a required application runtime, composition root, policy engine, bridge process or durable state owner.

Migration is performed as vertical slices:

1. Identify the exact Qt/Python responsibility, callers, state, data and device/process ownership.
2. Implement the replacement in the correct target owner: Rust for domain/application/device logic, Tauri for native desktop capabilities and React for presentation.
3. Add and execute parity, failure, cancellation, lifecycle, security and data-compatibility tests for that slice.
4. Switch all production callers to the new owner.
5. In the **same task/commit**, delete the replaced Qt/Python implementation, its obsolete wiring, Qt-only tests/adapters and now-unused dependency/imports. A migrated feature never remains as a hidden fallback.
6. Verify zero production references to that slice and confirm unrelated unmigrated slices still work.

Shared Qt host infrastructure may remain only while a named, unmigrated capability still requires it. Record that caller and delete the shared host immediately after the final caller is migrated. KRP-064/067 are not permission to postpone feature-level deletion.

Python may remain only in developer-only tooling excluded from the shipped runtime, or a narrowly approved temporary migration adapter with a named owner, typed contract, data boundary and explicit retirement task. No Python process or virtual environment may be required to install, launch, operate, update or recover the final product. No permanent Python fallback is allowed.

Rollback is to a previously supported Tauri release/package with compatible data migration. It is not a switch back to the old Qt UI or Python service graph.

## 8. Rejected alternatives

| Alternative | Decision | Reason |
|---|---|---|
| Keep Qt/PySide6 as the permanent host or fallback | Rejected | Preserves two UI/lifecycle paths and prevents complete Qt retirement |
| Keep Python as the permanent application backend | Rejected | Leaves policy, state and lifecycle outside the single Rust owner and requires Python in the product runtime |
| Put React on top of QtWebEngine as the final host | Rejected | The existing bridge remains Qt/Python-dependent; Tauri/WebView2 is the selected host |
| Build a microservice/distributed-services architecture | Rejected | Adds deployment, IPC and failure complexity without a demonstrated scaling/operational requirement |
| Add a second Harness/runtime/scheduler/RunStore | Rejected | Splits admission, cancellation, recovery and authorization authority |
| Make a giant shared crate own all domain stores and policies | Rejected | Destroys bounded-context ownership and creates dependency concentration |
| Keep `ui/` packages and `ui-spike/` app as separate product frontends | Rejected | Produces duplicate build, lockfile, design and navigation ownership |
| Let React call databases, shell, filesystem or provider APIs directly | Rejected | Bypasses Runtime authorization, audit, identity scoping and typed contracts |

## 9. Decisions deliberately left to later evidence

The following are not architecture reversals; they are implementation details assigned to the named tracker tasks:

- **KRP-010:** exact Cargo crate graph, module-to-crate placement, public API audit, existing `kira-core` SQLite-feature disposition, bridge removal/migration order and exact dependency edges. Do not invent a crate split before the graph is inspected.
- **KRP-004:** canonical IPC schema syntax/generation, exact command/event names, wire encoding, version negotiation and compatibility fixtures.
- **KRP-005 and phase gates:** executable pre-migration baseline and regression counts.
- **KRP-030–035:** concrete Tauri plugin/native API choices, window/tray/permission implementation and signed package/update integration.
- **KRP-040–053:** consolidated frontend package graph, route migration, product-page behavior, visual/accessibility and rendering budgets.
- **KRP-060–069:** exact production Qt/Python deletion manifest and cutover proof.
- **KRP-080–085:** real data migration drills, security/fault suites, clean installation, supported Windows/WebView2/device/performance acceptance.

A later implementation task may refine a physical module/crate boundary when source evidence justifies it. It may not silently change the decisions in this ADR: one Rust application runtime, one React UI, one Tauri host, explicit ports, one authority per state/side effect, least-privilege IPC, per-slice legacy deletion and no required Python runtime.

## 10. Consequences and implementation constraints

Positive consequences:

- There is one source of truth for application state, authorization, orchestration and lifecycle.
- Domains can be tested independently and infrastructure can be replaced without moving business policy.
- UI and desktop host remain thin; character/session identity is explicit end to end.
- Existing Memory, Emotion, Voice and Supervisor implementations are reused rather than rewritten without evidence.
- Migration can proceed incrementally while preventing completed features from retaining legacy fallbacks.

Costs and constraints:

- The Runtime and Tauri IPC contracts must be designed and tested before broad UI/domain cutover.
- Current Python/Qt services must be mapped and migrated; the existing Tauri scaffold is not sufficient.
- Data ownership and migration compatibility require dedicated tests and backup/rollback procedures.
- Windows device, WebView2, tray, capture and shutdown behavior cannot be accepted by source inspection alone.
- The exact Cargo graph remains an evidence-driven KRP-010 deliverable, not an assumption embedded in this ADR.

## 11. Verification boundary for KRP-003

Source inspection was performed against `new-main` on 2026-12-08, including the current architecture document, active tracker, application bootstrap, feature registry, module lifecycle manager, dependency container, current Rust workspace manifests, existing domain crates, Tauri scaffold and UI inventory.

This is a documentation/architecture decision task. No application code, dependency manifest, runtime configuration or user data was changed by this ADR. No Rust/Python/frontend test, build, GitHub Actions workflow, Windows GUI test, WebView2 measurement, device test or runtime acceptance was run. Those checks remain assigned to the implementation and acceptance tasks above.

KRP-003 is complete when this record and the target architecture agree on all ownership and dependency decisions. Source-level consistency can be checked now; executable proof belongs to the later tracker gates.


---

# Source: `docs/PLATFORM_FEATURE_UI_INVENTORY_2026-12-08.md`

# Kira Platform Rebuild — End-to-End Feature and UI Inventory

**Snapshot date:** 2026-12-08  
**Branch:** `new-main`  
**Source baseline:** `853bc5cfa11698a07ddb1e4d370f685bdf1fe2e2` (application/source snapshot inspected before the KRP-001 claim-only commit)  
**Purpose:** Reconcile the legacy PySide6 product UI, the React/WebShell implementation, existing shared UI packages, current page registries, native dialogs/window surfaces, and the target Rust/Tauri/React ownership model.  
**Evidence class:** Source-derived inventory. No application was launched, no browser/Qt/Tauri render was inspected, and no Windows/hardware acceptance was run. Anything requiring runtime observation is explicitly marked unknown.

## 1. Executive findings

1. **The current production desktop shell is still Qt/PySide6.** The product MainWindow and its feature-controller composition live under `kira/ui/`. The React/WebShell is an opt-in UI path hosted by Qt WebEngine and receives Core operations through the Python QWebChannel bridge. The default/fallback path is still the legacy Qt UI.
2. **There are two related but not yet consolidated React areas.** `ui/` contains shared React/TypeScript packages (tokens, glass, icons, i18n and Settings) plus a visual catalogue. `ui-spike/` contains the actual Vite application shell, page registry, Chat, Voice, Memories, Gallery and Preview route components. KRP-040 must consolidate these into one canonical workspace; the present tree is not yet one production frontend.
3. **The Tauri folder is a scaffold, not the desktop host.** The inspected `ui-spike/src-tauri/src/main.rs` only starts a default Tauri Builder. It does not construct the Kira Rust application runtime, register typed commands/events, or replace the Qt host.
4. **Route presence is not feature completion.** The React `PAGE_REGISTRY` marks its six route entries as `available`, but Gallery is a static character-art view, Memories is a basic Kira-scoped note list, Home resolves to the same Chat workspace, and several other workflows are absent from dedicated routes. The Python `PageRegistry` also labels every default entry `preview=False`; neither registry is a completion certificate.
5. **Current overall UI status is mixed/partial.** Many workflows already operate through existing Python application services and some Rust subsystems, but production ownership, IPC, lifecycle, host integration and page parity remain transitional. All features must be migrated by vertical slice and their exact Qt implementation removed in the same migration task after parity tests pass.

The older [source-derived Qt UI inventory](UI_INVENTORY.md) remains useful for detailed legacy widget/controller behavior and observed settings keys. This document adds the React/WebShell reconciliation and explicit migration ownership/status map; it does not claim that visual or target-Windows behavior has been verified.

## 2. Status vocabulary

- **IMPLEMENTED (legacy):** The inspected Qt/Python implementation contains the user workflow, but it is still attached to the legacy host and is not accepted as the final architecture.
- **PARTIAL:** A meaningful implementation exists, but material workflows, cross-character scope, host integration, failure/lifecycle coverage or target parity are incomplete.
- **PREVIEW:** The route/control is present but is primarily presentational or has only a narrow subset of the promised feature.
- **MISSING:** No complete user-facing implementation was found in the inspected source snapshot.
- **DEFERRED:** The capability is intentionally postponed until its owning migration phase; it is not to be presented as complete.

A React route can be technically routable and still be PREVIEW or PARTIAL. Status applies to the whole user capability, not merely the existence of a component.

## 3. Product pages and major feature surfaces

| Feature / surface | Current Qt/Python implementation and owner | Current React/WebShell implementation | Status and evidence gap | Final owner |
|---|---|---|---|---|
| Chat / conversations | Main chat surface assembled by `VoiceSettingsController`; session/history/message lifecycle in `SessionController` and `ChatController`; calls Chat and Session application services | `ChatWorkspace` uses the real QWebChannel bridge for conversations, history, streaming, cancellation, attachments, message actions and scoped operations | **PARTIAL.** Substantial functionality exists in both paths, but WebShell is still Qt-hosted and uses transitional Python IPC; complete behavioral parity and Rust ownership are not proven | React presentation; Rust Chat/Session application and domain services; Tauri typed IPC/native file capabilities |
| Home / Dashboard | Home and Chat currently point to the existing chat tab; the three-column dashboard skin is applied around that surface | `home` and `chat` are separate registry IDs, but the app renders the same Chat workspace rather than an independent Home dashboard | **PARTIAL.** No distinct, fully functional Home route/dashboard contract was found | React Home page and shell; Rust-backed character/status/dashboard use cases; Tauri only for native shell actions |
| Characters / profiles | `CharacterSettingsController` and `CharacterService` support profile CRUD, theme, traits/personality, notes/resources, initiative and per-character voice configuration | Settings domain panels expose character list/select/create/update/delete and active-character switching through the bridge | **PARTIAL.** Dedicated character-management page/surfaces and complete Kira/Ren/Mika end-to-end isolation are not proven in WebShell; Memories currently hardcodes Kira | React character/profile pages; Rust Character/Profile and identity scope; Tauri file/art selection |
| Appearance / theme | Qt Appearance page applies background, brightness, glow, transparency and Acrylic/Mica/off through the appearance runtime and window adapter | Shared tokens/glass packages plus Settings Appearance group; WebShell exposes UI language/text scale; native DWM effects remain host work | **PARTIAL.** Shared design foundation exists, but actual Windows material effects, per-character parity and final WebView rendering are unverified | React design system/presentation; Rust validated settings/theme state; Tauri native window effects |
| General Preferences / localization | Qt Preferences page includes language, web-search depth/fallback, design-guidance, history and memory actions, About/version | WebShell exposes Persian/English and text scale; Settings package defines broader groups, but the active Settings page hides some groups | **PARTIAL.** The active Settings composition does not expose every declared settings group and command | React preferences/localization UX; Rust settings validation/persistence; Tauri OS integration only where needed |
| Provider / model / route settings | `ProviderSettingsController` handles providers, credentials, model catalogue/import, Ollama, route/failover, benchmarks and network policy | Settings domain panels cover provider/route workflows through QWebChannel; credentials use dedicated secret-write calls | **PARTIAL.** UI is bridged to Python/Core, and full secret, provider lifecycle, offline and failure parity is not proven through Tauri IPC | React settings forms; Rust provider/routing/policy services; Tauri secure OS/vault integration |
| Voice / audio settings | `VoiceSettingsController` plus `RuntimeController`, `VoiceApplicationService` and ASR management own Voice page, devices, models, tests and live listening | Core-backed Voice page exposes route, devices/hot-plug, mic test/levels, ASR catalogue/install/cancel, WAV transcription, TTS test, Gemini Live settings, backend diagnostics | **PARTIAL.** Broad UI exists, but the bridge remains QWebChannel and the device/lifecycle owner is not yet exclusively Rust/Tauri | React Voice UI; Rust Voice runtime and device/session authority; Tauri native audio/device notifications |
| Voice Call (dedicated call experience) | Legacy inventory marks Voice Call navigation as a coming-soon placeholder; chat Call action mirrors the live toggle when available | Voice page can start/stop a voice conversation, but no independent, complete Voice Call product surface was found | **MISSING / DEFERRED.** Do not equate Voice settings or a start/stop control with a finished call surface | React call experience; Rust call/session/Voice orchestration; Tauri audio lifecycle |
| Eye / Vision | `AttachmentsVisionController` and `EyeVisionPage` cover attachment and capture workflows, monitor/profile/budget, visual session, OCR and privacy checks | Settings Eye/Vision domain controls, vision commands, monitor/budget controls and explicit privacy-gated capture are exposed through the bridge | **PARTIAL.** Capture authority and foreground/privacy behavior still depend on transitional host/services; real device/permission parity is unverified | React controls; Rust vision policy/session/frame authority; Tauri capture/monitor/permission adapters |
| Game Mode / Game Audio | Game Mode application service plus Qt controllers handle game profiles, desktop context, audio listener, commentary and highlights | WebShell exposes Game Audio state/error events and bounded status, Eye/Game settings and safe feedback; raw transcripts are intentionally not mirrored | **PARTIAL.** Full audio/capture ownership and all Game Mode workflows are not migrated to the target architecture | React Game Mode UI; Rust policy, game context and bounded event processing; Tauri capture/audio/native integration |
| News / Journal / AIWU | `NewsFeedService` and `NewsFeedPanel` render region-aware feeds inside the chat/dashboard shell | WebShell has a Journal/News sheet with refresh and manual region confirmation; region is Core-backed | **PARTIAL.** It is a sheet/surface rather than a complete standalone route; content, pagination and character boundaries need parity evidence | React feed/article/journal pages; Rust news/research application services; Tauri notifications if required |
| Memories | Qt Memory dialog and existing Rust Memory subsystem; legacy dialog is a separate surface from the main page registry | `MemoriesPage` calls `memory.list`, `memory.add_note` and `memory.delete_item`; those calls hardcode `character_id: "kira"` | **PARTIAL.** Basic note operations exist, but this page is not character-selectable and is insufficient proof of complete Memory search/learning/forget/recovery workflows | React Memory pages; Rust `memory_engine` and application services; no direct UI persistence |
| Gallery | Character profile/art selection exists in Qt settings; no complete standalone gallery workflow identified | `GalleryPage` renders three character avatar images and a local expand/collapse selection; no gallery service or asset-management contract is called | **PREVIEW.** Static character-art display only; no real collection, import, persistence or gallery actions | React Gallery UI; Rust metadata/index/persistence; Tauri file selection and safe asset access |
| Skills | General/Skills Qt page uses the shared-skills service for list/install/enable/disable/uninstall | Settings package has Skills domain panel and bridge operations for list/enable/uninstall; shared skill behavior is Core-backed | **PARTIAL.** Install/import and shared capability behavior need complete parity, permissions and Kira/Ren/Mika scope tests | React Skills management; Rust shared skill registry/installer/authorization; Tauri file picker |
| MCP / integrations | Provider/AI settings exposes MCP registry integration through existing services | Settings domain panel provides MCP listing/configuration surfaces via Core bridge | **PARTIAL.** Full lifecycle, authorization, secret handling and typed native/Core contracts are not accepted yet | React integration UI; Rust registry/authorization/dispatch; Tauri secure storage as adapter |
| Kode / coding tools / projects | Existing coding-agent service and Qt project/approval dialogs own selection and approvals; execution is not a UI-only concern | WebShell mirrors bounded Kode progress/output and a Kira-scoped stop command; generated markup is converted to text | **PARTIAL.** Project selection and approval dialogs remain native Qt; full execution broker and authorization migration is outstanding | React project/task/output UI; Rust Kode/execution broker and approval policy; Tauri process/workspace native adapter |
| Logs / diagnostics / Supervisor | Optional Qt Logs page plus existing diagnostic/log-capture and Supervisor paths | Settings/diagnostics and searchable redacted console snapshot/clear commands are present in WebShell | **PARTIAL.** Optionality, redaction, audit, failure behavior and all diagnostic ownership need consolidation | React diagnostics UI; Rust tracing/diagnostics and Supervisor contracts; Tauri process/OS health adapter |
| Help / About | Qt Help and About/version rows exist under General/Preferences | Settings workspace includes a Help group | **PARTIAL.** Content and update/version actions have not been verified as a complete migrated workflow | React Help/About pages; Rust version/update metadata; Tauri updater/OS integration |
| Notifications / clipboard / shortcuts / drag-and-drop | Qt window boundary and controllers install shortcuts, drag/drop, clipboard, notifications and window actions | WebShell exposes explicit host actions for notifications, clipboard and tray/window toggles; Chat handles attachment payloads | **PARTIAL.** Current host calls cross the Qt bridge and must be replaced with allowlisted Tauri capabilities | React intent/presentation; Tauri OS commands; Rust authorization and validation where side effects are sensitive |
| Companion / overlay / multi-window | Qt companion window/bubble, always-on-top, edge/focus/positioning, tray and animation services are current owners | WebShell exposes companion toggle/control actions but does not replace the native companion/overlay implementation | **PARTIAL (legacy implemented).** Native behavior remains Qt-owned; no production Tauri multi-window implementation found | React companion surfaces; Tauri windows/tray/positioning; Rust lifecycle, character scope and policy |
| Window frame / system tray / native effects | Custom Qt frame, minimize/close-to-tray, DWM Mica/Acrylic, window flags, resize and shutdown paths | Browser shell runs inside Qt WebEngine; it intentionally delegates native titlebar/tray/DWM behavior to host | **IMPLEMENTED (legacy) / MISSING (target host).** WebShell host actions do not constitute a Tauri desktop host | Tauri native window/OS capabilities; Rust lifecycle; React frameless titlebar and accessible controls |
| Dialogs / pickers | Existing Qt memory/model-picker dialogs plus Kode project/approval and native file/dialog workflows | Shared glass package supplies reusable Dialog/Sheet primitives; Settings has custom domain dialogs; host file/approval dialogs remain Qt | **PARTIAL.** A reusable visual primitive is not equivalent to migrating each workflow and its cancellation/error lifecycle | React in-app dialogs; Tauri native file/OS dialogs; Rust approval and validation |
| Search / research / image search | ChatController, ChatSearchApplicationService and WebSearchService handle search intents; preferences control web/image search | Chat command parser and Core-backed preferences retain `/web` and `/img` flows | **PARTIAL.** Search/source provenance, freshness, cancellation, fallback and policy ownership have not moved to Rust | React result/source presentation; Rust research/search policy and orchestration; network clients as adapters |

## 4. Registry and workspace reconciliation

### React route registry

Source: `ui-spike/src/navigation/pageRegistry.js` and `ui-spike/src/App.jsx`.

| Registry ID | Declared label/status | Actual current behavior | Inventory status |
|---|---|---|---|
| `chat` | `available` | Core-backed ChatWorkspace via QWebChannel | PARTIAL |
| `home` | `available` | Resolves to the same Chat workspace; not a separate Home dashboard | PARTIAL |
| `memories` | `available` | Basic list/add/delete note page, currently hardcoded to Kira | PARTIAL |
| `gallery` | `available` | Static Kira/Ren/Mika avatar cards | PREVIEW |
| `voice` | `available` | Core-backed Voice controls through QWebChannel | PARTIAL |
| `settings` | `available` | Core-backed SettingsWorkspace through QWebChannel; visible-group filter limits actual pages | PARTIAL |

The string `available` means only that the route is registered/renderable. It must not be used as a feature-completion signal. The generic `PreviewPage` is the fallback for an unresolved page and explicitly states that no functionality is simulated.

### Legacy Python page registry and tabs

Source: `kira/ui/page_registry.py`, `kira/ui/main_window_composition.py` and `docs/UI_INVENTORY.md`.

The Python `PageRegistry.DEFAULT_PAGES` lists chat, memories, home, gallery, voice and settings with `preview=False`. This is metadata/lifecycle state, not evidence that each page has a corresponding implemented screen. The actual Qt tab surfaces found in the source inventory are:

- Chat (including dashboard/Journal centre-surface switching).
- Characters.
- Appearance.
- General, containing Preferences, Skills and Help.
- AI/provider/model/route settings.
- Voice.
- Eye/Vision.
- Logs, only when the console-log capture service is injected.

The legacy inventory identifies Memories, Gallery and Voice Call as coming-soon navigation placeholders in the older dashboard, even though Memory is also available through a separate dialog and the WebShell now has a narrow Memories page. The discrepancy is resolved by treating each distinct workflow separately rather than inferring completion from a registry entry.

### React workspace split

- `ui/` holds shared packages: `@kira/tokens`, `@kira/glass`, `@kira/icons`, `@kira/i18n`, `@kira/settings`, and the local visual catalogue.
- `ui-spike/` holds the actual Vite app shell, route registry, Chat, Voice, Memories, Gallery, Preview, CSS, QWebChannel adapters and Tauri scaffold.
- `ui/packages/settings` declares groups for appearance, assistant, characters, connections, eye, news, preferences, skills and voice. The active WebShell `SettingsPage` filters visible groups to appearance, characters, connections, eye, skills and help, and separately renders language/text scale. Therefore assistant, news, preferences and voice settings are not all surfaced through that one SettingsWorkspace even though group/domain code exists; Voice is provided through a separate route.
- The package boundary is therefore **shared UI foundations plus a separate application**, not yet one canonical frontend workspace. This is the explicit purpose of KRP-040.
- `ui-spike/src-tauri` is not wired to the product runtime: the inspected entry point is only a default Tauri Builder and the scaffold has no typed Kira command/event composition. KRP-030/031 remain required.

## 5. Cross-cutting legacy surfaces and user actions

| Surface / action | Current evidence and owner | Status | Target ownership |
|---|---|---|---|
| Conversation sidebar actions (new, switch, rename, pin, share/export, archive, trash/delete) | SessionController and ChatApplicationService; QWebChannel ChatWorkspace commands and scoped bridge calls | PARTIAL | React rendering; Rust conversation application/domain contracts |
| Message actions (copy, edit, regenerate, speak) | ChatController/SessionController and Voice service; WebShell supports attachment-aware edit/regenerate and read-aloud | PARTIAL | React interaction; Rust Chat/Voice operations; Tauri clipboard |
| File/image attach, paste, drop and capture | Qt attachment adapters and vision controller; WebShell caps attachment count/size and uses Core attachment management | PARTIAL | React composer; Rust validation/authorization; Tauri file picker/clipboard/capture |
| Character switch and per-character state | CharacterService, SessionApplicationService, MoodService and profile settings; web has character commands but some page flows hardcode Kira | PARTIAL | Rust is identity authority; React holds presentation-only selection |
| Save/apply/restart/close-to-tray | LifecycleController and RuntimeSettingsApplicationService | IMPLEMENTED (legacy) | Rust application lifecycle plus Tauri OS/window adapter |
| Microphone/speaker lifecycle, model download and cancellation | VoiceApplicationService, ASR manager, workers; Rust voice crates exist but are not the sole production owner | PARTIAL | Rust exclusive device/voice owner; Tauri device integration; React status and controls |
| Screen capture, monitor selection and foreground privacy | AttachmentsVisionController, Vision/DesktopContext/GameMode services; WebShell explicit capture permissions | PARTIAL | Rust permission/freshness/frame authority; Tauri capture adapter; React consent/status |
| Tray/companion/overlay/window movement | Qt native frame, companion/window controller and platform effects | IMPLEMENTED (legacy) | Tauri windows, tray, positioning and notifications; Rust policy/lifecycle |
| Kode project selection and approval | Legacy Qt dialogs and coding-agent application service | PARTIAL | Rust authorization/approval/execution broker; React project UI; Tauri process/workspace integration |
| Runtime logs and diagnostic export | Optional console-log capture; WebShell redacted console snapshot and clear-visible action | PARTIAL | Rust diagnostics/audit; React diagnostics; Tauri process metadata |
| UI language, mixed-direction text and accessibility | Existing fa/en UI support in Qt and React i18n; actual host rendering has no target proof | PARTIAL | React i18n/accessibility; Rust stores validated preferences; Tauri provides scale/DPI integration |

## 6. Current ownership graph versus target ownership

### Current implementation ownership (observed)

- **Qt/Python presentation and host:** `kira/ui/main_window.py`, `main_window_composition.py`, feature controllers, page modules, dialog modules, custom frame, companion/window, shortcuts, Qt workers and QWebEngine host.
- **Python application services:** Chat, Session, Character, Provider, Settings, Voice, Vision, Desktop Context, Game Mode, News, Skills, Kode and lifecycle workflows are still connected through the Python application/service graph.
- **Transitional Web transport:** `kira/ui_bridge`, `window.kiraBridge`, QWebChannel and the `kira-qt-bridge-ready` event connect the React WebShell to Python/Core services.
- **React presentation:** `ui-spike/src` owns the WebShell application/routes; `ui/packages` owns shared presentation/settings primitives. No domain policy or direct database ownership should be added here.
- **Existing Rust subsystems:** `rust/kira-core`, `rust/kira_harness_core`, `rust/memory_engine`, `rust/emotional_engine`, `rust/kira_voice_runtime` and `rust/kse-supervisor` already contain reusable primitives or domain/runtime capabilities. Their presence does not mean they are yet the single production application composition root.

### Required target ownership

| Responsibility | Sole target owner | Must not own it |
|---|---|---|
| Domain invariants, application use cases, persistence decisions, character/session identity, provider policy, authorization, Harness Run lifecycle, Voice/Vision/Game/Memory/Emotion/Kode orchestration | Rust Core/application/domain crates | React components, Tauri command handlers, Python app services |
| Window, tray, notifications, clipboard, shortcuts, file dialogs, OS audio/capture/window APIs, multi-window and WebView2 hosting | Tauri 2 native adapters with narrowly scoped Rust platform services | React domain code, legacy Qt, Python UI host |
| Routes, pages, forms, chat rendering, accessible interactions, RTL/LTR, design system, toasts and visual state | One React/TypeScript application | Qt widgets, Rust domain code, direct DB/secret access |
| Cross-boundary commands, events and streams | Versioned typed Rust ↔ Tauri ↔ TypeScript contracts | QWebChannel compatibility bridge or untyped arbitrary command dispatch |
| External network/model/search/MCP integrations | Explicit Rust-owned application ports with isolated provider/client adapters | React components or a second hidden Python policy engine |

Character identity and session scope are Rust-owned data contracts. React may present the active selection but may not infer authority from a global tab or silently hardcode a character. Skills remain shared installable capabilities with explicit per-character authorization/association; Kira, Ren and Mika must use the same capability catalogue without leaking profile/session state.

## 7. Inventory of relevant source locations

**Legacy application shell and pages**
- `kira/ui/main_window.py`, `kira/ui/main_window_composition.py`
- `kira/ui/page_registry.py`, `kira/ui/pages/`
- `kira/ui/main_window_chat.py`, `main_window_session.py`, `main_window_voice_settings.py`, `main_window_provider_settings.py`, `main_window_attachments_vision.py`, `main_window_runtime.py`
- `kira/ui/dialogs/memory.py`, `kira/ui/dialogs/model_picker.py`
- `kira/ui/companion_session.py`, `kira/ui/custom_window_frame.py`, `kira/ui/window_feature_controller.py`
- `docs/UI_INVENTORY.md`, `docs/UI_VISUAL_SPEC.md`

**React application and shared packages**
- `ui-spike/src/App.jsx`, `navigation/pageRegistry.js`, `chat/ChatWorkspace.jsx`
- `ui-spike/src/pages/{Settings,Voice,Memories,Gallery,Preview}Page.jsx`
- `ui-spike/src/bridge/{call.js,contracts.ts}`
- `ui/packages/{tokens,glass,icons,i18n,settings}/`
- `ui/catalogue/`

**Host and backend boundaries**
- `ui-spike/src-tauri/Cargo.toml`, `ui-spike/src-tauri/src/main.rs`
- `kira/ui_bridge/` (transitional QWebChannel bridge)
- `rust/Cargo.toml` and the existing Rust crates listed in Section 6

## 8. Known unknowns and non-claims

- No actual Qt, WebView2, Tauri or browser runtime was launched for this inventory.
- No target-Windows screenshot, DPI, GPU, input-latency, native window-effect, audio device, monitor/capture permission, tray, overlay or long-session check was run.
- A source-declared route, setting, command or page component does not prove its backend command succeeds in a packaged product.
- Static image paths in Gallery do not establish an asset-management workflow.
- Presence of Rust crates does not prove those crates are wired into the production composition root.
- Current UI visual details and known source-level discrepancies should be cross-checked against [UI Visual Specification](UI_VISUAL_SPEC.md) and [UI Inventory](UI_INVENTORY.md). No visual approval is implied.

## 9. KRP-001 completion boundary and next tasks

KRP-001 is complete as a **source-backed inventory and ownership map** when this document is reviewed alongside the detailed legacy [UI Inventory](UI_INVENTORY.md), the current React sources listed above and the platform target architecture. Runtime screenshots, behavior parity, security tests and target-Windows acceptance remain independent gates and must not be claimed by an inventory task.

Recommended next sequence:
1. KRP-000 — capture the immutable source/test baseline, including owner-only local/Windows test limits.
2. KRP-002 — trace runtime dependencies, lifecycle, state/device owners and Python/Qt/Rust call graphs.
3. KRP-010 — audit every Rust Cargo manifest, public API and crate dependency edge before adding Kernel or composition-root code.
4. KRP-040 and KRP-030 remain the frontend workspace and Tauri-host milestones; neither should be mistaken for already completed by the existing spike.
