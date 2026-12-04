# Core chat idempotency contract (AND-023)

## Current Android client behavior

Each Android chat turn gets a canonical UUID before any remote side effect. The UUID is used as the local durable outbox request ID, the ModelRequest.requestId in Device mode, client_request_id in the Connected /v1/chat/messages body, and the Idempotency-Key HTTP header in Connected mode.

The local outbox stores a request fingerprint and length—not message or selected-document text. PREPARED means dispatch has not started; IN_FLIGHT means a side effect may have started; COMPLETED stores response IDs/route metadata; UNCERTAIN means the client cannot know whether Core/provider processing completed; ABANDONED means the process died before dispatch; REJECTED records a known local rejection. Interrupted IN_FLIGHT requests become UNCERTAIN. No outbox state is replayed automatically.

## Required Core server behavior for exactly-once effects

A request header alone does not make an API idempotent. Core must implement this contract before Android may claim server-side duplicate prevention:

1. Scope an idempotency key by authenticated account, HTTP method, and canonical endpoint. A key must not collide across accounts or unrelated operations.
2. Validate the key as a canonical UUID and require it on POST /v1/chat/messages for idempotent clients.
3. Compute a canonical request digest covering conversation_id, character_id, content, attachment_ids, approved_screen_context, and device_id.
4. Atomically reserve (account_id, endpoint, idempotency_key) with the digest and processing state before dispatching the provider or writing chat effects. A database uniqueness constraint must serialize concurrent requests with the same key.
5. For the same key and same digest: if completed, return the previously stored HTTP status and response body without a second provider dispatch or transcript append; if still processing, return a typed in-progress response without starting another dispatch; if terminally failed before side effects, return the recorded failure.
6. For the same key but a different digest, return HTTP 409 IDEMPOTENCY_KEY_REUSED without dispatching or mutating chat state.
7. Commit the final assistant response, user/assistant transcript IDs, selected route metadata, idempotency result and terminal status in one database transaction after the provider response. A crash after provider completion but before this commit requires a durable server-side run/dispatch journal or reconciliation strategy; a client header alone cannot close that gap.
8. Echo client_request_id in the response and persist an account-scoped lookup/history filter so a client recovering an UNCERTAIN request can reconcile by key without sending content again.
9. Retain idempotency records at least as long as the maximum supported client recovery window. Expired keys must not silently permit a duplicate dispatch for a still-recoverable chat turn.

## Compatibility and release gate

The inspected Core API contract defines /v1/chat/messages request fields and responses, but does not document Idempotency-Key, client_request_id, durable deduplication, or a reconciliation lookup. Android sends the stable key as a request extension, but the server may ignore it today.

- Android does not automatically retry UNCERTAIN requests.
- Android does not claim exactly-once processing for Connected chat yet.
- Core server implementation, atomic/concurrency tests, crash-recovery tests and contract-version update are required before enabling manual retry/replay of an uncertain Connected send.
- Until then, users are told to inspect Core conversation history before manually sending the same message again.

## Required server tests

- Same key + same digest concurrently: exactly one provider invocation and one pair of transcript messages; callers receive the same completed response.
- Same key + same digest after response loss: prior response replayed, provider not invoked again.
- Same key + different digest: HTTP 409 and no side effect.
- Server crash after reservation but before dispatch: safe lease/claim recovery without concurrent dispatch.
- Crash after provider completion but before response commit: durable reconciliation without a second invocation where the provider/run journal permits.
- Account A key cannot read or collide with account B key.
- Response echo/history lookup resolves an Android UNCERTAIN outbox entry without re-sending content.