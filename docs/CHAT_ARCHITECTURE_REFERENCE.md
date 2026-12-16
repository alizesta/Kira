# Consolidated Chat Architecture and Contracts

> Consolidated reference for chat application services, persistence, events, lifecycle, commands, attachments, retrieval, organization and transfer. Each source section is preserved to avoid losing contract details.


---

# Source: `docs/CHAT_APPLICATION_SERVICE.md`

# Chat Application Service (TASK 006)

## Purpose and ownership

`kira/chat/application_service.py` is the application orchestration boundary for character chat sessions. It is Qt-free and composes existing feature contracts; it does not reimplement their internal behavior.

| Component | Owns |
|---|---|
| `ChatApplicationService` | Request identity, session-scoped lifecycle, orchestration order, cancellation, terminal cleanup, application events |
| `ChatCoordinator` | Per-session bounded FIFO admission and provider dispatch adapter |
| `ContextBuilder` | Prompt composition and immutable message/context snapshots |
| `ResponseHandler` | Provider event normalization, ordered chunk aggregation, exactly-once attempt terminal state |
| `ChatPersistence` / `ChatHistoryService` | Durable message/history writes, conversation identity and recovery |
| `ChatSearchService` | Message matching, filters, ranking, pagination and source references over the injected persistence reader |
| MainWindow adapter | UI rendering, voice/avatar effects, character/tool/search policy and construction of context input |

The service receives persistence, system-prompt composition, provider worker construction, dispatch/event callbacks, scheduling and cancellation through constructor injection. Bootstrap creates the production factory in `kira/app/chat_composition.py` and injects it into MainWindow; the window binds its UI adapter callbacks only after construction. Direct MainWindow construction retains a compatibility fallback. It owns one coordinator per session and one response lifecycle per provider attempt.

## Public API

- `get_or_create_conversation(session_id)` resolves the durable conversation bound to a character session.
- `submit_message(session_id, text, attachments, voice, conversation_id=...)` creates a request ID and submits an immutable request to the owning session queue, preserving conversation identity.
- `start_provider_request(request_id, context, provider_callbacks=..., **provider_request)` delegates prompt composition to ContextBuilder and provider worker creation to the session coordinator.
- `handle_provider_event(event)` routes request/session-scoped provider events through ResponseHandler. A successful provider attempt emits `PROVIDER_FINAL`; the application may retry an empty answer before completing the logical request.
- `complete_request(request_id, content, ...)` persists the final assistant message before emitting the completed lifecycle event.
- `complete_local_request(request_id)` closes a local/agent handoff that does not use the provider stream.
- `cancel_request(request_id)` forwards user cancellation to the provider adapter and closes the request exactly once, persisting partial output as `cancelled`.
- `get_request_status(request_id)` returns `pending`, `running`, `completed`, `failed` or `cancelled`.
- `dispatch_next(session_id, busy=False)` schedules the next FIFO item for only that session.
- `close_session(session_id)` cancels that session's pending/active requests and releases its coordinator.
- `dispose()` closes every session and rejects future submissions; active partial output is persisted once as `interrupted` during application shutdown.
- `persist_message`, `recent_messages`, `conversation_context` and `message_count` accept the session's `conversation_id`; `clear_history`, `restore_history` and `import_history` remain application-facing history operations. The UI does not call the persistence adapter directly.

All public request/event contracts retain both `request_id` and `session_id`; the immutable `ChatRequest` passed through Coordinator carries both identifiers as well, so FIFO dispatch does not depend on `id(object)` or a side mapping. Requests additionally retain the durable `conversation_id`. Provider attempts use internal attempt IDs so a permitted plain-prompt retry can reuse the logical application request without violating ResponseHandler's duplicate-terminal protection.

## Request flow

```mermaid
flowchart TD
    UI[MainWindow / UI intent] --> S[ChatApplicationService.submit_message]
    S --> C[Session ChatCoordinator]
    C --> P[MainWindow application policy adapter]
    P --> H[ChatApplicationService.start_provider_request]
    H --> B[ContextBuilder]
    B --> D[ChatProviderDispatcher]
    D --> W[Provider worker]
    W --> R[ResponseHandler]
    R --> S2[ChatApplicationService event]
    S2 --> UI2[MainWindow render / voice / avatar]
    UI2 --> F[complete_request]
    F --> DB[ChatPersistence]
    DB --> T[Terminal request status]
```

Provider chunk and terminal callbacks are pinned to the immutable attempt/session identity captured at worker creation. MainWindow supplies a Qt signal dispatcher from the session relay, so worker-thread callbacks are marshalled to the GUI thread before ResponseHandler or UI observers run. The application service itself remains Qt-free. The service rejects mismatched, late and duplicate terminal events. The completed response is persisted before the completed event is published. Failed/interrupted/cancelled partial content is persisted with its corresponding status; a persistence failure is exposed in the application event and the service outcome rather than being silently treated as a durable write. Application shutdown uses the service-owned cancellation/persistence path and records partial output as `interrupted`; explicit user cancellation remains `cancelled`. MainWindow does not write the same partial stream a second time.

## Session isolation and concurrency

- A coordinator and active logical request slot are maintained per session.
- Each character session is bound to one stable persisted conversation ID; submit, history reads, context assembly and message writes carry that ID.
- A queued request cannot overtake earlier queued work.
- One session can complete while another session remains active.
- Changing the visible tab does not alter the request's captured session ID.
- Closing a session cancels only its own requests and clears only its own queue.
- Terminal state transitions are guarded so duplicate provider callbacks cannot persist or publish twice.
- Request history is bounded; active requests are not pruned.

## MainWindow responsibilities still present

This is an incremental extraction, not the removal of the legacy window. MainWindow remains the UI/application-policy adapter for:
- input validation that depends on the current UI, attachment tiles and voice capture;
- Coding Agent interception and confirmation commands;
- game/Vision attachment policy;
- web/image search policy and search-worker lifecycle;
- Memory, Mood, Character profile, Brain and Tool Agent enrichment;
- creation of the data snapshot passed to ContextBuilder;
- UI stream painting, speech, avatar/body reactions, status badges and local command presentation.

MainWindow no longer imports or invokes ChatCoordinator, ContextBuilder, ResponseHandler or the persistence service directly. It calls ChatApplicationService for submission, provider start, message persistence, history access, cancellation and queue draining. Tool Agent execution and web-search workers remain separate application capabilities; they are not hidden inside ChatApplicationService.

## Search boundary

Chat-history search is implemented by `ChatSearchService` in `kira/chat/search.py`, not by this orchestration service or MainWindow. Consumers inject the `ChatPersistence` facade as its repository reader; the search service owns matching and result shaping while persistence retains durable reads. See [CHAT_ARCHITECTURE_REFERENCE.md](CHAT_ARCHITECTURE_REFERENCE.md) for the request/result contract and usage.

## EventBus policy

The request/response path uses direct service methods and the injected event callback. EventBus is not used as a universal call router. Broadcast notifications may continue to use EventBus independently.

## Validation

The focused suite is `python -m unittest tests.test_chat_application_service tests.test_chat_application_wiring tests.test_chat_coordinator tests.test_chat_context_builder tests.test_chat_response_handler tests.test_chat_persistence_contract -v`. The tests are pure Python and do not require QApplication, Qt, Windows or GUI interaction. The same modules are included in the portable regression workflow. Broader history and character-session regressions should also be run where the environment permits.


---

# Source: `docs/CHAT_ATTACHMENTS.md`

# Chat Attachments & Content Processing

## Ownership and boundaries

`kira.chat.attachments` is the framework-independent attachment boundary. It owns managed temporary copies, validation, session scoping, metadata, content extraction and cleanup. It has no PySide6, Widget, MainWindow, Provider, Prompt, or Persistence dependency.

`kira/chat/attachment_content.py` owns the pure, bounded parsers for the supported formats (text, PDF, DOCX and ZIP) and image payload conversion. It has no Qt or legacy-module dependency. `kira.attachments` is now a compatibility facade that re-exports this parser API; it is not a second parser implementation. `kira.chat.attachments` composes that parser with session-scoped managed storage and also exposes the compatibility functions used by the existing asynchronous UI worker.

## Public contract

- `Attachment`: immutable record containing `attachment_id`, optional `message_id`, `session_id`, `filename`, `mime_type`, `size`, `source`, managed `path`, `metadata`, and `status`.
- `AttachmentManager.add_attachment(source, filename, session_id, message_id=None, metadata=None)`: copies a file or bytes into a unique session-owned path.
- `validate_attachment(filename, data)`: checks extension allowlist, size, and file signatures / content.
- `get_attachment(id, session_id)` and `list_attachments(session_id, message_id=None)`: scoped lookup. The session identifier is required for every direct lookup.
- `prepare_content(ids, session_id, text="", search=False)`: extracts supported content and returns structured `text`, `files`, and `images` data plus UI/history `display` and `stored` fields, bounded `errors`, and `prepared_count`. It does not build provider prompt text.
- `remove_attachment(id, session_id)` and `cleanup(session_id=None)`: remove only files under the manager's resolved storage root and owning session directory.
- `close()`: idempotent cleanup; an internally-created temporary root is removed.

## Supported formats and limits

This task preserves the existing parser's supported formats; it does not introduce new media formats.

- Images: PNG, JPEG, WEBP, GIF and BMP. Default input limit: 15 MiB.
- Documents/archives: PDF, DOCX and ZIP. Default input limit: 50 MiB.
- Text/source files: the existing allowlist of plain-text, configuration, data and source-code extensions. Default input limit: 50 MiB.
- ZIP extraction remains bounded by explicit archive-entry, per-member and expanded-size limits. Archives are inspected in place and are not extracted to arbitrary paths.
- Audio/video are not newly enabled: the current chat attachment parser does not decode or forward them.

The manager checks both the extension allowlist and file signatures. MIME metadata is derived from the validated content rather than trusted from the caller. Text is rejected when its content is binary or inconsistent with the text contract.

## Lifecycle and isolation

Files are copied into a private manager root and then into a directory derived from a one-way hash of the session identifier. Stored filenames use generated attachment IDs; user-provided names are metadata only. Identical content can be reused within the same session/message scope. Removal verifies both the session directory and manager root before unlinking. A lookup, preparation or removal request for another session is rejected.

A manager created without an explicit root owns a private temporary directory and removes it on `close()`. A manager given a root cleans managed files but leaves ownership of that root to its caller. Callers should close the manager when the owning chat application/service shuts down.

## Integration responsibilities

- UI: choose local files, display progress and status, and pass selected content through the chat attachment boundary.
- Chat Application Service: owns/injects the manager, stores the existing UI payloads under the active request ID (used as the request-scoped message key), exposes add/prepare/remove/cleanup methods, and removes temporary copies when the request completes, is cancelled, or its session closes.
- Context Builder: receives structured `text` / `files` / `images` data and composes the provider-facing user message. This is the only layer that combines extracted file text and image markers with the message prompt.
- Provider: receive already-prepared image/text content; it does not manage local files.
- Persistence: continue owning durable message/history records. The temporary manager is not a second history database.

The parser compatibility API is retained so current image paste, screen capture, game-vision and upload flows are not broken. Both `kira.chat.attachments` and the legacy `kira.attachments` import resolve to the single parser implementation in `kira.chat.attachment_content`; selected payloads are copied into managed storage by ChatApplicationService. The manager does not import or delegate to the legacy module.


## Current request pipeline

1. The UI attachment controller keeps selection, progress and preview responsibilities and supplies the existing image/text payload format.
2. ChatApplicationService validates that payload and registers each file under the current session and request-scoped message key.
3. AttachmentManager extracts file content into structured records. A single failed file is reported without discarding successfully prepared siblings.
4. ContextBuilder combines the original user text, extracted file text and image references into the provider-facing user message. AttachmentManager never creates a Provider prompt.
5. ChatApplicationService removes the managed temporary copies when the corresponding request reaches a terminal state. A session close also cleans any remaining files for that session.


---

# Source: `docs/CHAT_COMMANDS.md`

# Chat Commands & Actions

## Ownership

`kira.chat.commands` owns command definitions, aliases, registration, matching, parameter validation, permission decisions, dispatch, request/session correlation, idempotency and cooperative cancellation. It is independent of Qt, widgets, MainWindow, Providers and the Tool implementation layer.

`kira.chat.command_adapters` registers the command behaviors already present in Kira. It delegates parsing and execution to their existing owners; it does not reimplement tools or create a second permission system.

`ChatApplicationService` is the only application-facing dispatch boundary. It dispatches commands for an active request, accepts out-of-band controls for an active session, publishes command-dispatch lifecycle events through the existing Chat Events publisher, and cancels in-flight command work when a request/session is cancelled.

## Public contracts

- `CommandDefinition`: `command_id`, canonical `name`, `description`, JSON-Schema-subset `parameters`, `required_permissions`, injected `handler`, optional `aliases`, `matcher` or slash `parser`, `metadata`, and `enabled`.
- `CommandRequest`: immutable invocation with `command_id`, `name`, `request_id`, `session_id`, raw input, validated arguments, source and metadata.
- `CommandExecutionContext`: the command definition/request plus a cooperative cancellation signal.
- `CommandResult`: `command_id`, `request_id`, `session_id`, status, result/error and metadata.
- `CommandDispatch`: ordered results, handled/continue-chat state, rewritten text and merged metadata.
- `CommandStatus`: `pending`, `running`, `completed`, `failed`, `cancelled`, `rejected`.

## Registry behavior

`CommandRegistry.register()` rejects duplicate IDs, names and aliases. `set_enabled()`, `unregister()`, `get()` and `list_commands()` manage the registry without changing its dispatcher. Slash parsers handle explicit commands; text matchers handle deterministic natural-language controls. Unknown slash commands remain unclaimed so ordinary chat behavior is preserved.

Parameters are validated before permissions or handlers run. The supported schema subset includes required fields, additional-properties policy, scalar/object/array types, enums, numeric bounds, string lengths and regular-expression patterns. A command declaring permissions is rejected if no permission checker is injected or if the checker denies it. Permission-checker errors fail closed.

The idempotency key is `(session_id, request_id, command_id)`. A completed result is cached for duplicate calls; a concurrent duplicate receives a non-blocking pending result instead of executing the handler twice. Handlers may cooperatively observe cancellation through `context.cancelled` or `context.raise_if_cancelled()`. Cache size is bounded.

## Existing command adapters

| Command | Trigger | Existing owner |
|---|---|---|
| Usage report | `/usage [days]`, `/مصرف [days]` | `kira.usage` |
| Web search | `/web query`, `/search query`, `/سرچ query` | `kira.websearch` |
| Image search | `/img`, `/عکس` with an image attached | `kira.websearch` |
| Avatar body control | Existing Persian/English pose and gesture phrases | `kira.body` and the injected avatar adapter |
| Tool confirmation | Explicit confirmation/cancellation for a pending sensitive operation | `ToolAgent` / AccessManager |
| Tool task control | Status, pause, cancel, resume, add-step and change commands | `ToolAgent` / task store |
| Running task control | Status, pause, cancel, add-step and change while a task is running | `ToolAgent` / task store |
| Fixed desktop shortcuts | Existing app/browser shortcut phrases | `kira.actions` |

Tool calls emitted by a model remain owned by `kira.tools` and its existing protocol, registry, AccessManager and ToolAgent. Commands only delegate to that system. They do not execute arbitrary shell text and do not grant permission based on model output.

## Permissions and character/session identity

The default adapter assigns `desktop.launch` to fixed desktop shortcuts. The injected application permission checker denies this capability in Competitive Safe mode. Sensitive ToolAgent actions continue to require the existing explicit user-confirmation grant bound to the exact tool arguments; the Commands registry does not replace or bypass that grant.

The registry is shared by the chat application, so Kira, Ren and Mika use the same definitions. Runtime `session_id` and `request_id` remain the command result/cancellation identities. Where ToolAgent state is character-scoped, the adapter receives `character_id` separately and delegates to the matching character-owned task/confirmation state.

Out-of-band controls typed while a task is running receive a unique command request ID and carry the active chat request ID as `parent_request_id`. They do not enter the normal message queue. Cancellation of the active chat session cancels all command invocations belonging to that runtime session.

## Events and lifecycle

ChatApplicationService publishes `command_dispatch_started`, `command_dispatch_completed` and `command_dispatch_failed` through the shared typed Chat Events publisher. Event payloads contain command IDs and statuses, not raw command arguments or sensitive handler output. The command registry is closed during MainWindow shutdown after active work has been cancelled.

## Registering a new command

Register a `CommandDefinition` with a stable ID, unique name/aliases, a small parameter schema, required permissions, and an injected handler. Use a `parser` for slash commands or a `matcher` for deterministic text patterns. Keep the handler thin: delegate to the owning feature module, return a value or `CommandOutcome`, and raise `CommandCancelled` when cooperative cancellation is observed. Add the command through the adapter factory; do not add parsing branches to MainWindow.

## Test policy for TASK 010

Unit and integration test sources are included for registry contracts and adapters. By the agreed task sequence, no tests, compile checks, Windows tests or GUI tests are run until TASK 010 implementation is complete and the combined test phase begins.


---

# Source: `docs/CHAT_CONVERSATION_LIFECYCLE.md`

# Chat Conversation Lifecycle — TASK 013

## Ownership and boundaries

`kira/chat/conversation_lifecycle.py` owns durable Conversation state transitions and their policy. It is a Qt-free service constructed with the shared `ChatPersistence` façade and the application's existing `ChatEventPublisher`.

- `ChatPersistence` / `SqliteChatRepository` remain the only owners of SQLite, schema, transactions, backups, message rows and durable reads/writes.
- Lifecycle owns legal state transitions, lifecycle timestamps, explicit permanent-delete authorization and operation results.
- `SessionManager` continues to own runtime Session identity and states (`created`, `active`, `idle`, `closing`, `closed`, `failed`). A Conversation is durable history; a Session is a runtime interaction. Neither ID nor lifecycle is substituted for the other.
- `ChatApplicationService` may coordinate calls to this API but does not own transition rules.
- `ChatEventPublisher` sends notifications through the same application EventBus. Notifications do not replace direct calls or their results.
- No Qt, MainWindow, widget, independent database, or second persistence layer is introduced.

## Durable representation

The existing `conversations.status` column is authoritative:

| Status | Meaning |
|---|---|
| `active` | Visible in the normal conversation list |
| `archived` | Hidden from the normal list; messages and metadata remain |
| `trashed` | Soft-deleted and recoverable until permanent deletion |
| `closed` | Legacy persistence status retained for compatibility; not a Session state |

Lifecycle timestamps are stored under the existing conversation metadata key `_conversation_lifecycle`: `archived_at`, `deleted_at`, `restored_at`, `restored_from_trash_at`, `last_operation` and `changed_at`. Other metadata keys are preserved. This uses the existing durable row and requires no parallel store or schema migration.

The atomic repository operation `update_conversation_lifecycle(changes)` validates every ID and expected prior status inside one `BEGIN IMMEDIATE` transaction. It changes only conversation status, metadata and `updated_at`; it never modifies message rows. A stale state or missing ID rejects the entire batch.

## Public API

Import the public contract from `kira.chat`:

- `ConversationLifecycleService(repository, event_publisher, clock=None)`
- `list_conversations(character_id=None, statuses=(ConversationStatus.ACTIVE,))`
- `archive(conversation_id)`, `archive_many(conversation_ids)`
- `restore(conversation_id)`
- `trash(conversation_id)`, `trash_many(conversation_ids)`
- `restore_trashed(conversation_id)`
- `permanent_delete(conversation_id, authorization=...)`

The repository is the shared `ChatPersistence` object. The publisher is the shared `ChatEventPublisher` created by bootstrap. No lifecycle service creates or owns an EventBus.

Every successful operation returns an immutable `ConversationLifecycleResult` with conversation ID, prior/new status, UTC change time, operation, success and whether its event was published. Missing IDs, invalid transitions, repository failures and missing authorization are explicit exceptions; lifecycle exceptions expose stable `error_code` values.

### Transition policy

- Archive: `active -> archived`; group archive is supported.
- Restore: `archived -> active`.
- Soft delete: `active|archived|closed -> trashed`; group soft delete is supported.
- Restore from trash: `trashed -> active`.
- Permanent delete: only one `trashed` conversation per call. The caller must supply an authorization provider whose `authorize_permanent_delete(conversation_id)` returns the literal boolean `True`. No bulk permanent-delete API exists.

Group operations prevalidate all IDs and transitions, then persist through one atomic repository transaction. Permanent deletion delegates to the repository operation, which rechecks the trashed state inside its write transaction, refuses declared foreign-key dependents in other durable tables, takes a safety snapshot and deletes only messages with the selected `conversation_id` plus that conversation row. It does not delete Session state or messages belonging to other conversations.

No automatic retention or purge runs. Retention policy is intentionally not inferred; any future purge must be an explicit separately authorized operation.

## Events

The shared `ChatEventPublisher` publishes:

- `conversation_archived`
- `conversation_restored`
- `conversation_trashed`
- `conversation_restored_from_trash`
- `conversation_permanently_deleted`

Payloads contain `conversation_id`, `previous_status`, `new_status`, `changed_at` and `operation`. Events are emitted after durable commit. If notification delivery fails, the result reports `event_published=False`; the committed state is not misrepresented as rolled back.

## Search and transfer compatibility

`ChatSearchRequest.conversation_statuses` optionally filters results by `active`, `archived`, `trashed` and/or legacy `closed`. An empty tuple preserves the previous all-status search behavior. Filtering reads conversation rows from the same injected persistence repository.

TASK 012 export already serializes conversation status and metadata; its import validator now accepts `trashed` as well as the prior statuses. The lifecycle timestamps therefore travel with conversation metadata. Import remains owned by `ChatTransfer`; it does not execute lifecycle operations.

## Validation status and limitations

- Static source and contract review only. No tests, compile/import checks, GUI/Windows checks or application execution are permitted during TASK 013 implementation.
- Permanent deletion relies on the existing repository snapshot-and-delete operation. The repository checks SQLite-declared foreign-key dependencies. External references that are not represented by database foreign keys are not discoverable through the current persistence contract; any such integration must register a repository-level dependency guard before its records are made purgeable.
- Retention scheduling and automatic cleanup are intentionally not implemented.
- The API is independent and publicly exported. The composition root injects the lifecycle owner into `ChatApplicationService`, which exposes thin delegation methods for listing, archive, restore, soft delete and authorized permanent delete. It contains no transition rules; MainWindow and commands can call the application contract without duplicating lifecycle policy.


---

# Source: `docs/CHAT_EVENTS.md`

# Chat Events & Notification System (TASK 008)

## Ownership and composition

**kira/app/event_bus.py** remains the only in-process EventBus. TASK 008 extends that shared implementation; it does not create a second bus.

- **EventBus** owns subscriber registration, FIFO publication, callback fan-out, thread synchronization, delivery reports and shutdown.
- **ChatEvent** and **ChatEventType** in **kira/chat/events.py** define the immutable Chat notification contract and supported event names.
- **ChatEventPublisher** creates typed events and suppresses duplicate terminal notifications. It delegates delivery to the shared EventBus and does not own Chat state.
- Bootstrap constructs one EventBus and injects the same object into ModuleManager and ChatEventPublisher. ChatApplicationService owns request, stream and message-persistence publication because it owns those transitions. MainWindow publishes only session lifecycle and visible-history notifications until the separate Session Lifecycle extraction is merged.
- Coordinator, ResponseHandler and Persistence continue to own their existing responsibilities. Notifications report facts; they do not replace direct calls where a caller needs a return value or a guaranteed result.

## Event contract

Each ChatEvent is a frozen dataclass with:

| Field | Type | Meaning |
|---|---|---|
| event_id | string | Unique UUID-based event identity |
| event_type | ChatEventType | Validated event name |
| timestamp | timezone-aware datetime | Normalized to UTC |
| session_id | optional string | Owning character/session |
| request_id | optional string | Logical Chat request; omitted for session-wide facts |
| payload | immutable mapping | Event-specific data |
| metadata | immutable mapping | Correlation and producer annotations |

Nested mappings are read-only, sequences become tuples and sets become frozensets. Payload values are restricted to JSON-like immutable-compatible data; unsupported arbitrary objects are rejected instead of being shared between modules.

### Supported events and producer payloads

| Event | Producer meaning | Common payload fields |
|---|---|---|
| request_submitted | Request accepted into the Chat pipeline | attachment_count, voice, queued |
| request_started | The owning session begins processing the request | character_id |
| request_completed | The request reached a successful terminal result | content_length, response_status, persistence_ok |
| request_failed | Request ended unsuccessfully | error or reason |
| request_cancelled | User, session or application shutdown cancelled it | reason, persistence_ok |
| stream_started | A provider attempt began | provider_request_id, plain_retry |
| stream_chunk_received | A provider chunk was accepted by the response path | chunk, accumulated_length |
| stream_completed | Provider stream completed normally | content_length |
| stream_interrupted | Stream stopped or was interrupted | partial_length, reason |
| session_created | A character chat session was initialized | character_id, initial |
| session_activated | Session became the visible/active session | previous_session_id |
| session_deactivated | Session stopped being the visible/active session | next_session_id |
| session_closed | Session was removed or application shutdown closed it | reason |
| session_failed | Session setup failed while the legacy adapter was creating a character session | character_id, error; a future Session Lifecycle service may extend this to runtime failures |
| conversation_archived | Durable Conversation moved out of the active list | conversation_id, previous_status, new_status, changed_at, operation |
| conversation_restored | Archived Conversation returned to active | conversation_id, previous_status, new_status, changed_at, operation |
| conversation_trashed | Conversation soft-deleted and made recoverable | conversation_id, previous_status, new_status, changed_at, operation |
| conversation_restored_from_trash | Trashed Conversation returned to active | conversation_id, previous_status, new_status, changed_at, operation |
| conversation_permanently_deleted | Explicitly authorized trashed Conversation permanently removed | conversation_id, previous_status, new_status, changed_at, operation |
| conversation_metadata_updated | Conversation title/organization metadata changed | conversation_id, character_id, organization |
| message_saved | Message write succeeded | role, content, status, conversation_id |
| history_loaded | History read completed | message_count, conversation_id, limit |
| persistence_failed | History/message persistence operation failed | operation, role, status, error |

The request ID is stable across a queued request's admission and dispatch. The adapter preserves the original immutable ChatRequest through FIFO scheduling; it does not reconstruct a new request and accidentally change correlation identity. Provider-attempt IDs are included as payload data while the event's request ID remains the logical request identity.

## Subscription and publication

Subscribe to typed notifications through the publisher:

    from kira.chat import ChatEventType
    unsubscribe = chat_events.subscribe(ChatEventType.REQUEST_COMPLETED, on_request_completed)
    result = chat_events.publish(
        ChatEventType.REQUEST_COMPLETED,
        session_id="kira",
        request_id="request-uuid",
        payload={"content_length": 42, "persistence_ok": True},
    )
    if result.duplicate:
        ...  # a terminal notification for this lifecycle was already published
    unsubscribe()

Existing modules using EventBus.subscribe(name, callback) and publish(name, **payload) remain compatible. Typed consumers use subscribe_event() via ChatEventPublisher; legacy consumers on the same event name receive the typed envelope as keyword data.

## Delivery, ordering and failure policy

1. Subscriptions are recorded in registration order. Re-registering the same callback in the same delivery mode is a no-op; the returned unsubscriber is idempotent.
2. A publication takes a subscriber snapshot. Removing or adding subscriptions during a callback affects later publications, not the current snapshot.
3. All publications receive a monotonically increasing bus sequence and are processed FIFO. A publisher that becomes the dispatcher drains the queue synchronously. Concurrent and nested publishers enqueue without blocking and receive a queued=True report; the active dispatcher completes their fan-out in sequence.
4. A callback may publish recursively. Nested publications are queued until the current event has been delivered to its complete subscriber snapshot; this avoids recursive interleaving and deadlocks.
5. A failing subscriber is logged and included in EventPublishReport.failures. Other subscribers still run. The report records sequence, successful delivery count and subscriber errors.
6. Terminal notifications are de-duplicated by ChatEventPublisher: request terminal types share one request family; stream terminal types share one stream family per provider attempt (using payload.provider_request_id where available); and session close/failure share one session family. The bounded terminal ledger retains the most recent 8,192 lifecycle keys. A new session_created clears any stale terminal key for that session ID.
7. EventBus.close() releases all subscriptions and rejects later subscriptions/publications. Bootstrap closes it after ModuleManager shutdown so modules can unsubscribe during disposal.

The bus is thread-safe and callbacks run outside the subscription lock. Callbacks execute on the dispatcher thread (the thread that began draining); the bus does not marshal callbacks to Qt or any other event loop. A consumer that needs a specific thread must provide its own adapter. Delivery is synchronous for the thread that drains the queue. Recursive and concurrent publications never wait for the active callback; they return queued=True and are delivered after the current fan-out, avoiding callback-induced cross-thread deadlocks. Their eventual subscriber failures are logged by the dispatcher.

## Privacy and API boundary

message_saved carries message text because in-process consumers may need to index, display or classify the saved message. Subscribers are trusted in-process components and must not forward conversation content externally unless that module's own explicit feature contract authorizes it. The EventBus is not a persistence log, network transport, RPC layer or universal method router.

Use a direct service/API call whenever the caller needs a value, success/failure guarantee, mutation result or cancellation result. Publish a ChatEvent only after the owning component has made the corresponding state transition.

## Validation

Run the isolated non-GUI suite with:

    python -m unittest tests.test_chat_events -v

The tests cover immutable payloads, event catalog validation, fan-out, legacy API compatibility, duplicate subscriber prevention, unsubscription, subscriber failure isolation, snapshot semantics, nested and concurrent FIFO publication, session/request isolation, terminal de-duplication, bus cleanup, bootstrap wiring and request identity through queued dispatch. They do not import Qt or construct MainWindow.


---

# Source: `docs/CHAT_ORGANIZATION.md`

# Chat Conversation Metadata & Organization (TASK 014)

## Ownership

`kira/chat/organization.py` owns conversation titles, tags, folder assignment, favorite state, category, color, description, manual display order and organization filters. It is framework-independent and has no Qt, MainWindow, widget, SQL or Session dependency.

The service receives the existing `ChatPersistence` facade through the `OrganizationRepository` protocol. Persistence remains the sole owner of durable storage and transaction/schema behavior. No second database or cache is created.

## Metadata format and compatibility

All organization-owned fields live below the conversation-level metadata key `organization`. Existing top-level metadata keys and unknown nested values are preserved when the organization namespace is updated. Existing conversations without this key resolve to the default `inbox` folder, have no tags and are not favorited. Message content and message metadata are never modified.

The namespace supports `title_source` (`manual` or `automatic`), `tags`, `folder_id`, `favorite`, `category`, `color`, `description`, `order`, and additional bounded JSON-compatible keys.

Tags and folders are value-based, not separately catalogued entities. A tag or folder becomes durable when referenced by a conversation; unused empty definitions are descriptors only. Deleting a tag removes matching assignments. Deleting a folder moves its conversations to `inbox`. The default folder cannot be deleted. This avoids a parallel taxonomy database and allows future nested folder paths.

## API

- `ChatOrganizationService(repository, character_id=None, event_publisher=None)`
- `rename_conversation(id, title, automatic=False)`
- `create_tag(name)`, `delete_tag(tag_id)`, `add_tag(id, tag)`, `remove_tag(id, tag)`
- `create_folder(name)`, `delete_folder(folder_id)`, `move_conversation(id, folder_id)`
- `set_favorite(id, bool)`, `update_metadata(id, mapping)`, `get_organization(id)`
- `filter_conversations(OrganizationFilter(...))`

Filters combine by AND and return copied records; they never mutate source data. Supported sort keys are title, creation time, last activity and manual order. Structured domain and repository errors distinguish invalid input from persistence failures. Optional typed event publishing is best-effort after persistence.

## Adjacent module boundaries

- TASK 005 remains the only durable storage owner; organization calls its injected conversation metadata API and does not open SQLite.
- TASK 007 remains the owner of runtime Session identity and state.
- TASK 008 shared Chat Events is used for metadata change notifications.
- TASK 011 remains the owner of message text search/retrieval. Organization filters operate on conversation records and do not perform message matching.
- TASK 012 already exports/imports the complete conversation metadata object; the namespaced organization payload is preserved without changing the transfer schema.
- TASK 013 remains the owner of archive/restore/delete lifecycle. This service never changes conversation status or deletes conversations.
- TASK 006 coordinates calls; TASK 010 may invoke the public API but owns no organization rules.

## Atomicity and concurrency guarantees

Organization metadata is mutated only through the injected persistence facade. The SQLite repository provides two write-transaction operations:

- `mutate_conversations` applies one or more conversation callbacks under a single `BEGIN IMMEDIATE` transaction. Each callback receives an independent deep copy of the latest row; concurrent repository instances cannot overwrite a stale metadata snapshot.
- `mutate_all_conversations` selects the requested character's rows and applies the complete batch under the same write transaction. A callback or SQL failure rolls back every update in that batch.

Both operations persist only title and metadata. Conversation identity, character ownership, lifecycle status and timestamps are protected from callback mutation. Metadata must be a JSON object with finite JSON numbers; invalid values abort the transaction instead of being silently normalized or stored as non-standard JSON.

Single-conversation operations (rename, tag assignment/removal, favorite and metadata changes), bulk tag/folder deletion and folder movement all use those transaction boundaries. Folder existence is checked inside the move callback after SQLite has acquired its write lock, so a concurrent folder deletion cannot pass a stale pre-check and then be undone by a delayed move. In-process folder-registry changes are serialized by the service lock.

Empty folder/tag definitions remain process-local descriptors until a conversation references them. After a successful first assignment, the folder registry entry is discarded and later existence checks use the transactional repository state; this prevents a stale local entry from resurrecting a folder deleted by another service instance. Event publication is best-effort after commit; it is a notification channel, not a transactional outbox.


---

# Source: `docs/CHAT_PERSISTENCE.md`

# Chat SQLite persistence policy

## Contracts and ownership

`ChatPersistence` remains the application-facing facade. The repository
contract is split into conversation, message and history-maintenance
capabilities in `repository_contracts.py`; the SQLite repository retains its
existing public API.

`SqliteConnectionManager` owns normal database connections. Every operation
uses a `SqliteUnitOfWork`: successful scopes commit, exceptional scopes roll
back, and every scope closes its connection. Conversation/message CRUD remains
in the compatibility repository; crash recovery, snapshots and the durable
pending queue have independent owners.

## SQLite policy

- Journal mode: WAL, enabled and verified during initialization.
- Synchronous mode: FULL on every normal connection.
- Busy timeout: 250 ms; interactive operations do not wait indefinitely.
- Foreign keys: enabled on every normal connection.
- WAL autocheckpoint: 1000 pages.
- Read-only integrity/recovery connections do not mutate journal settings.

If the configured filesystem cannot enable WAL, initialization reports a
storage failure instead of silently downgrading the durability policy.

## Versioned migrations

Schema version 1 contains the existing conversation/message schema and
legacy conversation backfill. Version 2 adds `persistence_receipts`, whose
unique token makes replay idempotent if the process stops after the message
transaction commits but before the JSONL spool is removed. Migration DDL,
version records and data backfill execute inside the caller's transaction.
Existing databases receive an online SQLite backup before migration; newer
schema versions are rejected without downgrade.

## Crash and recovery

The emergency queue appends JSONL records, flushes and fsyncs the file. Replay
inserts a receipt and its message in one transaction. A failed Unit of Work
rolls back all its writes. Recovery runs `PRAGMA quick_check`, preserves an
unhealthy database and sidecars under a quarantine name, salvages readable
messages, and merges them with the newest healthy backup. Snapshots use
SQLite's online backup API, including committed WAL content.


---

# Source: `docs/CHAT_ARCHITECTURE_REFERENCE.md`

# Chat Search & Retrieval (TASK 011)

## Ownership

`kira/chat/search.py` owns message matching, filtering, relevance scoring, ordering,
pagination and result references. It has no Qt, MainWindow, widget, EventBus or
database dependency.

Persistence remains the source of truth. `ChatSearchService` receives a
`ChatSearchRepository` contract with one operation:
`messages_after(after_id, limit)`. The implementation supplied by
`ChatPersistence` delegates to the existing repository; SQLite remains owned by
`kira/chat/persistence.py`. Search does not create tables, indexes, files or a
parallel cache.

The cursor is ordered by monotonically increasing message ID, not timestamp.
This is important for imported legacy messages whose timestamps may predate newer
records: timestamp-based paging could skip records when combined with an ID cursor.

## Public API

The public contracts are exported from `kira.chat`:

- `ChatSearchRequest`: query, conversation/session ID, character ID, roles,
  inclusive start/end timestamps, match mode, sort order and page settings.
- `ChatSearchService(repository).search(request)`: executes a search.
  A string query plus keyword filters is also accepted.
- `ChatSearchPage`: result tuple, total count, page metadata and navigation flags.
- `ChatSearchHit`: message ID, conversation ID, character ID, sender role,
  full content, display snippet, timestamp, status, metadata, relevance score
  and a `ChatMessageReference`.
- `ChatSearchValidationError` and `ChatSearchRepositoryError`: distinguish
  invalid input from repository failures. A valid search with no matches returns
  an empty page and is not an error.

Example:

```python
from kira.chat import ChatPersistence, ChatSearchRequest, ChatSearchService

persistence = ChatPersistence(repository)
search = ChatSearchService(persistence)
page = search.search(ChatSearchRequest(
    query="connection timeout",
    character_id="kira",
    roles=("user", "assistant"),
    start_at="2026-01-01",
    sort_by="relevance",
    match_mode="phrase",
    page=1,
    page_size=20,
))
for hit in page.results:
    # Navigate to the source conversation and message using these stable IDs.
    print(hit.snippet, hit.reference.as_dict())
```

## Matching and filtering

- `exact`: the complete message text must equal the query (case-insensitive).
- `phrase`: case-insensitive contiguous phrase matching (default).
- `all_terms`: every token must occur in the message.
- `any_term`: at least one token must occur.
- Roles are limited to `user`, `assistant` and `system`.
- `conversation_id` filters the durable conversation identity.
- `session_id` independently filters the runtime session ID stored in message metadata by ChatApplicationService. Older imported messages without that metadata remain searchable by conversation/character, but cannot be attributed to a runtime session.
- Date-only boundaries include the full selected day; timestamps accept ISO-8601
  values and are compared in UTC. Naive timestamps are treated as UTC, matching
  the persistence layer's current timestamp convention.
- Sort modes are `relevance`, `newest` and `oldest`; page size is capped at 100.

## Integration boundaries

The UI may construct a request, call the service and render the returned hits.
It must not implement matching, sorting or pagination itself. Application Service
may coordinate a search request when an application workflow needs it, but it
does not own the search algorithm. Commands & Actions may expose a future command
that delegates to this service. EventBus is not a search transport.

No MainWindow or Qt integration is required for the service contract. Existing
web/image research workers are separate capabilities and are not reclassified as
chat-history search.

## Compatibility and limitations

- Existing conversation and message rows are read without migration or mutation.
- Search scans the persisted message stream in bounded ID-ordered batches; it
  currently performs matching and ranking in process rather than using a new
  full-text index.
- Relevance is a deterministic occurrence-based score with a phrase/all-terms
  bonus, not semantic or embedding similarity.
- Result pagination is computed after collecting matches, so very large histories
  may require substantial memory and scan time. A database-backed full-text index
  can be considered later without changing the public request/result contracts.
- Messages without a valid role or with empty content are excluded. Date-filtered
  searches also exclude rows whose timestamp cannot be parsed.

## Validation policy for TASK 011

Contract tests are provided in `tests/test_chat_search.py`, but no tests,
Windows checks or GUI checks are run during this implementation task. They are
reserved for the explicitly announced integration-test phase.


---

# Source: `docs/CHAT_TRANSFER.md`

# Chat Transfer — TASK 012

## Ownership

`kira/chat/transfer.py` owns JSON serialization, schema validation, secret-metadata filtering, import preview and orchestration. It is Qt-free and receives a `TransferRepository` port by constructor injection.

`ChatPersistence` / `SqliteChatRepository` remain the sole owners of durable storage and SQL transactions. The repository's `import_transfer_records` operation commits all imported conversations and messages in one database transaction. Transfer never opens a database or changes the active runtime Session.

## JSON contract

UTF-8 JSON uses `schema_version: 1`, `export_version: "1.0"`, UTC `exported_at`, and `conversations[]`. Each conversation carries its durable ID, character, title, status, timestamps, metadata and ordered `messages[]`. Messages retain integer IDs, role, content, timestamp, character/conversation IDs, metadata and lifecycle status. Ordering is `(created_at, id)`. Schema evolution requires an explicit parser/migration path; unknown versions are rejected.

## Import policy

- The entire document is size-bounded and validated before repository writes.
- JSON only: no pickle, object hooks, executable payloads or embedded file paths.
- Duplicate object keys, malformed records, unsupported roles/statuses, mismatched references and duplicate conversation IDs reject the document.
- Same-ID/same-character conversations are reused without overwriting existing metadata. A conversation ID owned by another character is remapped to a new UUID.
- Free message IDs are preserved when possible. If one non-duplicate ID collision occurs in a conversation, that conversation’s imported message IDs are allocated together to preserve equal-timestamp ordering; identical message fingerprints are skipped.
- All durable inserts run in one repository transaction and roll back on failure.
- `preview_import` validates/counts without writing and reports detected conversation-ID conflicts, message-ID collisions and exact duplicates; `import_data` validates again and the repository rechecks conflicts inside the write transaction.

## Security limits

- 20 MiB maximum file; 1,000 conversations; 100,000 messages; 2,000,000 characters per message; metadata depth 12.
- Sensitive metadata keys matching API keys, tokens, passwords, secrets, credentials, authorization, cookies or private keys are recursively removed.
- Export filenames are safe basenames only. Writes use a temporary file in the selected directory and atomic replacement.
- Import never accepts paths from the document and cannot alter provider configuration or runtime Session state.

## Composition

Construct `ChatTransfer(chat_persistence)`; the injected object must implement `list_conversations`, `get_messages` and `import_transfer_records`. The latter is exposed by the `ChatPersistence` facade and implemented by its repository.


---

# Source: `docs/CHAT_TRANSFER_FILE_ADAPTER.md`

# Flow 3 — Chat Transfer filesystem adapter

## Ownership

The concrete implementation of Core's ChatTransferFilePort is:

- Module: kira/infrastructure/chat_transfer_file_adapter.py
- Class: LocalChatTransferFileAdapter
- Contract: kira/core/interfaces/transfer.py

The Infrastructure adapter owns operating-system file access only. It does not parse JSON, validate transfer schemas, access SQLite, or persist Chat records. ChatTransfer remains the Application use case and ChatPersistence remains the sole durable-record owner.

## Import read guarantees

read_bytes(source, max_bytes=...):

- Accepts only a regular file and rejects symbolic links, directories, devices, and other special files.
- Requires a non-negative integer size limit; booleans are not accepted as integers.
- Checks the file's recorded size before reading and rechecks the opened file.
- Reads no more than max_bytes + 1 bytes, so a file that grows after the metadata check cannot cause an unbounded allocation.
- Uses O_NOFOLLOW when the platform provides it and compares file identity around open.

## Export write guarantees

write_bytes_atomically(directory, filename, content):

- Requires an existing destination directory and a simple ASCII basename; path separators and traversal names are rejected.
- Creates a private temporary file in the destination directory, writes and flushes the full payload, then calls fsync.
- Uses os.replace to atomically replace the final path on the same filesystem.
- Synchronizes the containing directory where supported.
- Removes the temporary file on failure; an existing destination remains untouched if replacement fails.

The Application service already limits serialized exports to its transfer-file size cap and passes the complete bytes payload to this adapter.

## Composition

The adapter is injected through the existing ChatTransfer(..., file_port=...) contract. Bootstrap creates LocalChatTransferFileAdapter by default and passes it through run_application(transfer_file_port=...). Callers may still inject a different ChatTransferFilePort explicitly. The Application service's legacy standard-library fallback remains only for compatibility with direct callers that bypass the production Composition Root.

## Verification

The new focused test module is tests/test_chat_transfer_file_adapter.py. It covers bounded regular-file reads, oversized inputs, directory/symlink rejection, argument validation, safe filenames, atomic replacement, and cleanup/preservation when replacement fails.

The test module was executed in an isolated Python environment against the adapter source: 9 tests passed. This is focused component verification, not full-repository or Windows/GUI acceptance.
