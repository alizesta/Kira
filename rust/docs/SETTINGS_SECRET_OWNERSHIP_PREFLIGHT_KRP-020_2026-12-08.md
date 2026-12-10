# Settings, Configuration and Secret Ownership Preflight — KRP-020

**Date:** 2026-12-08
**Branch:** new-main
**Status:** IMPLEMENTATION IN PROGRESS (2026-12-08). The original preflight remains the source-ownership baseline; implementation and remaining acceptance gates are appended in §10.
**Preflight execution:** The initial inspection was read-only. Subsequent implementation is recorded in §10; no owner settings file, user value or credential was read or modified.

## 1. Current canonical settings source

kira/settings_schema.py is the canonical dependency-free schema/defaults/choices/ranges source. Its current SETTINGS_SCHEMA_VERSION is 11. kira/settings_catalog.py derives typed UI-safe SettingSpec metadata from that schema; it does not own defaults or persistence. It classifies settings as global or character scoped and assigns apply modes live, next_use or restart.

kira/settings_store.py provides validated reads/writes through one in-memory settings map. Character-scoped keys require an explicit character_id. Unknown setting paths and invalid types/choices/ranges are rejected. Protected settings require an approved capability call; credentials can only be written through the dedicated secret operation. Change listeners receive key, character_id and apply mode.

kira/app/settings_application.py exposes the SettingsStore to application services. Existing Core services may still mutate the shared canonical mapping; persist_external_mutation is the compatibility bridge for those callers. KRP-020 must eliminate competing settings writers, not create another mutable map.

## 2. Current persistence and migrations

kira/config.py loads settings.json under the per-user Kira data directory, merges defaults, validates known values and preserves unknown user keys. It applies sequential migrations from schema versions 0 through 11, normalizes provider/routes and allowlists, strips process-local provider observations and saves repaired/migrated settings.

On corrupt settings, the current loader preserves a .corrupt backup and starts with defaults; it does not destroy the user's original file. Saves validate again, remove process-local keys, sync legacy route fields, write a temporary JSON file and replace settings.json.

Migration must preserve user choices and custom/unknown settings, not just copy current defaults. The exact owner data file is not accessible in this session and was not read.

## 3. Secret handling

kira/secret_store.py currently uses Windows DPAPI CryptProtectData/CryptUnprotectData and prefixes protected values with dpapi:. On non-Windows platforms protect returns the original string unchanged and unprotect cannot decrypt DPAPI data. config.py decrypts provider API keys and Tavily key during load and protects them on save.

SettingsStore.set_secret supports Tavily and built-in/custom provider API keys, limits secret input length, persists through the same settings callback and returns only configured/presence metadata. SettingsCatalog marks sensitive keys and exportable_settings recursively omits credentials and process-local observations.

Target requirements:
- use a dedicated OS-backed secret-store adapter on Windows (Credential Manager/DPAPI-backed vault or an approved equivalent) and a secure platform adapter for any future supported OS;
- normal settings DTOs expose only configured/presence state or opaque references; secret material is never returned to React, ordinary IPC events, logs, exports or error text;
- secret reads are restricted to the provider/feature adapter that needs them; writes are explicit capability operations with audit and approval where policy requires;
- migration reads old DPAPI values on the original Windows user context, writes them into the new vault, verifies retrieval, then atomically updates the settings reference; never print or log plaintext;
- if a DPAPI value cannot be decrypted under the owner account, preserve the original encrypted value and require re-entry; do not silently overwrite it with an empty secret.

## 4. Scope and apply semantics

Current SettingSpec metadata distinguishes global and character scope, typed value constraints, choices/ranges, group, sensitivity and apply mode. Character-scoped defaults include character_notes, character_initiative, character_voice, character_resources and character_tts_profiles. Other character data remains owned by the relevant domain.

RuntimeSettingsApplicationService currently configures native Memory adapters for the built-in Kira/Ren/Mika characters and updates shared capabilities when settings change. ProviderApplicationService owns route/provider reconfiguration. Voice has a declarative settings map that intentionally excludes character_tts_profiles because VoiceApplicationService owns that nested character data.

Preserve the following rules:
- every character-scoped read/write/reset includes validated CharacterId; no active-tab inference;
- shared/global settings remain global; do not accidentally copy them into each character profile;
- per-character voice, TTS, notes, resources and preferences stay isolated;
- live/next_use/restart apply modes remain explicit and are enforced by the owning Runtime service;
- settings reset affects only the selected key/group and selected character; sensitive values are never reset through ordinary bulk settings;
- settings export strips secrets and process-local observations.

## 5. Protected settings and capability policy

kira/harness/settings_policy.py classifies provider/MCP/security/update settings as protected and routes them through capability approval. SettingsStore also blocks direct ordinary writes to protected settings and all secret keys. This policy must converge with KRP-019's single capability catalogue; do not retain a second Python settings permission engine after cutover.

## 6. Target Rust ownership

Rust Runtime owns the one typed Settings service and schema/version migration authority. A typed settings repository persists validated settings and references to secrets; domain services subscribe to typed change events and apply only their declared settings. Tauri exposes allowlisted read/write/reset/export operations. React consumes SettingSpec metadata and safe values only.

Proposed boundaries:
- Settings domain: schema, typed validation, migration, scope, apply-mode and change-event semantics.
- SecretStore port: OS-specific vault adapter, never part of ordinary settings DTO.
- Provider/Voice/Memory/Emotion/Character domain services: read only the settings they own through typed ports; no direct mutable mapping.
- Tauri adapter: strict command allowlist and explicit CharacterId scope; no arbitrary dotted-key writes outside registered catalogue.
- React: renders catalogue metadata and configured flags; no credential state beyond the input buffer for a single explicit write.

Do not store secrets in RunStore, Chat history, Memory, Emotion, project workspaces, diagnostics or ordinary JSON exports.

## 7. Migration sequence

1. KRP-011/012 establish typed errors, IDs, event metadata and domain ports; KRP-013 constructs one Settings owner.
2. Freeze the existing v11 schema and exact migration behavior; add golden fixtures for every supported old version and unknown-key preservation.
3. Implement the Rust Settings catalogue from the canonical schema or generate typed projections from one schema source; prevent drift between Rust, TypeScript and migration definitions.
4. Implement transactional settings persistence with atomic file/database update and recovery backup; preserve the existing user data location and migration rollback path.
5. Implement SecretStore and DPAPI-to-vault migration with owner-context verification; never expose plaintext through Tauri.
6. Replace Python settings writes with typed use cases; route protected/secret mutations through KRP-019.
7. Move provider/Voice/Memory/Emotion/Character change listeners to typed Runtime events and enforce live/next_use/restart semantics.
8. Remove Python config/settings/secret writer only after every production caller uses the Rust owner and owner Windows migration is verified.

## 8. Required tests

- schema v0–v11 migration fixtures; unknown keys preserved; future schema refused safely;
- malformed values repaired or rejected according to declared policy; no type coercion surprises;
- corrupt settings backup, atomic save failure, interrupted migration and rollback;
- one writer under concurrent updates; no lost update across Tauri commands/services;
- global vs character scope, invalid/missing CharacterId, Kira/Ren/Mika/custom profile isolation;
- secret keys excluded from metadata/default/export/log/error/event payloads;
- DPAPI decrypt/protect on the original Windows user context; wrong account/decryption failure preserves ciphertext and requests re-entry;
- vault migration crash at every stage; no plaintext temp file or duplicate secret writer;
- protected setting writes require approved capability and explicit user intent;
- apply modes live/next_use/restart trigger exactly the owning service update and do not rebuild unrelated providers/devices;
- settings reset/export/import preserve per-character and provider configuration semantics.

## 9. Verification boundary

Reviewed: settings_schema.py, settings_catalog.py, settings_store.py, config.py migration/load/save, secret_store.py, SettingsApplicationService, RuntimeSettingsApplicationService, Harness settings_policy, MCP config and Voice settings map.

No owner settings file or secret was read. No migration, DPAPI call, vault access, provider call or test was executed. This report does not certify the owner's existing credentials are decryptable or that settings migration passes on Windows. KRP-020 implementation is ordered after KRP-011–013 and gated by KRP-005.

**No user settings or credentials were modified.**

## 10. KRP-020 implementation progress — 2026-12-08

The first Rust implementation now lives in `rust/kira_app/src/settings.rs` and is exported by the existing `kira_app` crate. It does not create a second runtime or a parallel frontend.

Implemented in source:

- Loads the generated v11 schema projection produced by `kira/settings_schema_codegen.py` from the crate build output. The Python generator is build/developer tooling; the installed runtime path uses the generated JSON and does not import Python.
- Implements typed schema metadata, validation, global and explicit-character scope, get/get-many, write, reset, search and metadata-only change events.
- Provides one Runtime lifecycle adapter (`SettingsRuntimeService`) and a cloneable `SettingsHandle`; the handle is unavailable before recovery and after shutdown. The service can publish changes through the shared `kira_app::events::EventHub`.
- Keeps the existing `settings.json` root shape and schema v11. Sequential v0–v11 migrations, default merge/repair, future-schema refusal and unknown-key preservation are implemented.
- Uses optimistic revision checks, a verified pre-write backup, temporary-file writes and atomic replacement. Windows replacement uses `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`; relying on `std::fs::rename` on Windows would fail when the destination already exists.
- Implements DPAPI protection compatible with the legacy `dpapi:<base64>` representation. Existing plaintext credentials are protected during load; credential reads are crate-visible provider callbacks only; ordinary reads/metadata/events/exports return no secret material. Empty secret writes clear the credential. DPAPI plaintext buffers are cleared before releasing the OS allocation.
- Implements redacted export and versioned import. Imported credentials and runtime-only observations are discarded, existing stored secrets are restored, all changed paths are authorized, one repository commit occurs, and only metadata change events are published.
- The Settings authorizer remains an injected port. KRP-019 must provide the one production capability authority; no permissive production default was added.

Thirty-three focused regression test cases are now authored for typed/global/character scope, generated v11 schema projection, malformed DPAPI preservation, legacy plaintext migration and clearing, secret handling, provider-secret preservation against hostile imports, all v0–v10 schema migrations, unknown-key retention, corrupt-file backup/recovery, reset behavior, optimistic revision conflict, repository backup/replacement, Runtime recovery/handle lifecycle and EventHub publication. These tests are not reported as passing: no Rust compiler/Cargo toolchain or local repository checkout is available in this execution environment, and GitHub Actions were not run. A source review found and corrected one inconsistent Reset test expectation: sensitive-setting reads return `{\"configured\": true}`, not a boolean. The test now checks the documented metadata shape and continues to assert that Reset leaves the existing secret configured. Source commit: `b879f5a33cd5da2a6588aeafffad87929620db2c`. The same test was corrected to reset the `connections` group, which contains the secret under test; it now proves that `network_policy` resets, `tavily_api_key` is excluded, the unrelated `enabled` preference remains unchanged, and the operation commits one revision. Source commit: `8dd9f69ce6f387584459ce88caa933d943364996`. Added the generated v11 schema projection regression (version, canonical network-policy default, sensitive provider keys and empty secret defaults) in `settings.rs`; Cargo/build execution remains pending. Source commit: `49aa5d76f336648889868515abb0660349b45a13`. `SettingsSchema::new` now also rejects a defaults-tree schema-version mismatch, global spec/default path drift, or a non-object root for character-scoped settings. Regression covers all three malformed projections; source/test commits: `209b45eda611add3f9d3b233629d77c9af93bffe`, `f738c10877c48ca34bf4ed72ca210516a4fc881e`. Added further fail-closed cases in `settings.rs`: a rejected single-setting write preserves the current value/revision and emits no event, and the same regression also attempts secret persistence and proves configured metadata stays false with no revision or event change (`21498d11e519ab325e9bfcd2dd2bb21d700fd146`, `8a5b803a39a452e4ad1c8696a407b9341e1c5c0b`). Its injected-failure fixture was updated with explicit defaults (`70e1ae024d9773a2eea2a08b8d88546ebaf769c2`); a rejected group reset preserves ordinary settings, configured-secret metadata, revision and event count (`cc67ad28c003b0764b8ca168f2212de6465b5b8f`); a rejected multi-key import leaves all values, revision and events unchanged (`fd6d3537fa4d5da5b057a59e1cda0f7dae7b2d41`); and a denied injected SettingsAuthorizer rejects both an ordinary mutation and a secret write without changing settings, configured-secret metadata, revision or event publication (`66a90909d7589819032a622781cca1c9a7312eff`; expands `2a2f9e3598b24aaf250adcac777cb7f0cec2a7c4`). These additional tests are authored only and remain unexecuted in this environment.

Added a dynamic custom-provider secret-read fix: `with_secret_for_provider` now accepts a `providers.<provider_id>.api_key` path only when the provider ID passes the same strict identifier validation as secret writes and the provider object is registered in Settings. This closes a mismatch where `set_secret` accepted runtime-registered custom providers but the provider-only read callback rejected them unless their key was a static schema spec. Added `runtime_registered_custom_provider_secret_is_available_without_static_schema_spec`, bringing the focused Settings test inventory to 26 authored cases; test execution remains pending. Source commit: `f32eb48233e725407e2eb17c862348ee50a042db`. Follow-up test refinement keeps the dynamic-provider regression scoped to the provider-only secret callback; the general `get`/catalogue contract remains governed by registered `SettingSpec` metadata. Test-only commit: `f8a2557c249eb86d87e5cf76a3e634360e64445e`.

A second small correctness fix makes resetting a global setting whose stored value already equals its default a true no-op: it no longer increments the repository revision or emits a `SettingsChanged` event. Added `resetting_an_already_default_global_setting_is_a_noop`, which checks the returned reset list, revision and event log. Source commit: `2c5c511366c814bc36c41a2f3a8802b6220afa78`. This test is authored only and remains unexecuted.

Hardened `SettingsSchema::new` so a sensitive setting must be a global string setting with an empty default, matching the dedicated secret write/read API and preventing credentials from being embedded in the generated defaults tree. Expanded `schema_rejects_sensitive_settings_outside_global_empty_string_contract` to reject character-scoped, non-string and non-empty-default secret specs. Source commits: `833989f8caee3cab220ff21baa656661d03b5fce`, `f7f8e37186bcffa133414cfc7348b2af24da05f0`. The regression has not been executed.

Added `importing_the_current_export_is_idempotent`: importing the current redacted export after restoring the service's existing secrets leaves the imported-key list empty, preserves the revision and emits no change event. Source commit: `30585aa59658c9c416e5be8a685839141308e3fc`. Authored only; not run.

Added `resetting_missing_character_override_is_a_noop_for_other_characters`: after writing a Ren-scoped note, resetting Kira's absent override leaves Ren's value intact, keeps Kira at the default, and emits no extra revision or change event. Source commit: `dd48645d78b4aabea490f7a34d2a18ee68d7c960`. Authored only; not run.

Fixed Runtime recovery retry ownership. `SettingsRuntimeService` previously consumed its injected `SettingsAuthorizer` with `Option::take()` before opening persisted settings; if settings recovery failed (for example, malformed DPAPI ciphertext), the `Runtime` remained in `Built` and a second `start()` could not retry because the authorizer had been lost. The service now retains the authorizer in a shared mutex-backed owner and passes a clone to each recovered `SettingsService`. Added `settings_runtime_service_can_retry_recovery_after_invalid_secret_is_repaired`, which verifies first-start recovery failure, repair of the invalid secret value, successful second start, a working `SettingsHandle`, and handle unavailability after shutdown. Source/test commit: `eed6c64661c0356e0c10a68e450345881e53f4ec`. Authored, not run.

Strengthened the sensitive-field schema boundary: every `SettingSpec` whose final path segment is classified as sensitive by the canonical Python `settings_catalog._is_sensitive()` rules must be explicitly marked `sensitive`. This prevents a canonical credential-shaped setting from routing through ordinary `set/get`; sensitive specs still require a global string with an empty default. Expanded `schema_rejects_sensitive_settings_outside_global_empty_string_contract` to reject a canonical secret-like spec incorrectly marked non-sensitive. The Rust classifier was then aligned exactly with the canonical v11 Python classifier to avoid rejecting unrelated generated settings. Source commits: `fc2bdc4997c9b2f6181f26aa2f3018ff5cd055db`, `18485be8b0f4c6ec9270a33ad35945241ff35558`. The existing schema regression count is unchanged; test remains unexecuted.

Bounded the Settings catalogue search input to `MAX_SEARCH_QUERY_BYTES = 512` before normalization, preventing arbitrarily large IPC search strings from causing unbounded allocation/work. Added typed `SettingsError::InvalidSearchQuery` and extended the existing search regression with a multibyte Persian query that exceeds the byte ceiling. Source commit: `4e5facd01d7a85e6de88c6089fecaec9c1413a7f`. This extends the existing regression; the authored test count remains 31 and has not been executed.

Character-scope input is now strict: `validate_character_id` rejects leading/trailing whitespace rather than silently trimming it into another valid character ID. Added `character_scope_rejects_whitespace_padded_ids_without_aliasing`, covering `get`, `set` and `reset`, and verifying Ren's stored value remains unchanged. Source commit: `10eef09ab79e861be3bfcb88dfb0515382c159de`. Authored, not run.

Aligned secret-name path handling with the canonical dotted-key contract: `is_sensitive_setting_name` now checks every dotted segment, not just the leaf, so nested `credentials`, `private_key`, `api_key`, `access_token` and similar segments are classified consistently with `settings_catalog._is_sensitive()`. Added `sensitive_name_detection_checks_every_dotted_path_segment`, including a negative ordinary-provider-path case. Source/test commit: `1c22715ba3f1e196f95cd0bd30e83623e43433a7`. Authored, not run.

### Remaining KRP-020 acceptance

1. Run `cargo test -p kira-app`, `cargo clippy -p kira-app --all-targets`, and the Windows-target build/test on the owner's supported environment; fix every failure.
2. Verify the generated schema clean build and compare all generated SettingSpec entries/defaults against canonical Python schema/catalog v11.
3. Exercise real DPAPI protect/unprotect and legacy ciphertext migration under the owner's Windows account; prove corrupt/wrong-account ciphertext is preserved and never silently replaced.
4. Integrate the injected Settings authorizer with KRP-019 and the SettingsHandle with the actual application composition root/typed Tauri adapters.
5. Verify per-character settings for Kira, Ren, Mika and custom profiles against real data. The separate `kira/characters/registry.py` profile CRUD and `characters/profiles.json` persistence are not yet migrated; KRP-017 remains open for that work.
6. Replace every production Python settings read/write only after the Rust owner is reachable from all production callers and the Windows migration/rollback has passed. Do not delete `kira/config.py`, `settings_store.py`, `secret_store.py` or `characters/registry.py` in this task while their callers remain.

### Current rollback and data-safety boundary

Revert the KRP-020 implementation commits to remove the Rust Settings slice; do not delete or rewrite the existing Python settings/profile files as rollback. No live owner settings file was touched. The repository-level backup and import protections are source-implemented but await execution on Windows. The current work does not certify production cutover or owner-data migration.


## Import secret binding across reordered arrays — 2026-12-09

The previous import restoration walked arrays with `zip`, pairing existing secret material by array position. Reordering two provider/server entries could therefore attach one record's saved credential to another entry. The restoration path now requires unique stable identity when a non-empty array contains secret-bearing data: `id`, `provider_id`, `server_id` or `uuid`. Existing secret values are restored only to an imported object with the same identity. If the array has no unique stable identity, or its type changes around secret-bearing data, import returns `InvalidImport` before committing; it does not guess by index. Deleting an entire secret-bearing array remains an explicit empty-array operation.

Added two focused regressions:
- `import_restores_array_secrets_by_stable_id_after_reordering`: reverses two service entries and verifies both DPAPI-like test secrets remain attached to their original IDs; an imported attacker-supplied credential is stripped.
- `import_rejects_reordered_secret_arrays_without_stable_identity`: refuses an ambiguous array and verifies the live Settings document is unchanged.

KRP-020 now has **35 focused regression tests authored, 0 run here**. Source/test commit: `d30967ebf26467702e61a406578017b8337732cc`. Cargo/rustc and a local checkout remain unavailable here; no GitHub Actions were run. The live user settings file and credentials were not accessed.


### Partial-identity rejection follow-up — 2026-12-09

Tightened the same array rule: when restoring credentials from a non-empty secret-bearing array, **every** imported record must carry the selected stable identity key and all values must be unique. A mixed array where only some records have IDs is rejected with `InvalidImport`; this prevents a partially identified record from silently losing its existing secret during import. Added `import_rejects_partially_identified_secret_arrays`. The final KRP-020 regression inventory is now **36 tests authored, 0 run here**. Follow-up source/test commits: `8b3210c7ef7d036cd9d7b36bc33f427be05a1eb6` and `cf0d6a938c1bb087d5ffef743d94790d15d44b51`. The identity-map key type was also made owned rather than borrowed in `ad5137b6877a0ed8ec55638fa8872e8a96e937e4`.


The strict-identity implementation was simplified to one validation pass: every record in both the stored and imported non-empty secret-bearing arrays must have a non-empty, trimmed, unique ID under the same identity field. Removed the obsolete optional-identity parameter and duplicate validation call. Follow-up source commit: `0a0534ae7fc477652d9e7c1adbefedb5453239e2`.


### Nested legacy credential container migration — 2026-12-09

A parent key classified as sensitive (for example `credentials`) previously stopped the migration walk when its value was an object or array. That left string descendants unprotected at rest even though canonical Python v11 `_is_sensitive()` classifies every descendant path as sensitive. The visitor now descends through all objects/arrays and evaluates the **full dotted path at each string leaf**; it protects nested object values and string-array entries while continuing to reject malformed DPAPI ciphertext. Added `nested_legacy_credentials_are_protected_recursively`, covering a nested provider endpoint/password and an array of token strings. KRP-020 now has **37 regression tests authored, 0 run here**. Source/test commit: `71feff1fd618baccfd338c1dc5b4baeba9eddf13`. This matches the canonical classifier in `kira/settings_catalog.py`; no live settings file was read or modified.


Stable-ID uniqueness is now explicitly covered as well: `import_rejects_duplicate_ids_in_secret_arrays` rejects duplicated record IDs and verifies the live Settings tree remains unchanged. KRP-020 now has **38 regression tests authored, 0 run here**. Source/test commit: `caf7c373b5cf6c915a84dbeb32a0a98d40db5138`.


### Malformed object-parent recovery — 2026-12-09

`merge_defaults()` previously ignored an existing non-object value when the canonical default at that path was an object. A malformed parent such as `providers: "malformed"` therefore blocked all nested schema defaults; `validate_known_settings()` could not see those child paths to repair them. It now replaces only that malformed parent subtree with the canonical object defaults and retains unrelated sibling settings. Added `malformed_object_parent_is_replaced_without_deleting_sibling_settings`. KRP-020 now has **39 regression tests authored, 0 run here**. Source/test commit: `c7f056d690e21fa5124aff95b6c0bb74001055a1`.
