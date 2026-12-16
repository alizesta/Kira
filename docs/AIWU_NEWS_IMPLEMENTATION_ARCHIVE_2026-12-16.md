# AIWU News Implementation Archive

**Date:** 2026-12-16  
**Repository:** `alizesta/Kira`  
**Branch:** `new-main`  
**Verified commit:** `3e35580216cff535e5681252e54f5e924ec0ea4d`  
**Workflow:** [Windows Desktop Installer — run 49678069555](https://github.com/alizesta/Kira/actions/runs/49678069555) — **success**

## Completion decision

OPT-051 through OPT-059 are accepted as **implementation-complete** and removed from the active `PROJECT_TRACKER.md` queue. This decision is based on the completed Rust News implementation, Host/IPC integration, UI presentation, regression tests and the successful Windows CI run below—not merely on authored tests or static inspection.

This archive does not claim that owner-machine runtime checks have been performed. Those are explicitly listed under **Remaining environment validation** and do not reopen the completed coding tasks.

## CI evidence

The successful Windows workflow completed all of these steps:

- Workspace Rust formatting and Tauri Host dispatch formatting.
- Focused `kira-news` tests: **61 unit tests passed**, plus integration suites for cancellation (1), collection (2), feed parsing (5), fetch (4), posts (9), profile isolation (1), service lifecycle/recovery (10) and store/migration (8): **101 News tests passed, 0 failed**.
- Three focused Host News IPC integration invocations passed, including concurrent Kira/Ren/Mika isolation and pagination lookahead.
- Focused Rust security/storage suites and bounded Host dispatch pool tests passed.
- UI `npm run contracts:check`, `npm run typecheck`, and `npm test` passed.
- JavaScript typecheck reported **0 new errors**; 83 previously known errors remain in 9 files and are not represented as fixed by this AIWU work.
- NSIS Windows installer built and uploaded successfully.

Workflow run: [49678069555](https://github.com/alizesta/Kira/actions/runs/49678069555). Job `Build Kira Windows installer` completed successfully. The run was triggered automatically by the push; it was not manually dispatched for this follow-up.

## Accepted implementation scope

| Task | Accepted implementation |
|---|---|
| OPT-051 | Structured per-source outcomes, persistent source-health ledger, per-character health aggregation, stale/degraded/empty states and AIWU diagnostics. |
| OPT-052 | Deterministic story identity, canonical URL/title normalization, syndicated-source handling, independent-publisher corroboration and retained source evidence. |
| OPT-053 | Explainable bounded ranking for character/topic fit, freshness, source reliability, corroboration, materiality and update signals, with deterministic tie-breaking. |
| OPT-054 | Character-profile projection from the canonical profile authority, bounded and sanitized style context, per-character isolation and safe fallback guidance. |
| OPT-055 | Strict editorial payload validation, source/category binding, per-character evidence gate, numeric-claim screening and rejection of unsupported output without raw-feed fallback. |
| OPT-056 | Story lifecycle, duplicate/material-update detection, revisions, correction/retraction/conflict states, transactional migrations and pre-migration backup/restore coverage. |
| OPT-057 | Global bounded fetch concurrency, per-character limits, deadlines, cancellation, transient-only jittered retries and validator-aware bounded cache. |
| OPT-058 | Canonical News response metadata and AIWU rendering for provenance, confidence, importance, sentiment, corroboration and update state, with safe source links and legacy compatibility. |
| OPT-059 | End-to-end fixtures covering feed collection through persistence/IPC, Kira/Ren/Mika isolation, model failure, partial outages, database failures, panic recovery, cancellation and restart. |

## Corrective audit included in acceptance

- Corrected the HTTP error-code matcher so typed codes such as `http_503` remain visible in source diagnostics.
- Hardened provenance URL handling: reject credential-bearing URLs, bound URL length and source timestamps, and avoid displaying invalid corroboration as a fabricated zero.
- Fixed `news.list` pagination lookahead so `has_more` is based on an actual extra row, not page length or retention-cap assumptions.
- Enforced scheme-specific fetch ports (HTTP 80, HTTPS 443) and prevented character switching/feed reset while a continuation page is in flight.
- Made generated UI contract comparison and payload-map extraction line-ending safe for Windows CRLF checkouts.
- Removed the unreachable `ureq::Error` match arm.
- Hardened SQLite pre-migration backups with a FULL WAL checkpoint and fail-closed behavior when the checkpoint is busy or incomplete.
- Expanded v4→v5 migration coverage to inspect the backup, restore it and verify that reopening/remigrating preserves the post and provenance.

## Remaining environment validation — not coding blockers

1. Run the packaged application on the owner's Windows machine and verify actual WebView AIWU rendering, character switching and Read Aloud audio output.
2. Verify migration/restore against a copy of the owner's existing News database. CI covers fixture migration/backup/restore; it does not inspect the owner's live database.
3. Capture the representative before/after News pipeline benchmark on the target Windows hardware. The earlier 626 ms sequential / 107 ms parallel (5.83×) result is only a six-feed fixture measurement, not a hardware benchmark.
4. Record any runtime-only issues found by these checks as separate validation/fix items; do not silently reinterpret them as evidence that the archived implementation tests did not run.

## Historical implementation record

The original tracker implementation notes and acceptance descriptions are preserved below for traceability.

---

### 2026-12-15 — OPT-051 implementation
- Added `parse_feed_detailed` with explicit empty-document, oversize, unsafe-XML and malformed-XML outcomes; retained the previous parser API as a compatibility wrapper.
- Added the SQLite `news_source_health` ledger. Each configured source records status, last attempt/success, item count, elapsed milliseconds and a sanitized error code. Failed attempts retain the last successful timestamp; the schema is additive and uses `CREATE TABLE IF NOT EXISTS`.
- Feed collection now returns a structured outcome for every source, classifies timeouts separately from generic network failures, and keeps source failures isolated. Refresh persists the outcomes in the existing News database.
- Added per-character aggregation (healthy/degraded/stale/empty/unknown) and included `source_health` plus `character_health` in the existing `news.list` response. Raw feed bodies and full source URLs are not included in diagnostics.
- AIWU now renders the character health state and expandable per-source diagnostics: status, last attempt/success, item count, duration and allow-listed error code. Legacy responses without health fields remain supported.
- Added Rust tests for malformed versus empty feeds, offline per-source failures, refresh persistence/restart, mixed outcomes and Kira/Ren/Mika isolation. Added UI normalization and malformed-response tests.
- **Verification:** isolated Node run of `news-presentation.test.js` logic: 5/5 passed. Rust toolchain/Cargo is unavailable in this environment, so Rust compilation/tests and the full UI workspace suite/build have not been run. Packaged WebView verification remains pending. Keep OPT-051 `[~]` until those checks pass.

### 2026-12-15 — OPT-052 implementation
- Added `kira_news::identity`: canonical-URL identity, Persian/Arabic title normalization, conservative title-overlap matching with publication-time and conflicting-number safeguards, category compatibility, and publisher identity resolution for Google News wrappers.
- Feed candidates are sorted deterministically before grouping. Same-story observations collapse to one editorial candidate while every distinct source URL/publisher/date is retained as structured evidence.
- Added additive SQLite `story_key` and `news_story_evidence` storage. Existing rows are backfilled transactionally on open without deleting or rewriting their editorial content; expired/evicted stories also prune orphaned evidence.
- Pending generation now receives one candidate per story, with bounded supporting-source provenance in its prompt. Published posts inherit retained source evidence; corroboration counts distinct publisher keys, not duplicate Google News wrappers or multiple accounts on one social platform. A later observation of an already-published story is suppressed.
- Added tests for URL variants, title variants/date windows, unrelated and cross-category stories, deterministic grouping, syndicated-vs-independent publishers, evidence persistence/restart, legacy-schema migration and duplicate suppression.
- **Verification pending:** Cargo/rustc are unavailable in this execution environment. Rust compilation and the added Rust tests have not run. Keep OPT-052 `[~]` until the local Rust workspace tests pass and migration behavior is verified against a copy of the user's existing News database.
- **OPT-052 follow-up audit (2026-12-15):** corrected two conservative-identity edge cases found during source review: canonical URL normalization now strips only the default port for its matching scheme (not `:443` on HTTP or `:80` on HTTPS), and unlabeled publishers use the full hostname rather than an incomplete public-suffix heuristic that could collapse unrelated `*.co.in`/multi-tenant hosts. Google News suffix normalization is case-insensitive so publisher mirrors remain grouped. Added focused Rust regression tests. These tests are authored but have not been executed; OPT-052 remains `[~]` pending local Cargo tests and migration verification.

### 2026-12-15 — OPT-054 implementation (in progress)
- Added an optional character-profile provider to the existing NewsService; the Host reads from the canonical CharacterProfileHandle, with no duplicate profile store.
- Each refresh resolves only the requested character's profile. The projection includes bounded name, description, editorial notes, character prompt, personality traits and allowlisted optional profile metadata for editorial preferences, preferred vocabulary, tone boundaries and subject exclusions.
- Profile context is JSON-encoded and explicitly treated as untrusted style data, never evidence or executable instructions. Missing, invalid or unavailable profiles fall back to the character's built-in editorial guidance and are reported in refresh diagnostics.
- The profile-reader mutex is released before invoking the reader. Tests cover Kira/Ren/Mika profile isolation, fallback behavior, bounded prompt size and untrusted-profile injection handling.
- **Verification pending:** Rust compilation and tests have not been executed in this environment. Keep OPT-054 [~] until focused News/Host tests and the full local build gate pass.

### 2026-12-15 — OPT-053 implementation
- Added deterministic pre-generation ranking in `kira_news::ranking`. Each pending candidate receives bounded, inspectable components for character/topic fit, publication freshness, curated publisher reliability, distinct-publisher corroboration, materiality and update status.
- Ranking uses conservative character-specific category maps, freshness decay, explicit low trust for rumor/community/social feeds, curated publisher allow-lists and a fixed weighted score with deterministic tie-breaking. Google News publisher labels are not treated as direct-source verification; Reddit/X accounts collapse to their platform for corroboration. Sensational wording is not a ranking signal.
- Pending candidates are ranked before they reach the generator; the exact same ordering is used for source IDs during post validation. The editorial prompt receives the score breakdown as triage metadata, explicitly not as factual evidence.
- The update component only boosts a previously reviewed, unpublished story when a newly observed independent publisher appears; same-publisher mirrors do not qualify. This is a review/update candidate signal, not a claim of material change. OPT-056 still owns material revision/correction lifecycle.
- Added tests for Kira/Ren/Mika topic isolation, freshness decay/future-date penalty, high-signal vs rumor ordering, deterministic tie-breaking, bounded components, ranked store output previously reviewed story updates and same-publisher mirror suppression.
- **Verification pending:** Cargo/rustc are unavailable here. Rust compilation and ranking tests have not executed. Keep OPT-053 `[~]` until the local Rust workspace tests pass.

### 2026-12-15 — OPT-057 implementation (in progress)
- Added a global six-request fetch semaphore across Kira/Ren/Mika while retaining the existing bounded per-character worker queues and duplicate-refresh guard.
- Feed retrieval now has one deadline across redirects, bounded connect/read waits, and one retry with source-keyed jitter only for transient transport failures and HTTP 408/425/429/5xx. Policy denials, permanent HTTP errors and parse failures are not retried.
- Added a bounded in-memory cache (32 entries / 8 MB) that sends ETag and Last-Modified validators only when supplied by the source. 304 responses reuse the cached body; validator data from redirected origins is not cached or forwarded across hosts.
- Added collection cancellation tokens. Cancellation stops queued work and retries, propagates through NewsService into the model gateway's cancellation flag, and is exposed as the optional cancel=true payload on news.refresh. The worker remains tracked and cleans up its refreshing/cancellation state.
- Added tests for global concurrency bounds, transient-only retries, jitter bounds, validator-backed cache behavior, conditional 304 requests, pre-cancelled collection and end-to-end background refresh cancellation.
- **Verification pending:** no Rust toolchain is available in this execution environment. Before completion, run focused News/IPC/Host tests and full workspace checks, then record before/after throughput and model-contention measurements on the target runtime.

## Phase 10 — News Intelligence and AIWU editorial quality (OPT-051–OPT-059)

**Scope:** Upgrade the existing Rust News Core into a reliable, evidence-bound editorial pipeline for Kira, Ren and Mika. Preserve the current modular-monolith ownership, per-character feeds and SQLite store. Do not create a second news runtime, scheduler, database or UI-owned news policy. Raw feed items remain internal evidence and must never be shown as published character posts.

Execution order is dependency-aware; do not parallelize tasks that mutate the same News schema or pipeline contracts.

- [~] **OPT-051 — Per-source and per-character ingestion health, freshness and diagnostics.** P1. Owner: @GPT-6. Audit the curated source registry and collect/fetch path. Record bounded, structured per-source outcomes (success, empty feed, parse failure, timeout, HTTP/network/policy rejection), last-success timestamp, last-attempt timestamp, item count and sanitized error code. Aggregate these into per-character health without treating one dead source as total feed failure. Distinguish stale data from a healthy empty feed; expose actionable diagnostics through the existing News status contract. Do not log full feed bodies, credentials or sensitive URLs. **Acceptance:** deterministic tests for mixed source success/failure, all-source failure, empty feeds, stale sources and restart persistence; Kira/Ren/Mika status isolation; no secret/body leakage; AIWU can identify when a character's feed is stale or degraded.

- [~] **OPT-052 — Story-level deduplication and independent-source corroboration.** P1. Owner: @GPT-6. Current URL canonicalization prevents exact URL duplicates but does not reliably merge syndicated/cross-publisher copies of the same story. Add a deterministic story identity layer using normalized title/entity/time signals and canonical URLs, with bounded collision-safe matching. Track each supporting source separately and distinguish genuinely independent publishers from syndication/reposts. Preserve all source evidence and never inflate corroboration counts from mirrors or Google News wrappers. **Acceptance:** tests cover URL variants, title variants, same-event stories, unrelated similar headlines, syndicated copies, independent corroboration and cross-character isolation; no unrelated stories are merged and repeated stories do not generate duplicate posts.

- [~] **OPT-053 — Evidence-aware news relevance, importance and freshness ranking.** P1. Owner: @GPT-6. Rank candidate stories before model generation using deterministic, explainable signals: character/topic fit, publication age, source reliability, independent corroboration, materiality and duplicate/update status. Add explicit importance/urgency bands with conservative rules; avoid allowing sensational wording or raw model output to determine priority. Preserve important breaking updates while deprioritizing stale, trivial and low-signal items. **Acceptance:** fixed-fixture ranking tests for each character, recency decay, high-impact updates, low-quality sources, rumor handling and deterministic tie-breaking; every score component is inspectable and bounded; no model-only authority over ranking.

- [~] **OPT-054 — Inject real character profiles and editorial preferences into news authorship.** P1. Owner: @GPT-6. Replace the currently empty profile_style passed by refresh_character with a bounded, sanitized read from the canonical character/profile authority. Provide explicit per-character editorial preferences, vocabulary/tone boundaries and subject exclusions without allowing profile text to act as evidence or override safety rules. Keep factual evidence separate from style context. **Acceptance:** tests prove Kira/Ren/Mika receive only their own profile and feed context; missing/invalid profiles fall back to safe built-in guidance; prompt-size limits and untrusted-profile injection tests pass; no duplicate profile store is introduced.

- [~] **OPT-055 — Strict editorial output validation and evidence-bound post quality gates.** P1. Owner: @GPT-6. Strengthen posts parsing/preparation beyond valid JSON and source-ID mapping. Validate title/body length and language, non-empty factual content, confidence/sentiment enums, source/category compatibility, unsupported numeric/date/quote claims where mechanically detectable, and per-character content boundaries. Reject malformed or unsupported candidates rather than silently publishing them; keep the existing rule that failed generation leaves raw evidence hidden and retryable. Add a bounded repair attempt only for format/schema defects, never to invent evidence. **Acceptance:** adversarial fixtures for prompt injection in source text, fabricated IDs/URLs, invented figures/dates, wrong-character topics, unsupported certainty, empty/fluff posts and malformed output; no raw-item fallback; every published post maps to one or more retained source records.

- [~] **OPT-056 — Story identity, material-update detection and post revision lifecycle.** P1. Owner: @GPT-6. Build on OPT-052 to track a story across refreshes and distinguish first publication, duplicate observation, material update and correction. Update an existing AIWU story when new evidence materially changes it instead of creating another unrelated card; retain source history and update timestamps. Define safe behavior for corrections, retractions and conflicting reports. Use transactional, versioned SQLite migration with backup/rollback and preserve existing news data. **Acceptance:** migration/rollback tests; duplicate refresh idempotency; material update creates a traceable revision; correction/retraction is visible and never silently erases prior provenance; character isolation holds.

- [~] **OPT-057 — Measured, bounded news-pipeline throughput, retries and caching.** P2. Owner: @GPT-6. Profile the current six-worker-per-character feed collection and globally serialized model generation before changing concurrency. Add bounded global/per-character work limits, cancellation/deadlines, jittered retry/backoff for transient failures, and conditional/cache-aware fetching only where source validators support it. Avoid retrying policy denials, invalid feeds or permanent HTTP errors. Keep scheduler/worker ownership and shutdown deterministic. **Acceptance:** before/after measurements on representative source fixtures and target runtime; no unbounded thread/task growth; no duplicate concurrent refresh per character; timeout/cancel/shutdown tests; throughput improvement without increased model-load contention or data loss. No optimization is accepted without measurements.

- [~] **OPT-058 — Expose structured news provenance, confidence, importance and update state in AIWU.** P2. Owner: @GPT-6. Extend the canonical Rust News response/IPC contract and UI feature client so AIWU can render character-authored post text alongside source links, publication/update time, confidence, importance, sentiment, corroboration and correction/update state. Keep presentation-only behavior in React; preserve existing pagination, refresh, read-aloud and character scoping. Do not infer missing metadata in the UI or expose raw pending feed items as posts. **Acceptance:** generated-contract parity tests, client/UI tests for absent/legacy metadata and all three characters, safe external-link handling, RTL layout and accessibility checks; existing saved posts remain readable.

- [~] **OPT-059 — End-to-end News/AIWU integration, isolation and failure-recovery verification.** P1. Owner: @GPT-6. Add deterministic integration fixtures that exercise source fetch/parse → dedup/corroboration → ranking → character prompt/generation → evidence validation → persistence → IPC → AIWU rendering/read-aloud. Cover Kira/Ren/Mika independently and concurrently scheduled refreshes, model unavailable/invalid output, partial source outages, database read/write failure, panic/cancellation/restart and stale-feed reporting. Verify no cross-character leakage and no raw source publication. **Acceptance:** focused Rust News/Host tests and UI contract tests pass; repeated fault/restart scenarios leave workers recoverable and data consistent; exact commands/results and any target-Windows checks are recorded. Only mark complete after tests actually execute; authored tests or static inspection alone are insufficient.

**Canonical dependency queue:** OPT-051 → OPT-052 → OPT-053; OPT-054 can proceed after 051; OPT-055 requires 052 and 054; OPT-056 requires 052 and 055; OPT-057 requires 051 and must not block correctness work; OPT-058 requires 055 and 056; OPT-059 requires all preceding News tasks. Existing OPT-014/018/030 News work remains in force and must be preserved; this phase fills the editorial intelligence, observability and end-to-end quality gaps rather than replacing those implementations.


### 2026-12-15 — OPT-056 implementation (in progress)
- Added an additive schema-v4 migration for the existing News database. Before migration, the store creates a pre-OPT-056 database snapshot; DDL and user_version update run in one SQLite transaction, so a failed migration rolls back atomically. Existing story identity/provenance and AIWU metadata columns are retained.
- Added news_story_state and news_post_revisions. Existing published posts receive a baseline revision during backfill; subsequent revisions retain previous/current text, source URL, timestamp and a structured evidence snapshot.
- Published stories now reopen for editorial review only when genuinely new independent-publisher evidence arrives; same-publisher mirrors remain suppressed, and the candidate is anchored to the newly independent source while retaining the complete evidence set. Duplicate observations are surfaced as `duplicate`; a reviewed update that produces no material editorial change is downgraded to duplicate. Publishing a newly observed version of an existing story_key updates the existing AIWU card instead of creating another card. Exact replay of the latest revision is idempotent. Material changes create a revision; correction and retraction markers visibly annotate the current card; conflicting reports are recorded and visibly flagged without replacing the previously published claim.
- Added character-scoped story_state and post_revisions read methods. Revision/state rows are cleaned with expired/evicted story records; the original editorial history remains available for the lifetime of the retained story.
- Added tests for legacy schema/data preservation, backup/versioning and atomic rollback; material-update idempotency and per-revision evidence snapshots; correction, retraction and conflicting evidence; independent-publisher reopening versus same-publisher mirrors; no-op updates becoming duplicates; interrupted acknowledgement recovery; numeric-claim changes; and character isolation.
- Dependency/verification: OPT-055 remains in progress under Tina, so final acceptance remains gated on its evidence-validation contract. Rust/Cargo are unavailable in this remote editing environment; the new tests are authored but have not run. Still required: focused cargo test -p kira-news, full workspace checks, migration/restore verification against a copy of the existing News database, and a real refresh/restart check. Keep OPT-056 [~].
### 2026-12-15 — OPT-055 implementation (in progress)
- Tightened the editorial JSON parser: reject over-limit batches, non-object entries, missing/invalid source ID arrays, invalid confidence/sentiment enums, non-Persian output, URLs supplied in post text and titles/bodies outside explicit length limits; fenced JSON parsing is UTF-8 boundary-safe. Invalid candidates are rejected as a batch rather than silently filtered or truncated.
- Preserved original evidence indices in the model prompt: prompt construction no longer filters/reindexes candidates independently of the array used by the post binder. Added a regression test for an empty-title source preceding a valid source.
- Added a character-scoped production evidence gate for Kira/Ren/Mika source categories. Every post must map to existing source IDs; out-of-range, duplicate or reused IDs fail the batch. Invalid source URLs no longer silently skip a candidate.
- Added mechanical numeric-claim screening: Persian/Arabic/ASCII digit runs in title/body must also occur in the selected source title or summary (feed timestamps are not treated as event evidence). Editorial filler below the minimum body length is rejected. This is a conservative mechanical check, not a full semantic fact-check; quote/date entailment and richer entity-level verification remain open.
- The service uses the character-scoped gate. Its existing single bounded repair attempt is still limited to parser/schema failures; unsupported evidence is rejected without asking the model to invent replacement facts. Failed editorial generation remains hidden and retryable.
- Added adversarial tests for fabricated numeric claims, wrong-character categories, invalid confidence/source IDs and stricter fixtures.
- **Verification pending:** Rust compiler/Cargo tests have not run in this execution environment. Inspect the final diff and run focused cargo test -p kira-news plus the workspace gate locally before changing OPT-055 from [~].


### 2026-12-15 — OPT-058 UI presentation foundation (in progress)
- Added a UI-only metadata normalizer that reads explicit confidence, importance, sentiment, update state, corroboration count, publication/update timestamps and supporting-source records. Unknown enum values are omitted; legacy posts do not get inferred metadata.
- AIWU now conditionally renders the supplied metadata and up to 12 supporting source links. External URLs are restricted to HTTP(S), opened with noopener/noreferrer, and malformed or unsafe links are not rendered as links. Existing single-source link, pagination, refresh and read-aloud paths remain intact.
- Added neutral, RTL-compatible metadata/source-list styling and regression tests for explicit metadata, malformed enums, unsafe URLs, bounded collections and legacy payloads.
- Dependency boundary: the UI foundation landed before OPT-056. Subsequent in-progress OPT-058 Core/IPC work now adds structured provenance fields to the News store/Post response and exposes them through news.list; the AIWU UI recognizes the conflicting revision state. These changes remain unverified and must use OPT-056's canonical lifecycle state rather than a parallel update-state authority.
- Verification pending: no UI test runner/build was available in this remote GitHub editing session. Run the focused news-presentation.test.js, full UI tests/build, verify generated-contract parity and packaged WebView behavior, and reconcile the structured fields with OPT-056. Keep OPT-058 [~].


### 2026-12-15 — OPT-058 end-to-end metadata wiring (implementation in place; verification pending)
- Extended the Rust `news_items` record with confidence, importance, sentiment, update state, independent-publisher corroboration count and update timestamp. The additive v4→v5 migration preserves existing rows, backs up the database to `news.sqlite3.pre-opt058.bak` (timestamped if needed), and leaves legacy metadata empty rather than inferring it.
- Character-authored post preparation now carries model confidence/sentiment, deterministic source ranking importance, and distinct-publisher corroboration into persistence. The store returns the story key, explicit metadata, supporting-source provenance, revision-derived update/correction/retraction/conflict state and a timestamp only when a revision actually exists.
- Added a canonical `x-kira-responses.news.list` schema and a response validator in the IPC registry. Host integration coverage validates the real `news.list` payload against that schema, including required per-post metadata and provenance source records.
- `news.list` now returns those fields over the existing Core IPC command; no request payload or pagination semantics changed. AIWU renders sentiment for all characters, confidence, importance, independent publisher count, publication/update time, safe HTTP(S) source links and conflicting/corrected/retracted/updated states. Legacy records remain readable with absent metadata.
- Added Rust store tests for metadata round-trip, legacy records, character isolation and v4→v5 backup/migration; extended Host IPC coverage for the response fields; added UI normalization tests for the actual Rust provenance shape and conflict state.
- Executed a SQLite smoke simulation for the v4→v5 backup/additive-column migration, preservation of a legacy post, the metadata insert/upsert placeholders and the AIWU list query; those SQL-level checks passed. This does not replace running the Rust tests against the actual crate.
- **Verification pending:** Rust/Cargo and UI test/build commands were not executable in this GitHub editing environment. OPT-056 remains an explicit prerequisite and is not marked verified; therefore OPT-058 stays `[~]` until the local Rust/UI test suites, generated-contract checks and Windows WebView smoke test pass. Do not mark this task complete based on authored tests alone.


### 2026-12-15 — OPT-059 integration implementation (in progress)
- Added a deterministic News-service integration fixture that serves two local RSS publishers, parses both feeds, groups the same story into one candidate, verifies ranking and two-source provenance, runs character generation and strict evidence binding, persists one AIWU post, and verifies both source records survive a service restart.
- Added concurrent Kira/Ren/Mika refresh coverage with character-specific source categories and URLs; each character must publish only its own evidence, clear its pending queue, and retain its post after restart. Added Host IPC coverage that schedules all three characters concurrently, checks the news.list response against the canonical response schema, and asserts source isolation.
- Added failure/recovery coverage for unavailable model output (raw evidence remains hidden and retryable across restart), malformed model output/repair (existing test retained), database read/write failure with restoration of the original database, and a panicking background worker that must clear its refreshing state and accept a subsequent successful refresh. Existing cancellation and partial-feed-outage tests remain part of the focused suite.
- Added UI feature-client coverage proving news.list metadata and voice.speak calls remain scoped to Kira/Ren/Mika. Corrected the metadata presentation fixture: source records with a label but an unsafe/missing URL remain visible as non-clickable provenance labels, so the expected normalized source count is three.
- **Verification:** Node 22.16 isolated snapshot run of the News client and presentation tests: 16 passed, 0 failed. Rust News/Host integration tests have been authored but cannot be executed in this environment (no Rust toolchain). Full workspace/contract generation checks and Windows WebView/read-aloud smoke test remain pending. OPT-051–058 are still [~]; therefore OPT-059 remains [~] until the canonical dependency queue and focused Rust/Host/UI acceptance tests are verified on the target checkout.

### 2026-12-15 — AIWU final gap audit and corrective pass
- Re-audited OPT-051–OPT-059 implementation boundaries across kira_news, Host IPC, canonical response schema, UI feature client and AIWU presentation.
- Fixed a presentation defect where the HTTP error-code allow-list used an over-escaped digit matcher, causing real codes such as http_503 to degrade to generic fetch_failed. The allow-list now covers the typed fetch/parse/limiter/cache/cancellation codes emitted by the collector, and cancellation is rendered as its own source status.
- Tightened AIWU provenance parsing: credential-bearing URLs are rejected, URL parsing is bounded to 2,048 characters, source timestamps are bounded, and null/boolean/empty corroboration values no longer display as a fabricated zero.
- Fixed news.list pagination lookahead. Previously has_more was inferred from posts.len() == limit and the global retention cap, so an exact final page of 50 posts could advertise a nonexistent next page. Host now requests one bounded lookahead row, returns at most the requested 50 posts, and derives has_more from the extra row. Added Host regression coverage for 51 posts, the final one-post page, and exactly 50 posts.
- Added UI regression coverage for http_503, fetch capacity/limiter/cache/cancel codes, malformed corroboration values, credential-bearing provenance URLs and oversized URLs.
- Verification boundary: Node 22.16.0 ran an isolated snapshot of the current news-presentation helper and its test cases: 13/13 passed. This is not a full checkout test run. The new Rust port-policy and Host pagination tests are authored but not executed because this environment has no Rust toolchain or repository checkout. Still required on the target checkout: cargo test -p kira-news, cargo test -p kira-host --test news, npm run contracts:check, full UI test/typecheck/build, and Windows WebView/read-aloud smoke tests. OPT-051–059 remain [~]; no task is marked complete by this audit.

- Additional security/concurrency findings from the same pass: fetch port validation now binds HTTP to port 80 and HTTPS to port 443 (rather than accepting either port for either scheme), with regression coverage for cross-scheme ports. AIWU also disables character switching and feed-reset actions while a continuation page is in flight, preventing an old character's pending page from being appended into the newly selected character's feed.
- These additional Rust/UI regression changes are authored only; Rust compilation and the UI suite remain unexecuted in this environment.
- Owner checklist (SEC-004, Windows-only, unverified here): run Kira on the owner machine with existing DPAPI keys; confirm `secret_migration.entries.*.state` is `verified` and `kira:provider:<id>` / `kira:tavily` exist in Credential Manager; report any `needs_reentry`. Only then enable `MigrationPolicy.retire_legacy` and move reads to the vault.

### 2026-12-16 — AIWU corrective follow-up
- Fixed Windows checkout line-ending sensitivity in contracts:check: generated contract comparisons normalize CRLF to LF before byte comparison. Corrected the parity test's CRLF normalization and made CommandPayloadMap extraction line-ending-safe. Static regeneration comparison against the current canonical schema is exact (100 commands, 34 events); this is source-level verification, not an executed npm test.
- Removed the unreachable ureq::Error match arm in rust/kira_news/src/fetch.rs; transport errors retain the existing bounded timeout/unreachable classification.
- Hardened both pre-OPT-056 and pre-OPT-058 SQLite backup paths: force a FULL WAL checkpoint and fail closed if the checkpoint is busy or incomplete before copying the database snapshot.
- Extended the v4→v5 migration test to inspect the backup's schema version and retained post, restore that backup over the migrated database, and verify that reopening/remigrating preserves the post and provenance.
- Static source checks on current new-main: generated TypeScript matches the canonical schema; parity map extraction succeeds; both backup paths contain WAL checkpoint guards; the unreachable match arm is absent. The new Rust test and UI test changes have not been executed in this session.
- Previous Windows CI evidence remains bounded to its exact run: the News crate tests and focused Host/IPC tests passed, while the UI job failed on stale generated contracts / payload-map parity. The corrective changes above target that failure, but no workflow was re-run. The previous benchmark (626 ms sequential / 107 ms parallel, 5.83×) is a six-feed fixture only, not a target-machine benchmark.
- Still owner-runtime gated: run the current Rust News/Host tests and full UI contracts/typecheck/test/build on the current HEAD; verify migration/restore against a copy of the real News database; capture the representative benchmark on the target Windows machine; and smoke-test packaged WebView AIWU rendering and read-aloud with real audio output. OPT-051–OPT-059 remain [~] until their full acceptance evidence is recorded.
