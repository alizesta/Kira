# Chat Architecture and Contracts

This reference describes the current Rust Chat pipeline and React client. The old MainWindow/Python/Qt source inventories are historical and are not current implementation guidance.

## 1. Ownership

- React owns transcript presentation, composer interaction, local optimistic IDs, stream rendering and conversation view models.
- The versioned UI/Core bridge carries commands and events.
- Rust Host composes the turn pipeline in rust/kira_host/src/chat.rs and tool execution in chat_tools.rs.
- kira_chat owns provider-neutral context, route selection, gateway execution, retry policy, per-session queueing and provider runtime state.
- Host owns concrete persistence, provider drivers, authorization adapters, event delivery and process/device boundaries.

UI must not call provider SDKs, write the chat database or construct a second prompt/route pipeline.

## 2. Request lifecycle

The canonical flow is:

UI submit → typed IPC envelope → scope validation → request registration → per-session FIFO admission → context assembly → policy-ordered provider gateway → optional brokered tool loop → persistence/finalization → exactly one terminal event.

Every request carries a unique request ID and explicit character/session scope. Conversation ID may be attached when a request belongs to an existing conversation.

## 3. Identity, isolation and queueing

- A session is bound to one character for its lifetime.
- Each session has its own FIFO lane; a busy session must not block unrelated sessions.
- Duplicate request IDs and character/session mismatches are rejected.
- Queue capacity is bounded. A full queue returns a typed admission result rather than silently dropping a request.
- Switching character/session cancels or isolates old work. Late provider chunks and events must not update a different active conversation.
- Kira, Ren and Mika transcripts, Memory, Emotion, prompt context and voice settings remain separate.

## 4. Context assembly

kira_chat::context is provider-neutral. It assembles the base prompt through injected collaborators and combines:
- Character identity and active mode.
- Relevant conversation history.
- Memory and mood projections.
- Body/context and active capability descriptions.
- Tool results and current turn extras.
- Text, image and supported file attachments.

Context budgets and optional-segment drop order must be deterministic. Stable prefixes should remain stable when only conversation history changes. The builder owns no persona text or provider SDK.

## 5. Provider gateway, retry and failover

The single gateway owns execution ordering, provider runtime state, cooldown/quota gates, cancellation, retry and alternate-route failover.

- Route policy is separate from provider execution and health.
- Same-target retry is allowed only for explicitly read-only/idempotent operations.
- Never replay ambiguous side effects.
- Partial output or cancellation ends the current turn; do not silently restart on another provider and duplicate user-visible content.
- Failover candidates must independently satisfy network policy, role allowlist, modality and capability requirements.
- Cooldown and quota state use an injected monotonic clock.
- Provider errors are typed and distinguish transient transport failures from key/model rejection and policy denial.

## 6. Streaming and terminal-state guarantees

- Stream chunks and total response bytes are bounded.
- Chunks are correlated to request/session/conversation identity.
- Cancellation, timeout, provider failure, tool failure and success converge on one terminal transition.
- Exactly one terminal event is emitted for a request.
- Late chunks after cancellation/finalization are ignored.
- The UI stream buffer is UTF-8 safe and bounded; rendering must not grow without limit during a long response.

## 7. Tools and attachments

Model tool calls are data, not authorization. Tool schemas are validated and execution passes through the shared Capability Broker and owner-approval path. Tool output is bounded and treated as untrusted context.

Attachments are normalized at the Host boundary. Validate type, size, path and payload; avoid exposing arbitrary filesystem paths. Image payloads and file text consume explicit context budgets. A rejected or truncated attachment must be reported honestly.

## 8. Persistence and conversation operations

Host owns durable conversation/history storage and migration. Application/Chat contracts remain independent of SQLite details. Preserve:
- Stable conversation and message identity.
- Character/session ownership.
- Ordered append and update semantics.
- Atomic metadata changes and bounded history reads.
- Recovery behavior after interrupted writes or restart.

Import/export, transfer and deletion must validate ownership, size and schema before committing. Never overwrite an existing conversation silently.

## 9. React Chat client

ui/src/chat/ChatWorkspace.jsx composes the Chat view. Pure helpers under ui/src/chat/ cover:
- UTF-8-safe bounded stream buffering.
- Conversation contract normalization.
- Local request/message IDs.
- Timestamp parsing.
- Message threading and supplemental events.
- Stale-load guards and turn-edit contracts.
- News refresh presentation.

Keep these helpers transport-neutral and unit-testable. The client must ignore stale responses and use the bridge's typed error/event contract.

## 10. Verification

- Rust queue tests: per-session FIFO, character binding, duplicate IDs and bounded admission.
- Gateway tests: route policy, cooldown/quota, transient retry, failover, cancellation and partial-output behavior.
- Host integration: scope validation, exactly-one terminal event, persistence and tool broker approval.
- UI tests: bridge envelope validation, stream-buffer UTF-8/bounds, stale-load guard, message threading and conversation contracts.
- Windows acceptance: packaged WebView2 streaming, long-session memory/scroll behavior and restart persistence.

A test file or source inspection is not a passing test. Record exact command, commit and environment in the root tracker.

## 11. خلاصهٔ فارسی

چرخهٔ Chat از IPC تایپ‌شده شروع می‌شود، Scope شخصیت/Session بررسی می‌شود، درخواست وارد FIFO همان Session می‌شود، Context ساخته می‌شود و Gateway واحد Provider را اجرا می‌کند. Host مالک Persistence و Adapterهاست؛ kira_chat مالک Context، Queue، Route، Retry و Gateway است؛ React فقط Transcript و Stream را نمایش می‌دهد. هر Session به یک Character متصل است و برای هر درخواست دقیقاً یک Terminal Event باید منتشر شود. Retry روی همان Provider فقط برای عملیات Read-only یا Idempotent مجاز است؛ پس از Partial Output یا Cancellation نباید درخواست دوباره اجرا شود. Tool Call از Capability Broker و Approval عبور می‌کند. تست‌ها باید Queue، Gateway، Scope، Persistence، Stream و WebView2 واقعی را پوشش دهند.