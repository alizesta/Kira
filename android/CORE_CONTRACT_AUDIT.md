# Kira Core API and feature-parity contract audit

> Historical audit snapshot from 2026-12-04. For the current active-branch implementation and client comparison, see [CORE_OPERATIONAL_READINESS.md](CORE_OPERATIONAL_READINESS.md) and [ANDROID_WINDOWS_FEATURE_PARITY.md](ANDROID_WINDOWS_FEATURE_PARITY.md).

**Audit date:** 2026-12-04  
**Reference branch:** `feature/android-ai-assistant`  
**Reference commit:** `28bf4fa19bf45436578132acb05faa24471b2620`  
**OpenAPI:** `shared/contracts/kira-core-api-v1.yaml` — blob `34711a45c7dc5591f233162add8e481e10b745b0`  
**Feature parity:** `shared/contracts/feature-parity.json` — blob `01ea86bcbb1869a1881c7e07a42ff155e4763366`  
**Android Core client:** `android/app/src/main/java/ai/kira/mobile/data/remote/KiraCoreClient.kt` — blob `032075a11e6f7cecc0a0337e0784659fe01086df`  
**Backend:** `server/kira_core/app.py` — blob `cd652b699ab43f0a10c83362b76de6c731e44519`

This is a static comparison of the contract, server route declarations, Android client methods and feature-parity document. No OpenAPI validator, generated client, server test, Android build or live HTTP call was run.

## 1. Endpoint coverage

The OpenAPI contract declares 17 path templates covering health, authentication, account, settings, provider credentials, characters, conversations/messages, chat, memory, devices and sync. The Core service now implements signed keyset pagination for conversation/message reads; the remaining contract mismatches below are still open. The Android `KiraCoreClient` contains methods for the principal account/profile/settings/credential/conversation/chat/memory/device/snapshot/import operations; refresh is internal to its authenticated request path and health is not exposed as a client method.

This broad route coverage is useful, but route-name parity is not behavioral parity. The following discrepancies are verified in the actual request models and handler implementations.

## 2. Contract/server/client mismatches

| Contract area | Contract/client expectation | Actual backend behavior | Required resolution |
|---|---|---|---|
| Login device metadata | OpenAPI login request permits optional `device` metadata | `LoginRequest` contains only email/password; Pydantic ignores the extra field by default | Remove the unused field or implement device registration semantics explicitly |
| Chat device identity | OpenAPI and Android `sendMessage` include optional `device_id` | `ChatRequest` does not declare `device_id`; backend ignores it | Add validated device binding and ownership checks, or remove it from the contract/client |
| Approved screen context | Contract and client send `approved_screen_context` | Field exists in `ChatRequest`, but `_core_chat_sync` never consumes it | Do not claim screen context is integrated; define safe typed payload/provenance or remove until supported |
| Conversation pagination | OpenAPI and active Core service support signed `keyset-v1` cursor pages | Handler now uses `(created_at DESC, id DESC)`, validates account/filter-bound HMAC cursors and caps pages at 200 | Android client consumes explicit capability marker and continuation cursor; live server validation remains at phase gate |
| Message pagination | OpenAPI and active Core service support signed `keyset-v1` cursor pages | Handler now uses `(created_at ASC, id ASC)`, validates account/conversation-bound HMAC cursors and caps pages at 500 | Android client consumes continuation cursors and incrementally loads message pages; live server validation remains at phase gate |
| Chat attachments | OpenAPI accepts `attachment_ids`; Android client passes an array | Any non-empty list returns HTTP 501 | Mark unsupported in contract/client until storage, ownership, validation and retention are implemented |
| Rate limiting | OpenAPI documents HTTP 429 for chat | No application rate-limit implementation was found | Implement documented limits and consistent 429/error schema |
| Chat brain semantics | Contract says Core is the single shared Brain and performs routing/failover | Handler calls `HybridRouter` directly; no complete Harness Run, ToolRegistry/Skills, approval or Supervisor lifecycle | Reword as transitional Core chat or implement the canonical Harness API before claiming parity |
| Skills ownership | Feature-parity says shared Core owns `skills_library` | No Skill ORM model, Skills endpoint or Skills sync data appears in audited Core code | Add explicit Skills API/storage in a separate scoped design, or remove Core ownership claim until implemented |
| Snapshot scale | Contract describes account restore snapshot | Handler loads all account messages and embeds them in one response; no cursor/size bounds are specified | Add bounded snapshot pagination/streaming and size policy before large accounts |
| Import credential consent | Contract says each credential transfer is explicit opt-in | Optional `provider_credentials` are accepted inside the same import request | Preserve a separate explicit confirmation boundary in client UX and audit; consider a distinct endpoint/consent token |
| Error schema | Most operations have sparse response definitions | Backend returns multiple ad-hoc FastAPI error bodies and HTTP codes | Define common typed error envelope and document 401/403/404/409/422/429/5xx behavior |

## 3. Feature-parity document reconciliation

The parity JSON describes a two-native-client/one-shared-Core target. It is a useful product direction, but several statuses and ownership statements are not backed by the current Android/Core integration.

| Capability | Evidence in legacy Android source | Core/backend evidence | Recommended status interpretation |
|---|---|---|---|
| Account/session | AND-018 now wires account lifecycle and Keystore session storage; AND-019 adds authenticated account profile/settings reads | Auth/account endpoints exist | **Client integration present; live server and device acceptance pending** |
| Kira/Ren/Mika characters | AND-019 exposes profile listing and the authenticated revision-sync factory; existing character-keyed cache feeds context resolution | Account-owned profile API exists | **Shared profile client path integrated; live sync and phase gate pending** |
| Conversation/chat | AND-019 exposes bounded typed reads for Core conversations and messages; these remain separate from device-local transcript rows | Complete-response Core chat exists | **Shared history read path integrated; server cursor pagination is missing; Connected chat remains transitional** |
| Provider routes | Local provider discovery, free-model filtering and priority ordering exist | Shared settings and encrypted credential endpoints exist; Core router builds its own route view | **Local route manager present; shared account synchronization pending** |
| Memory | Local character-keyed memory exists | Account/character-scoped revisioned memory exists | **Local memory present; shared-memory adapter integration pending** |
| Voice | Shenava offline ASR and Gemini Live audio session source exist | No Core voice runtime endpoint | **Android-native voice source present; platform-specific acceptance pending** |
| Attachments | Local chat attachment support and encrypted local storage are present | Core rejects non-empty attachment IDs with 501 | **Device-local attachment path present; shared attachment support absent** |
| Screen context | Overlay assistant exists; no MediaProjection implementation was found in the audited Android file inventory | Chat field is currently unused | **Overlay is not proof of screen capture; screen context remains unimplemented** |
| Floating companion | Overlay service and settings UI exist | Core only shares character/account state | **Native overlay source present; platform acceptance/security review pending** |
| Skills | Local skill library and per-character assignments/connectors exist | No shared Skills model/endpoint | **Device-local Skills present; shared catalogue/sync absent** |
| AI coding workspace | No Android coding workspace found | No corresponding Core Run/agent contract | **Not implemented** |
| Local model runtime | No Android local LLM runtime found | Local models are device-scoped by design | **Not implemented** |
| Desktop/device tools | Read-only HTTPS connector execution exists | No canonical mobile capability/approval/Run API | **Narrow local connector feature only; general tool parity absent** |

The parity JSON should distinguish **source exists**, **locally integrated**, **Core-connected**, **Harness-connected**, and **device-accepted** states. A single `implemented/in_progress/planned` label hides materially different readiness levels.

## 4. Android Core client transport findings

The legacy Core client is a useful API adapter reference, but it is not release-hardened yet:
- Uses synchronous `HttpURLConnection` calls and `readText()` without a response-size bound or cancellation hook.
- Relies on default redirect behavior; it does not explicitly reject redirects.
- Accepts a base URL using a simple `startsWith("https://")` / `startsWith("http://127.0.0.1")` check rather than parsing and validating scheme/host structurally.
- Dynamic character/conversation identifiers are interpolated into URL paths without path-segment encoding.
- No request idempotency key is exposed for chat.
- Refresh is attempted on 401; on refresh failure the session is cleared. Concurrent refresh behavior is not coordinated across simultaneous requests.

These are transport-hardening items for AND-017, not a reason to discard the client.

## 5. Canonical contract decisions to preserve

1. Account identity is provider-independent; email/password is the initial method and Google linking must preserve the same Account ID.
2. Shared account state includes canonical character profiles, conversations, long-term memory, cloud credentials/routes, shared settings and device registry.
3. Microphone/speaker devices, local model endpoints, filesystem paths, OS permissions and screen-capture sessions remain device-local.
4. Provider secrets are never returned from read APIs; Core stores encrypted credentials and decrypts only in memory for routing.
5. Desktop migration is explicit and non-destructive; local source data remains until the user confirms successful import.
6. Windows and Android remain native clients; they share contracts and canonical domain ownership, not UI or OS adapters.
7. Connected chat must eventually use one canonical Harness execution path. Transitional `HybridRouter` chat must remain explicitly labelled until replaced.

## 6. AND-003 disposition

**Result:** route coverage and contract/parity discrepancies recorded.  
**Critical mismatches:** ignored device identity, unused approved screen context, missing pagination, unsupported attachments, undocumented rate-limit implementation, Skills ownership without API, and Core chat incorrectly described as full shared Brain/Harness behavior.  
**Files changed on target branch:** this audit document and Android tracker only.  
**Tests/validator/build/live API:** not run.  
**Next task:** AND-004 — build the Android application foundation (single composition root, module boundaries and lifecycle-aware startup).
