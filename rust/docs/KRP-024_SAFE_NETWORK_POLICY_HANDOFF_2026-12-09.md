# KRP-024 Slice 1 — Safe network policy (Rust) — Handoff

Owner: Claude 4 · Date: 2026-12-10 · Branch: new-main (via PR #333)

## Changed
- New crate `rust/kira_research` (depends only on `kira-core`, `url`, `regex`, `serde_json`). **Not yet registered in the workspace**: `rust/Cargo.lock` is 82 KB and the GitHub tool rewrites whole files, so the registration was left out to avoid corrupting it. To activate (one commit, Windows/Linux dev box): append `, "kira_research"` to `members` in `rust/Cargo.toml`, then run `cd rust && cargo metadata` (adds the lock entry `kira-research 0.1.0` with deps `kira-core`, `regex`, `serde_json`, `url` before `kira-vision`) and commit both files. Until then `cargo test -p kira-research` only works after this step.
- Source of truth ported from `kira/webintel/netguard.py`, `engine.allowed_url`, `rank.canonical_url`, `tools/registry` secret patterns. Python is NOT touched or deleted yet.

## Contracts
- `clean_url`, `check_host_syntax`, `ip_blocked` — ports 80/443/8080/8443 only; localhost/.local/.internal/… and dotless names refused; IPv4 odd spellings canonicalized; IPv6 default-deny outside 2000::/3.
- `HostResolver` + `check_destination` — whole DNS answer judged, empty answer fails closed, `10.10.34.0/24` tolerated only with proxy; returns `Destination.pinned` that a transport must connect to.
- `HttpTransport` / `BodyStream` ports — ONE request per call, no cookies/Authorization/redirects (`fixed_headers` is the only header set).
- `SafeFetcher::fetch` — manual redirects (re-validated each hop, loop + limit), peer check, status, content-type allowlist (images opt-in, SVG never), byte cap, total deadline, `AtomicBool` cancel; bodies always closed.
- `safe_query`, `safe_url`, `contains_secret`, `KnownSecrets`; `UrlProvenance` (user text URLs + same-session URLs only, bounded).
- `mcp::config::parse` (port of `kira/mcp/config.py`) — user-only `kira_mcp.json`: exactly one transport per server, name normalization + collision report, clamped timeouts/limits, unknown level = `sensitive`, header/token values are env-variable NAMES only (plain identifiers), no `user:password@` in addresses, 256 KiB file cap. `mcp::protocol` (port of the protocol half of `kira/mcp/client.py`) — JSON-RPC envelopes, every server-initiated request refused with `-32601` except `ping`, strict `initialize`/`tools/list` (pagination ≤10 pages, ≤200 tools, repeated/invalid cursor refused)/`tools/call` validation, 4 MB line cap, `child_env` (system variables + user-written ones only, never Kira's environment), `http_headers` (values read from named env vars at call time, header-injection characters refused). No process, socket or env access inside: transports are adapters.
- Errors: `GuardError` (Persian `user_message`, `IntoEnvelope` codes `research.*`).

## Stricter than Python (intentional)
Percent-decoded URL privacy check; Tavily/Bearer/Basic patterns; whitespace/control chars in URLs refused; `؟` trimmed from pasted URLs; Location length cap; empty DNS answer refused; unknown direct peer refused.

## Verification
`cd rust && cargo test -p kira-research` → 77 passed (57 unit + 20 end-to-end). `cargo clippy -p kira-research --no-deps --all-targets -- -D warnings` clean. `cargo fmt -p kira-research -- --check` clean. `cargo metadata --locked` ok (before the `serde_json` dependency was added; regenerate the lock as above). Mutations (unknown peer accepted / link-local allowed / redirect target not re-cleaned / server request answered / URL userinfo accepted) each failed a test. Linux only; no Windows acceptance needed (no OS API).

## Known gaps / next
1. Real adapter: `reqwest`/WinHTTP `HttpTransport` honoring `pinned` + proxy settings (separate crate/feature).
2. MCP adapters: stdio child process (no shell, `child_env`, cancel + kill on close) and HTTP POST/SSE transport over `SafeFetcher`-style pinned connections, both feeding `mcp::protocol`; hub/registry/agents and KRP-019 broker wiring.
3. Slice 2: search providers + session/ranking/freshness (coordinate with `kira_app::research` owner first); slice 3: news refresh.
4. Wire `kira_app` research tool handlers to this crate, then delete the Python netguard users.

## Rollback
Remove `kira_research` from workspace members and delete the directory; nothing else depends on it.
