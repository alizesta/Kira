# Settings and Secrets Architecture

Status: target architecture and implementation contract, 2026-12-14.
Scope: Rust-native Settings and Secrets for Kira's existing modular monolith. This document refines ADR-002 and is implemented only through SEC tasks in `PROJECT_TRACKER.md`.

## 1. Architectural decision

**Settings and Secrets are Rust-owned domains.** The installed application has no Python runtime; neither domain may be implemented in Python or duplicated in the React/Tauri shell. Keep one Rust Core and one Runtime owner. Do not add a process, service, crate or vault framework unless a measured or security requirement proves it necessary.

- `kira_app::settings` owns the domain model, schema validation, setting scopes, revision semantics, authorization ports, migration policy, typed errors and the `SettingsService`.
- `SettingsRepository` is the persistence port. The production Host adapter owns filesystem paths, bounded reads, atomic replacement, backup/recovery and platform-specific file behavior. The concrete repository must not remain in the Application crate.
- `SecretStore` is the OS-vault port. The production Windows Host adapter owns Credential Manager API calls. The Application domain must not depend on Win32 APIs or a concrete vault.
- The Runtime composition root constructs exactly one Settings service and injects its repository, secret store, authorizer and event sink. No feature or UI component constructs a second writer.
- Tauri commands are thin adapters. The React shell uses the typed Settings feature client and generated IPC contract; it never reads the settings file or calls a provider SDK directly.

## 2. Current implementation facts

Verified in current source:

- `kira_app::settings::SettingsService` is the single writer for schema-versioned global and per-character settings.
- `SettingsRepository` has load, optimistic-revision commit and corrupt-document preservation operations. The concrete `JsonFileSettingsRepository` currently remains in `kira_app::settings`; SEC-016 must move this filesystem adapter to Host while preserving its on-disk behavior.
- `SecretStore` already defines protect, presence and closure-scoped secret consumption. The concrete `DpapiSecretStore` and DPAPI FFI also currently remain in `kira_app::settings`, storing `dpapi:<base64>` values inside `settings.json`; SEC-016 moves this legacy platform adapter to Host.
- Production `SettingsRuntimeService` currently hardcodes both `JsonFileSettingsRepository` and `DpapiSecretStore` inside the Application module; SEC-016 moves concrete composition to Host and injects the ports into the one Runtime-owned Settings service.
- Secret access is provider-scoped; IPC returns presence/status rather than a secret value; exports redact secret fields; provider removal retires its Settings subtree.
- Credential state codes and a provider connection-probe primitive have been added. SEC-002 is not complete until the probe is safely wired through Host/IPC/UI and its tests run.
- Existing code has versioned Settings migrations through schema v12, revision checks, staged writes, change events and Settings tests. The remaining work is to prove backup/recovery, migration crash-safety, cache consistency and Windows vault behavior on the current checkout.

These facts are a baseline, not a claim that the target architecture is already complete.

## 3. Target module and dependency boundaries

```text
React Settings pages
  └─ typed Settings client / generated IPC contract
       └─ Tauri Settings command adapter (thin, allow-listed)
            └─ kira_host composition + Settings handlers
                 ├─ kira_app::settings::SettingsService
                 │    ├─ SettingsSchema / validation / migrations
                 │    ├─ SettingsRepository port
                 │    ├─ SecretStore port
                 │    ├─ SettingsAuthorizer port
                 │    └─ revisioned SettingsChanged events
                 ├─ Host JSON SettingsRepository adapter
                 └─ Host Windows Credential Manager SecretStore adapter
                      └─ Windows Credential Manager
```

Dependency direction is inward: Application defines ports; Host implements filesystem/OS adapters; Tauri and React consume the canonical IPC contract. Application/domain code must not import Tauri, React, Windows APIs, filesystem paths or provider SDKs.

No Python Settings/Secrets implementation, PyO3 bridge, second settings file, parallel cache authority or second Runtime is permitted.

## 4. Settings domain contract

The Settings domain must provide:

1. One schema authority with version, defaults, type, scope (global/character), validation bounds, choices, dependencies, sensitivity and apply mode.
2. Version-by-version, deterministic and idempotent migrations. Unknown future versions fail closed.
3. One Runtime-owned writer. Mutations validate and authorize before persistence; optimistic revision checks reject stale writes.
4. Atomic persistence with a pre-migration backup, durable flush/replace, bounded recovery and a visible recovery notice. Corrupt bytes are preserved; never silently reset.
5. Character-scoped reads/writes that cannot leak between Kira, Ren and Mika. Active-character identity remains owned by the profile registry, not duplicated in Settings.
6. Revisioned change events emitted only after a successful durable commit. Consumers invalidate or refresh read models by revision; failed commits publish nothing.
7. Import/export that preserves existing secrets and never imports credential material from an untrusted Settings document.
8. Typed IPC envelopes and generated TypeScript contracts. UI receives public metadata and non-secret values only.

The existing JSON document remains the canonical Settings store for ordinary preferences. Do not move all preferences to a database merely to make the architecture appear more sophisticated.

## 5. Secrets domain contract

### Storage and ownership

- Windows Credential Manager generic credentials are the production vault, with stable targets `kira:provider:<provider-id>` and `kira:tavily`.
- `settings.json` stores only non-secret metadata such as provider identity, configured state and a credential reference. It must not contain plaintext keys or DPAPI ciphertext after migration is accepted.
- The Windows adapter is compiled only for Windows. Tests use an in-memory fake implementing the exact same `SecretStore` contract. Unsupported production platforms fail closed; no plaintext/file fallback.
- Credential Manager is user-scoped. It does not make secrets portable across Windows accounts or machines. The product must explain that limitation and provide deliberate passphrase export/import if portability is required.
- The Application layer knows only `SecretStore`; it does not know Credential Manager, DPAPI, Win32 types or credential target naming.

### Plaintext lifetime and API

A user-entered key necessarily travels one way from the password input to Rust over the local IPC request. After receipt:

- Rust validates and protects it immediately; the IPC response contains only a boolean/state, stable error code and revision.
- Never return a secret value to WebView, React state after submission, localStorage, events, diagnostics, exports, logs, panic messages or error strings.
- No `settings.get_secret`, key-read IPC command, debug formatting or secret-bearing approval summary.
- Providers receive bytes only inside a narrow closure for the duration of the outbound request. Use `zeroize::Zeroizing` (or an equivalently reviewed primitive) for plaintext/key buffers and avoid unnecessary String copies.
- Trim permitted surrounding whitespace/BOM, reject control characters and enforce a documented maximum length before storage/use.
- Do not claim that Rust prevents same-user malware from accessing a user-scoped OS vault. That threat is explicitly out of scope.

### Credential state machine

One shared typed state is used by Providers, Host, IPC and UI:
`not_configured`, `configured`, `unreadable_for_this_user`, `rejected_by_provider`, `provider_unreachable`.

A status query must not disclose the key, request URL, authorization header or response body. HTTP 401/403 indicate rejection; 429 indicates the credential was accepted but rate-limited; transport/timeouts and non-auth server failures are not mislabeled as invalid credentials.

### Lifecycle

Provider create/update/test/remove, Tavily, migration, re-protection and backup/import must use the same SecretStore path. Removing a provider must not leave an orphan credential; failure must not silently delete provider metadata or user data. All transitions are idempotent and report typed outcomes.

## 6. Cross-store migration and crash recovery

Credential Manager and `settings.json` cannot participate in one atomic transaction. DPAPI migration is therefore a small, recoverable saga, not a best-effort sequence:

1. Inventory every sensitive key and its current storage format before migration.
2. Read the legacy DPAPI value without modifying it.
3. Decrypt under the current Windows user. If it is unreadable, preserve it and expose `unreadable_for_this_user`; never overwrite it with an empty value.
4. Write the plaintext to the new vault target, then read it back and compare in constant time.
5. Persist a versioned migration marker/state and update the Settings metadata using an atomic revision-checked commit.
6. Only after verified metadata commit may the legacy value be retired. Keep the DPAPI reader behind a compatibility flag until the owner machine confirms migration.
7. On interruption at any point, startup resumes idempotently. It must not duplicate, lose or silently replace a credential.

Tests must cover decryptable, undecryptable, already migrated, write failure, read-back mismatch, Settings commit failure, process interruption at every boundary, retry and rollback. Never delete or overwrite the user's only recoverable copy.

## 7. Backup and restore

Optional secret export is an explicit user action and separate from ordinary Settings export:

- Versioned file header and authenticated format.
- Argon2id passphrase derivation with reviewed parameters and AES-256-GCM authenticated encryption.
- Strict input/file size limits, authenticated failure, no partial import.
- Import stages all entries, validates identities, re-protects into the active OS vault, verifies read-back and commits metadata only after every entry succeeds.
- Plaintext and derived-key buffers are zeroized. No secret is exported by default; no passphrase is logged or persisted.

## 8. Required security and reliability tests

- Same SecretStore contract suite against fake and real Windows adapter.
- Canary values scanned across Settings get/set responses, events, provider errors, logs, crash evidence, diagnostics/support bundles, exports, IPC traces and WebView-visible state.
- Adversarial tests for malformed/oversized values, control characters, invalid provider IDs, duplicate credential refs, orphan cleanup, corrupt Settings documents, stale revisions, cross-character access and unauthorized operations.
- Migration fault injection at every cross-store boundary and restart/retry.
- Settings tests for schema upgrades, backup restore, corruption recovery, revision ordering, cache invalidation and Kira/Ren/Mika isolation.
- Run Rust formatting, focused crate tests, Host integration tests, UI contract/typecheck/build and Windows-only Credential Manager/DPAPI migration tests. Report any unavailable target-hardware test as unrun; do not mark it passed.

## 9. Ordered implementation dependencies

The canonical queue is in `PROJECT_TRACKER.md`. The high-level order is:

1. Inventory all settings/secret fields, owners, readers, writers and migration formats.
2. Make Runtime composition inject SettingsRepository and SecretStore; keep one owner.
3. Harden Settings persistence/schema recovery and secret byte handling.
4. Implement and contract-test the Windows Credential Manager adapter.
5. Implement the crash-safe DPAPI-to-vault migration protocol and execute migration.
6. Unify all credential sources (including Tavily) and provider lifecycle.
7. Wire status/test/re-protect operations through authorized Host/IPC commands.
8. Add explicit passphrase backup/import.
9. Complete WebView, diagnostics and log canary coverage.
10. Retire the DPAPI compatibility reader only after owner-machine migration acceptance.

A downstream task cannot start until its coding prerequisites are complete. Independent tests may be authored earlier, but must not be used to mark implementation complete.

## 10. Explicit non-goals

- No Python implementation or Python-to-Rust bridge.
- No second Settings service, second source of truth, settings database rewrite or microservice.
- No Tauri Stronghold adoption without a concrete requirement and comparative review.
- No claim that Credential Manager protects against malware running as the same Windows user.
- No automatic cloud sync or cross-device secret replication.
- No removal of legacy credentials before verified migration and owner acceptance.

## 11. Settings/Secrets completion gate

This subsystem is 10/10 only when all SEC tasks are verified, the Rust ownership/dependency boundary is mechanically enforced, migration and restore fault tests pass, canary scans find no secret leakage, the real Windows vault path is exercised on the owner machine, no unresolved critical/high issue remains, and an independent reviewer signs off. A source-only inspection or green build alone is insufficient.
