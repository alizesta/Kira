# KRP-024 Research Runtime — Implementation Handoff

**Date:** 2026-12-10  
**Branch:** `new-main`  
**Status:** IN PROGRESS — provider-independent Research state, durable SQLite repository, bounded ZIP Skill installation, untrusted-page text safety and an isolated DNS/SSRF destination policy authored; Research storage, Skills and network transport are not wired into production Runtime.  
**Latest source review:** 22 Rust test annotations (16 state-core + 6 SQLite integration tests). Tests were not executed.

## Scope delivered

Added `rust/kira_app/src/research.rs` and exported it from `rust/kira_app/src/lib.rs` as `kira_app::research`. Added `rusqlite 0.32` to `rust/kira_app/Cargo.toml` and its existing lockfile package dependency.

The module is provider-independent. It does not perform HTTP, DNS resolution, HTML extraction, web search, model synthesis, or MCP process execution.

The Research state API provides:

- Explicit `ResearchScope` keyed by validated `CharacterId` and `SessionId`; Kira/Ren/Mika and distinct sessions are isolated.
- Settings/request budgets: defaults of 8 searches, 10 pages, 90 seconds and 9,000 characters; hard caps of 20 searches, 25 pages, 300 seconds and 14,000 characters. Request values can only reduce the Settings ceiling.
- Running/paused/done/cancelled/failed lifecycle, pause/resume, shared `CancelToken` checks, monotonic active-time accounting and a 24-hour session TTL.
- Freshness-aware search/page cache: 10-minute search TTL for time-sensitive content, 6-hour search TTL for stable content, 30-minute page TTL for time-sensitive content and 12-hour page TTL for stable pages. Freshness is persisted with each cached record; News searches are always treated as time-sensitive.
- Bounded search results, pages, links, excerpts, findings, citations and serialized session size; stable one-based citation numbering; provider/source metadata; Persian/Arabic query normalization.
- Source-provenance gate: only user-supplied URLs, URLs returned by this session's searches, and links recorded from an accepted page are eligible for opening.
- `ResearchRepository` atomic mutation contract plus an in-memory adapter for deterministic tests/previews and a durable SQLite adapter for production composition.
- Page excerpts are passed through `research::content::scrub_injection` before persistence; it removes full suspicious English/Persian instruction sentences, defuses Kira protocol-looking tags, and records the removal count. `compress_passages` sanitizes again, ranks query-relevant passages using normalized English/Persian tokens and stable source order, and applies a strict output-size bound. This pattern-based filter is a defense-in-depth heuristic, not a semantic guarantee; remote content remains untrusted and still needs policy-aware model-context handling.
- `research::netguard::ResearchNetworkPolicy` parses URLs, rejects credentials and credential-like query parameters, limits schemes/ports, rejects local/internal/single-label hostnames, resolves every DNS answer through an injectable resolver and fails closed if any answer is non-public. IPv4 special/reserved ranges and non-global IPv6 ranges are blocked. `RedirectChain` revalidates every hop, blocks loops and caps redirects at four; response/connect/overall limits are hard-capped at 3 MiB, 8 seconds and 40 seconds. **This is a destination-policy/planning layer only, not an HTTP client. No network request is issued.** The future transport must use the exact validated socket addresses without a second DNS lookup, disable automatic redirects, and re-run the guard for every hop; it must also explicitly handle proxy behavior without allowing remote proxy DNS to bypass IP pinning.
- Skills can now be installed from either a directory or ZIP archive in the existing private staging/atomic-publish flow. ZIP extraction is entry-by-entry (never generic `extract`), rejects symlinks, encrypted entries, absolute/parent/traversal/backslash/drive paths, duplicate paths, Windows device-name/trailing-dot/trailing-space aliases and non-regular entry types. Archive bounds are 8 MiB compressed, 128 entries, 64 files, 256 KiB per file, 1 MiB expanded total and eight nested directory levels. Extracted content is still instruction-only and is never executed.
- Recovery semantics: SQLite commits a domain transition even when its API returns a domain error (for example, budget exhaustion pauses and persists the session). A persisted `Running` state with no process-local monotonic instant is recovered as `Paused` before further work.

## Skills ZIP installation

`SharedSkillService::install` now accepts an external ZIP source in addition to a directory. It extracts into the same temporary staging directory as directory installs, discovers exactly one Skill root, validates the manifest and instruction file, enforces the existing 200-Skill library limit, and publishes the final Skill directory only after validation. Failed extraction/validation leaves no final Skill and staging is cleaned up.

The ZIP reader is pinned to the version already present in the workspace lockfile (`zip 9.9.0`) with only the DEFLATE reader feature enabled. Paths are checked both lexically and with `ZipFile::enclosed_name`; generic archive extraction is intentionally not used because its semantics permit internal symlinks and do not enforce this package's aggregate limits. The archive is read incrementally and each entry is independently capped before it is written. The ZIP writer API used in tests provides deterministic archives and explicit symlink entries for rejection coverage.

New ZIP tests cover a valid wrapped Skill, Zip Slip/absolute/Windows/backslash/device-name paths, symlink entries, over-sized individual files, aggregate expanded-size limits and excessive archive entry counts. Existing directory install and symlink behavior remain covered.

## SQLite repository

`SqliteResearchRepository` owns a versioned `research_sessions` table with a composite `(character_id, session_id)` primary key and JSON session payload.

- Database schema version 1; unknown/future versions and incompatible unversioned databases are refused.
- Main database file is checked for regular-file/reparse status and opened with SQLite `SQLITE_OPEN_NOFOLLOW`.
- Payload bound: 4 MiB; stored sessions capped at 256; process-active sessions capped at 16; in-memory session cache capped at 32.
- Immediate SQLite transactions serialize mutations; payload schema and evidence bounds are revalidated on load/write.
- Expired rows older than the 24-hour TTL are pruned when a new Research session starts.
- `synchronous=FULL` and a bounded busy timeout are configured.

The repository is **not yet constructed by the production Runtime/Tauri host**. The host must provide a resolved application-data path under an owner-only directory/DACL and must preserve the same file security for the database and its directory. The SQLite no-follow flag covers the database filename, not the trustworthiness or ACL of the parent directory. A secure app-data path and owner-only ACL creation remain host responsibilities.

The standalone Research network policy is also **not wired to a production HTTP transport**. The existing Python WebIntel netguard still remains authoritative; do not switch callers or enable outbound web access until a Rust transport consumes the pinned socket list and passes DNS-rebinding, redirect, proxy, peer, response-size and timeout acceptance tests.

## Security and ownership boundary

`valid_http_url` checks URL shape and provenance only. It is **not an SSRF defense** and does not resolve DNS or reject private/link-local destinations. No network adapter is enabled by this slice. Before any connection, the shared network adapter must revalidate DNS/IP results, redirects, proxy behavior, response size, deadlines and connection targets at connect time.

Raw HTML, scripts and remote page content are not fetched or parsed here. The existing extraction and prompt-injection defusing policy must be ported before page excerpts can enter model context. Model synthesis must use the one KRP-018 ModelGateway; no parallel model client is introduced. MCP-discovered tools remain untrusted and must go through the single KRP-019 authorization/taint/approval broker.

No Python Research caller was switched, no old Python implementation was deleted, no external service was contacted, and no user data was imported or modified. The existing Python WebIntel owner remains authoritative until parity and migration are proven.

## Changed paths and source commits

- `rust/kira_app/src/research.rs` — state core and SQLite repository; principal commits: `00e4d7a95fbda500062f5af4ae4f400a7e736ec9`, `b77491d0302c70b79ca01cba18289bd98d98738a`, `e72f1122ac56cc944dea9f275640fe80855dc4d8`, `7772c480ee0e70449d41b8260f9b2fcfac569d1c`, `adebfcffbe57600164d449496db117ca81029196`, `645ef2b4a4c9bfef94797cf7ee906f8b3a2091e2`, `c1e951330e3767e358d4697778853f8f7b49f816`, `1cfb9fcc8152c1f84e9704d52c41c5c234c656a4`, `e2e81eabec24f9dc827b8f20ae7530ce9e4df5d0`.
- `rust/kira_app/src/lib.rs` — exports `pub mod research;` in `9dc96269ff1a7968e416785ffe91082b4df93943`.
- `rust/kira_app/Cargo.toml` — direct `rusqlite` dependency in `89c9a99c6831472966a563d444771ac680cb9571`.
- `rust/Cargo.lock` — `kira-app` dependency graph in `7c256fd126239c0e11d35f0cc7568396fa74ae2a`.
- `rust/kira_app/tests/research_sqlite.rs` — six SQLite persistence/recovery tests in `57a9d73b4b3c6dbe0b21ec09e7dc736c5672b155`, extended in `e275325ef17461c78955bc0629e6aac9bdbe6550`.
- `rust/kira_app/src/skills.rs` — bounded ZIP extraction, path/symlink/device-name checks in `20732a6d8154dd1008ab442756269af40ae9a5df`, `31e1b1eeefe1af09af6e399f78a23672f0aad381` and `caeca49911a96306dbd26418184abc42fd8af7cd`.
- `rust/kira_app/tests/skills.rs` — four ZIP installation/security regressions added in `697688dd352d03db3b0b531581076541e06f0c70` and `e2be984da49814abcdf3964bdc5d8ba5bd432e46` (15 test annotations in the complete Skills integration test file).
- `rust/kira_app/Cargo.toml` and `rust/Cargo.lock` — direct ZIP reader dependency and lock resolution in `9aa1e4bacaeb7252a11411cdb0f330bd7c197b96` and `f017e00e2c20940cac17a2e96a8074b37c48b02f`.
- `rust/kira_app/src/research/content.rs` — untrusted sentence filtering, Kira protocol defusing, Persian/English passage ranking and bounds in `ee7a3304ba6d33b40ff69c2a815032715cfb0c95`, `c6ea282a82eab2938100e3fdb481a7d3ab032cea`, `22679ce20a9cf082544e8c2b74aaafb3ece96268`, `d749e72d1a2957f50394e1ec9d387a7ac1054493`.
- `rust/kira_app/src/research.rs` — `PageEvidence` sanitizer integration and removal accounting in `9a131de2e05e4edc9f5dcbfdf1f3b5208cbab5a4`.
- `rust/kira_app/src/research/netguard.rs` — DNS-pinned target policy, strict IP/domain checks, credential URL rejection and redirect revalidation in `fb73d943561e109f4291bbc1db2798d0b2c83fd1`, `3939224113d5297533e193bc713556c3e4629d84`, `6481867451bf6ec60a89a4057c8441079a64504d`; exported in `280e0ce3052fd39977a969e39b4de96f2604e1e5`.
- `rust/kira_app/Cargo.toml` / `rust/Cargo.lock` — direct `url 2.5.9` dependency and lock update in `50ec1b01eb3ff359209898ce357e61c2c2758a1f` and `819db39886de577bb1bc5649fa96b7110d5764b4`.

## Verification actually performed

- GitHub reads confirmed the current branch source, Research module exports, manifest/lock dependencies, database schema, 17 Research state-core test annotations, 6 SQLite persistence tests, 9 content-safety tests, 9 network-policy tests (41 Research tests total) and 15 Skills test annotations (four ZIP-specific tests added in this slice).
- Source-level review checked test call signatures, serialized-state bounds, no-follow database open, TTL pruning, character/session keys, pause-on-domain-error persistence, restart recovery and active/cache/session caps.
- **No Rust tests, formatter, Clippy or Cargo build were executed.** This execution environment has no local Kira checkout and no `cargo`/`rustc` toolchain. GitHub Actions were not dispatched; no test pass is claimed.

Required verification when a Rust environment is available:
```sh
cargo fmt --all --check
cargo test --locked -p kira-app research::
cargo test --locked -p kira-app --test research_sqlite
cargo test --locked -p kira-app research::content::
cargo test --locked -p kira-app research::netguard::
cargo test --locked -p kira-app
cargo clippy --locked -p kira-app --all-targets -- -D warnings
```
Also run workspace tests and Windows acceptance for app-data ACL/reparse handling and orderly pause/shutdown before production cutover.

## Remaining work — KRP-024 is not complete

1. Wire `SqliteResearchRepository` into the single Runtime owner with the secure application-data path/DACL, lifecycle shutdown/pause, schema recovery and backup/restore policy. Reconcile/migrate legacy Python session JSON without deleting originals.
2. Integrate the new DNS-pinned destination policy with the single production HTTP transport. The transport must consume only validated socket addresses, disable automatic redirects, revalidate every redirect, and explicitly define trusted proxy/system-proxy handling without remote DNS bypass. Test IPv4/IPv6 loopback, private/link-local/reserved targets, DNS rebinding, redirects to internal hosts, proxy bypass, peer pinning, oversized/slow/chunked responses and redirect loops.
3. Port extraction, HTML boilerplate removal, prompt-injection defusing, ranking, freshness and source-independence analysis.
4. Implement typed search/read adapters behind the shared network boundary, preserve cancellation/deadlines end-to-end and use only KRP-018 ModelGateway for synthesis.
5. Migrate Research tools and UI/IPC operations; prove pause/resume, citation identity and character/session isolation with durable storage. Only then retire the Python WebIntel owner.
6. Port News as a separate character-scoped domain: seven-day retention, 180-item cap, source records distinct from generated editorial posts, URL deduplication, source attribution and generation grounded only in known source records.
7. Finish the started Skills slice: wire the shared registry/ZIP installer into the Runtime lifecycle, bind per-character enablement through KRP-020 Settings, inject enabled instructions through KRP-018 ContextBuilder and expose typed IPC; installed Skills remain shared across Kira/Ren/Mika with per-character enablement.
8. Finish MCP config-to-runtime integration: strict JSON-RPC client, stdio/HTTP process lifecycle, user-only server config, named environment-variable secret resolution at call time, SSRF-safe HTTP, bounded schemas/output, rejection of sampling/roots/elicitation and KRP-019-only authorization. Registry metadata must never launch a server automatically.
9. Add Windows/Unix failure, timeout, cancellation, restart, shutdown, privacy/redaction, prompt-injection and cross-character acceptance tests; remove corresponding Python owners only after behavior parity.

## Rollback

No production caller or persisted user data was changed by this slice. Revert the Research/Skills source and test commits and the `kira-app` dependency commits listed above to remove these isolated slices. No destructive migration, Python deletion or legacy data migration has occurred.

## Next implementation step

Complete Runtime composition and shutdown ownership for the SQLite repository only after the Host app-data ACL/path contract is available; then continue with the shared SSRF-safe network adapter. Do not add provider HTTP or model ownership before those security/integration contracts are ready.
