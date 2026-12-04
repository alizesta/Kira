# Android Core cache lifecycle

## Ownership and scope

Every Core-owned settings snapshot is keyed by `(account_id, device_id)`. Shared Memory and Character Profile snapshots are keyed by `(account_id, device_id, character_id, document_type)`. Revisioned reads and writes verify the authenticated Core account against the requested account scope before accessing the shared-document cache. A revision is monotonic: a payload change without a revision increase is rejected as a Core protocol violation.

## Conflict handling

- A dirty local Memory/Profile draft is never replaced by a background refresh.
- A revision conflict stores both local and authoritative remote payloads in a separate durable conflict row.
- Refresh and subsequent local saves stop while a conflict is unresolved.
- The owner must explicitly accept the remote version or retry the reviewed local version against the exact remote revision.
- A repeated conflict updates only the remote side of the conflict record; the local draft remains intact.
- Settings conflicts are stored separately from the clean settings snapshot and follow the same explicit-resolution rule.

## Retention and size bounds

Clean remote snapshots expire after 30 days. TTL pruning never deletes dirty shared-document rows or conflict records. Settings, shared documents and conflict payloads are bounded to 256,000 characters per payload by domain validation and SQLite constraints. The schema has one row per account/device/document key.

## Account switch and logout

When a login or registration changes the active Core account, and when Core logout completes, only clean remote snapshots for the previous account/device are invalidated. Dirty local documents and durable conflicts are retained for later review. Local transcripts, local memory, device/character preferences and provider credentials are not part of this cache cleanup.

`CoreAccountLifecycleCoordinator.clearRemoteSnapshots(accountId, deviceId)` is the explicit scoped cache-clear primitive. It has the same non-destructive behavior: it clears clean remote snapshots only. It is not a full application-data wipe and must not be labelled as one in UI.

## Transcript ordering

Device transcripts remain local and are ordered by persisted per-conversation sequence, not wall-clock timestamps. The SQLite repository reads pages newest-first for keyset pagination and returns each page in ascending sequence order. Turn IDs are idempotent within a conversation/role, and the chat context composer validates page scope and strictly increasing sequence before composing chronological model history. Core transcript pages remain read-only account data; they are not merged into or silently appended to the local Device transcript.

## Verification status

Unit tests cover dirty-draft preservation, stale revisions, same-revision payload mutation, conflict persistence/resolution, authenticated-account mismatch, account switching, logout, explicit cache clearing, and chronological history paging. Tests are authored but have not been run in this environment. SQLite migration execution, process-death behavior, live Core conflict semantics, and device-level verification remain phase-gate work.
