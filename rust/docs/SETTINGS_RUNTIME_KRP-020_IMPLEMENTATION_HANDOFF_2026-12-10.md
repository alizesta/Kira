# KRP-020 — Rust Settings and Secret Ownership Handoff

**Status:** implementation in progress; executable verification and production authorization wiring remain open.  
**Branch:** `new-main`  
**Owner:** `@ChatGPT`

## Scope and ownership

`rust/kira_app/src/settings.rs` is the single Settings owner behind the existing `kira_app::Runtime`. It owns the canonical generated v11 schema, typed validation and scope, versioned migration, atomic revision-checked persistence, corrupt-file preservation, secret protection, redacted export/import and metadata-only SettingsChanged publication. The installed runtime consumes generated schema data; it does not execute Python.

The owner is exposed through a lifecycle-bound `SettingsHandle`. UI/host callers receive typed reads/writes and safe configured-secret metadata; provider credentials are available only through the crate-visible provider callback and never through ordinary settings reads or IPC responses.

## Data and security guarantees implemented

- Preserves the historical `settings.json` root shape and keys while migrating schema versions 0–11.
- Validates global and explicit-character scopes, canonical IDs, value types, choices, ranges, defaults-tree consistency and sensitive-key classification.
- Uses optimistic revision checks, verified pre-write backups, synced temporary files and atomic replacement (Windows `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`).
- Preserves corrupt source bytes before recovery; malformed ciphertext is not silently rewritten or exposed.
- Protects legacy plaintext credentials through the platform secret store, supports explicit clearing, and exposes only `{configured: true|false}` metadata.
- Imports versioned exports in one transaction, strips imported credentials/runtime observations, restores existing secrets only through unambiguous stable array identities, repairs malformed default parents and authorizes every changed path.
- Re-importing the current export and resetting already-default or absent character overrides are no-ops: no revision bump and no duplicate event.
- Validates write payloads before consuming one-shot authorization. No-op protected resets do not request or consume an authorization grant.

## Recent hardening commits

- `a3abad62df144e375b7828b54099f752f676f2a3` — protected no-op reset does not require a grant; regression added.
- `1566085db17f4c4a7aa673dc8e300f9ca96ecd89` — validate setting and secret writes before consuming one-shot authorization.
- `6ef974be4bf5a6b00110cc3f53fb9b129a1d166a` — invalid write does not consume a grant; regression added.

## Verification status

**41 focused Settings regression tests are authored; 0 have been executed in this environment.** No Cargo build, Rust test, Clippy, formatting, generated-schema clean build, DPAPI or Windows acceptance result is claimed. The local runner has no Rust toolchain or repository checkout; GitHub Actions has not been dispatched for this task.

The suite covers schema/scope/type validation, DPAPI and corrupt-secret handling, legacy plaintext migration/clear, redaction/import, schema-version migrations, corrupt backup/recovery, atomic replacement/backup, revision conflicts, Runtime handle lifecycle, reset idempotency and EventHub publication.

## Remaining acceptance gates

1. KRP-019 must provide the production capability-backed Settings authorizer. The current host-local grant adapter is transitional; it does not bind grants to the full session/run/policy/exact-argument digest required by the capability authority.
2. Wire the Settings handle and metadata-only change events through the production Tauri/host composition and replace the transitional authorizer without introducing another Settings writer.
3. Run `cargo fmt --all --check`, `cargo test -p kira-app --locked`, `cargo clippy -p kira-app --all-targets --locked`, the focused secret/schema suites and then the workspace suite.
4. Verify generated schema output from a clean build and execute Windows DPAPI, migration, atomic replacement, backup/restore and corrupt-ciphertext acceptance on the supported Windows host.
5. Migrate callers and remove Python Settings ownership only after the Rust owner is the sole production writer and parity/data recovery are accepted.

Do not mark KRP-020 complete until these gates have actual evidence. No Python Settings implementation has been deleted.

## Rollback

Revert only the KRP-020-owned Settings implementation, schema projection and tests together. The source work has not modified the user's installed settings or credential files. Never roll back or overwrite concurrent KRP-019 capability work.

## Host composition regression — Settings Runtime IPC (2026-12-12)

- Added `host_settings_reads_and_writes_through_the_runtime_owned_service` to `rust/kira_host/tests/bootstrap.rs`.
- The integration test starts the real Host/Runtime against a temporary data directory, reads the canonical `appearance.glow` default, writes a new validated integer value through `settings.set`, checks the returned revision and value, then reads it back through `settings.get`.
- This verifies the existing Host registration path uses the Runtime-owned Settings service; it does not bypass the transitional authorizer and does not test protected settings/import grants.
- Commit: `2af51174aaa03715f80ef58a1b3a65a73ce4c0b5`.
- Test authored but not run: no Cargo/rustc or local checkout is available. Existing 41 focused Settings unit tests also remain unrun; no Actions were triggered.


## Host Settings event integration — 2026-12-12

- The Host now creates its shared `EventHub<HostEvent>` before Runtime recovery and injects a `SettingsChangeSink` adapter into the sole `SettingsRuntimeService`.
- Every committed Settings mutation publishes the registered `settings_changed` event through the same stream consumed by `Host::drain_events`. The event carries only setting key, optional character scope, apply mode and revision; it never carries a setting value or credential.
- Extended `host_settings_reads_and_writes_through_the_runtime_owned_service` to verify the event arrives and remains metadata-only.
- Commit: `3696fce57016fa0372399b5714037234c6a1f9cb`.
- Verification: source diff reviewed; test authored but not executed. Cargo/rustfmt are unavailable in this execution environment; no GitHub Actions were dispatched.


## Web Settings change-event consumer — 2026-12-12

- `SettingsPage` subscribes to the bridge's normalized `settings_changed` events and forwards only that event type to the Settings workspace.
- `SettingsWorkspace` reloads the affected key only when it belongs to the currently displayed group and selected character. Events for another character are ignored; sensitive values are excluded from the refresh path.
- Added a `normalizeEvent` regression proving character scope and metadata-only payload preservation.
- Commits: `f50a32e1e258e98f049b7790e3ea9594c5bd1bc8` and `84fabd5e7c35074f050ba132b7b5f3dbca57a3ff`.
- Verification: source diff reviewed; frontend tests/typecheck/build not run in this execution environment.
