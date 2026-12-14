# SEC-015 — Settings/Secrets inventory (source-backed, updated 2026-12-14)

Scope: `rust/kira_app/settings_schema_v12.json`, `rust/kira_app/src/settings.rs`, Host provider/voice/MCP adapters, `ui/packages/settings/src/index.tsx`, `ui/packages/settings/src/domain-panels.tsx`, and the MCP configuration/runtime modules. This is a static source review; Windows DPAPI, Rust tests, UI tests and production provider calls have not been executed in this pass.

## 1. Secret-bearing settings

| Key | Scope | Durable owner / format | Writers | Production readers / status |
|---|---|---|---|---|
| `tavily_api_key` | global | `settings.json`, DPAPI-protected | Settings secret operation remains available for compatibility | No production consumer is connected. The Settings UI now marks this field unsupported and does not render an input until a Tavily adapter exists. |
| `providers.groq.api_key`, `providers.cloudflare.api_key`, `providers.mistral.api_key`, `providers.openrouter.api_key` | global | DPAPI-protected Settings secret | `settings.set_secret` with `provider_api_key` and provider id | Host `SecretLookup` resolves on demand; `ProviderKey` returns a redacted, zeroizing `SecretString` to OpenAI-compatible/Anthropic provider adapters. |
| `providers.<custom-id>.api_key` | global | DPAPI-protected Settings secret; provider metadata/routes are separate | Same provider secret operation | Same Host lookup path. Removing a custom provider retires its credential and routes. |
| `providers.google.api_key` | global | DPAPI-protected Settings secret | Same provider secret operation | `GoogleKey` reads the protected secret first and retains the documented `GEMINI_API_KEY` environment fallback. Both paths resolve through the same key/status function. |
| Gemini Live key | derived, ephemeral | Resolved from `providers.<gemini_live_provider>.api_key` | No separate writer | Host constructs a temporary String inside `GeminiLiveConfig`; its Drop clears the owned buffer. The Host transfers it into the Live bridge, whose worker and endpoint/error-redaction buffers use zeroizing owners. Third-party networking internals may still create transient copies. |

The Settings service never exposes a secret through generic `get`, export, metadata or events. Provider-only reads remain behind `with_secret_for_provider`. Decrypted Settings bytes are held by `SecretMaterial`, which overwrites its buffer on drop.

## 2. Secret-adjacent configuration

- MCP `env` maps a child-process environment key to the **name** of a variable in Kira's process environment. `headers_env` and `token_env` also accept names only. The parser validates these names and rejects literal values; Host resolves them at runtime and fails closed if a required source variable is absent.
- MCP status is surfaced as `no_servers`, `starting`, `connected`, `degraded` or `failed`; `available` remains a compatibility Boolean. UI text no longer describes an unconnected server as a missing Host implementation.
- `ollama_url`, provider base URLs and account identifiers are not credentials. `providers_user.json` stores route/provider metadata only; API keys remain in Settings.

## 3. Ownership and persistence

- Write path: `settings.set_secret` -> Host Settings adapter -> `SettingsService::set_secret` -> normalization -> DPAPI protection -> atomic Settings repository commit.
- Read path: Host `SecretLookup` and Gemini Live configuration use provider-only access. The generic `SettingsHandle::with` still holds its Mutex while the supplied operation runs; disk and DPAPI work can therefore block other Settings operations. This remains an open contention/latency item (BUG-009).
- Credential presence: `DpapiSecretStore::is_configured` now attempts actual decryption and checks for non-empty plaintext. `secret_state` continues to distinguish NotConfigured, Readable and Unreadable.
- Settings backups are verified before atomic replacement and the repository now retains at most 10 generations, pruning older files best-effort after a successful commit. Corrupt-document snapshots remain a separate recovery path.
- Legacy secret migration/re-protection remains in Settings recovery. No plaintext fallback is introduced by the DPAPI adapter.

## 4. UI and retry behavior

- Generic sensitive Settings fields are rendered by `SettingEditor` in `ui/packages/settings/src/index.tsx`. The secret draft is cleared immediately before the save attempt, on both success and failure; a separate Clear input action is available. The parent reports failures without logging the secret.
- Provider cards in `ui/packages/settings/src/domain-panels.tsx` save metadata and credentials in separate IPC calls. If metadata succeeds but credential storage fails, the UI reloads the provider metadata, explicitly reports partial success and retains the typed key in that Provider form for an intentional retry.
- Tavily's generic secret field is intentionally disabled in the current UI because there is no production consumer. The underlying legacy storage path is retained for compatibility; it should not be mistaken for an active Tavily integration.

## 5. Remaining review items

1. `tavily_api_key` has no production reader; keep the UI disabled until a real adapter and privacy policy are implemented.
2. `GEMINI_API_KEY` remains a backwards-compatible environment fallback. Decide separately whether to remove it; the current behavior and credential status are now consistent.
3. `SettingsHandle::with` still holds the global Settings mutex through disk and DPAPI work (BUG-009). A safe serialized worker/optimistic-commit design is still needed before changing this ownership model.
4. Zeroizing wrappers clear Kira-owned credential buffers. Transient copies inside HTTP/WebSocket libraries are outside the current wrapper's control and need separate investigation if stronger guarantees are required.
5. The backup retention policy and DPAPI decryptability changes require Windows runtime/fault-injection verification.

**Validation status:** Source and documentation were updated on `new-main`. No `cargo test`, `cargo check`, TypeScript build, UI test, DPAPI test or Windows runtime test was run in this pass. This inventory is therefore source-backed, not runtime-certified.
