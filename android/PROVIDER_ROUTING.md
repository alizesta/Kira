# Android provider routing contract

## Scope and ownership

- Device-mode routes and encrypted credentials are scoped by account ID and device ID.
- Connected mode will implement the same ModelGateway contract through the canonical Core/Harness adapter; it must not run alongside the device gateway for one turn.
- Kira/Ren/Mika identity, conversation and session IDs travel with every ModelRequest.
- The provider registry is configuration, not an authorization system.

## Free-only policy

- Initial provider catalog: Gemini, OpenRouter and Mistral. A provider is eligible only when it currently exposes a verified free chat model; Mistral is presently configured as unsupported for free chat because its only previously allowlisted API model, Leanstral 26.03, was retired on 2026-06-30. Free moderation-only endpoints are not chat routes.
- A provider is selected explicitly before its API key is submitted. An unknown key is never probed against multiple providers.
- Gemini/Mistral use a narrow model allowlist. OpenRouter additionally requires input and output pricing to be exactly zero and a `:free` model ID.
- Unknown models, paid models, missing pricing and unsupported chat capabilities are ineligible.
- No hidden paid fallback exists. If refresh removes a selected model, that route is disabled rather than silently switching models.

## Routing and failure behavior

- Eligible routes require enabled state, a decryptable key, chat capability and verified-free status.
- Priority is deterministic: ascending configured priority, then provider ID.
- At most two routes are attempted per turn.
- Failover is allowed only for explicit HTTP 401/403/429 rejection or failures known to occur before request dispatch (DNS/connection establishment).
- Timeouts, TLS failures, generic I/O failures, HTTP 5xx, authorization errors and any failure after a text delta are not retried automatically because the provider may have processed the request.
- Redirects and OkHttp automatic connection retries are disabled. Timeouts and stream sizes are bounded.
- Flow cancellation cancels the active OkHttp call. API keys are never included in ModelRequest, ModelEvent or exception messages.

## Persistence

- Provider route metadata and verified-free model IDs are stored in SQLite under account/device scope.
- API keys are AES-GCM encrypted with a non-exportable Android Keystore key. Decryption/key invalidation fails closed and requires reconnect.
- Provider endpoints are fixed in the supported catalog; arbitrary base URLs are rejected.
- A successful refresh that returns zero eligible free models clears that provider cache and disables its selected route. A failed network refresh preserves the previous cache but never widens the allowlist.
- The model cache is an eligibility snapshot, not a guarantee of provider uptime or quota.
