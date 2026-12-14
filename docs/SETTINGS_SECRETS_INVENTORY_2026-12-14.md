# SEC-015 — Settings/Secrets inventory (source-backed draft, 2026-12-14)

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
- Provider status in `providers_user.json`: metadata only; must stay free of credentials (SEC-020).

## 3. Code paths touching secrets (single writer today)

- Write: IPC `settings.set_secret` -> Host `settings.rs:156` -> `SettingsService::set_secret` -> `SecretStore::protect` (`DpapiSecretStore`) -> settings.json. Key allow-list in `resolve_secret_target` (`tavily_api_key`, `provider_api_key`).
- Read: `SettingsHandle::with(&mut SettingsService, cb)` (broad mutable callback under one mutex; SEC-021). Readers: `bootstrap.rs:372` SecretLookup, `device.rs:448`.
- Presence: `secret_state` = Readable/Unreadable/NotConfigured; `get` returns `{configured: is_configured(stored)}` (syntactic prefix check only, not decryptability; SEC-022).
- Legacy migration: `protect_legacy_secrets` (settings load) wraps plaintext/`test:` values; `reprotect_secrets` re-wraps under active store. Schema migrations v9->v10, v11->v12 do not touch secrets.
- Persistence: `JsonFileSettingsRepository` atomic write, per-commit full backup `settings.json.backup-<rev>` plus corrupt backup (growth -> SEC-024). Revision is a content fingerprint (SEC-018).

## 4. UI / IPC

- Contract: `ui/src/bridge/contracts.ts:306` `secret_key: "tavily_api_key" | "provider_api_key"` (write-only). No secret-read command is expected; must be proven in SEC-007.
- No `.tsx/.jsx` file matched `type="password"`/`secret` in the grep used; the editor location still needs a targeted trace (SEC-007 note on clear-on-failure).

## 5. Open findings for dependent tasks

1. `tavily_api_key`: stored but no reader found -> confirm and decide whether SEC-012 is migration-only or also wiring.
2. `GEMINI_API_KEY` env fallback exists in production (SEC-022 to remove).
3. Secrets are copied to `String` in `bootstrap.rs` SecretLookup and `device.rs` (SEC-005/SEC-022).
4. `secret_state`/`get` report syntactic presence, not decryptability (SEC-022).
5. Only DPAPI representation `dpapi:<base64>` exists in production; legacy sources: plaintext values in settings.json, `test:` prefix (tests only).
6. Unclassified secret-like fields: none found in schema; custom-provider fields beyond `api_key` in `providers_user.json` not yet audited field-by-field.

Status: SEC-015 stays `[~]` until item 6 and the UI trace are completed and the owner reviews.
