# Settings and Secrets Architecture

Status: proposed target architecture, 2026-12-14. Supersedes the scattered notes in `RUST_STATE_OWNERSHIP_2026-12-13.md` and refines ADR-002 in `ARCHITECTURE_DECISIONS_2026-12-14.md`.

## 1. Current state (verified in source)

- `kira_app::settings::SettingsService` is the single writer of the schema-versioned settings document (global and per-character) and of secret values.
- Secrets sit in the document as `dpapi:<base64>` strings (`DpapiSecretStore`, `SecretStore` trait: `protect`, `is_configured`, `with_secret`).
- Provider keys: `providers.<id>.api_key`; Tavily: `tavily_api_key`. Reads are closure-scoped (`with_secret_for_provider`), IPC exposes presence only, exports redact, error text never carries bodies or keys, canary tests exist.
- Known weaknesses: (1) DPAPI ties a blob to the Windows user, so copying the data folder to another account or machine makes keys unreadable and the UI shows "missing key" or `auth`; (2) ciphertext lives inside settings.json; (3) no key test button; (4) no key backup path; (5) rotation (`reprotect_secrets`) has no IPC or UI; (6) key bytes pass through plain `String`s.

## 2. Principles

1. One owner: only `SettingsService` writes settings and secrets. Features receive a read-only provider-scoped closure.
2. Secrets never leave Rust: not to the WebView, logs, events, exports, error strings or localStorage.
3. Storage is an adapter behind `SecretStore`; the domain never knows whether it is DPAPI, Credential Manager or a test fake.
4. Failure must be distinguishable: missing, unreadable for this user, rejected by provider, provider unreachable. Never one generic "auth".
5. Migrations are additive and verified: read back and compare before clearing the old copy; never delete user data.
6. Backups never rely on OS-user-bound protection.

## 3. Target design

**Storage.** Windows Credential Manager generic credentials, target `kira:provider:<id>` (and `kira:tavily`), via one Rust adapter (`windows-sys` CredRead/CredWrite or the `keyring` crate with the windows-native backend), compiled only on Windows. `settings.json` keeps `configured: bool` and a `credential_ref` only. Credential Manager is also bound to the Windows user, so it does not by itself solve account moves. Its benefits are OS-managed storage, user-visible and removable entries, no ciphertext in the data folder, and no custom crypto. The account-move problem is solved by diagnostics plus a clear "re-enter key" flow plus passphrase backup (below). Blob limit is 2560 bytes, fine for API keys. Tauri Stronghold is rejected: heavy dependency, own vault and password, no benefit over the OS store for a single-user desktop app (I could not confirm its deprecation status from the Tauri page, so this rests on fit, not on deprecation).

**States per credential** (one enum, shown in Settings): `not_configured`, `configured`, `unreadable_for_this_user`, `rejected_by_provider`, `provider_unreachable`. Mapped to distinct error codes and Persian/English messages that name the provider.

**Key hygiene.** Trim whitespace and BOM on write and read, reject control characters, cap length, hold bytes in `zeroize::Zeroizing`, never format keys with `{:?}`.

**Test connection.** Per provider, a minimal authenticated request (model list or one-token call) run on demand; result is a state above plus HTTP status and the provider's error status/reason string only.

**Backup/restore.** Optional export file: Argon2id-derived key, AES-256-GCM, versioned header. Import re-protects into the current store. No export by default.

**Rotation.** Expose `reprotect_secrets` through one owner-approved IPC command and a Settings action; fail-closed, no partial commit (already implemented in the library).

**Settings document safety.** Versioned schema with ordered migrations, backup copy before each migration, atomic write (temp + rename), corruption recovery that restores the last good copy and reports it, never silent reset.

**Migration DPAPI → Credential Manager.** At startup: for each `dpapi:` value, decrypt under the current user, write to Credential Manager, read back and compare, then clear the setting; undecryptable values become `unreadable_for_this_user`; already-migrated values are skipped. Keep the DPAPI read path behind a flag until the owner machine confirms.

## 4. Threats covered / not covered

Covered: key leakage through logs, events, exports, IPC, WebView; partial writes; silent reset; another local app reading settings.json. Not covered: malware running as the same Windows user (it can read any user-scoped store); physical access with the logged-in session. These are accepted and stated.

## 5. Acceptance

Canary tests across settings reads, exports, events, errors, logs and the new adapter; migration tests (decryptable, undecryptable, already migrated, interrupted); fake-store tests for all state transitions; no unwrap/expect in production paths. Windows run of the real adapter is an owner checklist item.
