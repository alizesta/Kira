# SEC-015 — Settings/Secrets inventory (source-backed, 2026-12-14)

Scope: `settings_schema_v12.json`, `kira_app/src/settings.rs`, `kira_host/src/{bootstrap,providers,settings,device}.rs`, `mcp_config.rs`, `ui/src/bridge/contracts.ts`. Static source reading only; nothing was executed on Windows.

## 1. Secret-bearing keys (schema `sensitive: true`)

| Key | Scope | Class | Durable owner / format | Writers | Readers |
|---|---|---|---|---|---|
| `tavily_api_key` | global | credential | `settings.json` value `dpapi:<base64>` | `SettingsService::set_secret` via Host `settings.rs` (IPC `secret_key=tavily_api_key`) | **No production consumer found** (only settings, tests, research privacy redaction). Verify before SEC-012. |
| `providers.groq.api_key` | global | credential | same | `set_secret` (`provider_api_key` + provider id) | `with_secret_for_provider` via `SecretLookup` (bootstrap.rs) -> `ProviderKey` |
| `providers.cloudflare.api_key` | global | credential | same | same | same |
| `providers.mistral.api_key` | global | credential | same | same | same |
| `providers.openrouter.api_key` | global | credential | same | same | same |
| `providers.<custom-*>.api_key` | global | credential | same path in settings.json; provider metadata/routes live separately in `providers_user.json` | same | same; removal retires secret (test `removing_custom_provider_retires_its_secret_and_routes`) |
| `providers.google.api_key` (id `google`) | global | credential | same | same | `GoogleKey::key()` **falls back to env `GEMINI_API_KEY`** (providers.rs:447) -> SEC-022 |
| Gemini Live key | n/a | derived read | resolved from `providers.<gemini_live_provider>.api_key` | n/a | `device.rs` ~448 `with_secret_for_provider` (copies to `String`) |

## 2. Non-secret but secret-adjacent

- MCP server config (`mcp_config.rs`): `env` map and `headers_env`/`token_env` hold **names** of env variables, resolved at call time by Host (`mcp_runtime.rs:381`, `mcp_http.rs:75` read ambient `std::env::var`). Values are never persisted; Debug prints keys only. Ambient env is an implicit secret source; track under SEC-022/SEC-006.
- `ollama_url`, `providers.*.base_url`, `account_id`: not secrets.
- `providers_user.json` (`RouteRegistry`): `{providers: [], routes: []}` metadata only. Base URLs are validated by `clean_url`, which rejects `user@host` credentials and control characters. API keys stay exclusively in Settings. No other credential-like field found in the registry code.

## 3. Code paths touching secrets (single writer today)

- Write: IPC `settings.set_secret` -> Host `settings.rs:156` -> `SettingsService::set_secret` -> `SecretStore::protect` (`DpapiSecretStore`) -> settings.json. Key allow-list in `resolve_secret_target` (`tavily_api_key`, `provider_api_key`).
- Read: `SettingsHandle::with(&mut SettingsService, cb)` (broad mutable callback under one mutex; SEC-021). Readers: `bootstrap.rs:372` SecretLookup, `device.rs:448`.
- Presence: `secret_state` = Readable/Unreadable/NotConfigured; `get` returns `{configured: is_configured(stored)}` (syntactic prefix check only, not decryptability; SEC-022).
- Legacy migration: `protect_legacy_secrets` (settings load) wraps plaintext/`test:` values; `reprotect_secrets` re-wraps under active store. Schema migrations v9->v10, v11->v12 do not touch secrets.
- Persistence: `JsonFileSettingsRepository` atomic write, per-commit full backup `settings.json.backup-<rev>` plus corrupt backup (growth -> SEC-024). Revision is a content fingerprint (SEC-018).

## 4. UI / IPC

- Contract: `ui/src/bridge/contracts.ts:306` `settings.set_secret` takes `secret_key: "tavily_api_key" | "provider_api_key"` (write-only); no secret-read command exists in the generated contract.
- **No UI source (outside tests and generated contracts) references `set_secret`, `secret_key` or `api_key`.** Either the secret editor lives under a different name or the shipped UI cannot enter keys. The clear-on-failure behavior described in SEC-007 therefore cannot be verified from source; locate the editor (or confirm it is missing) first.

## 5. Open findings for dependent tasks

1. `tavily_api_key`: stored but no reader found -> confirm and decide whether SEC-012 is migration-only or also wiring.
2. `GEMINI_API_KEY` env fallback exists in production (SEC-022 to remove).
3. Secrets are copied to `String` in `bootstrap.rs` SecretLookup and `device.rs` (SEC-005/SEC-022).
4. `secret_state`/`get` report syntactic presence, not decryptability (SEC-022).
5. Only DPAPI representation `dpapi:<base64>` exists in production; legacy sources: plaintext values in settings.json, `test:` prefix (tests only).
6. UI secret editor not found in source (see section 4) -> SEC-007/SEC-011 must start by locating or creating it.

Status: all schema keys, owners, readers, writers, formats and migration sources are listed; no unclassified secret-like field found. Ready for owner review; SEC-015 can be closed on that review.
