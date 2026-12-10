# KRP-024 Slice 1 — Safe network policy (Rust) — Handoff

Owner: Claude 4 · Date: 2026-12-10 · Branch: new-main (via PR #333)

## Changed
- New crate `rust/kira_research` (depends only on `kira-core`, `url`, `regex`). **Not yet registered in the workspace**: `rust/Cargo.lock` is 82 KB and the GitHub tool rewrites whole files, so the registration was left out to avoid corrupting it. To activate (one commit, Windows/Linux dev box): append `, "kira_research"` to `members` in `rust/Cargo.toml`, then run `cd rust && cargo metadata` (adds the lock entry `kira-research 0.1.0` with deps `kira-core`, `regex`, `url` before `kira-vision`) and commit both files. Until then `cargo test -p kira-research` only works after this step.
- Source of truth ported from `kira/webintel/netguard.py`, `engine.allowed_url`, `rank.canonical_url`, `tools/registry` secret patterns. Python is NOT touched or deleted yet.

## Contracts
- `clean_url`, `check_host_syntax`, `ip_blocked` — ports 80/443/8080/8443 only; localhost/.local/.internal/… and dotless names refused; IPv4 odd spellings canonicalized; IPv6 default-deny outside 2000::/3.
- `HostResolver` + `check_destination` — whole DNS answer judged, empty answer fails closed, `10.10.34.0/24` tolerated only with proxy; returns `Destination.pinned` that a transport must connect to.
- `HttpTransport` / `BodyStream` ports — ONE request per call, no cookies/Authorization/redirects (`fixed_headers` is the only header set).
- `SafeFetcher::fetch` — manual redirects (re-validated each hop, loop + limit), peer check, status, content-type allowlist (images opt-in, SVG never), byte cap, total deadline, `AtomicBool` cancel; bodies always closed.
- `safe_query`, `safe_url`, `contains_secret`, `KnownSecrets`; `UrlProvenance` (user text URLs + same-session URLs only, bounded).
- Errors: `GuardError` (Persian `user_message`, `IntoEnvelope` codes `research.*`).

## Stricter than Python (intentional)
Percent-decoded URL privacy check; Tavily/Bearer/Basic patterns; whitespace/control chars in URLs refused; `؟` trimmed from pasted URLs; Location length cap; empty DNS answer refused; unknown direct peer refused.

## Verification
`cd rust && cargo test -p kira-research` → 58 passed. `cargo clippy -p kira-research --no-deps --all-targets -- -D warnings` clean. `cargo fmt -p kira-research -- --check` clean. `cargo metadata --locked` ok. Mutations (unknown peer accepted / link-local allowed / redirect target not re-cleaned) each failed a test. Linux only; no Windows acceptance needed (no OS API).

## Known gaps / next
1. Real adapter: `reqwest`/WinHTTP `HttpTransport` honoring `pinned` + proxy settings (separate crate/feature).
2. Slice 2: search providers + session/ranking/freshness; slice 3: news refresh; slice 4: skills/MCP over HTTP.
3. Wire `kira_app` research tool handlers to this crate, then delete the Python netguard users.

## Rollback
Remove `kira_research` from workspace members and delete the directory; nothing else depends on it.
