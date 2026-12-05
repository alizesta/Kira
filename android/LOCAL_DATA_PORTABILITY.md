# Android local data portability

## Scope and consent

`LocalDataPortabilityService` is available from `KiraContainer.localDataPortability`. Both export and import require explicit consent. The caller must tell the user that the export is **unencrypted JSON** and may contain private conversation text and long-term memories before collecting consent. SHA-256 detects modification; it does not provide confidentiality or authenticate the archive author.

Version 1 includes only:
- Device-mode conversation titles and messages for Kira, Ren and Mika
- Long-term local memories for those characters

It deliberately excludes:
- Provider API keys, encrypted provider credential rows and provider routes
- Core access/refresh tokens, account settings, shared documents and conflict snapshots
- Chat outbox entries and idempotency metadata
- Transient session memories, device identity and Android permissions

## Import guarantees

`preview(bytes, explicitConsent)` validates format/version, size and record limits, character/role values, field bounds and SHA-256 digest without writing to SQLite. The UI should display the returned counts and obtain a second explicit confirmation before calling import.

`importArchive(...)` is transactional and additive. It generates new session, conversation, message and memory IDs, so existing records are not overwritten. The archive UUID is recorded in `app_metadata`; importing the same archive again is a no-op. A failed transaction leaves no partial import. The caller must pass the active installation-scoped local account and device IDs.

## Recovery guarantees

The durable chat outbox is recovered once per account/device scope per process. `PREPARED` becomes `ABANDONED` (not dispatched); `IN_FLIGHT` becomes `UNCERTAIN` (dispatch may have happened). Neither state is replayed automatically. The process-level guard is recorded only after the SQLite recovery transaction succeeds, allowing a failed recovery attempt to be retried.

## Remaining acceptance work

- Add the SAF export/import screen with plaintext-export warning, preview counts and confirmation UX.
- Run migration, export/preview/import, duplicate-import, corrupted-archive and rollback tests against Android SQLite.
- Exercise force-stop/reboot recovery and verify that no outbox item is automatically replayed.
- Consider a separately versioned encrypted archive format before offering cloud sharing or automatic backups.
