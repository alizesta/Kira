# Chat, Context and Provider Routing Preflight — KRP-018

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-018 implementation is not started. KRP-011–017 shared Kernel/domain/Runtime/identity prerequisites and KRP-005 executable baseline remain open.
**Execution:** Source inspection only; no code, route configuration, provider secret, database, dependency or lockfile changes; no tests, provider calls, Cargo commands or GitHub Actions.

## 1. Current Chat application boundary

The repository already has a substantial UI-agnostic Chat application layer:
- ChatApplicationService owns per-session request queues, request state, attachment ownership, provider worker dispatch, context construction, response normalization, history facade, cancellation and request lifecycle events.
- ChatCoordinator owns one FIFO request queue per session and dispatches through the injected ProviderWorkerPort. It does not own persistence, session creation or provider configuration.
- ContextBuilder is provider-neutral and accepts explicit ContextRequest data; it composes history, character profile/context, body context, tools, capabilities, summaries and bounded history fitting.
- ResponseHandler is Qt-free, aggregates streamed chunks and enforces exactly-once request terminal transitions.
- ChatHistoryFacade delegates durable conversation/history operations to ChatHistoryService and ConversationLifecycleApplicationPort.
- ChatPersistence/SQLite repositories own conversations and messages. This is Chat domain state, not Harness RunStore state.

These Python modules are a useful port/behavior inventory. They are not yet the final Rust production authority and must not coexist with a second Rust Chat queue/provider router after cutover.

## 2. Current request and session semantics

ChatApplicationService maintains coordinator and active-request maps keyed by session_id. Requests carry request_id, session_id, optional conversation_id and character_id. FIFO dispatch is per session, so one busy character does not block another. Control requests target the active parent request in that same session.

Attachments are registered and cleaned up under a session_id; request attachment IDs are tracked separately and passed to ContextBuilder. The Rust Runtime must validate the Character → Session → Conversation association from KRP-017 before resolving history or attachments.

Conversation operations include create/get/list/update/archive/restore/trash/permanent-delete and per-character history/message queries. Edit/regenerate must preserve existing turn semantics: update or replace the intended turn in the same conversation/session and persistence store, not append a second divergent conversation or leave a stale UI-only response.

## 3. Context assembly

ContextBuilder currently accepts a typed ContextRequest and returns ContextResult. It bounds history by character count, removes oldest complete turns before the current turn, creates deterministic summaries for dropped history, composes a stable prefix and keeps character/body/tool/capability context ordered.

Migration must preserve:
- explicit character profile and character-scoped preferences/notes;
- session/conversation-specific history and attachment references;
- bounded current-turn preservation and deterministic compaction;
- provider-neutral messages and system prompt; no provider SDK or Qt dependency in context domain;
- clear provenance/taint distinction between user instructions, trusted system policy, retrieved external content, tool output and summaries;
- stable context cache keys scoped by character/session and relevant capability/profile version;
- no accidental reuse of one character's prompt/history/attachments for another character.

## 4. Provider and route ownership today

ProviderApplicationService creates HybridRouter instances and manages provider/model/route configuration. routes.py defines providers separately from routes: provider connections and credentials are stored in Settings; each route points to a provider/model with enabled state, timeout, cooldown and priority. Legacy provider-order settings are normalized/migrated into route entries.

HybridRouter currently owns route execution, provider failover, streaming, route/model cooldowns, quota state, cancellation and telemetry. ProviderRuntimeState owns transient per-router health/cooldown/quota maps; related routers may explicitly share this state. ProviderRetryPolicy prevents ambiguous same-target replay, partial-output replay and retry after cancellation. RoutePolicyEngine is deterministic policy selection and is intentionally separate from provider health/cooldown/retry execution.

Provider drivers live under hybrid_providers.py and infrastructure/providers/provider_registry.py. HybridRouter is the existing single provider execution path; do not introduce a second Rust router alongside it during migration.

Route policy already includes:
- local/cloud privacy/network permission gates;
- role-specific provider and model allowlists;
- manual preferred route and failover semantics;
- Vision modality/capability filtering and explicit custom-provider opt-in;
- task-aware local/cloud ordering for surface/deep roles;
- per-route timeout/cooldown and provider-specific quota/usage state.

Provider secrets currently live in the Settings provider configuration. In the target, secret material must be resolved only by a Rust secret/provider adapter; React receives only masked/presence metadata or opaque secret references. Provider/model catalog refresh and connection tests must not become arbitrary network commands exposed to the UI.

## 5. Target Rust Chat/Model boundary

Rust Runtime owns Chat request admission, per-session queue ordering, context/history orchestration, route policy, provider attempt lifecycle, retry/failover decisions, cancellation and exactly-once terminal outcome. Provider network drivers are adapters behind a typed ModelProvider port; they do not own a competing global route manager.

Target flow:
1. Validate typed CharacterId/SessionId/ConversationId and request idempotency at Runtime admission.
2. Resolve the owning conversation and load bounded history through the Chat repository port.
3. Build typed ContextRequest from character profile, preferences, attachments, skills/tool context and explicit trusted/untrusted provenance.
4. Apply network privacy, role, modality, allowlist, manual-route and capability policy before any provider request.
5. Execute the selected route through one ModelGateway/provider port; maintain per-attempt ID, timeout, cooldown, quota state and cancellation.
6. Stream chunks through KRP-016's bounded stream authority; preserve event/request/stream IDs and exactly one terminal outcome.
7. Apply retry policy: never replay ambiguous non-repeatable requests, partial output or cancelled requests; fail over only when the error and request semantics permit it.
8. Persist final/edit/regenerate result through Chat domain persistence and publish the terminal event; RunStore is not the Chat transcript store.

## 6. Migration order and adapters

- KRP-011–017 establish typed Kernel contracts, Chat/Provider ports, composition and identity scope.
- Keep current ChatApplicationService/HybridRouter as the compatibility adapter while Rust Runtime use cases are introduced behind explicit ports.
- Move Chat queue/session request lifecycle and ContextBuilder behavior into Rust without moving canonical transcript data into RunStore.
- Move RoutePolicyEngine, ProviderRetryPolicy and ProviderRuntimeState semantics into one Rust route owner; preserve provider-specific quota handling and explicit sharing scopes.
- Wrap existing provider drivers as adapters only if they can satisfy typed streaming/cancellation/deadline contracts without a Python runtime dependency. Otherwise port each driver or retain a clearly bounded external provider process adapter.
- Migrate Settings/provider configuration through KRP-020; secret reads/writes must use the approved secret store and never cross React.
- Migrate attachments and file references through KRP-019/023/041 with session ownership and capability checks.
- Replace QWebChannel/Qt worker dispatch with typed Tauri IPC and Runtime streams. Delete the old Python coordinator/worker/router caller only after the new path proves parity.

## 7. Required behavior and tests

- per-session FIFO queueing with independent concurrent sessions and strict character isolation;
- request admission rejects mismatched character/session/conversation and stale/duplicate request IDs;
- explicit user messages such as greetings are not silently reclassified as web-search requests by generic fallback logic;
- ContextBuilder golden tests for prompt ordering, stable prefix, history truncation, deterministic summaries, current-turn preservation, token/character bounds and provenance;
- edit/regenerate replaces the intended last turn and persists the new result without duplicate/stale messages;
- attachment ownership, deletion, cleanup and concurrent session isolation;
- provider route selection matrix for local/cloud/privacy/role/modality/manual preference/allowlist/disabled/no-key/no-model/cooldown/quota;
- retries: no same-target replay for ambiguous timeout/5xx, partial output or cancellation; alternate route only under explicit policy;
- stream chunk ordering, cancellation race, exactly one terminal event, provider failover midstream and late callback suppression;
- provider secrets never appear in React state, events, telemetry or error messages;
- connection tests/model catalog refresh have bounded deadlines and cannot mutate active chat route unexpectedly;
- per-character route/settings isolation and explicit Kira/Ren/Mika context.

## 8. Verification boundary

Reviewed: ChatApplicationService, ChatCoordinator, ContextBuilder, ResponseHandler, ChatEvent definitions, ChatHistoryFacade, ChatPersistence, Chat composition, ProviderApplicationService, routes.py, RoutePolicyEngine, HybridRouter, ProviderRetryPolicy, ProviderRuntimeState and Harness ModelRequest.

No provider was contacted, no tests were run and no route/settings data was modified. This preflight does not claim that every provider driver has already been audited for cancellation, secret handling or retry safety. KRP-018 implementation is ordered after KRP-011–017 and gated by KRP-005.

**No source code or user data was modified.**