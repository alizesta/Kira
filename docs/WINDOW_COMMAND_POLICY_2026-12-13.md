# Tauri window command policy

**Source:** `ui/src-tauri/src/main.rs::kira_host_dispatch`

| Window label | Allowed Host commands | Scope restrictions |
|---|---|---|
| `main` | Full v1 Host dispatcher | Host schema, SessionManager, capability and command-level authorization remain authoritative. |
| `companion` | `settings.get`, `character.list`, `voice.status`, `emotion.current` | `settings.get` may request only `active_character_id`; list/status require empty payloads; `emotion.current` must include exactly one `character_id`, match the envelope scope, and equal the active character read from Host Settings. |
| Any other label | None | Denied before Host dispatch. |

## Enforcement details

- The invoking `WebviewWindow` is injected by Tauri; the frontend cannot select or spoof the label in the IPC payload.
- Companion's active character is read from Host using a narrow internal `settings.get` request. If that read fails or the setting is absent, emotion reads are denied.
- Denials use the shared v1 `error_response` envelope with `window_forbidden`; no command handler runs.
- The allowlist is intentionally read-only. Companion cannot submit Chat, mutate Settings, alter providers, execute Kode, invoke MCP, open arbitrary filesystem paths or control devices through Host dispatch.
- Main-window commands still pass through the canonical schema, Host handlers, SessionManager scope checks and existing Capability Broker. Window allowlisting does not replace those controls.

## Tests and limitations

- Unit tests cover allowed companion commands, disallowed mutations, active-character matching, envelope mismatch and extra payload fields.
- Not yet verified on a packaged Windows Tauri runtime. Add invoke-level tests for both window labels and verify capability JSON/CSP independently; this policy does not prove plugin API permissions are least-privilege.
- MCP owner approval remains a separate requirement. No MCP `tools/call` handler is registered.
