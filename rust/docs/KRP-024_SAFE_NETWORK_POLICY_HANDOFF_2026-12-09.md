# KRP-024 Slice 1 — Safe network policy (Rust) — Handoff

Owner: Claude 4 · Date: 2026-12-11 · Branch: new-main (via PR #333, stdio via follow-up PR)

## Changed
- New crate `rust/kira_research` (depends only on `kira-core`, `url`, `regex`, `serde_json`). **Not yet registered in the workspace**: `rust/Cargo.lock` is 82 KB and the GitHub tool rewrites whole files, so the registration was left out to avoid corrupting it. To activate (one commit, Windows/Linux dev box): append `, "kira_research"` to `members` in `rust/Cargo.toml`, then run `cd rust && cargo metadata` (adds the lock entry `kira-research 0.1.0` with deps `kira-core`, `regex`, `serde_json`, `url` before `kira-vision`) and commit both files. Until then `cargo test -p kira-research` only works after this step.
- Source of truth ported from `kira/webintel/netguard.py`, `engine.allowed_url`, `rank.canonical_url`, `tools/registry` secret patterns. Python is NOT touched or deleted yet.

## Contracts
- `clean_url`, `check_host_syntax`, `ip_blocked` — ports 80/443/8080/8443 only; localhost/.local/.internal/… and dotless names refused; IPv4 odd spellings canonicalized; IPv6 default-deny outside 2000::/3.
- `HostResolver` + `check_destination` — whole DNS answer judged, empty answer fails closed, `10.10.34.0/24` tolerated only with proxy; returns `Destination.pinned` that a transport must connect to.
- `HttpTransport` / `BodyStream` ports — ONE request per call, no cookies/Authorization/redirects (`fixed_headers` is the only header set).
- `SafeFetcher::fetch` — manual redirects (re-validated each hop, loop + limit), peer check, status, content-type allowlist (images opt-in, SVG never), byte cap, total deadline, `AtomicBool` cancel; bodies always closed.
- `safe_query`, `safe_url`, `contains_secret`, `KnownSecrets`; `UrlProvenance` (user text URLs + same-session URLs only, bounded).
- `mcp::config::parse` (port of `kira/mcp/config.py`) — user-only `kira_mcp.json`: exactly one transport per server, name normalization + collision report, clamped timeouts/limits, unknown level = `sensitive`, header/token values are env-variable NAMES only, no `user:password@` in addresses, 256 KiB file cap. `mcp::protocol` — JSON-RPC envelopes, every server-initiated request refused with `-32601` except `ping`, strict `initialize`/`tools/list`/`tools/call` validation, 4 MB line cap, `child_env`, `http_headers`.
- Errors: `GuardError` (Persian `user_message`, `IntoEnvelope` codes `research.*`).

## Stricter than Python (intentional)
Percent-decoded URL privacy check; Tavily/Bearer/Basic patterns; whitespace/control chars in URLs refused; `؟` trimmed from pasted URLs; Location length cap; empty DNS answer refused; unknown direct peer refused.

## Verification
`cd rust && cargo test -p kira-research` → 83 passed (63 unit + 20 end-to-end; the 6 stdio tests are `cfg(unix)`). `cargo clippy -p kira-research --no-deps --all-targets -- -D warnings` clean. `cargo fmt -p kira-research -- --check` clean. Regenerate the lock as above. Mutations (unknown peer accepted / link-local allowed / redirect target not re-cleaned / server request answered / URL userinfo accepted) each failed a test. No GitHub Actions run.

## Known gaps / next
1. Real adapter: `reqwest`/WinHTTP `HttpTransport` honoring `pinned` + proxy settings (separate crate/feature).
2. MCP: `mcp::stdio::StdioClient` is done (no shell, scrubbed child env, bounded lines, deadline + cancel, server requests refused, 6 unix tests; Windows `CREATE_NO_WINDOW` path compiled only on Windows and needs the Windows acceptance run). Still open: HTTP POST/SSE transport over pinned, redirect-free connections; hub/registry/agents and KRP-019 broker wiring (MCP tools stay untrusted).
3. Slice 2: search providers + session/ranking/freshness (coordinate with `kira_app::research` owner first); slice 3: news refresh.
4. Wire `kira_app` research tool handlers to this crate, then delete the Python netguard users.

## Rollback
Remove `kira_research` from workspace members and delete the directory; nothing else depends on it.
