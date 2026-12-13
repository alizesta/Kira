# Kira Optimization Tracker

**Program:** Kira Optimization  
**Active branch:** `new-main`  
**Tracker owner:** Project owner  
**Created:** 2026-12-13  
**Previous tracker:** [Archived Kira Platform Rebuild Tracker](docs/PROJECT_TRACKER_ARCHIVE_2026-12-13.md)  
**Architecture reference:** [Platform Rebuild Architecture](docs/PLATFORM_REBUILD_ARCHITECTURE.md)

> This is the single active implementation tracker for the next quality phase. Its purpose is to make the existing Kira Core and Web Shell measurably independent, modular, secure, reliable, observable and performant. Improve the existing architecture in place; do not perform a wholesale rewrite or introduce parallel runtimes.

## Mission: an evidence-backed 10/10 architecture

At completion, Kira must have one authoritative Rust application Core, a replaceable React Web Shell, thin Tauri/native adapters, explicit domain ownership, mechanically checked contracts, deterministic lifecycle, recoverable persistence, least-privilege security and measured performance.

**10/10 is an acceptance result, not a promise or a checkbox.** It may be declared only after all 40 tasks have passed their acceptance criteria, the scorecard below is 10/10 in every dimension, all required target-Windows and real-runtime evidence is recorded, and an independent architecture review finds no unresolved critical/high-severity issue. Averages cannot hide a weak dimension.

The objective is not to create more layers, crates, processes or abstractions. Keep a modular monolith unless measurements prove process isolation is necessary. Preserve existing features, user data, Kira/Ren/Mika separation, offline behavior and the current single Runtime/dispatcher/event authority.

## Historical status and carried scope

The previous tracker contained 62 task rows: 53 marked `[x]` and 9 marked `[!]` at the archived snapshot. All original task details and evidence are preserved in the archive. The 9 blocked items remain open as engineering scope and are explicitly mapped into these 40 tasks; they have not been declared complete.

The earlier source audit also identified concrete defects in Provider routing, attachments, message edit/regeneration, IPC response shapes and size limits, route configuration, request cleanup, SQLite error handling, history pagination, Voice event polling, message-delete result handling, keyboard shortcuts, JS/JSX type checking and worker panic finalization. These must be revalidated against the current source and closed under the relevant tasks below.

## Status semantics

- `[ ]` Not started.
- `[~]` In progress — claim the task and record the owner before editing.
- `[x]` Completed and verified — implementation, focused tests, regression checks and evidence are recorded.
- `[!]` Blocked — exact blocker, impact and safe next action are recorded.

A code change, source inspection, authored-but-unrun test, green build alone, or assumption about Windows acceptance is not sufficient for `[x]`. Do not claim a test, benchmark, security check or platform result unless it was actually executed. Record skipped/unavailable checks plainly.

## Non-negotiable engineering rules

1. Work on `new-main`; never commit directly to `main`. Before each write, inspect current HEAD and target blobs. Preserve concurrent work and use expected-SHA/fast-forward updates.
2. Do not run GitHub Actions unless the owner explicitly requests it. Prefer local tests and report environment limitations.
3. Preserve the existing application behavior and user data. No destructive migration without a tested backup, restore path and rollback.
4. Keep one composition root, one Runtime authority, one command registry, one event authority and one owner per persistent store. Do not add duplicate schedulers, buses, registries, stores or agent loops.
5. Domain code must not depend on React, Tauri, Windows APIs, concrete database drivers or provider SDK implementations.
6. UI code must not own domain policy, provider routing, credentials, device ownership or direct database access.
7. Native commands remain thin adapters. Enforce least privilege and validate every request at the Core boundary.
8. Prefer typed errors and explicit states. Avoid production `unwrap()`/`expect()` and silent error-to-default fallbacks.
9. Every long-running operation must support scoped cancellation, deadlines, bounded work/queues and exactly one terminal outcome.
10. Optimize only after profiling. Every performance change must include a before/after measurement and retain correctness.
11. Do not leave compatibility paths, dead code or duplicate implementations after a vertical-slice cutover.
12. Avoid microservices and unnecessary framework additions. Introduce new crates/processes only when an evidenced boundary requires them.
13. Every task records files, interfaces, data impact, tests actually run, failures, benchmark/security evidence where relevant, rollback and remaining limitations.
14. One primary implementation owner per task. Do not edit tasks or files actively owned by Hana or another contributor; reconcile changes from the latest branch before proceeding.

## 10/10 acceptance scorecard

Every dimension must independently score **10/10** at final review:

| Dimension | Required proof for 10/10 |
|---|---|
| Architecture and ownership | One owner per state/policy/side effect; documented boundaries; no hidden cross-domain state mutation. |
| Dependency integrity | Acyclic, inward dependency graph; forbidden dependency rules enforced automatically. |
| Core independence | Rust Core runs, starts, stops and is tested without React or Tauri; no UI-owned application lifecycle. |
| Web Shell quality | Presentation-only UI, page lifecycle cleanup, typed domain clients, accessible Persian RTL/English LTR and replaceable transport. |
| Contract integrity | One canonical IPC schema; generated or mechanically checked Rust/TypeScript contracts; no shape drift. |
| Runtime reliability | Deterministic request state machine, exactly-once finalization, cancellation, timeout, backpressure, panic and shutdown coverage. |
| Data integrity | Single-writer ownership, transactional/idempotent migrations, backup/restore, corruption handling and character isolation. |
| Security and privacy | Threat model, least privilege, fail-closed authorization, secret isolation, bounded I/O and adversarial tests. |
| Observability and recovery | Correlated structured diagnostics, health/readiness, redaction, actionable fault evidence and tested recovery. |
| Performance and verification | Agreed budgets measured on target hardware; no unexplained regressions; complete local, integration, fault and Windows evidence. |

**Final gate:** zero unresolved critical/high-severity defects; all medium/low findings fixed or explicitly owner-accepted with bounded risk and a deadline; all scorecard dimensions independently evidenced; independent reviewer sign-off plus owner acceptance. If evidence is missing, the score is not 10/10.

## Execution phases

The 40 tasks are grouped into 8 phases of 5 tasks. Execute in dependency order. A later task may be inspected early, but implementation must respect prerequisites and ownership.

---

## Phase 0 — Forensics, baseline and architecture decisions (OPT-001–OPT-005)

- [~] **OPT-001 — Freeze the optimization baseline and acceptance environment.** [Initial static baseline](docs/OPTIMIZATION_BASELINE_2026-12-13.md) recorded at source commit `0e929c529d368738cd5741b14cc03f627f3b3aa8`; target-machine tool versions, execution results and performance measurements remain pending. Record the exact source commit, Rust/Node/npm/Tauri/WebView2 versions, workspace/package layout, supported Windows target, current test inventory, known failures and reproducible build commands. Capture startup, idle CPU/RAM, UI responsiveness, Chat first-token/stream latency, Voice input-to-output latency, memory growth and representative long-session behavior. Define measurement methodology and provisional budgets with the owner; do not invent targets after seeing results. **Acceptance:** versioned baseline report, reproducible commands, raw measurements and a list of unavailable hardware/environment checks.
- [~] **OPT-002 — Build the complete dependency and layering graph.** [Machine-readable graph](docs/DEPENDENCY_GRAPH_2026-12-13.json) and [source audit](docs/DEPENDENCY_AUDIT_2026-12-13.md) recorded at the inspected `new-main` HEAD. Static Cargo and npm package graphs show no package cycles; compiler-resolved module graph and toolchain verification remain pending. Generate Cargo crate/module, React package, UI import, Tauri command, Python-adapter and external-process dependency graphs. Detect cycles, reverse dependencies, hidden dynamic imports, duplicate implementations and unowned edges. Distinguish production runtime dependencies from developer tools and approved external adapters. **Acceptance:** machine-readable graph plus reviewed violation report; every production dependency has a named owner and purpose.
- [~] **OPT-003 — Establish the ownership and state inventory.** [State inventory](docs/OWNERSHIP_STATE_INVENTORY_2026-12-13.md) and [machine-readable map](docs/OWNERSHIP_STATE_INVENTORY_2026-12-13.json) captured. Source review found split active-character selection (`profiles.json` vs `settings.json`), duplicate font-scale persistence, a Voice profile schema-key mismatch and separate attachment retention; reconciliation and runtime tests remain pending. Map ownership for character/profile, session, conversation, turn, request, Memory, Emotion, Voice, Vision, Provider, Settings, tools, files, devices and persisted data. Identify every mutable state copy, cache, writer, synchronization mechanism and UI mirror. **Acceptance:** one authoritative owner and write path for every state item; documented read models, cache invalidation and cross-character isolation rules.
- [~] **OPT-004 — Trace critical end-to-end execution paths.** [Critical flow traces](docs/CRITICAL_FLOW_TRACES_2026-12-13.md) and [machine-readable graph](docs/CRITICAL_FLOW_TRACES_2026-12-13.json) recorded. Source review found unresolved attachment/IPC mismatches, regeneration metadata drift, detached-worker cleanup gaps and an MCP discovery-only boundary; end-to-end runtime verification remains pending. Trace Chat, streaming, Voice, Vision/capture, Memory retrieval/write, Provider routing, MCP/Kode/tool approval, file attachments, startup and shutdown from UI interaction to Rust domain service and infrastructure adapter. Include normal, failure, cancellation and recovery paths. **Acceptance:** sequence diagrams or equivalent traces with exact source locations, contracts and ownership at every boundary; all unhandled transitions listed.
- [~] **OPT-005 — Ratify target architecture, threat model and SLOs.** [Architecture/threat review](docs/OPTIMIZATION_ARCHITECTURE_REVIEW_2026-12-13.md), [16-item risk register](docs/OPTIMIZATION_ARCHITECTURE_RISK_REGISTER_2026-12-13.json) and [10-SLO proposal](docs/OPTIMIZATION_SLO_PROPOSAL_2026-12-13.md) recorded. Existing 2026-12-08 target decision is reaffirmed; KSE launcher integration, per-window Host authorization, attachment/worker gaps and owner-approved numerical budgets remain open. Reconcile current reality with the approved platform architecture. Decide only evidence-backed boundaries, document ADRs for material changes, define service-level objectives and performance budgets, set severity definitions and create the defect register. **Acceptance:** owner-approved architecture/ADR set, threat model, objective SLOs, risk register and traceability from every known blocker/audit finding to an Optimization task.

## Phase 1 — Rust Core independence and modular boundaries (OPT-006–OPT-010)

- [~] **OPT-006 — Reduce Host to a composition root and lifecycle boundary.** [Host composition audit](docs/HOST_COMPOSITION_AUDIT_2026-12-13.md) and [machine-readable inventory](docs/HOST_COMPOSITION_AUDIT_2026-12-13.json) recorded. Bootstrap reduced from 1,101 to 674 lines by moving profile migration/defaults, storage-path selection and Host adapters to their owning modules; current Cargo/Windows verification remains pending. Audit the responsibilities in `kira_host`, especially bootstrap and dispatch. Extract cohesive runtime construction, service registration and lifecycle coordination behind explicit interfaces without creating a service locator or duplicate registry. **Acceptance:** Host wiring is thin and reviewable; startup order is explicit; dependencies are injectable in tests; existing behavior and shutdown semantics remain intact.
- [ ] **OPT-007 — Enforce bounded-context and hexagonal boundaries.** Define stable ports for Chat, Brain, Identity, Memory, Emotion, Voice, Vision, Providers, Research, Kode and persistence. Move business rules inward; keep SDK, SQLite, filesystem, device and OS details in adapters. **Acceptance:** domain modules compile and test without platform/transport implementations; cross-domain calls use typed application services or events; no domain reaches into another domain's private store.
- [ ] **OPT-008 — Prove the Rust Core runs headlessly and independently.** Provide a supported Core entry/use-case surface that can initialize, accept work, emit events, report health and shut down without mounting React or starting Tauri. Reuse the existing Host/hostd seams where appropriate; do not add a parallel runtime. **Acceptance:** automated headless integration tests exercise Chat/use-case startup, cancellation, persistence and shutdown with no WebView/Tauri process; the same Core instance is used by the desktop host.
- [ ] **OPT-009 — Make dependency direction mechanically enforceable.** Add deterministic checks over Cargo metadata and frontend package/import graphs for prohibited edges, accidental cycles, duplicate ownership and unsupported platform imports. Keep exceptions narrow, documented and reviewed. **Acceptance:** local verification command fails on fixture violations and passes on the actual repository; the check is part of the documented release gate.
- [ ] **OPT-010 — Stabilize Core APIs and module documentation.** Document public types, IDs, invariants, errors, lifecycle expectations and compatibility guarantees for each production crate/bounded context. Reduce accidental public APIs and avoid a bloated shared kernel. **Acceptance:** each production crate has a clear purpose, public-contract documentation and focused tests; shared kernel contains only genuinely domain-neutral primitives.

## Phase 2 — Web Shell, Tauri and contract integrity (OPT-011–OPT-015)

- [ ] **OPT-011 — Separate UI presentation from domain clients.** Move command orchestration, response normalization, retries, validation and domain-specific request behavior out of page components into typed feature clients/hooks. Pages render view state and dispatch user intent only. **Acceptance:** Chat, Settings, Voice, Home, Memory, Vision, Projects, News and Companion use a consistent client boundary; no page accesses storage or embeds business policy; client behavior is independently testable.
- [ ] **OPT-012 — Establish one canonical, generated IPC contract.** Make the versioned schema the source of truth for command names, payloads, responses, errors, events and streams. Generate or mechanically verify Rust and TypeScript types; validate required/optional fields and response envelopes; cover every registered and unimplemented command. Fix observed Provider ID, Attachment envelope, Edit/Regenerate metadata and Delete result-shape mismatches. **Acceptance:** contract generation/check is deterministic; a deliberate schema drift fails local checks; contract tests prove every command and event agrees on both sides.
- [ ] **OPT-013 — Harden the Tauri/native boundary and per-window permissions.** Review every command/plugin/capability, CSP, filesystem/dialog access, clipboard, notifications, shortcuts, window controls, companion controls, deep links and update surface. Keep commands thin and reject untrusted payloads at the Core boundary. Review global Tauri API exposure and remove permissions not required by actual call sites. **Acceptance:** command-to-capability matrix, least-privilege manifests, production/dev CSP review, negative authorization tests and no arbitrary shell or unrestricted file access from WebView.
- [ ] **OPT-014 — Unify UI state, errors, loading and mutation semantics.** Define consistent pending/success/empty/stale/failed/cancelled states, optimistic-update rollback, request correlation, stale-response rejection, user confirmation for destructive actions and typed error presentation. Fix keyboard shortcuts while editing and ensure JSX/JS files are covered by lint/type/syntax checks. **Acceptance:** critical pages have tested success/failure/race behavior; no silent false-success; no shortcut steals typing input; all production frontend sources are covered by static checks.
- [ ] **OPT-015 — Make page and transport lifecycle deterministic.** Define mount/activate/deactivate/unmount ownership for subscriptions, timers, polling, stream readers, media tracks, observers and native listeners. Prevent overlapping polls and out-of-order event handling; support a replaceable transport for browser tests/dev without fabricating production capabilities. **Acceptance:** repeated navigation/window hide/show leaves no leaked listeners/timers; streams preserve sequence; all in-flight requests are cancelled or safely finalized; Web Shell can be exercised without launching Tauri.

## Phase 3 — Runtime lifecycle, concurrency and fault containment (OPT-016–OPT-020)

- [ ] **OPT-016 — Implement one explicit request lifecycle state machine.** Define legal states and transitions from creation/admission through queue/run to completed, failed, cancelled or timed out, then finalization. Bind request ownership to character/session/conversation and reject cross-scope cancellation. **Acceptance:** every path reaches exactly one terminal state and one cleanup/finalization; registry/session entries are removed; transition invariants are property- or model-tested.
- [ ] **OPT-017 — Unify deadlines, cancellation, retry and idempotency.** Propagate cancellation/deadline tokens through queues, providers, tools, Voice and persistence boundaries. Define retry safety by operation class and prevent duplicate side effects. Apply bounded queue capacity, backpressure and per-session fairness. **Acceptance:** timeout/cancel tests cover queued and running work; retries do not duplicate messages, tool execution or writes; queues remain bounded under overload.
- [ ] **OPT-018 — Make worker panic and task failure cleanup-safe.** Audit every thread/task spawn, join, panic boundary and detached worker. Use guards/supervision so panic, early return and thread-creation failure cannot strand requests, consume budgets or skip cleanup. **Acceptance:** injected panic and spawn failure produce one observable terminal error, release resources and leave the Runtime usable; no unbounded detached worker remains.
- [ ] **OPT-019 — Guarantee ordered, bounded event and stream delivery.** Define sequence numbers, correlation, per-scope ordering, bounded buffering, overflow policy, listener disposal and terminal-event semantics. Reuse the single EventHub; do not introduce another bus. **Acceptance:** concurrent Chat/Voice/domain events cannot be reordered or silently lost; overflow is explicit and observable; subscriber teardown is tested.
- [ ] **OPT-020 — Make startup, health, shutdown and restart deterministic.** Define startup phases, readiness checks, service dependencies, degraded states, shutdown deadlines, drain order and restart/recovery behavior. Ensure main-thread ownership constraints are respected. **Acceptance:** cold start, partial startup failure, graceful shutdown, forced timeout and restart tests leave no orphan process/thread/device lease or corrupted state.

## Phase 4 — Domain Engine isolation and feature parity (OPT-021–OPT-025)

- [ ] **OPT-021 — Isolate Chat, Brain, Character and Conversation ownership.** Define ownership for turn context, identity, character profiles, reflection, message history, tool outcomes and per-character state. Close remaining message edit/regenerate semantics and preserve Kira/Ren/Mika isolation across concurrent sessions. **Acceptance:** behavior-level tests cover create/edit/regenerate/delete, scope mismatch, concurrent characters, tool outcomes and restart continuity; no UI-owned or duplicated authority.
- [ ] **OPT-022 — Isolate Memory and Emotion without cross-domain state access.** Specify event contracts, timestamp/clock rules, storage authority, retrieval APIs and observation backpressure. Ensure one writer per store and explicit recovery behavior. **Acceptance:** independent tests cover ingestion/retrieval, timestamp monotonicity, persistence failures, restart, profile isolation and queue saturation; Chat remains available under non-critical observation failure.
- [ ] **OPT-023 — Isolate Voice, Audio and Device ownership.** Define one owner for microphone/output devices, capture sessions, VAD/DSP buffers, ASR/TTS routing, live sessions and audio teardown. Preserve interruptibility and character-specific voice behavior. **Acceptance:** device exclusivity, echo/feedback, cancellation, disconnect/reconnect, underrun/overrun, latency and long-call tests pass on supported hardware; Voice failure does not corrupt Chat lifecycle.
- [ ] **OPT-024 — Isolate Vision, Perception, Capture and Game Mode.** Define consent, availability, capture scheduling, frame budgets, privacy policy, context delivery and Game Mode authority behind Core contracts. Complete the blocked Vision/Game Mode parity rather than displaying unsupported UI actions. **Acceptance:** unsupported operations are unavailable with explicit reasons; permission denial and device loss are safe; capture limits/privacy and real UI-to-Core workflows are tested.
- [ ] **OPT-025 — Unify Providers, Research, News, MCP, Skills and Kode boundaries.** Define provider/route identities, configuration ownership, secret references, network policy, tool discovery, user approval, process execution and diagnostics. Complete missing real handlers for MCP/tool approval and remaining product actions; remove placeholder success. **Acceptance:** route configuration actually reaches runtime; provider add/edit/delete/recreate cannot reuse stale credentials; tools are allowlisted, scoped, approved and auditable; blocked News/Kode/MCP capabilities are either implemented end-to-end or explicitly removed by owner decision.

## Phase 5 — State, persistence and data integrity (OPT-026–OPT-030)

- [ ] **OPT-026 — Establish single ownership for application and character state.** Catalogue all durable/transient state, define authoritative owner and read-model/cache rules, and remove duplicate mutable copies across React, Host and Engines. Ensure character/session/conversation scopes cannot bleed across Kira, Ren and Mika. **Acceptance:** state ownership map matches implementation; concurrency and cross-scope tests prove isolation; UI derives from Core events/results rather than inventing authority.
- [ ] **OPT-027 — Harden storage schemas, transactions and migrations.** Audit every SQLite/file-backed store, migration versioning, locking, transaction boundaries, schema compatibility and multi-database behavior. Replace silent `unwrap_or_default`/empty-registry fallbacks with explicit, recoverable errors. **Acceptance:** migrations are atomic, idempotent, versioned and compatibility-tested; corrupted stores are not silently reset or overwritten; concurrent access and rollback are tested.
- [ ] **OPT-028 — Prove backup, restore and crash consistency.** Exercise interruption during writes/migrations, process kill, disk-full, permission loss, corrupted backup and interrupted update. Validate backup integrity before restore and retain originals until acceptance. **Acceptance:** documented recovery drills restore conversations, Settings, Memory, Emotion and character data to a verified point; no silent data loss; rollback procedures are executable.
- [ ] **OPT-029 — Make attachment and file transfer safe, complete and bounded.** Align UI, IPC and Core byte limits; avoid Base64 inflation where possible; stream or stage large payloads safely; enforce MIME/extension/content validation and path boundaries. Ensure non-image content actually reaches model/context extraction and edit/regenerate retrieves the correct attachment envelope. **Acceptance:** PDF/TXT/JSON/code/image tests prove expected model-visible content; exact size boundaries pass/fail consistently; cleanup, cancellation and malicious-file tests pass.
- [ ] **OPT-030 — Make persistence concurrency, retention and observability explicit.** Audit connection pools, busy timeouts, transaction duration, WAL/checkpoint behavior, cache limits, history pagination, retention and disk pressure. Surface read/write failures to the owning use case instead of silently continuing with empty data. **Acceptance:** long-session/history stress tests remain bounded; pagination works beyond current UI caps; database contention and I/O failure are visible and recoverable.

## Phase 6 — Security, privacy and recovery (OPT-031–OPT-035)

- [ ] **OPT-031 — Complete authorization and Capability Broker verification.** Map every side effect to a capability, scope, approval requirement and audit record. Enforce default-deny and validate character/session/workspace ownership at execution time, not only in UI. **Acceptance:** negative tests cover forged scope, replay, privilege escalation, stale grants, cross-character access and unapproved tool/process execution.
- [ ] **OPT-032 — Harden secrets, redaction and privacy boundaries.** Map secret creation, storage, retrieval, rotation and deletion; prevent credentials and private content from leaking through logs, diagnostics, errors, events, crash reports or UI settings. Review telemetry minimization and data retention. **Acceptance:** secret canaries remain absent from every output channel; permissions and key lifecycle are documented; redaction tests include nested/encoded/sensitive payloads.
- [ ] **OPT-033 — Enforce filesystem, process, network and device policies.** Audit path canonicalization, symlink/reparse-point handling, traversal, workspace boundaries, subprocess environment, executable allowlists, network egress, SSRF, device leases and cleanup. **Acceptance:** adversarial tests prove containment and fail-closed behavior on supported Windows; spawned processes cannot inherit unintended secrets or escape approved workspaces.
- [ ] **OPT-034 — Prove failure containment and supervised recovery.** Define health states and bounded recovery for Provider outages, database unavailability, Voice/Vision device loss, worker panic, Host disconnect and partial Engine failure. Reuse the existing Supervisor only within its approved trust boundary. **Acceptance:** fault injection proves non-critical Engine failure does not stop unrelated capabilities; recovery is bounded, observable and does not create duplicate workers or writers.
- [ ] **OPT-035 — Run an adversarial security and reliability campaign.** Test untrusted prompt/tool content, IPC fuzz cases, malformed envelopes, oversized inputs, race conditions, cancellation during side effects, process escape, log leakage, corrupted state and update tampering. **Acceptance:** reproducible test corpus, severity-ranked findings, fixes and regression tests; no unresolved critical/high issue and no undocumented accepted risk.

## Phase 7 — Performance, complete regression and final 10/10 verification (OPT-036–OPT-040)

- [ ] **OPT-036 — Build trustworthy performance instrumentation and budgets.** Instrument cold/warm startup, idle/peak CPU and RAM, VRAM where relevant, UI interaction/render cost, Chat first-token and stream latency, Voice end-to-end latency, Vision frame cost, database latency and request queueing. Use correlation IDs without logging private content. **Acceptance:** reproducible benchmark suite, baseline distributions (p50/p95/p99 where meaningful), target-hardware methodology and owner-approved budgets.
- [ ] **OPT-037 — Optimize measured bottlenecks across Core, Voice and Web Shell.** Profile before changing code; prioritize high-impact allocation, lock contention, queueing, serialization, unnecessary polling/rendering, stream batching, image/frame processing and provider routing. Preserve semantic behavior. **Acceptance:** every optimization includes before/after data, workload, hardware, confidence/variance and regression evidence; no material correctness, accessibility or reliability regression.
- [ ] **OPT-038 — Pass long-session, concurrency and resource-stability tests.** Exercise multiple characters, long conversations/history, concurrent requests, sustained Voice/streaming, Vision sessions, provider failover, repeated navigation, device reconnect and hours-long operation. **Acceptance:** no unbounded memory/thread/file/handle growth, deadlock, ordering corruption, cross-character leakage or unexplained performance drift; all configured budgets hold.
- [ ] **OPT-039 — Complete the full product, compatibility and Windows acceptance matrix.** Test every shipped route/action against real Core capabilities, clean install/update/rollback, offline launch, data migration, Persian RTL/English LTR, DPI/scaling, GPU/CPU, audio, capture, tray/companion and shutdown. Run Rust format/lint/workspace and focused integration suites plus frontend contract/type/lint/build/tests locally. **Acceptance:** every required feature is either working end-to-end or explicitly removed by owner decision; every test result and platform limitation is recorded; no GitHub Actions run unless separately authorized.
- [ ] **OPT-040 — Obtain independent architecture review and certify the 10/10 gate.** Re-run dependency, ownership, security, contract, dead-code/duplicate-path and production-package audits against the final commit. Have a reviewer who did not implement the relevant tasks challenge the evidence and score each dimension. **Acceptance:** all 40 tasks have evidence; all 10 scorecard dimensions independently score 10/10; no unresolved critical/high findings; medium/low risks are fixed or owner-approved; Windows/runtime/performance gates are evidenced; owner accepts the final report. If any condition fails, record the score below 10 and open corrective tasks rather than declaring victory.

## Definition of a completed task

Every task completion entry must contain:
- commit SHA and exact changed paths;
- responsibility/API/state/data impact;
- focused test commands and exact pass/fail counts actually observed;
- related regression, typecheck, lint, build and platform results;
- benchmark/security evidence where relevant;
- known failures, skipped tests and environment limits;
- migration/rollback and user-data impact;
- cross-task dependencies and remaining blockers.

## Final 10/10 certification record

Do not fill this section until OPT-040 passes.

| Dimension | Final score | Evidence / reviewer |
|---|---:|---|
| Architecture and ownership | —/10 | Pending |
| Dependency integrity | —/10 | Pending |
| Core independence | —/10 | Pending |
| Web Shell quality | —/10 | Pending |
| Contract integrity | —/10 | Pending |
| Runtime reliability | —/10 | Pending |
| Data integrity | —/10 | Pending |
| Security and privacy | —/10 | Pending |
| Observability and recovery | —/10 | Pending |
| Performance and verification | —/10 | Pending |

**Final result:** NOT CERTIFIED. No 10/10 claim is valid until independent review and owner acceptance are recorded.


## Execution log

### 2026-12-13 — OPT-001 started
- Owner: ChatGPT implementation session; branch: `new-main`.
- Baseline report: [docs/OPTIMIZATION_BASELINE_2026-12-13.md](docs/OPTIMIZATION_BASELINE_2026-12-13.md).
- Static source baseline captured from commit `0e929c529d368738cd5741b14cc03f627f3b3aa8`: 21 Rust workspace members, 50 Rust integration-test source files, 6 UI JavaScript test files; declared Node 22.15.0/npm 10.9.2/Tauri CLI 2.13.0/Tauri 2.8.0.
- No local checkout or Windows runtime was available. No tests, builds, benchmarks or GitHub Actions were run or claimed as passing.
- Remaining exit evidence: actual target toolchain/WebView2 versions; local Rust/UI tests and Tauri build; startup/CPU/RAM/UI/Chat/Voice/long-session measurements; owner-approved budgets.
- Status remains `[~]`; do not mark complete until the remaining evidence is recorded.


### 2026-12-13 — OPT-002 source graph captured
- Source HEAD inspected: `7e20b0c3837d0993a02f875020667965e49b0027`; 21 Rust workspace crates plus the separate Tauri desktop crate.
- Recorded Cargo path edges, crate module roots, seven UI workspace packages, UI imports and route-split imports, four Tauri commands, 103 domain IPC command owners, 34 schema events, Python adapter imports and child-process boundaries.
- Static Cargo and npm workspace package graphs show no cycles. The Settings package has one type-only source cycle.
- Recorded findings DEP-001–DEP-009, including unconditional PyO3 edges in emotion/memory crates, candidate stale Python base requirements, missing React peer metadata in `@kira/i18n`, direct page-to-transport imports and the application layer's concrete storage/Live transport dependencies.
- No Cargo metadata, npm, Python, or Windows integration command was executable in this remote source-inspection session. No test/build/action is claimed as passing.
- Status remains `[~]` pending compiler/package-manager verification, complete intra-Rust-module edge resolution and owner review of production dependency ownership.


### 2026-12-13 — OPT-003 source inventory captured
- Inspected bootstrap Runtime composition and persistent/transient state owners for profiles, sessions, Chat, attachments, Memory, Emotion, Brain, Settings, Provider routes, Voice/devices, Vision, Projects, Kode, Skills, MCP and News.
- Recorded durable paths, single writers, transient state, scopes, read models and caches in the Markdown and JSON inventory.
- Findings OWN-001–OWN-008 recorded. Active-character selection is written to the profile registry but is also independently read from global Settings; the Chat switch path updates the former, not the latter. Also found double-persisted font scale and a `character_tts_profiles` versus `character_voice` schema mismatch to verify.
- Confirmed Chat transcript is authoritative and Memory observations are asynchronous with history backfill; attachments are persisted separately from transcript under bounded retention; Voice device inventory is an OS-derived in-memory cache; Kode durable run tickets are distinct from in-memory Chat approvals.
- No tests or runtime verification executed. OPT-003 remains `[~]` pending source-of-truth reconciliation and execution of cross-character/persistence regression tests.


### 2026-12-13 — OPT-004 source traces captured
- Traced startup/shutdown, Tauri IPC, Chat/streaming, file/image/screen capture, Voice/device, Memory/Brain, Provider routing, MCP discovery and Kode approval/process execution.
- Recorded exact ownership and contract boundaries in `docs/CRITICAL_FLOW_TRACES_2026-12-13.md` and the JSON flow graph.
- Findings FLOW-01–FLOW-11 cover detached-worker terminal cleanup, size and attachment data handling, attachment/delete response shape, regenerate metadata, MCP tool-call unavailability, Kode worker-control cleanup, active-profile/Voice key split, Provider-secret atomicity and event replay limitations.
- No runtime or test execution was performed. OPT-004 remains `[~]`; implementation fixes belong to their linked owner tasks and must be followed by end-to-end execution on Windows.


### 2026-12-13 — OPT-005 architecture/threat/SLO review
- Reconciled the accepted 2026-12-08 platform target with current source. The normal launcher now runs the Rust/Tauri executable and one shared Host/Runtime; the target architecture remains valid.
- Found a critical deployment mismatch: standard install/start/update does not install or invoke the KSE Supervisor/verified activation path. `docs/KSE_STARTUP_GUARD.md` still describes a missing PowerShell launcher and old Qt/Python entrypoint.
- Recorded 16 architecture/security/verification risks, including shared broad Host dispatch permission between main/companion windows, attachment contract mismatch, Chat/Kode worker finalization, MCP discovery-only behavior, optional Python Piper, KSE integration, and outdated IPC/threat-model documentation.
- Drafted 10 measurable SLO indicators covering startup, IPC, Chat, UI, Voice, resources, Vision, request lifecycle, data integrity and security. Numeric latency/resource thresholds remain owner-approved after the current Windows baseline; no targets were invented from nominal frame markers.
- Synchronized `docs/PLATFORM_IPC_CONTRACT_V1.md` with the active Tauri/Rust transport and current 103-command/34-event schema inventory; the old Qt/85-command references are now explicitly historical.
- No tests, builds, Windows service installation, KSE activation/rollback or target-hardware benchmarks were executed. Historical 2026-12-08 regression evidence remains red/partial; current HEAD rerun is required.
- OPT-005 remains `[~]` pending owner decisions, numerical SLO approval and real Windows/security verification.


### 2026-12-13 — OPT-006 Host composition extraction
- Source HEAD inspected: `d4ae6a5d42ac8efbd9b4d215ccc19de1163ba105`.
- Reduced `rust/kira_host/src/bootstrap.rs` from 1,101 to 674 lines. Moved chat database-path policy to `SqliteChatStore`; default Kira/Ren/Mika profiles and legacy Settings profile import to `kira_app::character_profile_bootstrap`; ProviderSwitch to `providers.rs`; ProfilePrompt to `chat.rs`; RequestRegistryCanceller to `identity.rs`; SettingsChangeSink adapter to `settings.rs`.
- Added focused tests for fresh/legacy/Tauri database selection and relocated legacy profile migration coverage to the application profile module using the real Mika stock profile.
- Preserved the single `RuntimeBuilder`, one Host Dispatcher/EventHub, and the existing `(Host, Runtime)` lifecycle contract. Tauri continues to own Runtime on its main thread; headless hostd continues to use the same Host implementation.
- Static re-fetch confirmed adapter definitions are in their owner modules, bootstrap constructs them once, no duplicate Host/Runtime/Dispatcher/service registry was added, and existing Host integration tests do not import the moved profile helper functions directly.
- No local checkout was available, so `cargo fmt`, `cargo test --workspace --locked`, `cargo clippy` and Windows/Tauri lifecycle tests have not been run. No GitHub Actions were started.
- OPT-006 remains `[~]` until current-HEAD Rust verification and Windows startup/shutdown acceptance pass.
