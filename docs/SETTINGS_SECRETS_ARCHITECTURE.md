# Settings and Secrets Architecture

Status: target architecture and implementation contract, 2026-12-14.
Implementation tracker: `PROJECT_TRACKER.md`, SEC-001–SEC-024.
Scope: Rust-native Settings and Secrets inside Kira's existing modular monolith. This document refines ADR-002. It is a target specification, not a claim that the current implementation already satisfies it.

## 1. Architecture decision

Settings and Secrets are **Rust-owned domains**. The production product has one Rust Core, one Runtime authority and one replaceable React Web Shell. There is no Python implementation, second Settings service, parallel secret vault, extra process or new crate unless an independently measured boundary proves one is necessary.

The architecture is deliberately small:

- `kira_app::settings` owns the domain model, schema, validation, authorization ports, typed operations, revision rules, migration policy and domain errors.
- `kira_host` owns concrete filesystem and Windows Credential Manager adapters, Windows-only legacy DPAPI compatibility, path selection and production composition.
- The Runtime composition root constructs exactly one Settings owner and injects its repository, vault, authorizer and event sink.
- Application consumers such as Voice depend only on a narrow `SettingsReader` port defined in Application (for example typed `get_many` of non-secret settings). Host implements/injects that port. They never receive a mutable `SettingsService`, a Host concrete type or a generic callback that exposes the writer lock.
- Host IPC handlers use a separate typed Settings command facade for authorized mutations and provider-scoped secret access. The facade points to the same Runtime owner/snapshot; it is not a second store or service.
- Tauri is a thin native command adapter. React uses the typed Settings client and generated IPC contract. Neither layer owns persistence, provider routing, credential policy or direct filesystem access.
- `RouteRegistry` remains the single owner of provider endpoints, labels and routes. Settings/Secrets must not become a second source of truth for provider metadata; the vault entry is keyed by stable provider identity.

No domain code depends on React, Tauri, Win32 APIs, concrete filesystem paths or provider SDKs. Host adapters implement ports defined inward by the Application/Core.

## 2. Source audit: verified current state and concrete gaps

The following findings were checked against `new-main` source on 2026-12-14:

1. `SettingsService`, `SettingsRepository` and `SecretStore` exist, but `JsonFileSettingsRepository`, `DpapiSecretStore`/DPAPI FFI and the concrete `SettingsRuntimeService` are still colocated in `kira_app::settings`. This is a dependency-direction violation. SEC-016 moves those concrete adapters/composition to Host while retaining domain ports in Application. App Voice currently consumes the broad `SettingsHandle`; SEC-016/021 must replace that dependency with a narrow read port before the concrete handle moves.
2. `SettingsHandle::with` takes one exclusive `Mutex<Option<SettingsService<...>>>` for the whole callback. Host uses it for settings reads, Provider credential reads and other Runtime consumers. The Provider key lookup performs credential status/decryption while this global lock is held. Mutations can perform backup creation, full-file writes and flushes while holding the same lock. Consequently, independent readers can wait behind storage I/O and each other.
3. The current `SecretStore` API (`protect(plaintext) -> String`, `is_configured(protected)` and `with_secret(protected, closure)`) is ciphertext-oriented, cannot select a stable provider target, and has no credential-delete operation. SEC-003 replaces this with the typed target-aware vault contract; do not disguise a target ID as ciphertext.
4. `SecretLookup` returns `String`; Host copies decrypted key bytes into a new `String`; Provider key adapters trim and allocate another `String`; the Gemini driver holds that string while the request/stream runs. `SecretMaterial` clears one intermediate buffer, but it does not clear these later copies.
5. Provider key lookup and `unavailable()` are separate calls. When a key is absent/unreadable, the Provider may perform the same Settings/vault lookup twice to determine the failure state.
6. `GoogleKey` silently falls back to `GEMINI_API_KEY` after the Settings lookup. This is a second credential source that bypasses the common Settings/Secrets lifecycle and can make UI status disagree with the key actually used.
7. Local store availability and remote provider validation are represented together by `CredentialState`. "Unreadable for this Windows user" is a local vault condition; "rejected by provider" and "provider unreachable" are network outcomes. They must be distinct types and displayed as separate facts.
8. `SettingsService::get` reports a sensitive value as configured using `SecretStore::is_configured`. For DPAPI this checks the stored encoding shape, not whether the current Windows user can actually decrypt it. Status must represent the real vault outcome.
9. The current Settings repository creates and verifies a full backup on every ordinary commit, naming it from the previous revision. This creates unbounded backup growth and extra file reads/writes. In addition, `SettingsService::set` persists even when the value is identical; `set_many` already avoids a no-op commit.
10. The current `revision_of` is an FNV-1a 64-bit content fingerprint used as an optimistic concurrency token. It is not monotonic. `SettingsWriteResult.revision` and `SettingsChanged.revision` currently carry this token; a cache must not treat a larger numeric value as newer. SEC-018 must separate an opaque content/compare token (ETag) from a persisted monotonic commit generation for event ordering and stale-read rejection.
11. The SEC-002 connection-test primitive creates its own `ureq` client from a caller-supplied URL. The normal Gemini path uses the guarded provider transport/network policy. The probe must not become a second route around endpoint validation, DNS pinning, proxy policy, timeouts or redirect rules.
12. The current schema/IPC secret input allows up to 4096 characters/bytes, while the Windows Credential Manager generic credential blob limit is 2560 bytes. The vault adapter, Settings constant, IPC schema and UI validation must agree on a byte limit. Microsoft documents `CredentialBlobSize` as at most `CRED_MAX_CREDENTIAL_BLOB_SIZE = 5 * 512` bytes: [CREDENTIALW](https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw).
13. `kira_app::voice::SettingsVoiceProfileProvider` currently consumes the generic `SettingsHandle<A>` and calls its unrestricted `.with` closure. Moving the concrete Runtime/repository/vault adapter into Host must not make Application depend on Host. Application needs a narrow, object-safe Settings read port; Host implements that port using the same immutable committed snapshot.

These are implementation gaps, not reasons to introduce another runtime or a service layer.

## 3. Ownership and storage map

| Data | Single durable owner | Consumers |
|---|---|---|
| Global and per-character preferences | Settings JSON repository through SettingsService | Core services and UI read models |
| Settings schema/defaults/apply modes | Rust SettingsSchema | SettingsService and Settings UI catalog |
| Provider endpoints, labels and routes | Host RouteRegistry / provider registry | Planner and ModelGateway |
| Provider API key | Windows Credential Manager target `kira:provider:<provider-id>` | The matching provider driver, per request |
| Tavily API key | Windows Credential Manager target `kira:tavily` | Research/News adapter that needs it |
| Active character identity | Character profile registry, not Settings | Settings projection and character-scoped operations |
| Credential availability | Derived from the active vault entry; never a persisted duplicate | Settings UI and provider access |
| Last provider validation result | Bounded, non-secret connection-status read model | Settings UI/Diagnostics |

After migration, Settings JSON contains no plaintext key and no DPAPI ciphertext. It must not persist a second copy of provider metadata or a manually-maintained `configured` flag that can diverge from the vault. A stable credential target is derived from the validated provider ID; if a reference is persisted for compatibility, it is metadata only and must be verified against that ID.

The DPAPI blob in the current Settings file is a legacy migration source only. The Application domain does not know DPAPI or Credential Manager.

## 4. Runtime structure and dependency direction

```text
React Settings UI
  └─ typed Settings client / generated IPC
       └─ thin Tauri command adapter
            └─ kira_host composition and authorization
                 ├─ kira_app::settings::SettingsService
                 │    ├─ SettingsSchema / validation / migrations
                 │    ├─ SettingsReader port (used by App Voice)
                 │    ├─ SettingsRepository port
                 │    ├─ SecretStore / SecretLease ports
                 │    ├─ SettingsAuthorizer port
                 │    └─ revisioned change notifications
                 ├─ Host typed Settings command facade
                 ├─ Host JSON SettingsRepository adapter
                 ├─ Host Windows Credential Manager adapter
                 └─ Host legacy DPAPI migration adapter
```

All adapters are injected into one Runtime-owned Settings service. No feature creates a second writer or opens `settings.json` directly. Application consumers such as Voice receive only the Application-defined read port, implemented by Host over the same committed snapshot; Host IPC receives typed commands, not arbitrary mutable closures. Tests inject in-memory repository/vault fakes through the same contracts used by production.

Keep this as a modular monolith. Do not create a separate Settings process, Settings microservice, vault process, or additional Cargo crate solely to create a visual layer boundary.

## 5. Concurrency and performance contract

The current global Settings mutex is not the target design. Preserve single-writer correctness without serializing every read behind disk I/O.

### Read path

- Publish an immutable Settings snapshot after each successful commit. Keep two independent version values: (1) a SHA-256 content ETag used only for compare-and-swap against unexpected external file changes; (2) a persisted monotonic `settings_generation` stored in a reserved top-level metadata field in the same JSON document, incremented exactly once per successful logical commit and used for event ordering and stale-read rejection. Legacy files without the field start at generation 0. The generation is never user-editable and is stripped from ordinary exports/imports. Never compare the ETag numerically. Expose a narrow object-safe `SettingsReader` port in Application (at minimum typed `get_many` and read-only catalog access); Host implements it over the committed snapshot so App Voice does not depend on Host or a concrete mutable `SettingsHandle`.
- Readers clone an `Arc` to the current snapshot under a very short standard-library read lock, then release the lock before validation, formatting, provider calls or other work.
- Read-only operations (`get`, `get_many`, catalog/search, active-character projection) use the immutable snapshot and never take the writer lock.
- No filesystem access, Credential Manager calls, DPAPI calls, network calls, event callbacks or user-supplied closures execute while a snapshot lock is held.
- Secret lookup reads the credential reference/identity from a snapshot, releases the snapshot lock, then accesses the vault. It never keeps the Settings lock while decrypting or using a key.
- Do not add a cache with an independent source of truth. The published snapshot is a read model of the committed Settings document and is replaced atomically by revision.

### Write path

- Exactly one serialized writer owns Settings mutations and the repository commit sequence. Keep it behind a typed Host command facade; remove the unrestricted public `SettingsHandle::with(&mut SettingsService, callback)` escape hatch after all call sites are migrated.
- Each mutation validates and authorizes the complete operation, stages a new document, checks the expected ETag, writes `settings_generation + 1` into the staged document, persists atomically, publishes the new immutable snapshot and only then emits change events carrying the monotonic generation.
- Failed validation, authorization, backup, serialization or disk commit changes neither the published snapshot nor the event stream.
- A no-op preference update returns the current revision without file I/O or a change event.
- Batch operations use one repository commit and one revision. Do not write once per field for a single logical form submission.
- No arbitrary callback is accepted while a writer lock is held. Event publication and external consumers run after the commit and after releasing internal locks.
- Lock order is explicit and one-way: Settings writer → repository/vault operation. No adapter or callback may call back into Settings while an internal Settings lock is held.

A dedicated writer thread/queue is not the default. Add one only if target-machine measurements prove synchronous Host persistence violates the agreed interaction budget. If introduced, it must be a single bounded writer queue with backpressure, cancellation semantics and exactly one durable writer—not an unbounded async task per setting.

### Required measurements

Use OPT-036 plus SEC-021 to record read/write p50/p95/p99, lock wait, vault lookup duration, file serialization/flush duration and event-to-UI refresh lag on the owner Windows machine. Include concurrent reads while writes and migrations are active. Do not invent latency budgets before measuring the target machine; once agreed, enforce them in the acceptance record. A fast average must not hide a high p95 or stalled reader.

## 6. Settings domain contract

1. One schema authority defines version, defaults, type, scope (global/character), bounds, choices, dependencies, sensitivity and apply mode.
2. Migrations are deterministic, ordered, idempotent and forward-only. A future schema fails closed; it is never overwritten by an older build.
3. One Runtime-owned writer is responsible for validation, authorization, revision checks, persistence and change events.
4. Kira, Ren and Mika settings are character-scoped and isolated. Active-character identity remains owned by the profile registry; Settings exposes a projection only.
5. Events contain metadata only (key, character, apply mode and monotonic generation). They are emitted after commit. Consumers reject stale generations and refresh read models without losing newer local input. The content ETag is only for compare-and-swap and is never used as an ordering sequence. `settings_generation` is internal metadata: it is excluded from the Settings catalog, `settings.get`, ordinary exports and untrusted imports.
6. Import/export of ordinary Settings never imports, exports or replaces credential material. Import preserves the currently installed credentials by stable ID and rejects malformed/ambiguous secret-bearing structures.
7. The React Settings page renders the schema catalog and calls typed clients. It does not own domain validation, provider policy or persistence.
8. The JSON Settings document remains the canonical ordinary-preference store. Do not replace it with SQLite merely for architectural fashion.

## 7. Secret model and lifecycle

### Distinct state types

Do not use one enum for unrelated local and remote facts:

- `CredentialAvailability`: `not_configured`, `available`, `unreadable_for_this_user`, `vault_unavailable`.
- `ProviderValidation`: `unknown`, `accepted`, `rejected_by_provider`, `rate_limited`, `unreachable`.

A provider's 401/403 response is a validation result, not proof that the vault cannot read the key. A timeout or 5xx is not an invalid credential. UI may show both availability and last validation result, with a timestamp, without persisting stale network state as vault truth.

### Storage

- Production Windows storage is Credential Manager generic credentials, using stable targets `kira:provider:<validated-id>` and `kira:tavily`. The target is a typed `CredentialTarget` derived from a validated provider ID or a fixed built-in credential kind; callers cannot pass arbitrary target strings.
- The final `SecretStore` port is target-aware and has only three operations: `store(target, SecretBytes)`, `read(target) -> SecretLease`, and idempotent `remove(target)`. `read` returns one non-Clone lease or one typed local-availability error; the UI status path reads and immediately drops the lease rather than having a weaker `exists` check. Both `SecretBytes` and `SecretLease` are redacted-Debug, non-Clone wrappers backed by zeroizing memory. No method returns ciphertext or plaintext as a `String`.
- The Credential Manager adapter exists only in Host and is compiled only on Windows. The same contract suite runs against an in-memory fake and the real Windows adapter.
- Settings JSON does not store a duplicate credential target or manually-maintained `configured` flag; the target is derived from the validated credential owner. Only a temporary migration journal may record a target and migration stage, never key material.
- Unsupported production platforms fail closed; there is no plaintext Settings-file fallback.
- Credential Manager is scoped to the Windows user/logon context. Moving data to a different Windows account can require key re-entry; explain this explicitly instead of reporting a false "missing" or generic auth error.
- The adapter enforces the Windows blob limit in **bytes**, not Unicode characters. The Settings constant, JSON schema, IPC schema and UI all use the same validated UTF-8 byte limit. No chunked credentials.

### Secret bytes and lifetime

- Define a non-Clone, non-Serialize, redacted-Debug `SecretLease` backed by `zeroize::Zeroizing<Vec<u8>>` (or an equivalent reviewed primitive). It is created only after vault retrieval and is dropped/zeroized immediately after the provider request/stream finishes or fails.
- Provider lookup is one operation that returns either a `SecretLease` or one typed local availability error. It must not call the vault once for the key and again to discover the error state.
- Provider drivers do not retain credentials on the driver, cache them across requests, convert them into long-lived `String` values or clone them into application state. Validate UTF-8 once only where an HTTP header requires it; keep the lease alive until the request/stream has completed.
- The HTTP library may internally copy a header while a request is active; the application must not create additional uncontrolled copies, and the request object must be dropped before the lease is zeroized.
- The Settings input field necessarily contains the user-entered value transiently. It is sent one-way to Rust, cleared immediately after submit whether success or failure, and cleared again on component unmount, dialog close or provider-target change. Provider create/edit drafts follow the same rule; clearing only on successful save is insufficient. The value is never re-read from Rust, never stored in localStorage, and never echoed in IPC responses, events, error text or diagnostics. On Rust receipt, use a typed secret request path, minimize copies and clear mutable buffers where ownership permits. Do not claim the initial WebView input itself never exists.
- Remove implicit `GEMINI_API_KEY`/ambient environment fallback from production credential resolution. All production provider keys use the same SecretStore lifecycle. Any developer-only override must be explicit, visibly enabled, non-persistent and unavailable in packaged production builds.
- Never put a secret in Debug output, telemetry, event payloads, panic messages, support bundles or URL query parameters.

### Provider lifecycle

Create, replace, test and remove operations use the same validated provider identity. Provider metadata/routes are owned by RouteRegistry; key material is owned only by SecretStore. Cross-store operations are an idempotent saga because Credential Manager and `providers_user.json` cannot share one transaction.

For removal: mark the provider as pending retirement, retire the credential, finalize registry deletion, then clear the operation marker. On startup, reconcile interrupted operations deterministically. If any step fails, preserve enough metadata to retry or restore; never leave an invisible orphan credential or silently delete a provider definition whose key retirement failed.

## 8. Provider connection test

The existing SEC-002 `ureq` probe is only a primitive and must not ship as an independent network path.

- UI supplies only the provider ID. It cannot supply an arbitrary URL, header name, redirect target or credential value.
- Host resolves the configured provider through the same validated provider registry used by ModelGateway.
- Connection validation reuses the provider's guarded HTTP transport and the same network egress policy, DNS pinning, proxy policy, endpoint allowlist, TLS rules, timeout and redirect behavior as normal inference.
- The probe performs the lightest authenticated operation supported by that provider. It does not request or return model content unless the provider's protocol requires a minimal metadata response.
- Response is bounded and status-only: provider ID/label, validation state, HTTP status, safe provider reason code and checked-at timestamp. Never return response body, request URL, authorization header or API key.
- Cancellation and timeout are bounded. Tests cover success, 401/403, 429, 5xx, connection failure, DNS rebinding/blocked destination, redirect, timeout, malformed response and secret canaries.

Do not create a second generic HTTP stack for one button.

## 9. Persistence, backups and recovery

- Normal preference writes use validated JSON, revision checks, unique temporary files, flush, atomic replacement and the platform's required directory durability semantics.
- Do not create an unbounded full-file backup for every slider or preference update. Maintain a bounded last-known-good recovery set plus an immutable pre-migration backup for each schema migration. Define and test retention by count/size/age. Corrupt source bytes are preserved before recovery.
- Migration backup must be verified before a destructive schema transition. Recovery never silently resets the document. The UI/Diagnostics receives a safe notice when defaults or a backup were restored.
- No-op updates do not write. Batch updates commit once. Large imports are validated and staged completely before mutation.
- File I/O is Host-owned. Repository tests inject write/flush/rename failures and process interruption; tests prove the original file or a verified recoverable copy remains.
- Do not prune the only backup needed to reverse an incomplete migration. Retention cleanup runs only after a newer verified recovery point exists.

## 10. DPAPI-to-Credential Manager migration

Credential Manager and Settings JSON do not share an atomic transaction. Migration is an explicit recoverable saga:

1. Inventory every sensitive key and its exact legacy format/owner.
2. Read the original DPAPI value without modifying it.
3. Decrypt only under the current Windows user through a Host-owned `LegacySecretReader`. An unreadable value is preserved and marked `unreadable_for_this_user`; never replace it with empty text.
4. Write plaintext into the new Credential Manager target through `SecretStore::store` using a bounded, zeroized `SecretBytes` value.
5. Read the new credential back through `SecretStore::read` and compare the bytes in constant time, then immediately drop the verification lease.
6. Commit versioned migration metadata with an atomic revision-checked Settings write.
7. Only after the verified metadata commit may the old DPAPI field be retired.
8. Startup resumes any interrupted stage idempotently. A retry never overwrites a newer credential or loses the only recoverable copy.
9. Keep the legacy DPAPI reader until owner-machine migration, backup and restore are explicitly accepted. Remove it only in SEC-014.

Fault-inject every boundary: decrypt failure, vault write failure, read-back mismatch, Settings commit failure, process termination before/after each marker, duplicate retry, rollback and two credentials with different outcomes.

## 11. Backup and restore of credentials

Secret export is separate from ordinary Settings export and requires explicit user action:

- Versioned authenticated file format.
- Argon2id-derived key with documented, versioned parameters and AES-256-GCM authentication.
- Strict file/entry/size limits, stable provider IDs and all-or-nothing import.
- Import stages the complete set, validates identities, re-protects into the active vault, reads back/verifies each item and commits metadata only after every item succeeds.
- Plaintext, passphrase and derived-key buffers are zeroized. No passphrase is persisted or logged. A wrong passphrase or corrupt file changes nothing.

## 12. Security boundary and threat model

Protected: accidental disclosure through Settings reads, IPC responses, events, logs, traces, error messages, support bundles, export/import, diagnostics, child-process environments and WebView readback; unauthorized secret mutation; malformed IDs/values; partial migrations; corrupt persistence; cross-character leakage; network redirect/egress bypass.

Not protected: malware or a debugger already executing with the same Windows user's privileges can generally access that user's Credential Manager entries or process memory. Physical access to an unlocked session is also out of scope. Do not claim the OS vault prevents same-user malware.

Least privilege is enforced at the Core boundary. The WebView never receives a read-secret operation. The Settings editor may submit a new secret, but can only receive state/presence and safe errors back.

## 13. Required verification

### Contract and unit tests
- Settings schema validity, every supported migration, future-version rejection, no-op writes, batch atomicity, ETag compare-and-swap, monotonic generation across restart, and typed error mapping.
- Same SecretStore contract suite against memory fake and real Windows Credential Manager.
- SecretLease zeroization/lifetime, non-Clone behavior, redacted Debug, no double lookup and no ambient environment fallback.
- Provider validation state distinct from local vault availability.
- Credential Manager size/encoding boundary tests in bytes across Rust, IPC and UI.

### Concurrency and performance
- Parallel read benchmark while a writer performs persistence; reads must continue from the last committed immutable snapshot.
- Concurrent writes prove serialized generation order, no lost update, one generation per logical commit, no duplicate event, restart continuity, no generation regression on import and fail-closed stale ETag.
- Benchmark Settings reads, provider vault lookup, set, set_many, file commit/flush, backup/recovery and end-to-end UI update with p50/p95/p99.
- Verify no-op updates produce zero writes/events; backups remain inside the configured retention limit after a large mutation campaign.
- Measure on the target Windows machine before claiming latency budgets or absence of bottlenecks.

### Security and integration
- Canary scans across Settings, IPC, logs, events, diagnostics, crash records, provider request errors, exports and support bundles.
- Provider connection test uses the same guarded network transport; blocked destinations and redirects cannot bypass normal provider policy.
- Migration fault injection and restart/recovery against a disposable copy of real-format Settings data.
- Kira/Ren/Mika scope tests; no data deletion or destructive migration without a tested backup/restore path.
- Rust fmt/check/test/clippy, Host integration, UI typecheck/contracts/build, and Windows-only real vault migration smoke. No GitHub Actions unless the owner explicitly requests them.

## 14. Explicit non-goals

- No Python Settings/Secrets, PyO3 bridge or parallel implementation.
- No second Settings service, Settings database rewrite, microservice or independent event bus.
- No additional cache with its own truth, unbounded worker queue or per-setting background task.
- No Tauri Stronghold adoption without a concrete requirement and comparative review.
- No automatic cloud sync or credential replication across Windows accounts/devices.
- No DPAPI/legacy deletion before verified migration and owner acceptance.
- No performance optimization without measurement.

## 15. Ordered implementation dependencies

The canonical queue is in `PROJECT_TRACKER.md`. The current dependency intent is:

1. Inventory all settings/secret fields and ownership (SEC-015).
2. Move concrete repository/vault/runtime composition into Host and inject ports (SEC-016).
3. Establish bounded, read-optimized concurrency and typed secret lifetime (SEC-021/022).
4. Harden validation and recovery policy (SEC-005/009/024).
5. Implement the Windows Credential Manager adapter behind SecretStore (SEC-003).
6. Implement crash-safe DPAPI migration and provider lifecycle reconciliation (SEC-017/004/012/020).
7. Wire authorized settings maintenance and passphrase backup/import (SEC-010/008).
8. Integrate safe connection testing through the normal guarded provider transport (SEC-023/002).
9. Complete WebView isolation, provider status UI, revision/cache consistency and cross-character/concurrency tests (SEC-007/011/018/019).
10. Complete canaries/Diagnostics redaction and retire DPAPI only after owner-machine acceptance (SEC-013/006/014).

A later task cannot bypass a coding prerequisite. Independent tests may be authored early but cannot be used to mark implementation complete.

## 16. Settings/Secrets 10/10 exit gate

This subsystem can be scored 10/10 only when every SEC task is verified; concrete adapters respect inward dependencies; readers are not serialized behind storage writes; no unbounded backup growth or avoidable no-op write remains; credential bytes have a bounded, zeroized lifetime; there is one credential source and one provider metadata owner; connection checks cannot bypass network policy; migrations and restore survive fault injection; Kira/Ren/Mika remain isolated; canary scans find no leakage; target-Windows vault evidence and performance distributions are recorded; no unresolved critical/high issue remains; and an independent reviewer signs off.

A source-only audit, documentation change, compile pass or average benchmark is not sufficient. No architecture is honestly "bug-free" by declaration: the 10/10 result is earned by invariants, adversarial tests, measured performance and review evidence.
