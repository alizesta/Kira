# Chat Architecture and Contracts

This reference describes the current Rust Chat pipeline and React client.

## 1. Ownership

- React owns transcript presentation, composer interaction, local optimistic IDs, stream rendering and conversation view models.
- The versioned UI/Core bridge carries commands and events.
- Rust Host composes the turn pipeline in `rust/kira_host/src/chat.rs` and tool execution in `chat_tools.rs`.
- `kira_chat` owns provider-neutral context, route selection, gateway execution, retry policy, per-session queueing and provider runtime state.
- Host owns concrete persistence, provider drivers, authorization adapters, event delivery and process/device boundaries.

UI must not call provider SDKs, write the chat database or construct a second prompt/route pipeline.

## 2. Request lifecycle

Canonical flow:

UI submit → typed IPC envelope → scope validation → request registration → bounded per-session FIFO admission → context assembly → policy-ordered provider gateway → optional brokered tool loop → persistence/finalization → exactly one terminal event.

Every request carries a unique request ID and explicit Kira session/conversation scope. Conversation identity is propagated into tool context so cached observations and tool results cannot leak across conversations.

## 3. Identity, isolation and queueing

- Kira is the only active product identity; there is no character selector or multi-character Chat scope.
- Each session has its own FIFO lane; a busy session must not block unrelated sessions.
- Queue capacity is bounded. A full queue returns a typed admission result rather than silently dropping a request.
- Stop/cancellation applies to the owning request and must not cancel unrelated sessions.
- Late provider chunks, tool results and events must not update a different active conversation.
- Conversation deletion must not silently create a blank replacement conversation.

## 4. Context assembly

`kira_chat::context` is provider-neutral. It assembles:
- Kira's canonical system identity and applicable policy.
- Relevant conversation history.
- Bounded Memory evidence and read-only internal Emotion projection.
- Active capability descriptions and current-turn extras.
- Tool results and supported text/image/file attachments.

Context budgets and optional-segment drop order must be deterministic. Stable prefixes should remain stable when only conversation history changes. Memory and Emotion are distinct from the Chat transcript.

## 5. Provider gateway and modality routing

The single gateway owns execution ordering, provider runtime state, cooldown/quota gates, cancellation, retry and alternate-route failover.

- Route policy is separate from provider execution and health.
- Candidates must satisfy network policy, model role, modality and actual capability requirements.
- Image bytes are sent only to a route that declares Vision support. Text-only routes never receive image payloads.
- One-shot screenshot and Eye-frame tools use the same capability-aware gateway path; the UI must not assume that a provider is image-capable based only on its name.
- Same-target retry is allowed only for explicitly read-only/idempotent operations. Never replay ambiguous side effects.
- Partial output or cancellation ends the current turn; do not silently restart on another provider and duplicate user-visible content.
- Cooldown and quota state use an injected monotonic clock.
- Provider errors distinguish transient transport failures from key/model rejection and policy denial.

## 6. Streaming and terminal-state guarantees

- Stream chunks and total response bytes are bounded.
- Chunks are correlated to request/session/conversation identity.
- Cancellation, timeout, provider failure, tool failure and success converge on one terminal transition.
- Exactly one terminal event is emitted for a request.
- Late chunks after cancellation/finalization are ignored.
- The UI stream buffer is UTF-8 safe and bounded.
- The UI releases `busy` and tool/activity state only from the authoritative terminal request event, not merely from a stream-done notification.

## 7. Tools, approvals and attachments

Model tool calls are data, not authorization. Tool schemas are validated and execution passes through the shared Capability Broker and owner-approval path. Tool output is bounded and treated as untrusted context.

- Tool progress and approval events are rendered in the existing Chat activity surface.
- Desktop mutations require the configured approval/authorization path and cancellation support.
- Attachments are normalized at the Host boundary. Validate type, size, path and payload; avoid exposing arbitrary filesystem paths.
- Screenshot images are ephemeral and Conversation-scoped. A follow-up may reuse a fresh accepted frame from that same Conversation; another Conversation must not see it.
- A rejected or truncated attachment must be reported honestly.

## 8. Persistence and conversation operations

Host owns durable conversation/history storage and migration. Application/Chat contracts remain independent of SQLite details. Preserve stable conversation/message identity, ordered append/update semantics, atomic metadata changes, bounded history reads and recovery after interrupted writes.

Import/export, transfer and deletion must validate ownership, size and schema before committing. Never overwrite an existing conversation silently.

## 9. React Chat client

`ui/src/chat/ChatWorkspace.jsx` composes the Chat view. Pure helpers under `ui/src/chat/` cover stream buffering, conversation contracts, timestamps, message threading, tool progress and stale-load protection.

The current Chat surface includes a bounded message queue, reliable Stop, global keyboard shortcuts, tool execution/approval progress and screenshot viewing. Keep helpers transport-neutral and unit-testable. The client must ignore stale responses and use the bridge's typed error/event contract.

## 10. Verification

- Rust queue tests: per-session FIFO, bounded admission, duplicate IDs and cancellation.
- Gateway tests: route policy, modality/capability filtering, cooldown/quota, transient retry, failover and partial-output behavior.
- Host integration: scope validation, exactly-one terminal event, persistence and tool broker approval.
- UI tests: bridge envelope validation, stream-buffer UTF-8/bounds, stale-load guard, message threading, tool progress and conversation contracts.
- Windows acceptance: packaged WebView2 streaming, queue/Stop behavior, screenshot attachment and restart persistence.

A test file or source inspection is not a passing test. Record exact command, commit and environment in the root tracker.

## 11. خلاصهٔ فارسی

چرخهٔ Chat از IPC تایپ‌شده شروع می‌شود؛ درخواست وارد صف محدود همان Session می‌شود، Context ساخته می‌شود و Gateway واحد Provider را اجرا می‌کند. Kira تنها هویت فعال است. Memory و Emotion داخلی به Context کمک می‌کنند اما جایگزین Transcript نیستند. تصویر فقط به Route دارای Vision ارسال می‌شود و cache فریم به Conversation جاری محدود است. هر درخواست دقیقاً یک Terminal Event دارد و UI فقط با همان رویداد وضعیت busy/activity را آزاد می‌کند. Tool Call از Capability Broker و مسیر Approval عبور می‌کند.
