# KRP-024 — Safe network policy and MCP stack (Rust) — Handoff

Owner: Claude 4 · Date: 2026-12-12 · Branch: new-main (PRs #333, #334–#341)

## Changed
- New crate `rust/kira_research` (default deps: `kira-core`, `url`, `regex`, `serde_json`). **Not yet registered in the workspace**: `rust/Cargo.lock` is ~82 KB, changes often, and the GitHub tool rewrites whole files, so the registration was left to a machine with cargo. To activate (one commit): append `"kira_research"` to `members` in `rust/Cargo.toml`, run `cd rust && cargo metadata` (adds `kira-research 0.1.0` to `Cargo.lock`), commit both files together. Then `cargo test -p kira-research --all-features`.
- Source of truth ported from `kira/webintel/netguard.py`, `engine.allowed_url`, `rank.canonical_url`, `tools/registry` secret patterns and `kira/mcp/{config,client}.py`. Python is NOT touched or deleted yet.

## Modules and contracts
- `url_policy` — ports 80/443/8080/8443 only; localhost/.local/.internal/dotless names refused; IPv4 odd spellings canonicalized; IPv6 default-deny outside 2000::/3.
- `resolver` — whole DNS answer judged, empty answer fails closed; returns `Destination.pinned` a transport must connect to.
- `fetch` — `HttpTransport` / `BodyStream` ports; manual bounded redirects (each hop re-validated), peer check, content-type allowlist, byte cap, deadline, `AtomicBool` cancel.
- `privacy`, `provenance`, `error` — outbound secret/private-data refusal, URL provenance, Persian `GuardError` messages (`research.*` codes).
- `mcp::config` — user-only `kira_mcp.json`: one transport per server, env-variable NAMES only for secrets, 256 KiB cap, no `user:password@`, unknown level = `sensitive`.
- `mcp::protocol` — JSON-RPC envelopes; every server-initiated request refused (-32601) except `ping`; strict initialize / tools list / call validation; 4 MB line cap; scrubbed child env; header-injection refusal.
- `mcp::stdio::StdioClient` — no shell, `env_clear`, bounded lines, deadline + cancel, `close()` does not join reader threads. Windows `CREATE_NO_WINDOW` is `cfg(windows)` and untested.
- `mcp::sse::SseDecoder` — bounded (4 MB event/line, 16 MB stream).
- `mcp::http::HttpClient` over the `McpPost` port — session id + protocol headers, JSON or SSE answers matched by id, server requests in the stream ignored, 401/403/404/5xx mapped.
- `mcp::registry` — allow/deny (deny wins), name validation, per-tool level (default Sensitive), `mcp__<server>__<tool>` names, description cap.
- `mcp::hub::McpHub` — connects all configured servers; a failed server is reported, others keep working; unknown servers / unexposed tools refused before any connection; a dead stdio process is not restarted silently.
- `adapter_ureq` (feature `ureq-adapter`, off by default) — `UreqTransport` (HttpTransport) and `UreqPost` (McpPost): connect only to the validated pinned address via a pinned resolver, redirects off, no cookies, answer cap; proxy mode fails closed.
- `mcp::capability` (feature `capability`, off by default; needs `kira-capability`) — declares each representable MCP tool as a KRP-019 `Capability` (`mcp.<server>.<tool>`; Read→Read, Action→Control, Sensitive→Elevated; always `external`; server keywords = intent gate; only flat string/int/number/bool args), `McpAdapter` for backend `mcp`, `McpCaller` implemented by `McpHub`. It never decides permission.

## Stricter than Python (intentional)
Percent-decoded URL privacy check; Tavily/Bearer/Basic patterns; whitespace/control chars in URLs refused; `؟` trimmed from pasted URLs; Location length cap; empty DNS answer refused; unknown direct peer refused.

## Verification (local copy, before each push)
`cargo test -p kira-research --all-features` → 87 unit + 20 end-to-end passed (79 unit without features; stdio tests are `cfg(unix)`). `cargo clippy -p kira-research --all-features --no-deps --all-targets -- -D warnings` and `cargo fmt -p kira-research -- --check` clean. Mutations (server request answered, URL userinfo accepted, resolver ignores pin, Sensitive→Read, tool filter removed) each failed a test. Pushed blobs were compared with local `git hash-object`. No GitHub Actions run; nothing was run on the Windows target.

## Known gaps / next
1. Registration in the workspace + lock (see Changed). Windows acceptance run of the stdio adapter.
2. Proxy support in the ureq adapters (peer evidence must be proven first); MCP over legacy SSE transport is not implemented.
3. Wiring: create the `McpHub` and the `kira_capability` catalogue/broker backend `mcp` in the host; per-session MCP error display; restart policy for dead stdio servers.
4. Slice 2: search providers + session/ranking/freshness (coordinate with the `kira_app::research` owner first; its `netguard` overlaps this crate's policy — the user decides which one is canonical); slice 3: news refresh.
5. Tracker row KRP-024 is not updated by this work (owned by another writer).

## Rollback
Remove `kira_research` from workspace members (if registered) and delete the directory; nothing else depends on it.
