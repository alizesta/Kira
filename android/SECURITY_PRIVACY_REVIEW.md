# Android security, privacy and data-integrity review (AND-038)

Status: static review in progress. This document records source-level controls and gaps; it is not a penetration-test or device-security certification.

Review scope: Android app source on `feature/android-harness`, including credential stores, Core lifecycle, capability dispatcher, SQLite schema/migrations, local data portability, manifest, Rust-domain storage and existing adversarial tests.

## Controls confirmed in source

| Area | Source evidence | Static assessment |
|---|---|---|
| Provider API keys | `AndroidKeyStoreSecretVault`, `SqliteProviderRepository` | AES-GCM with randomized IV and provider-specific non-exportable Android Keystore key alias; plaintext is returned only to the provider adapter when needed |
| Core access/refresh tokens | `AndroidKeyStoreCoreSessionStore` | AES-GCM ciphertext in private SharedPreferences, non-exportable Keystore key, distinct AAD for access/refresh, bounded token/account lengths, synchronous commit and fail-closed read |
| Logout | `HttpCoreAccountRepository.logout`, `CoreAccountLifecycleCoordinator` | Local session ciphertext is cleared even if server revocation fails; clean remote snapshots are invalidated while dirty drafts/conflicts and local transcripts are deliberately retained |
| Backup | `AndroidManifest.xml` | `allowBackup=false`; cleartext network traffic disabled; no broad storage permission |
| Capability execution | `AndroidCapabilityDispatcher`, `CapabilityInputValidator`, `CapabilityOriginPolicy` | Fixed handler registry, origin-bound dispatch, bounded strict input schemas, active local scope checks, one-use user confirmation, OS permission checks, concurrency limits, execution timeouts and fail-closed errors |
| Audit/logging | `CapabilityAuditTrail` | Bounded in-memory metadata only; does not persist request/response bodies, credentials, confirmation tokens or document text |
| Local database | `KiraLocalDatabase` | Separate `kira_android.db`; foreign keys enabled; character checks on scoped tables; downgrade rejected; missing migration fails closed; migrations v2–v8 are explicit |
| Outbox | `SqliteChatOutboxRepository`, schema migration v7 | Request text is not retained in the current outbox; only a SHA-256 fingerprint and length are stored |
| Export/import | `LocalDataPortabilityService`, `LocalDataArchiveCodec` | Explicit consent, plaintext export warning, bounded UTF-8/JSON archive, exact-field validation, SHA-256 corruption detection, import preview, additive transaction, duplicate-import marker, excludes provider credentials/Core cache/outbox/device identity/system messages |
| Rust native data | `RustDomainRepository`, JNI bridge | App-private directory with account/device hash and character subdirectory; character ID is validated in native layer; native request payloads are bounded |

## Findings and required remediation

### P1 — No user-facing full local-data deletion flow

The current UI supports Core logout and additive local export/import, and the local-memory repository supports scoped memory deletion. There is no single explicit, user-confirmed operation that deletes all local data for the installation/account scope, including conversations/messages, long-term and session memory, provider routes and their Keystore aliases, device/character preferences, outbox rows, Core caches/conflicts and Rust native files.

Core logout intentionally preserves local transcripts, preferences and provider credentials. This is defensible as logout semantics, but it is not a local-data erasure control. The release must either add a separately confirmed “erase local data” workflow with transactional DB cleanup, native-session closure, Rust file removal and Keystore alias deletion, or explicitly defer the feature and disclose the retained-data behavior. Do not conflate logout with deletion.

### P2 — Android Keystore behavior lacks direct automated tests in the current test tree

The current unit-test tree includes adversarial archive codec tests, but no focused tests for provider-secret encryption/decryption, provider-key alias separation, Core-token AAD separation, missing/invalidated key recovery, partial token-store corruption or guaranteed local logout clearing. These paths require Android Keystore instrumentation tests on supported API levels; a JVM mock alone cannot prove hardware-backed behavior.

### P2 — Export digest is integrity detection, not archive authenticity or confidentiality

The archive SHA-256 detects accidental/tampered payload mismatch only. Anyone able to edit an archive can recompute the digest. Export is deliberately plain JSON, with an explicit UI warning and consent checkbox. Do not describe the digest as a signature, encryption or trusted-origin proof. Imported content must continue to be treated as untrusted user data.

### P2 — Account lifecycle preserves local device-scoped data by design

Core account switching/logout invalidates only clean server snapshots and preserves local records. Device-mode local identity is installation-scoped. This behavior must be visible in account/logout copy and must not be represented as account-wide deletion. A future erase workflow must be separate and must not delete unrelated device/account scopes.

## Adversarial checks already present in source/tests

- Archive rejects unknown fields, system-role messages, malformed UTF-8, non-increasing sequences, invalid character IDs, oversized content/counts and checksum mismatch.
- Capability dispatcher validates exact input keys/types/lengths and consumes confirmation grants against capability, account, device, character and input digest.
- Database enforces allowed character IDs and foreign-key relations for sessions/conversations/messages/memory; downgrade and missing migration paths fail closed.
- Outbox rejects request-ID reuse with a different character, mode, fingerprint or length.
- Rust JNI validates character-scoped session handles and event scope; app-private directory separation is explicit.

## Required follow-up before AND-038 can be marked implementation-complete

1. Decide and implement the separate local-data erasure path, or obtain explicit owner acceptance to defer it with visible retention disclosure.
2. Add Android instrumentation tests for Keystore provider secrets and Core session tokens, including wrong-AAD/cross-provider and missing/invalidated-key cases.
3. Add database migration fixtures for every supported upgrade path and adversarial archive import tests on Android runtime.
4. Run static secret/log scan and inspect release manifest/merged manifest; verify no debug logging, exported component or backup path leaks sensitive data.
5. Run device-level permission denial/revocation, account switch/logout, import rollback, native storage isolation and app-data restore/backup checks.
6. Record exact device/API/build and evidence. No GitHub Actions are authorized.

## Verification status

This review used source inspection only. No Android build, instrumentation test, emulator, physical device, runtime Keystore, penetration test, backup/restore test or release merged-manifest inspection was run. Findings remain open; AND-038 must remain in progress until the release-critical remediation and evidence are complete.
