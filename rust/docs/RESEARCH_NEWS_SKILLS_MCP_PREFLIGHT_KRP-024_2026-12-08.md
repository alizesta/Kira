# Research, Search, News, Skills and MCP Preflight — KRP-024

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-024 implementation is not started. KRP-005 and KRP-011–019 Runtime/domain/identity/capability prerequisites remain open.
**Execution:** Source inspection only; no web search, news refresh, MCP server, skill installation, network request, code, settings or dependency was changed; no tests, Cargo commands or Actions were run.

## 1. Web search and Deep Research

kira/webintel is a provider-independent research engine: search/read/extract/rank/compare/report are plain code and do not call a model directly. It currently uses kira/websearch.py for provider fallbacks (Tavily, Gemini/Google and DuckDuckGo).

Current behavior:
- Search kinds include web, news, docs and images; result count is bounded and cached within a research Session.
- ResearchStore holds searches, fetched-page excerpts, findings, subtopics, report state and budget outside the model conversation so provider failover does not lose progress.
- Deep Research runs plan → search/read per subtopic → fill evidence gaps → analyze/report; it has explicit search/page/time budgets, deadlines, pause/resume and cancellation.
- A page may be opened only if its URL came from the user's message or the current research Session's known search/page URLs. A fetched page cannot direct Kira to an arbitrary new address.
- netguard normalizes URLs, checks public/global address safety, blocks private/internal destinations and unsafe redirects/proxies, bounds redirects/bytes/time, respects the user's configured proxy/VPN, clears cookies and redacts/refuses secrets/private values in outbound search queries and URLs.
- extract removes boilerplate and defuses prompt-injection/tool-protocol-like content before text is passed to the model. Results retain publisher/date/source-kind/credibility metadata and bounded excerpts.
- rank classifies source kind/credibility, canonicalizes URLs and supports source independence/gap analysis.

These are important security and quality contracts; do not replace them with a naive HTTP fetcher or model-directed URL opener.

## 2. Character-scoped News

kira/news_feed.py owns a separate rolling seven-day News store in news_feed/news.sqlite3. It is not personal Memory and does not read/write the Memory domain. Current store limits are 180 items per character; the built-in character IDs are Kira, Ren and Mika.

kira/news_sources.py defines curated RSS/Atom/Google News sources tuned by character/category. Feed collection uses the SSRF-safe fetcher and bounded concurrent requests. Health feeds have local category filtering.

NewsFeedStore persists source records, model-authored posts, URL deduplication, expiry, processing state and per-character refresh status. kira/news_post_generator.py asks the character's configured Chat model to create short editorial posts from new source records, preserving source IDs and confidence/sentiment. Existing posts are context, not evidence; unsupported facts, invented dates/figures/quotes and stale duplicates must be rejected.

Preserve separate character feeds, the seven-day expiry, 180-item cap, source deduplication, editorial voice, source attribution and the distinction between source records and generated posts. Do not merge News with Chat transcript, Memory or Emotion stores.

## 3. Shared Skills

kira/skills/registry.py implements a shared instruction-only Skill library. Each Skill is a directory with manifest.json and SKILL.md; only SKILL.md is supported. Manifest and instruction files are bounded (256 KiB), skill IDs are validated, library size is capped at 200, ZIP paths/symlinks and unsafe sources are rejected, and installation is staged/atomic. Skill bundles are never executed as code.

kira/skills/service.py owns global enablement plus per-character enabled_by_character/disabled_by_character overrides. A character-specific disable overrides global enablement. Skill text is explicitly untrusted guidance: it cannot grant capabilities, override system policy or authorize tool actions.

All installed Skills must remain shared and installable for Kira, Ren and Mika; enablement and invocation context may be character-scoped. Do not create Kira-only skill registries or copy the shared library into each character profile.

## 4. MCP lifecycle and trust boundary

kira/mcp/config.py reads kira_mcp.json from the user's data directory. The file is intentionally user-authored only: tools/models cannot register or edit MCP servers. It supports bounded stdio and HTTP servers (maximum 12), timeouts, max-tools, per-tool allow/deny and user-declared permission levels. Credentials are named environment variables, not values stored in the MCP config file.

kira/mcp/client.py is a minimal JSON-RPC MCP client. It launches only configured stdio commands with an explicitly constructed environment; it rejects server-originated requests such as sampling/roots/elicitation so a server cannot reach the model or local disk through Kira. HTTP transport has bounded response/deadline behavior and safe redirect handling.

kira/mcp/hub.py owns background server refresh, per-server locks, reconnect backoff, tool discovery/schema validation, registration into the existing ToolRegistry, and bounded shutdown/interrupt. Server annotations such as readOnlyHint are ignored because the server is untrusted. Permission level comes only from the user's config; a lower-risk server tool also requires the user's current message to mention the server/name/keyword. MCP output is labeled untrusted and must pass normal KRP-019 authorization/taint policy.

The public MCP Registry search is discovery only. Registry metadata never launches a server automatically; user confirmation and an explicit local config entry are required.

## 5. Target Rust ownership

Rust Runtime owns the application lifecycle and typed domain services for Research/Search, News, Skills and MCP. Tauri exposes explicit user-approved operations; React renders bounded results/status. Search/network, MCP process and external server output remain untrusted adapters.

Required ownership:
- Search/Research: safe query/URL policy, research Session budget, cache, source evidence, extraction/ranking and resumable report state; one provider-independent engine using KRP-018 ModelGateway only for final synthesis.
- News: one character-scoped rolling store and refresh scheduler, with explicit source provenance and generated-post pipeline.
- Skills: one shared installation/library authority, strict manifest/file bounds, global/per-character enablement and untrusted instruction injection into context.
- MCP: one server configuration authority, one process/client lifecycle, strict protocol parser, bounded tool schemas and output, no server-originated privileged callbacks.
- Capability boundary: discovered MCP tools are descriptors, not automatically authorized capabilities; KRP-019 performs the only authorization/approval/taint/idempotency checks.

## 6. Migration order

1. KRP-011–019 establish shared time/deadline/events, identity, ModelGateway, ACI/capability catalogue and execution broker.
2. Port netguard URL/SSRF/secret policy as a shared safe network adapter before migrating web search or MCP HTTP.
3. Move ResearchStore/session budgets and deep-research orchestration into the Rust Research domain; preserve pause/resume, cache and source evidence.
4. Move extraction/ranking/report construction into provider-independent Rust modules; keep provider search adapters behind typed network ports.
5. Move NewsFeedStore and refresh/post generation into a News domain with character-scoped store and shared ModelGateway.
6. Move Skill registry/install validation and shared per-character enablement into Rust; retain instruction-only/no-code policy.
7. Move MCP config/lifecycle/client into Rust with the same user-only configuration boundary, explicit env-secret references, protocol restrictions and KRP-019 tool registration.
8. Integrate all external outputs as untrusted provenance; no model/remote server can mutate its own permissions or install a new server/skill.
9. Remove Python webintel/news/skills/MCP owners and Qt registry workers per feature slice after parity and shutdown tests.

## 7. Required security and behavior tests

- SSRF: loopback/private/link-local/multicast/reserved/IPv6/IPv4-mapped addresses, DNS rebinding, redirect to internal host, proxy bypass, oversized/slow/chunked body and redirect loops;
- outbound privacy: secrets/API keys/tokens/passwords/private identifiers are refused or redacted from search query, URL, headers, logs and errors;
- URL provenance: user-provided/current-research URLs only; fetched page cannot instruct arbitrary navigation;
- prompt injection: HTML/script/hidden text/tool-like syntax and remote instructions are defused and marked untrusted;
- Research budgets/deadlines/pause/resume/cache preserve evidence and never exceed configured search/page/time limits;
- News feeds are isolated per character, expire after seven days, cap at 180, dedupe canonical URLs and preserve source IDs/confidence;
- news post generation cannot invent source IDs, facts, dates, figures, quotes or corroboration; stale duplicates are skipped;
- Skills: ZIP traversal/symlink/bomb/file-count/size/manifest mismatch/duplicate ID/unsafe path rejection; install atomicity; no executable code; character disable override;
- shared Skill library visible to all characters with per-character settings isolation;
- MCP: no automatic server launch from registry metadata; no server-originated sampling/roots/elicitation; strict JSON-RPC/schema/size/deadline handling;
- MCP process receives only declared environment variables plus short safe system allowlist; secret env values never appear in logs or outputs;
- MCP tools default to sensitive/approval unless user config explicitly lowers level; annotations are ignored; server mention gate and current user intent are enforced;
- MCP timeout/connection loss is not retried when a call may have had a side effect; shutdown interrupts child processes and joins boundedly;
- remote server output remains untrusted and cannot inject a capability, alter settings, or bypass KRP-019.

## 8. Verification boundary

Reviewed: webintel engine/extract/netguard/session/rank, news feed/source/post generator, Skills registry/service, MCP config/client/hub/registry and Chat search application service.

No network request, RSS refresh, MCP server, registry query, Skill install, model synthesis or test was run. This preflight does not certify external source availability or owner-specific MCP environment variables. KRP-024 implementation remains ordered after KRP-011–019 and gated by KRP-005.

**No external server was launched and no user configuration was modified.**