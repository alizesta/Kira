# Settings and Secrets Architecture

**Status:** maintained architecture contract; implementation and verification status belong to the root tracker, SEC-001–SEC-024.  
**Related:** [Platform Migration History](PLATFORM_MIGRATION_HISTORY.md), [Architecture Reference](ARCHITECTURE_REFERENCE.md).

## 1. Ownership

Settings and Secrets are Rust-owned domains inside Kira's existing modular monolith.

- Application owns the Settings model, schema, validation, authorization ports, typed operations, revision rules, migration policy and domain errors.
- Host owns filesystem and Windows Credential Manager adapters, path selection and production composition.
- One Runtime constructs one Settings owner and injects its repository, vault, authorizer and event sink.
- Application consumers use a narrow read-only SettingsReader port. They do not receive a mutable SettingsService or unrestricted callback.
- Tauri is a thin command adapter; React uses the generated, versioned IPC contract.
- RouteRegistry owns provider endpoints, labels and routes. Settings must not become a second provider-metadata store.

Do not add another Settings service, process, database, event bus or cache with an independent source of truth.

## 2. Single-owner data map

| Data | Durable owner |
|---|---|
| Global and per-character preferences | Settings JSON through SettingsService |
| Schema, defaults and migrations | Rust Settings schema |
| Provider endpoints and routes | RouteRegistry |
| Provider credentials | Windows Credential Manager |
| Active character | Character profile registry |
| Credential availability | Derived from the active vault entry |
| Last provider validation | Bounded, non-secret status read model |

Credential targets are derived from explicit Settings fields: the built-in Google/Gemini key uses the sensitive `google_api_key` field and target `kira:provider:google`; custom provider keys use `providers.<id>.api_key` and target `kira:provider:<id>`; Tavily uses `kira:tavily`. The built-in Google credential is never registered as a custom RouteRegistry provider. Settings JSON must not retain plaintext, duplicate ciphertext, or a manually maintained configured flag after migration.

## 3. Concurrency and persistence

- Publish an immutable committed Settings snapshot.
- Readers clone the snapshot under a short read lock and perform validation, formatting and provider work after releasing the lock.
- One serialized writer validates, authorizes, stages and commits mutations.
- No filesystem, vault, network, event callback or user-supplied closure runs while a snapshot lock is held.
- Keep an opaque content ETag for compare-and-swap and a separate monotonic generation for event ordering. Never use an ETag as a sequence number.
- A successful logical write persists atomically, publishes the new snapshot and then emits the ordered change event.
- Failed writes change neither the published snapshot nor the event stream. No-op updates perform no disk write or event; batch updates use one commit.
- Backups are bounded by count, size and age. Preserve the newest verified recovery point and any backup needed by an incomplete migration. Use no-follow bounded reads and atomic publication.

The target machine must provide read/write p50/p95/p99, lock wait, vault lookup, file flush and event-to-UI latency before numerical performance budgets are claimed.

## 4. Secret contract

Local vault availability and remote provider validation are different facts:

- Availability: not configured, available, unreadable for this user, vault unavailable.
- Provider validation: unknown, accepted, rejected, rate-limited or unreachable.

The vault API is target-aware and limited to store, read and idempotent remove. Read returns a non-Clone, redacted, zeroizing SecretLease or one typed local-availability error. Secret material must not be returned as String, logged, serialized, placed in events or exposed to WebView.

Provider drivers acquire one request-scoped lease and drop it after the request/stream. Remove implicit GEMINI_API_KEY production fallback. Do not duplicate credential lookup to discover status.

The Windows Credential Manager adapter enforces the credential blob limit in bytes. Unsupported production platforms fail closed; there is no plaintext Settings-file fallback.

## 5. Provider connection tests

The UI sends only a provider ID. Host resolves the configured route and uses the same guarded transport, DNS pinning, proxy, redirect, TLS, timeout and egress policy as normal provider requests. Never accept arbitrary URLs or return response bodies, keys, headers or secret-bearing diagnostics. Responses are bounded and status-only.

## 6. Legacy DPAPI retirement and backup

The DPAPI compatibility reader was retired by SEC-014 (owner confirmed 2026-12-16). Legacy `dpapi:` ciphertext is never decrypted again:

1. A legacy field with a readable Credential Manager value leaves the vault value authoritative; the legacy field is preserved untouched.
2. A legacy field without a vault value is preserved verbatim and journaled `needs_reentry`; the user re-enters the credential.
3. The former built-in Google path `providers.google.api_key` and the dedicated `google_api_key` field share the journal identity `provider:google` and the existing built-in target. Startup migration recognizes the old alias, while provider reconciliation never treats Google as a custom provider.
4. Migrations never delete user data. Interrupted credential removals (`retiring`) still resume idempotently.

Secret backup/import is separate from ordinary Settings export. It requires explicit user action, authenticated encryption, a passphrase-derived key, strict bounds, all-or-nothing staging and zeroization. Ordinary Settings export never exports credentials.

Google backup entries are slot-aware: each of up to 1,024 keys is encrypted as an independent ordered entry, including the persisted disabled-key marker. Import accepts the legacy combined Google field, converts it to slots, read-back-verifies the complete replacement keyset, commits its marker, and retires the old target under one rollback-capable Vault transaction. The version-1 container remains compatible; its bounded entry count is 1,280 and its encoded size is capped at 4 MiB.

## 7. Security and acceptance

Protect against leakage through IPC, UI state, logs, events, crash records, diagnostics, exports, child-process environments and provider errors. A same-user malware/debugger compromise is outside the protection guarantee; do not claim the OS vault prevents it.

Acceptance requires schema/migration tests, no-op and batch-write tests, concurrent reader/writer ordering, vault contract tests against fake and Windows adapters, SecretLease lifetime/zeroization checks, network-policy tests, migration fault injection, Kira/Ren/Mika isolation, redaction canaries, and Windows owner-machine verification.

A source review or authored test is not a passing test. See the active tracker for exact implementation and execution status.

## 8. خلاصهٔ فارسی

Settings و Secrets مالکیت Rust دارند؛ Application قرارداد و منطق دامنه را نگه می‌دارد و Host مالک فایل و Credential Manager است. کلید داخلی Google/Gemini از فیلد حساس مستقل `google_api_key` به Target موجود `kira:provider:google` می‌رود و هرگز Provider سفارشی محسوب نمی‌شود. فقط یک Runtime و یک Writer مجاز است. خواندن از Snapshot تغییرناپذیر و با قفل کوتاه انجام می‌شود. کلیدها در Credential Manager و با Lease کوتاه‌عمر، غیرقابل Clone و Zeroize نگه‌داری می‌شوند. وضعیت نیاز به ورود مجدد DPAPI قدیمی از ناخوانایی واقعی Vault جداست. مهاجرت DPAPI فقط پس از نوشتن، خواندن مجدد و تأیید مقدار جدید اجازهٔ حذف مقدار قدیمی را دارد. وضعیت اجرا و تست فقط از ترکر فعال و شواهد واقعی استخراج می‌شود.