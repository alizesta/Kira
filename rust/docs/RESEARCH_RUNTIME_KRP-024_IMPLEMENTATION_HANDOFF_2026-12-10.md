# KRP-024 Research Runtime — Implementation Handoff

**Date:** 2026-12-10  
**Branch:** `new-main`  
**Status:** IN PROGRESS — first provider-independent Research state slice authored; not production-wired or accepted.  
**Current source head at handoff:** `1564f84fe20b4930b5dab09c24dd42bda8245e18`

## Scope delivered in this slice

Added `rust/kira_app/src/research.rs` and exported it from `rust/kira_app/src/lib.rs` as `kira_app::research`.

This is a provider-independent Research session/state core. It does not perform HTTP, DNS, HTML extraction, web search, model synthesis or MCP process execution.

The new API contains:

- Explicit `ResearchScope` keyed by validated `CharacterId` and `SessionId`; Kira/Ren/Mika or separate sessions cannot read one another's research state through this store.
- Bounded settings/request budgets: defaults of 8 searches, 10 pages, 90 seconds and 9,000 characters, with hard caps of 20 searches, 25 pages, 300 seconds and 14,000 characters. Per-call limits can lower, never raise, the Settings ceiling.
- Running/paused/done/cancelled/failed lifecycle, resumable pause, cancellation via the shared `CancelToken`, active-time accounting via the injected monotonic clock and a 24-hour persisted-session TTL.
- Search/page cache freshness: 10-minute search TTL for time-sensitive content, 6-hour search TTL for stable content, 30-minute page TTL for time-sensitive content and 12-hour page TTL for stable pages. Freshness is retained on the stored record, so a later caller cannot extend a news result's life by passing a less strict flag.
- Bounded result, page excerpt, link, finding and citation counts; stable one-based citation numbering; provider and source metadata; Persian/Arabic query normalization.
- URL provenance gate: only URLs supplied by the user or already returned/recorded by the current research session can be opened. A fetched page's recorded links become eligible only after the parent page is accepted by the session store.
- `ResearchRepository` atomic mutation port and an in-memory test adapter. The module explicitly requires a durable repository before production enablement.
- 16 focused Rust regression tests authored for scope isolation, limits, pause/resume, cancellation, terminal-state preservation, elapsed-time accounting, expiry, cache freshness, provenance, stable citations, text bounds, unknown sources and URL shape validation.

## Security and ownership boundary

`valid_http_url` checks URL shape only. It is **not** an SSRF defense and does not resolve DNS or reject private/link-local destinations. Before any production network connection, a shared adapter must enforce the existing netguard policy at connection time, including DNS/IP validation, redirects, proxy behavior, body/deadline bounds and safe error handling. URL provenance does not replace SSRF validation.

Raw HTML, scripts and untrusted page content are not fetched or parsed by this module. The existing extraction/prompt-injection defusing policy remains to be ported before remote excerpts are sent to the model. Model synthesis must use the single KRP-018 ModelGateway; no parallel model client is introduced here. Any MCP-discovered tool remains an untrusted descriptor and must pass the single KRP-019 authorization/taint/approval broker.

No Python Research caller was switched, no old Python implementation was deleted, no external service was contacted and no user settings/research data was read or modified.

## Changed paths and source commits

- `rust/kira_app/src/research.rs` — created in `00e4d7a95fbda500062f5af4ae4f400a7e736ec9`; refined in `b4a90dbbf30d379771e7ca50590e707bb917ef4e`, `891fb20fde280eddd13656c13c7dbea614c1d848`, `84484edc07f87339d3e0bebb8354a4a693cf34ab` and `1564f84fe20b4930b5dab09c24dd42bda8245e18`.
- `rust/kira_app/src/lib.rs` — exports `pub mod research;` in `9dc96269ff1a7968e416785ffe91082b4df93943`.

The follow-up Research call-site commit updated the test invocation signatures to pass explicit freshness flags. Final source review found 16 `#[test]` annotations and all visible `record_search`/`record_page` test calls include the updated argument list.

## Verification actually performed

- GitHub branch and file reads confirmed the commits, module export and 16 test annotations.
- Static source review checked Research call sites, cache tagging, scope keys, citation limits and the cancellation/terminal-state regression.
- **No Rust tests, formatter, Clippy or Cargo build were executed.** This execution environment has no local Kira checkout and no `cargo`/`rustc` toolchain available. GitHub Actions were not dispatched; quota was preserved. Do not interpret tests-authored as tests-passed.

Required commands when a Rust environment is available:
```sh
cargo fmt --all --check
cargo test --locked -p kira-app research::
cargo test --locked -p kira-app
cargo clippy --locked -p kira-app --all-targets -- -D warnings
```
Also run the workspace and Windows acceptance gates before production cutover.

## Remaining work (KRP-024 is not complete)

1. Implement a durable, atomic `ResearchRepository` using the approved app-data/storage ownership and migration/backup contract. Validate persisted schema, size bounds and malformed/future versions on recovery.
2. Port the shared netguard as the only production network boundary. Test IPv4/IPv6 loopback, private/link-local/reserved destinations, DNS rebinding, redirects to internal hosts, proxy bypass, oversized/slow/chunked responses and redirect loops.
3. Port provider-independent extraction, HTML boilerplate removal, prompt-injection defusing, ranking, freshness and source-independence analysis. Remote page content remains untrusted.
4. Implement typed search/read adapters behind the shared network ports, using the existing provider integrations and KRP-018 ModelGateway only for synthesis. Preserve cancellation and deadlines end to end.
5. Migrate Research tools and UI/IPC operations; prove pause/resume, citation identity and character/session isolation with real durable storage. Only then remove the Python WebIntel owner.
6. Port News as a separate character-scoped domain: seven-day retention, 180-item cap, source records distinct from generated editorial posts, URL deduplication, source attribution and generation grounded only in known source records.
7. Finish the already-started Skills slice: ZIP install with traversal/symlink/bomb limits, Runtime service registration, KRP-020 Settings binding, KRP-018 ContextBuilder injection and typed IPC; all installed Skills stay shared across Kira/Ren/Mika with per-character enablement.
8. Finish MCP config-to-runtime integration: strict JSON-RPC client, stdio/HTTP process lifecycle, user-only server config, named environment-variable secret resolution at call time, SSRF-safe HTTP, bounded schema/output, rejection of sampling/roots/elicitation and KRP-019-only authorization. Registry metadata must never launch a server automatically.
9. Add failure, timeout, cancellation, restart, shutdown, privacy/redaction, prompt-injection and cross-character tests; after behavior parity, delete the corresponding Python owners slice-by-slice in the same cutover task.

## Rollback

No production caller or persisted user data was changed by this slice. Revert the Research source/export commits listed above to remove the isolated module. No destructive migration or legacy deletion has occurred.

## Next implementation step

Build the durable Research repository and recovery validation around the existing store port; do not add HTTP or model ownership until the shared network/security and KRP-018 integration contracts are ready.
