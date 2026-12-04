# Android local identity and persistence model

**Owner task:** AND-005  
**Database:** `kira_android.db`, schema version 5  
**Legacy database:** `kira_local_core.db` is not opened, altered or deleted by this implementation.

## Identity scopes

- `AccountId`: authenticated Core account or a device-local namespace.
- `DeviceId`: stable UUID stored in `app_metadata`; generated once per installation/database.
- `CharacterId`: closed set `kira`, `ren`, `mika`.
- `ConversationId`: unique conversation identity.
- `SessionId`: explicit context/session identity associated with one conversation.
- `MessageId`: unique message identity.

Device mode derives `AccountId("local:<device-id>")`. This prevents two devices' local records from colliding and does not pretend that local data belongs to a shared Core account. Core account linking/sync must be explicit and revision-aware.

## Tables

- `app_metadata`: installation-scoped device identity.
- `sessions`: account/device/character-scoped session lifecycle.
- `conversations`: account/device/character/session ownership and timestamps.
- `messages`: account/device/character/conversation/session-scoped transcript with stable IDs, per-turn idempotency key and monotonic per-conversation sequence.
- `device_preferences`: non-secret app/device-scoped preferences keyed by account, device and preference key. Credentials are never stored here; use Keystore-backed secret storage.
- `character_preferences`: character-scoped preferences keyed by account, device, character and preference key.
- `provider_models` and `provider_routes`: device/account-scoped verified-free model cache and route priorities; API keys are encrypted through the Android Keystore vault.
- `local_memory`: device-local SESSION and LONG_TERM entries. SESSION rows require a matching session and future expiry; LONG_TERM rows are character-scoped and sessionless.
- `core_shared_documents` and `core_shared_conflicts`: revisioned Core memory/profile cache and durable conflict snapshots, each keyed by account, device, character and document type. These tables are separate from device-only preference tables.
- `core_account_settings`: revisioned, non-secret shared account settings cache keyed by account and device; it never stores provider credentials or access tokens.

Composite foreign keys ensure a message's account/device/character/conversation/session match its parent records. Query APIs require account and device scope; conversation history is always requested with an explicit character/account/device context.

## Migration and preservation policy

- The new database uses a distinct filename, so the legacy database is preserved untouched.
- Schema version is explicit. Version 2 adds provider-route storage and per-turn message idempotency; version 3 adds local memory; version 4 adds revisioned Core shared-document cache and conflict snapshots. Upgrades are sequential and non-destructive; missing migrations fail closed.
- Downgrades fail rather than dropping tables or data.
- No destructive fallback, automatic legacy import or silent cross-account merge is allowed.
- Legacy import is a later explicit, previewable, non-destructive workflow after schema parity and owner approval.
- SQLite access is synchronous at the repository boundary. Callers must dispatch database work off the main thread; the initial Compose root does so with `Dispatchers.IO`.

## Scope not claimed

Local SESSION/LONG_TERM notes remain device-owned and are not the canonical shared semantic-memory engine. Core-shared memory and character-profile documents use revision-aware cache keys that include account, device, character and document type; device-only preferences remain in their separate tables. Core authentication/transport wiring and live synchronization are still deferred to AND-017/AND-018.
