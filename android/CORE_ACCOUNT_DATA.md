# Android shared Core account data (AND-019)

## Connected repository

`HttpCoreAccountDataRepository` uses the AND-017 HTTPS-only `CoreJsonTransport` and the Keystore-backed access-token supplier. It exposes typed reads for:

- `GET /v1/account`: account ID, email, display name, linked identity labels and creation timestamp.
- `GET /v1/settings`: revisioned shared settings. Credential values are not read or cached.
- `PUT /v1/settings`: optimistic revision write; HTTP 409 is converted to a domain conflict and never silently overwritten.
- `GET /v1/characters`: only the built-in Kira/Ren/Mika profiles are returned to the Android character domain. Each profile retains its server revision and can be synchronized through the existing `CoreRevisionSyncCoordinator`.
- `GET /v1/conversations` and `GET /v1/conversations/{id}/messages`: typed, bounded account-wide history reads. Character filtering is performed locally because the current server implementation does not provide a reliable cursor/filter contract.

The app composition root exposes `coreAccountDataRepository(baseUrl)`, `coreAccountSettingsSync(baseUrl)`, and `coreRevisionSync(baseUrl)`. These factories share the same encrypted session store and hardened transport boundary as account authentication.

## Revisioned settings cache

Schema version 5 adds `core_account_settings`, keyed by account and device. The migration creates only the new table and preserves all existing local records. Cache writes are monotonic: an older server revision cannot overwrite a newer cached revision. Explicit invalidation is scoped to the exact account/device pair.

`CoreAccountSettingsSyncCoordinator` serializes refresh/save operations with a coroutine Mutex. A revision conflict triggers one authoritative read and returns both the local proposal and remote payload for explicit conflict handling; it does not merge or retry automatically.

Character profile and shared-memory documents continue to use the existing account/device/character/type revision cache. Device-only character preferences and local conversation transcripts are not written into Core shared data.

## Cursor pagination

The active branch now includes the Core service and OpenAPI contract with signed keyset pagination:

- Conversations are ordered by immutable `created_at DESC, id DESC`, with a maximum page size of 200.
- Messages are ordered by `created_at ASC, id ASC`, with a maximum page size of 500.
- Responses include `pagination_version: keyset-v1`, `has_more`, and an opaque `next_cursor` when another page exists.
- Cursors are HMAC-signed with the Core token secret and bound to the authenticated account plus the conversation endpoint/filter scope. Reuse across accounts, characters, conversations or endpoint types is rejected.
- The Android client sends only allowlisted query parameters, validates the pagination capability marker and cursor consistency, and exposes the next cursor to callers. The Connected chat view loads additional message pages only after an explicit user action.
- Older Core deployments that do not advertise `keyset-v1` remain detectable; the client reports their legacy fixed-limit behavior rather than pretending pagination is active.

The server implementation is source-integrated but not deployed or live-verified. Cursor validity depends on a stable `KIRA_TOKEN_SECRET`; rotating that secret invalidates outstanding cursors, which clients must handle by restarting pagination from the first page.

## History ownership and compatibility

Core conversation/message records remain separate typed remote documents. They are not inserted into the local `conversations`/`messages` tables because the Core response does not carry the Android-local session/device ownership fields required by those tables. No local history is overwritten, no automatic merge occurs, and no schema migration is needed for remote history reads.

## Verification boundary

Source review only. No Android Gradle/JUnit build, live Core server call, APK, emulator, device, or GitHub Actions run is claimed. The Phase 4 gate remains pending.
