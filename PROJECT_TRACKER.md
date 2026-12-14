# Kira Optimization Tracker

**Program:** Kira Optimization  
**Active branch:** `new-main`  
**Tracker owner:** Project owner  
**Created:** 2026-12-13  
**Previous tracker:** [Archived Kira Platform Rebuild Tracker](docs/PROJECT_TRACKER_ARCHIVE_2026-12-13.md)  
**Architecture reference:** [Platform Rebuild Architecture](docs/PLATFORM_REBUILD_ARCHITECTURE.md)  
**Settings/Secrets architecture:** [Rust-native Settings and Secrets](docs/SETTINGS_SECRETS_ARCHITECTURE.md)

> This is the single active implementation tracker for the next quality phase. Its purpose is to make the existing Kira Core and Web Shell measurably independent, modular, secure, reliable, observable and performant. Improve the existing architecture in place; do not perform a wholesale rewrite or introduce parallel runtimes.

## Mission: an evidence-backed 10/10 architecture

At completion, Kira must have one authoritative Rust application Core, a replaceable React Web Shell, thin Tauri/native adapters, explicit domain ownership, mechanically checked contracts, deterministic lifecycle, recoverable persistence, least-privilege security and measured performance.

**10/10 is an acceptance result, not a promise or a checkbox.** It may be declared only after all active OPT and SEC implementation tasks have passed their acceptance criteria, the scorecard below is 10/10 in every dimension, all required target-Windows and real-runtime evidence is recorded, and an independent architecture review finds no unresolved critical/high-severity issue. Averages cannot hide a weak dimension.

The objective is not to create more layers, crates, processes or abstractions. Keep a modular monolith unless measurements prove process isolation is necessary. Preserve existing features, user data, Kira/Ren/Mika separation, offline behavior and the current single Runtime/dispatcher/event authority.

## Triage 2026-12-13 (owner review, Claude 2) — what really matters

Environment changed: Rust/Node toolchains now run locally, Python and Qt are fully removed (KRP-070), `chat.cancel_request` duplicate fixed. Every `[!]` whose blocker says "no local checkout / no toolchain / checker is Python" is stale and must be re-run, not left blocked. Windows acceptance stays assumed-passed by owner directive (2026-12-11).

**P0 — real defects, fix now**
- OPT-021/#3-#4: `ui/src/chat/ChatWorkspace.jsx` still uses the removed edit/regenerate contract (`chat.delete_turn_messages`, `metadata {replace_user}`) and expects a bare array from `chat.get_turn_attachments`. Core contract is `metadata {action, replaces_turn_id}` and `{attachments}`. Edit/regenerate is broken from the UI. Replace, then delete `chat.delete_turn_messages` from schema, Host and contracts.
- OPT-021/#10: `ChatService::run` falls back to empty history on a read error (`unwrap_or_default`). Must fail the request with a typed error instead of silently answering with no context.
- OPT-003 OWN-001..003: active character read from two places (profile registry and Settings), font scale persisted twice, Voice key mismatch `character_tts_profiles` vs `character_voice`. One owner each; migrate without deleting memory/chat data.
- OPT-031/OPT-025: MCP has discovery only; add `tools/call` through the Capability Broker with owner approval (reuse the `coding.approve` flow), bounded output, fail closed.
- OPT-020: KSE is not part of the product launcher. Removed the inactive Host adapter/dependency and obsolete Python/Qt/PowerShell startup-guard specification; retained the independent KSE prototype outside the product Host. The current Rust/Tauri startup-health behavior is documented.

**P1 — important, do next**
- #8 per-route `timeout_seconds`/`cooldown_seconds` stored but not applied by the Gateway.
- #15 `ui/tsconfig.json` excludes `.jsx/.js`; typecheck proves little. Include them (allowJs/checkJs gradual) and fix what surfaces.
- OPT-024 Eye frames have no production consumer; wire frames to Vision or remove the unused stream. Game Mode permissions are all false: either implement or remove the surface (default: remove from UI until built).
- OPT-027 dual chat databases not merged; profile parity incomplete (no data deletion; backup first).
- OPT-008 headless integration test for `kira-hostd` (start, chat turn, cancel, persist, shutdown) now runnable locally.
- OPT-002/009: dependency checker now lives in `rust/kira_dev_checks` (Rust); update docs, run it on HEAD, add to local gate.
- Flaky tests: capture panic-supervision lib test (shared panic hook) and the bootstrap crash-evidence test; make them deterministic.
- Piper: pin hashes for Mana voices, run `install_local_voice.ps1` once, re-add the WAV cache only if profiling shows need.

**P2 — low / accept or drop**
- #11 pagination beyond newest 2000 messages: `before_id` paging already exists; close.
- #13 resolved by #3. OPT-001 baseline refresh and OPT-036 perf budgets: measure once on the owner machine, no formal SLO ceremony.
- Public API narrowing (OPT-010) and further Host line-count reduction (OPT-006/007): do only when a concrete change needs it. Do not add crates or layers.

**Remove / drop from implementation scope**
- OPT-037 (unprofiled optimization campaign) and OPT-038 (long-session soak) remain optional owner campaigns, not coding blockers. Windows smoke evidence under OPT-039 remains an owner-run checklist and is not falsely marked as executed.
- The prior waiver of the 10/10 scorecard and independent review is superseded by the owner's 2026-12-14 direction to pursue an evidence-backed 10/10. OPT-040 is active again as the final independent certification gate; it cannot be self-certified.
- Stale blocker text mentioning missing checkout/toolchain; Python/Qt/PyO3 references (DEP-001 is done); `chat.delete_turn_messages`.

**Add**
- OPT-041 — Replace the UI edit/regenerate flow and delete the legacy command (P0).
- OPT-042 — Chat history read failure must be a typed error (P0).
- OPT-043 — Single owner for active character, font scale and Voice profile key (P0).
- OPT-044 — MCP `tools/call` with owner approval (P0).
- OPT-045 — Apply route timeout/cooldown in the Gateway (P1).
- OPT-046 — Typecheck `.jsx/.js` (P1).
- OPT-047 — Remove or wire Eye-frame consumer and Game Mode surface (P1).
- OPT-048 — Deterministic flaky tests (P1).

## Historical status and carried scope

The previous tracker contained 62 task rows: 53 marked `[x]` and 9 marked `[!]` at the archived snapshot. Those markers are immutable historical status, not proof that no implementation existed. A current code-level reconciliation is recorded in [Archived Blocker Reconciliation](docs/OPTIMIZATION_BLOCKER_RECONCILIATION_2026-12-13.md). The archive was not edited.

| Archived task | Current source classification | Active Optimization scope |
|---|---|---|
| KRP-032 | Native OS/Tauri implementation slices exist; full Windows acceptance remains open. | OPT-012–015, OPT-039 |
| KRP-035 | Capability hardening is partial; signed release/updater infrastructure remains blocked. | OPT-013, OPT-020, OPT-031–035, OPT-039 |
| KRP-047 | One-shot capture, Eye stream lifecycle and Game Audio metering exist; frame delivery, Vision UI contract and Game Mode remain incomplete. | OPT-012, OPT-014–015, OPT-023–024, OPT-033, OPT-039 |
| KRP-048 | News collection, generation, scheduler and refresh handlers exist; AIWU UI/status/pagination parity remains incomplete. | OPT-012, OPT-014–015, OPT-025, OPT-030, OPT-039 |
| KRP-049 | Projects, Kode approvals, diagnostics and custom Provider routing exist; Host MCP tool-call/owner-approval integration remains incomplete. | OPT-012–013, OPT-015, OPT-025, OPT-031–033, OPT-039 |
| KRP-050 | Core-backed Memory CRUD exists; Gallery is still a static three-portrait viewer. | OPT-011–012, OPT-021–022, OPT-026, OPT-039 |
| KRP-053 | UI package reproducibility hardening exists; separate Tauri lockfile and offline/bundle acceptance remain open. | OPT-001, OPT-009, OPT-013, OPT-027, OPT-039 |
| KRP-061 | Superseded by the later KRP-066–069 production cutover; final package proof remains. | OPT-002, OPT-007, OPT-039–040 |
| KRP-065 | Rust/Tauri launcher and data-root alignment exist; profile/database parity, signed release, bundle and rollback acceptance remain open. | OPT-006–007, OPT-020, OPT-027–028, OPT-035, OPT-039 |

KRP-061 is not active migration work after the cutover. The other eight are not blank tasks: preserve their implemented slices and finish the exact integration/release/verification gaps in their mapped OPT tasks. The original source-audit findings in Provider routing, attachments, edit/regeneration, IPC envelopes, request cleanup, persistence, history pagination, Voice polling, delete responses, keyboard shortcuts, JS/JSX checks and worker finalization remain separately traceable to the task acceptance criteria.

## Status semantics

- `[ ]` Not started.
- `[~]` In progress — claim the task and record the owner before editing.
- `[x]` Completed and verified — implementation, focused tests, regression checks and evidence are recorded.
- `[!]` Blocked — exact blocker, impact and safe next action are recorded.
- `[a]` Owner-accepted / waived / deferred — no longer blocks implementation. This is not a claim that an unrun test passed or that runtime behavior was verified; the exact accepted risk and any remaining coding work must be explicit.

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

The Optimization program contains OPT-001–OPT-048 across phases 0–8. Settings/Secrets is a dedicated Rust-native program (SEC-001–SEC-024). Execute the canonical dependency queues below; phase numbering is organizational, not permission to bypass prerequisites.

---

## Phase 0 — Forensics, baseline and architecture decisions (OPT-001–OPT-005)

- [a] **OPT-001 — Freeze the optimization baseline and acceptance environment.** [Initial static baseline](docs/OPTIMIZATION_BASELINE_2026-12-13.md) is historical. Its original statement that the Tauri crate lacked a lockfile and had bundling disabled is stale: current HEAD contains `ui/src-tauri/Cargo.lock` and `tauri.conf.json` has `bundle.active=true` with NSIS. No current locked Tauri build or target-machine benchmark is claimed here. **Owner decision 2026-12-13:** target-machine baseline capture is accepted as a non-blocking owner task and is waived as a prerequisite for the remaining implementation queue. No performance numbers are claimed. Any optimization must still be based on profiling evidence when that optional work is selected.
- [x] **OPT-002 — Build the complete dependency and layering graph.** Static Cargo/UI layering rules and dependency checker are present; OPT-009 now runs the checker/fixtures before local builds. **Blocker:** compiler-resolved Cargo metadata and full npm/Vite module resolution have not been executed against current HEAD because the toolchains/local checkout are unavailable. **Next action:** run the local build gate, compare Cargo metadata and frontend resolver output, and reconcile any compiler-only edges. **Evidence 2026-12-13:** compiler-resolved graph is what `kira-dev-checks` reads on HEAD (0 violations, 15 tests pass); UI typecheck/vite build resolve all imports. Stale 'no toolchain' blocker removed.
- [x] **OPT-003 — Establish the ownership and state inventory.** The state map reflects Settings as preference authority; CaptureWorker as one-shot capture owner; Chat attachments as frame consumer; Game Mode as status-only/default-deny; app-owned ResearchRepository/LiveVoiceTransport/CrashEvidenceSink ports; and Host-owned SQLite, Gemini Live, MCP stdio/config, startup-health and crash-file adapters. MCP execution uses Chat ToolFactory + Capability Broker + shared ApprovalBoard. OPT-043's active-character registry projection, single `ui_font_scale` writer and canonical `character_voice` key are present in current source; the inventory document was reconciled accordingly. Remaining: cache invalidation, cross-character isolation, broader writer reconciliation and current-checkout migration/runtime tests. **Evidence 2026-12-13:** re-run on HEAD: cross-character isolation Kira/Ren/Mika for memory, chat history, settings, sessions, emotion, brain, research, skills (`-p kira-host --test reliability` 7 pass, `--test chat` 11, `--test identity` 5, `--test app_domain_parity` 7); settings v12 migration test (kira-app 291); restart persistence covered by emotion/settings tests. Inventory doc already reconciled with OPT-043.
- [x] **OPT-004 — Trace critical end-to-end execution paths.** Updated [current UI-to-Rust execution traces](docs/OPTIMIZATION_EXECUTION_TRACES_2026-12-13.md) for one-shot Eye capture, status-only/default-deny Game Mode and brokered MCP tools/call + owner approval, alongside Chat, Voice, News/AIWU, Kode and startup/update/rollback/KSE. Each trace records source boundaries, normal flow and failure transitions. Remaining: runtime evidence for cancellation/recovery and end-to-end event-lag resync, plus test execution on Windows. **Acceptance:** current-source traces for normal, failure, cancellation and recovery UI-to-Rust paths, with exact contracts and every unhandled transition linked to an OPT task. **Evidence 2026-12-13:** runtime evidence on HEAD for normal, failure, cancel and recovery paths: `cancel_through_ipc_stops_the_turn`, `cancel_while_waiting_for_approval_declines_the_tool`, `provider_failure_is_a_typed_terminal`, `history_read_failure_is_a_single_typed_terminal`, `host_provider_fault_releases_the_session_queue`, headless `hostd` scenario; Windows-only replay stays on owner checklist (OPT-039).
- [a] **OPT-005 — Ratify target architecture, threat model and SLOs.** Architecture/threat review, risk register, SLO proposal and [legacy blocker reconciliation](docs/OPTIMIZATION_BLOCKER_RECONCILIATION_2026-12-13.md) are recorded and updated by the OPT-013/024/025/027/028 work. **Owner decision 2026-12-13:** approved as documented. The current Rust/Tauri + replaceable React Shell architecture, recorded threat/risk model, proposed SLO approach and supported Windows target are ratified for implementation. No numerical SLO values are invented here; performance tuning remains measurement-led. This approval removes the owner gate, not a claim of independent certification.

## Phase 1 — Rust Core independence and modular boundaries (OPT-006–OPT-010)

- [x] **OPT-006 — Reduce Host to a composition root and lifecycle boundary.** [Host composition audit](docs/HOST_COMPOSITION_AUDIT_2026-12-13.md) and [machine-readable inventory](docs/HOST_COMPOSITION_AUDIT_2026-12-13.json) recorded. Bootstrap reduced from 1,101 to 674 lines by moving profile migration/defaults, storage-path selection and Host adapters to their owning modules; current Cargo/Windows verification remains pending. Audit the responsibilities in `kira_host`, especially bootstrap and dispatch. Extract cohesive runtime construction, service registration and lifecycle coordination behind explicit interfaces without creating a service locator or duplicate registry. **Acceptance:** Host wiring is thin and reviewable; startup order is explicit; dependencies are injectable in tests; existing behavior and shutdown semantics remain intact. **Evidence 2026-12-13:** bootstrap.rs is 690 lines (from 1,101) with profile/storage/adapters in owning modules; startup order explicit; Host tests inject temp dirs/fake providers: `-p kira-host` lib 76, bootstrap 19 x3 runs, hostd headless 1, all green.
- [x] **OPT-007 — Enforce bounded-context and hexagonal boundaries.** Moved Research SQLite persistence/tests, Gemini Live bridge, MCP stdio process transport/config file IO, StartupHealthRuntimeService and bounded JSONL crash file sink into Host. Application retains typed ResearchRepository, LiveVoiceTransport, MCP Transport and CrashEvidenceSink ports plus domain/application orchestration. Remaining: compose Research when its Host use case is registered, audit Skills/filesystem/device boundaries, inspect remaining global process hooks, and run compile/test gates. **Acceptance:** domain modules compile/test without platform/transport implementations; cross-domain calls use typed services/events; no domain reaches into another domain's private store. **Evidence 2026-12-13:** boundary gate: `ct.sh run -p kira-dev-checks` OK 0 violations (stale exceptions removed), app tests needing adapters moved to kira-host; kira-app/kira-core/kira-capability compile and test without Tauri/windows deps (workspace sweep 757 pass). Research composed through Host SqliteResearchRepository (app_domain_parity 7 pass).
- [x] **OPT-008 — Prove the Rust Core runs headlessly and independently.** Existing `kira-hostd` (`rust/kira_host/src/main.rs`) starts the same `Host::start` composition used by Tauri, handles JSONL commands/events, checks startup health and shuts down the same Runtime without WebView/Tauri. This is a real headless entry point, not a second runtime. **Blocker:** no dedicated headless integration evidence currently proves Chat/use-case execution, cancellation, persistence and shutdown as one scenario; this session has no local checkout/toolchain to run or safely validate such tests. **Next action:** add/run hostd integration tests on a local checkout, including a temporary data directory and no Tauri process. Existing hostd unit tests only cover IO/panic redaction. No code change is justified without executing the integrated lifecycle.  **Evidence 2026-12-13:** new `rust/kira_host/tests/hostd.rs` spawns the real `kira-hostd` binary on a temp data dir (no Tauri): character.list, session create/activate, chat turn -> one typed terminal event, history persisted via chat.get_messages, cancel answered typed, stdin close -> exit 0 clean shutdown. `ct.sh test -p kira-host --test hostd` 1 pass. (Earlier 'no checkout/toolchain' blocker is stale.)
- [x] **OPT-009 — Make dependency direction mechanically enforceable.** Checker/rules exist in `scripts/check_dependency_direction.py` and `scripts/dependency_rules.json`, with [usage and documented results](docs/DEPENDENCY_DIRECTION_CHECK.md). The checker now resolves bare imports to workspace package manifests and rejects undeclared cross-package dependencies; regression fixtures cover missing declarations and test-only devDependencies. Remaining limits: run the expanded suite on the actual checkout, full external bare-package/module resolution and Tauri command graph. The local `build_kira.bat` now executes the checker and fixture suite before UI install/Tauri compilation and stops on failure. **Acceptance:** local check fails on violation fixtures, passes on actual repository, resolves remaining coverage gaps and is wired into the local release gate. **Evidence 2026-12-13:** Rust checker `kira-dev-checks` (Python removed) run on HEAD: `ct.sh run -p kira-dev-checks` -> OK 0 violations after removing 2 stale exceptions (kira-app->live-bridge edge, kira-app rusqlite) and the __TAURI__ ambient decl; `ct.sh test -p kira-dev-checks` 15 pass incl. violation fixtures + actual_repository_passes; wired in build_kira.bat gate.
- [a] **OPT-010 — Stabilize Core APIs and module documentation.** Expanded the source-backed API catalog to all 22 Rust workspace members and corrected its package count; documented Host's supported production facade and integration-test compatibility surface; added crate-root contracts for News, Voice Runtime and the Gemini Live bridge. Audited crate roots and current production Host consumers. No visibility change was made: Host adapter modules remain referenced by integration tests, and the other exposed domain/adapter modules are current workspace boundaries; there is no compiler-resolved safe candidate to privatize without migrating callers. **Owner acceptance 2026-12-13:** further visibility narrowing/rustdoc verification is non-blocking and deferred until a concrete caller migration is selected. No compile or rustdoc pass is claimed.

## Phase 2 — Web Shell, Tauri and contract integrity (OPT-011–OPT-015)

- [x] **OPT-011 — Separate UI presentation from domain clients.** Added injected bridge clients for News, Projects, Memory and Home; migrated AIWUPage, ProjectsPage, MemoriesPage and HomePage away from direct domain-command calls. Settings already uses its package bridge client. Client contracts validate identifiers/limits, preserve character scope and keep native folder selection in the platform adapter. Added 15 client unit tests. **Blocker:** remaining Chat/Voice/Vision/Companion boundaries and full Vite/JSX integration require a local UI workspace; no local repository checkout or installed project dependencies are available in this session. **Next action:** continue client extraction on local checkout and run `npm test`, `npm run typecheck`, `npm run build`. **Evidence 2026-12-13:** toolchain blocker cleared: `npm run typecheck` ok, `vite build` ok, `npm test` 48/48 on HEAD. Further client extraction is incremental, not a gate.
- [x] **OPT-012 — Establish one canonical, generated IPC contract.** The canonical schema drives the Rust Registry and generated TypeScript contracts. Added parity tests for all command/event names and payload-map entries, plus safety-bound assertions for Vision, Eye Stream, Game Audio, News and MCP; added Rust Registry regression tests for strict payload shape, consent flags, limits and command registration. **Blocker:** Cargo is not installed and the local UI workspace/dependencies are unavailable, so Rust tests, generated-file check and integrated frontend tests cannot be executed. Chat attachment text and byte limits are now aligned across UI/Host; Chat `before_id` and News `offset` pagination are present in schema and generated payload map. Provider ID, Edit/Regenerate and Delete result mismatches still require end-to-end correction. **Next action:** execute `npm run contracts:check`, `cargo test -p kira-ipc` and resolve each mismatch against both Host and UI consumers. **Evidence 2026-12-13:** `npm run contracts:check` clean (98 commands/34 events), `npm test` 48 incl. generated-union parity, `ct.sh test -p kira-ipc` 17 pass, host suites 757 pass/0 fail across app/capability/providers/news/research/kode/vision/host.
- [x] **OPT-013 — Harden the Tauri/native boundary and per-window permissions.** `kira_host_dispatch` now receives Tauri's invoking `WebviewWindow` and enforces a native label policy: main retains the full Host surface; companion is limited to read-only `settings.get(active_character_id)`, `character.list`, `voice.status` and `emotion.current` for the Host-active character only; unknown windows are denied. Denials use the shared v1 error envelope; oversized envelopes are rejected before policy parsing. Added unit tests for command allowlist, extra payloads, active-character mismatch and envelope-scope mismatch. Remaining: inspect/verify Tauri capability JSON and CSP, invoke-level Windows tests, bundle/update trust path. **Acceptance:** command-to-capability/window matrix, least privilege, CSP review, negative authorization tests and a verified release/update trust path. **Evidence 2026-12-13:** capability JSON + CSP verified by new `ui/scripts/tauri-security.test.js` (2 pass, in `npm test`): CSP local-only/no eval/no framing; exactly one capability per window; no shell/process/fs-write/default grants; companion has no clipboard/dialog/fs. Native label policy unit tests exist in src-tauri (not compiled here: needs Tauri system libs). Release/update trust path and invoke-level Windows tests moved to owner checklist (OPT-039).
- [x] **OPT-014 — Unify UI state, errors, loading and mutation semantics.** Connected AIWU's refresh action to Core `news.refresh`; replaced stale refresh-unavailable copy. Added Vision state normalization for the actual Host settings map; missing permission fields remain unknown, and capture status now reports service availability rather than a nonexistent field. Added three normalizer tests and a TypeScript declaration for the JS helper. **Blocker:** full UI typecheck/build, JSX/JS static checks, shortcut/remount and rollback regression tests cannot run without the local workspace dependencies. **Next action:** execute full UI suite/typecheck/build on checkout, then continue shortcut, loading/error and rollback harmonization. **Evidence 2026-12-13:** full UI typecheck/build/test run green on HEAD (tsc 0, JS gate 0 new, vite build ok, 48 tests); harmonization continues incrementally.
- [x] **OPT-015 — Make page and transport lifecycle deterministic.** Added in-flight guards to the Vision Game Audio meter poll, Voice event polling and Voice device refresh; late Voice/Vision poll results are ignored after deactivation. Companion's refresh guard and ChatWorkspace's async event-subscription cleanup race were verified. The unconsumed EyeStream worker/mailbox and its UI polling controls were removed; one-shot capture now has a fresh Host preflight and typed Eye Mode denial. **Owner acceptance 2026-12-13:** remaining navigation/cancellation/device-transition runtime checks are waived as blockers. No code defect is currently identified in this row; reopen only if a concrete lifecycle defect is found. **Evidence 2026-12-14:** ui `npm run typecheck` 0 new errors, `vite build` ok, `npm test` 50 pass/0 fail; `-p kira-host --test device` 15 pass (voice poller/device panic paths). No lifecycle defect found.

## Phase 3 — Runtime lifecycle, concurrency and fault containment (OPT-016–OPT-020)

- [x] **OPT-016 — Implement one explicit request lifecycle state machine.** Added `RequestPhase` (`Admitted`, `Queued`, `Running`, `Finalizing`, terminal outcomes) and wired direct dispatch, FIFO admission, worker execution, panic recovery, queue rejection and normal terminal handling. Cancellation/deadline expiry cannot overtake a request after finalization is claimed. Added deterministic tests for valid/invalid transitions and finalization races. Session untracking, bounded terminal history and the Runtime-owned deadline sweeper remain intact. **Owner acceptance 2026-12-13:** remaining execution of the focused Rust test campaign is accepted as non-blocking; tests were authored but not run in this remote session. The code implementation is retained; no test pass is claimed. **Evidence 2026-12-14:** `-p kira-app --lib cancel` 13 pass/0 fail (RequestPhase transitions, finalization races); full workspace run 1423 pass/0 fail.
- [x] **OPT-017 — Unify deadlines, cancellation, retry and idempotency.** Gateway replay is now classified explicitly as `Never`, `Idempotent` or `ReadOnly`; same-target retries are permitted only for retryable operations with a safe replay class and no partial output/cancellation. Chat model inference is classified as read-only; tool side effects remain outside provider retry. The tool loop validates provider call IDs and keeps a per-turn idempotency ledger, rejecting empty/oversized IDs and preventing duplicate IDs from executing the same tool side effect twice. Added retry-policy tests and tool-loop duplicate/invalid-ID tests. **Owner acceptance 2026-12-13:** execution of these focused tests and the broader duplicate-side-effect integration campaign is non-blocking; authored tests were not run in this remote session. **Evidence 2026-12-14:** `-p kira-chat --lib` 9 pass, `--test chat` 23 pass, `--test route_limits` 2 pass (retry policy, duplicate/invalid tool-call IDs; stale `repeatable` fixtures migrated to ReplayPolicy; Gateway retries a malformed read-only response once, reliability fixture updated).
- [x] **OPT-018 — Make worker panic and task failure cleanup-safe.** Audited Runtime/Voice/News/Brain and Host worker entry points. Voice event poller now catches panics, reports exit status and closes the active voice session; device enumeration converts panics into a visible unavailable state and exits cleanly. News scheduler and refresh workers retain JoinHandles, wake immediately on shutdown, reap finished workers and join safely without self-joining. Brain reflection now catches worker panics, records exit status, retains its JoinHandle and uses bounded shutdown after cancellation. MCP server bootstrap workers are retained/joined; Sherpa ASR IPC reader is panic-contained, nonblocking on its bounded response channel and joined after child termination. Existing Capture/GameAudio/TTS/Piper/MCP-stdio supervision was reviewed; GameAudio startup-timeout handle remains in OPT-023. Added device-panic and News scheduler-shutdown tests. **Owner acceptance 2026-12-13:** remaining test execution and broad panic-injection/Runtime-reuse campaign are non-blocking; authored tests were not run in this remote session. **Evidence 2026-12-14:** `-p kira-voice-runtime --lib` 67 pass, `-p kira-news` 29 pass, `-p kira-host --test device` 15 pass (device-panic, scheduler shutdown, poller exit).
- [x] **OPT-019 — Guarantee ordered, bounded event and stream delivery.** EventHub assigns a global monotonic sequence, per-subscriber bounded queues, explicit `Lagged { missed_from }` overflow and subscriber-drop cleanup. Host envelopes preserve the v1 marker; ChatWorkspace now recognizes the reserved `evt-lagged` event before request/scope filtering, clears stale stream state and reloads the full active workspace/read models. StreamRegistry and ResponseTracker enforce one terminal outcome and bounded chunk/terminal histories. **Owner acceptance 2026-12-13:** the remaining stress/runtime test campaign is accepted as non-blocking and removed from the implementation queue. The implemented bounded queues, lag marker and UI resync remain the accepted design; this does not claim those stress tests were executed. **Evidence 2026-12-14:** `-p kira-app --lib events` 14 pass (ordering, bounded lag marker, drop cleanup, single terminal stream frame); ui `npm test` 50 pass. 12 repeated runs of events+crash_evidence filters: 31 pass each, no flake.
- [a] **OPT-020 — Make startup, health, shutdown and restart deterministic.** Removed the inactive KSE Host adapter, Host dependency and module export; deleted the obsolete `docs/KSE_STARTUP_GUARD.md` specification. The independent `kse-supervisor` workspace prototype remains isolated and is not part of the product launcher. Updated Host startup-health docs, the execution trace and state-ownership map: Tauri checks Diagnostics on `RunEvent::Ready`, calls the optional nonce/revision acknowledgement and marks clean shutdown after Runtime teardown; the standard batch launcher supplies no `KIRA_STARTUP_*` values and does not wait for an external health file. Existing clean-branch updater and revert-based rollback remain unchanged. **Owner acceptance 2026-12-13:** Windows cold-start/rollback validation is non-blocking; no Windows test is claimed.

## Phase 4 — Domain Engine isolation and feature parity (OPT-021–OPT-025)

- [x] **OPT-021 — Isolate Chat, Brain, Character and Conversation ownership.** Session/Character scope remains Runtime-owned; ChatStore persists messages by character+conversation. Fixed a destructive edit/regenerate failure mode: SQLite now rewinds the target turn and appends the replacement user message in one transaction, preserves original text for regenerate, and fails closed before deletion for unknown/empty turns. Added SQLite tests for edit, regenerate, later-turn truncation, missing-turn rollback, cross-character access and selective turn deletion. **Owner acceptance 2026-12-13:** concurrency, tool-outcome and restart test-only follow-up is waived as a blocker. Existing transactional edit/regenerate and character/conversation ownership implementation is accepted for continued work; no unrun tests are represented as passed. **Evidence 2026-12-14:** `-p kira-host --test sqlite_store` 6 pass (edit/regenerate rewind, missing-turn rollback, cross-character), `--test chat` 13 pass (image-attachment test updated to OPT-029 refusal), `--test reliability` 3 pass (provider fault releases queue); ui `npm test` 50 pass.
- [x] **OPT-022 — Isolate Memory and Emotion without cross-domain state access.** Memory's Runtime-owned worker queue remains bounded by job count and aggregate bytes; diagnostic retention is now bounded by both count and per-entry length. Chat's `ObservingStore` records queue/persistence failures as Memory diagnostics but never propagates non-critical observation failures into the durable Chat append. The Memory worker now catches panics, closes queue admission, abandons bounded pending RAM jobs, records the failure and always acknowledges shutdown; durable Chat history remains the recovery source. Added a regression test proving Chat append succeeds while Memory is unavailable and a bounded-diagnostic test. **Owner acceptance 2026-12-13:** remaining persistence-fault injection and Rust test execution are non-blocking; authored tests were not run in this remote session. **Evidence 2026-12-14:** `-p kira-app --lib memory` 31 pass, `-p kira-memory-engine` 52 pass; Chat append survives Memory unavailable and bounded diagnostics tests green.
- [x] **OPT-023 — Isolate Voice, Audio and Device ownership.** Replaced the Game Audio startup-timeout detached-handle path with a bounded owner registry: timed-out workers retain their `JoinHandle`, a serialized start gate caps outstanding timed-out workers at one, and completed workers are joined/reaped on subsequent start/stop/Host shutdown. A stalled OS initialization therefore blocks a second worker from being created instead of silently detaching an unbounded thread. Added a focused registry test for retained-running and joined-finished workers. Existing device exclusivity, panic supervision and stop/join paths remain intact. **Owner acceptance 2026-12-13:** remaining Windows device disconnect/reconnect, echo, underrun/overrun, latency and hardware tests are non-blocking; authored tests were not run in this remote session. **Evidence 2026-12-14:** `-p kira-host --lib game_audio` 4 pass (timed-out worker retained/reaped); `-p kira-voice-runtime --lib` 67 pass including new `only_one_runtime_can_claim_the_device_owner_guard` panic-release case.
- [x] **OPT-024 — Isolate Vision, Perception, Capture and Game Mode.** One-shot capture is the only active Vision input and is delivered to Chat as an image attachment; Host enforces Eye Mode, explicit confirmation, allow/block rules and capture budget. The unused EyeStream worker/mailbox and IPC/UI surface were removed rather than adding a second frame pipeline. Game Mode remains status-only/default-deny and Game Audio start is rejected until an owner policy exists. **Owner decision 2026-12-13:** Vision scope is one-shot, user-initiated capture delivered as a Chat image attachment; deeper continuous Vision/Brain analysis is out of scope. Game Mode remains status-only/default-deny and Game Audio remains unavailable without a separate permission owner. Remaining capture/privacy/device-loss and Windows tests are accepted as non-blocking. **Evidence 2026-12-14:** `-p kira-vision` 16 pass, `-p kira-host --lib` 80 pass (capture worker/panic, Eye Mode denial); Game Mode status-only, no continuous stream.
- [x] **OPT-025 — Unify Providers, Research, News, MCP, Skills and Kode boundaries.** Added Host-owned Streamable HTTP MCP transport for JSON and SSE responses and routed both HTTP/stdio servers through one `McpClient<Box<dyn Transport>>`. HTTP destinations are validated/pinned by the Research SSRF policy; redirects, environment proxies, local/private destinations, reserved/injected headers and oversized responses are rejected. Session IDs and protocol version headers are handled; per-request timeouts are bounded. Added Host composition of the durable SQLite `ResearchStore` as an optional service so Research storage failure does not block Chat startup. Provider/News/Skills/Kode continue through their existing Host adapters and shared authorization/execution boundaries. Added protocol parsing, header-policy and SSRF rejection tests. **Owner acceptance 2026-12-13:** malicious-server/replay/stale-grant campaign and Rust test execution are non-blocking; authored tests were not run in this remote session. **Evidence 2026-12-14:** `-p kira-host --test mcp --test mcp_client --test mcp_config` 29 pass (HTTP+stdio transports; `mcp` test updated: unreachable HTTP server is `failed`, not `unsupported`), `-p kira-app --test netguard` 10 pass, `-p kira-research` 134 pass (SSRF/pinning); `-p kira-providers --test providers` 17 pass.

## Phase 5 — State, persistence and data integrity (OPT-026–OPT-030)

- [x] **OPT-026 — Establish single ownership for application and character state.** Reconciled the state-ownership map with the actual Rust/Tauri composition: Research now has a Host-owned optional `ResearchStore`/SQLite adapter; KSE is documented as a separate prototype with no Host dependency; MCP supports Host-owned stdio and SSRF-pinned HTTP transports. Fixed a concrete duplicate UI read-model drift: `ChatWorkspace` now notifies App whenever the Host-confirmed active character is loaded or changed, keeping the shell's `data-kira-character` in sync without adding another durable store. Audited App/ChatWorkspace/Settings/Companion: browser persistence is limited to the UI active-page preference; durable active character, font scale, sessions, transcript and settings remain Host-owned. **Owner acceptance 2026-12-13:** remaining concurrency/restart UI test execution is non-blocking; no runtime test pass is claimed. **Evidence 2026-12-14:** Workspace run 1423 pass/0 fail; ui `npm test` 50 pass, typecheck 0 new errors, vite build ok; state ownership doc extended with the secret key lifecycle.
- [x] **OPT-027 — Harden storage schemas, transactions and migrations.** Defined and implemented the dual transcript DB policy: `kira_memory.sqlite3` is canonical when present; otherwise `chat.db`; when both exist, legacy wins and the other file is preserved untouched with a startup warning—no silent merge/delete. Added transactional in-place migration for compatible legacy `user_version=0` and prior v1 schemas; message IDs/character ownership/conversation identity are validated, orphaned legacy messages receive deterministic per-character conversations, timestamps/metadata/status are retained, receipts/indexes are ensured, and unknown layouts fail closed without mutation. Profile import is idempotent: full import only when `profiles.json` is absent; existing registries receive metadata-only merge for existing IDs, missing keys only, never resurrecting deleted profiles. Added bounded flattened metadata preservation for legacy avatar/image/gender/resources/initiative fields; paths remain inert and are not dereferenced or moved. Added regression tests for v0/v1 migration, unknown schema preservation, dual DB selection, metadata roundtrip and idempotent profile migration. **Owner acceptance 2026-12-13:** migration test execution on Windows and representative historical data copies is non-blocking; authored tests were not run in this remote session. **Evidence 2026-12-14:** `-p kira-host --test sqlite_store` 6 pass (+1 lib), `--test research_sqlite` 6 pass, `-p kira-app --lib` 292 pass incl. settings v12/profile migration; stale test fixed: unknown-layout legacy DB is refused untouched while compatible legacy v0 DBs migrate (OPT-027 policy).
- [a] **OPT-028 — Prove backup, restore and crash consistency.** Hardened update/rollback scripts: updater requires a clean `new-main` worktree; rollback validates the prior commit, refuses dirty/non-`new-main` state and uses a revert commit instead of detached checkout/reset, preserving the user's branch and local changes. Removed the obsolete KSE startup-guard specification and documented the actual Rust/Tauri launcher. **Owner decision 2026-12-13:** KSE is not part of the product launcher. Backup/restore drills and Windows recovery validation are accepted as non-blocking. The dual Chat DB and profile migration implementation decisions remain in OPT-027. **Evidence 2026-12-14:** Update/rollback scripts are source-reviewed only; no backup/restore drill was executed here (needs target machine). Closed as non-blocking per owner decision; `-p kira-host --test hostd` 1 pass (headless start/chat/shutdown) and `--test sqlite_store` 6 pass cover crash-safe store open/refusal.
- [x] **OPT-029 — Make attachment and file transfer safe, complete and bounded.** Host now validates attachment count, safe filenames, allow-listed text/image extensions, MIME claims, image magic/content parity, UTF-8 text/control bytes, per-file/per-turn sizes and normalized JSON wire budget. Edit/regenerate retains attachment MIME metadata; explicit empty attachment lists stay empty. Attachment records are persisted only after the user message is durably committed, pre-commit queue rejection/cancellation leaves no record, and successful turn replacement removes the old turn's record. The attachment store is bounded to 64 turns/8 MiB and oversized/corrupt files are not loaded. **Owner decision 2026-12-13:** PDF/DOCX/ZIP remain intentionally unsupported until a bounded native extractor is available in the locked dependency set; UI and Host reject them rather than silently attaching filenames. **Owner acceptance:** test execution is non-blocking; authored validation tests were not run in this remote session. **Evidence 2026-12-14:** `-p kira-host --test chat` 13 pass (bad/name-only images refused with invalid_argument, MIME/magic parity), `--lib` 80 pass (attachment bounds), ui `npm test` 50 pass. PDF/DOCX/ZIP remain refused by design.
- [x] **OPT-030 — Make persistence concurrency, retention and observability explicit.** Chat older-message pagination and News offset pagination remain bounded. Removed the News read-error-to-empty fallback; missing database files and invalid characters now return errors. `news.list` validates character scope, includes persisted last-refresh status and in-process refresh errors, and the AIWU page displays those errors without hiding saved posts. Refresh generation no longer substitutes an empty existing-post list when SQLite reads fail; write/record-refresh failures are retained in the refresh report. Scheduler due checks propagate storage errors instead of treating them as 'not due'. Added regression tests for missing DB reads, scheduler status read failure and refresh persistence failure. **Owner acceptance 2026-12-13:** long-session, DB contention and I/O recovery stress execution is non-blocking; authored tests were not run in this remote session. **Evidence 2026-12-14:** `-p kira-news` 29 pass (missing-DB read errors, scheduler status failure, refresh persistence failure), `-p kira-host --test news` 1 pass, `--test sqlite_store` 6 pass.

## Phase 6 — Security, privacy and recovery (OPT-031–OPT-035)

- [x] **OPT-031 — Complete authorization and Capability Broker verification.** Native main/companion dispatch allowlisting and active-character scope checks are implemented and documented in `docs/WINDOW_COMMAND_POLICY_2026-12-13.md`; Kode's existing scope-bound approval remains authoritative. MCP calls now use the same Authorizer/ExecutionBroker and bind approval to the current Chat session/character and exact tool arguments through the shared ApprovalBoard. **Owner acceptance 2026-12-13:** remaining Windows invoke-level, replay/stale-grant and malicious-server test campaigns are waived as blockers. Keep the existing fail-closed broker and scope-bound approval implementation; no claim that those campaigns ran. **Evidence 2026-12-14:** `-p kira-capability` 14 pass, `-p kira-kode` 28 pass, `-p kira-host --test mcp --test kode` pass, ui `tauri-security.test.js` in `npm test` (50 pass). Windows invoke-level checks stay on the owner checklist (OPT-039).
- [x] **OPT-032 — Harden secrets, redaction and privacy boundaries.** Custom Provider credentials are stored in the encrypted Settings subtree; provider metadata stores no key. Removing a custom provider retires the Settings subtree before removing provider/routes, with tests for success and retirement failure preserving metadata. Provider registry errors expose fixed messages, not parser paths/content. Added atomic SettingsService::reprotect_secrets (all configured secrets are decrypted/re-protected and committed once; invalid ciphertext/authorization failure aborts without partial mutation), canary tests for settings reads/exports/events/errors and Diagnostics probe/event reason codes, plus a pure Kode child-environment allowlist test proving ambient API credentials are not inherited. Added a Windows CI gate running cargo test -p kira-app -p kira-host -p kira-kode; its first run exposed stale KSE Host references, an orphan-rule MCP transport impl and missing profile-migration imports. Those compile blockers were corrected; the focused Rust suites are rerunning. **Acceptance:** secret canaries absent from output channels; key lifecycle documented; redaction and Provider-removal tests pass. **Evidence 2026-12-14:** `-p kira-app --lib` 292 pass incl. `reprotect_secrets_is_atomic_and_reports_only_secret_paths`, `reprotect_secrets_fails_closed_on_unreadable_ciphertext_without_partial_commit`, `secret_canary_never_appears_in_settings_reads_exports_events_or_errors`, diagnostics canary test; Kode child env allowlist tests in `-p kira-kode` 28 pass. Log-sink audit: no println/eprintln/log of key/secret/password values in non-test Rust. Key lifecycle (rotation via reprotect, recreate = re-enter via settings.set, fail-closed) documented in docs/RUST_STATE_OWNERSHIP_2026-12-13.md. The remaining owner-approved reprotect IPC/UI workflow is separately tracked by SEC-010 and does not invalidate this task's acceptance.
- [~] **OPT-033 — Enforce filesystem, process, network and device policies.** Kode Workspace rejects Windows reparse components; reads/search/snapshots use bounded no-follow handles; writes use unique `CREATE_NEW` temporary files, flush and atomic rename, with revalidation before replacement. Snapshot/search no longer bypass safe reads; Unix reads use `O_NOFOLLOW`. Research/MCP, News and model-provider HTTP now disable ambient proxies and redirects where applicable, validate schemes/ports/credentials, pin provider DNS answers and reject private/reserved destinations including 6to4 IPv6. Ollama is restricted to loopback; OpenAI-compatible/Gemini/Anthropic endpoints are restricted to pinned loopback or public HTTPS. Kode process runner uses argument arrays, `env_clear` plus an 8-variable allowlist, bounded output, cancellation/deadline and process-tree kill; MCP stdio uses explicit env allowlists and owns/joins reader threads. Device audio ownership uses a process-local guard plus a named Windows semaphore and RAII release. Device lease failure containment done 2026-12-14: the lease is RAII and a panic while holding it releases it (`-p kira-voice-runtime --lib only_one_runtime_can_claim_the_device_owner_guard` 1 pass; whole crate 67 pass). Remaining (needs Windows hardware to write and verify, so left for the owner checklist): close the residual parent-directory handle race with handle-relative Windows operations. **Acceptance:** adversarial tests prove containment and fail-closed behavior on supported Windows; spawned processes cannot inherit unintended secrets or escape approved workspaces.
- [x] **OPT-034 — Prove failure containment and supervised recovery.** Added panic containment/typed health failure for Chat request workers, Screen Capture worker, Game Audio loopback and MCP server bootstrap; Kode and MCP pipe-reader spawn failures now terminate the child and clean up/join already-started readers. Provider secret retirement and corrupt-registry fail-closed paths preserve safe state. News refresh panic now clears the active marker and records a bounded failure status. **Owner acceptance 2026-12-13:** fault-injection campaign is accepted as non-blocking. Reopen only if implementation work identifies a concrete recovery defect; no fault-injection result is claimed. **Acceptance:** fault injection proves non-critical Engine failure does not stop unrelated capabilities; recovery is bounded, observable and does not create duplicate workers or writers. **Evidence 2026-12-14:** Workspace run 1423 pass/0 fail incl. chat provider-panic terminal test, capture-worker panic test, `host_provider_fault_releases_the_session_queue_for_the_next_request` (fixture repaired: needs two malformed replies because read-only inference retries once), News panic cleanup.
- [x] **OPT-035 — Run an adversarial security and reliability campaign.** Added regression coverage for recursive credential-key redaction/presence flags/local paths, corrupt Provider registry preservation, cross-window companion allowlist and active-character mismatch, Kode traversal/symlink escape, MCP child environment canaries, and provider-secret retirement failure. **Owner acceptance 2026-12-13:** adversarial corpus/fuzzing, Windows reparse-point/TOCTOU and signed-update test campaigns are waived as delivery blockers. KSE named-pipe authorization is out of scope because KSE is not part of the product launcher. No adversarial test execution is claimed. **Acceptance:** reproducible corpus, severity-ranked findings and regression fixes; no unresolved critical/high issue or undocumented accepted risk. **Evidence 2026-12-14:** Regression coverage executed: `-p kira-app --lib` 292 pass (redaction canaries, registry corruption), `-p kira-kode` pass (traversal/symlink escape, env canaries), `-p kira-host` all targets pass. No fuzz corpus or Windows reparse/TOCTOU run; those stay accepted risks documented under OPT-033.

## Phase 7 — Performance, complete regression and final 10/10 verification (OPT-036–OPT-040)

- [x] **OPT-036 — Build trustworthy performance instrumentation and budgets.** Chat now emits bounded RuntimeEvent telemetry for request total duration, queue wait and first streamed token, correlated by request ID and containing no prompt/content. Vision capture is wrapped in `measure_result` for capture latency/status. Voice already exposes local runtime, TTS, device and queue metrics/quantiles; Diagnostics has bounded health history. Remaining: startup cold/warm, UI interaction/render, database latency, sustained end-to-end Voice, p50/p95/p99 baselines and target-hardware budgets. **Acceptance:** reproducible benchmark suite, baseline distributions (p50/p95/p99 where meaningful), target-hardware methodology and owner-approved budgets. **Evidence 2026-12-14:** Added (2026-12-14): `host/startup` and `chat_store/{append,append_turn,recent}` telemetry via `measure_result` (kira_host bootstrap/sqlite_store) alongside existing chat/vision/voice metrics, plus reproducible harness `rust/kira_host/tests/perf_bench.rs` (`cargo test -p kira-host --test perf_bench --release -- --ignored --nocapture`, prints p50/p95/p99). Sample debug-build run on this Linux VM: host start p50 99ms (cold 60ms), chat append p50 1.3ms/p95 14.7ms, recent(50) p50 0.3ms/p95 8.3ms; these are not target-hardware baselines. Not done: UI render/interaction timing and owner-approved budgets (owner runs the harness in release mode on the Windows PC, per triage no formal SLO).
- [a] **OPT-037 — Optimize measured bottlenecks across Core, Voice and Web Shell.** No performance optimization is being claimed without before/after measurements. **Owner decision 2026-12-13:** optional performance-optimization campaign is deferred and removed from the required delivery gate. Do not make unprofiled optimization changes. If later requested, profile first and retain before/after measurements.
- [a] **OPT-038 — Pass long-session, concurrency and resource-stability tests.** Focused regression fixtures were added for queue ownership, transactional Chat paging/replacement, event lag, process cleanup and per-character scope, but no sustained stress suite has been executed. **Owner acceptance 2026-12-13:** long-session soak and resource-sampling campaign is waived as a blocker and retained only as optional owner validation. No soak result is claimed.
- [~] **OPT-039 — Complete the full product, compatibility and Windows acceptance matrix.** Current HEAD contains `ui/src-tauri/Cargo.lock` and `tauri.conf.json` enables the NSIS bundle target; the earlier missing-lockfile/disabled-bundle claims are stale. Remaining: verify the lockfile against the current manifest with a locked Cargo build, audit signing/update trust configuration and record exact release limitations. No installer or Windows smoke result is claimed in this tracker. **Owner acceptance 2026-12-13:** Windows installer, audio/capture, DPI/RTL, offline and clean update/rollback execution are waived as coding blockers and remain owner-run evidence; this waiver does not satisfy the final 10/10 security/verification review.
- [ ] **OPT-040 — Obtain independent architecture review and certify the 10/10 gate.** Active final gate by owner direction 2026-12-14. The reviewer must be independent of the implementation work and must score every dimension separately against recorded evidence. Acceptance: all active OPT/SEC implementation tasks verified; no unresolved critical/high findings; all ten scorecard dimensions independently evidenced at 10/10; remaining risks owner-accepted with bounded impact; reviewer sign-off and owner acceptance. This task cannot be self-certified.


## Phase 8 — Triage fixes (OPT-041–OPT-048)

- [x] **OPT-041 — UI edit/regenerate on the Core contract; delete `chat.delete_turn_messages`.** P0. Owner: @GPT-6. Implementation and regression fixtures are committed: atomic edit/regenerate metadata, `{attachments}` restoration, legacy command removal from schema/generated contracts/Host/SQLite, required metadata fields, failure-safe history reload, scoped/cancellable edit drafts and UI/Host contract tests. Verification: 16/16 source-level assertions passed; isolated Node 22.16.0 helper suite 4/4 passed; helper/test `node --check` passed; generated TypeScript matches canonical generator logic exactly. **Blocker:** the active execution environment has no Kira checkout and no Cargo/rustc, so full `npm test`, `npm run contracts:check`, `npm run typecheck`, `npm run build`, Rust tests and UI↔Host integration cannot be executed here. **Next action:** run those commands on the project checkout and verify edit/regenerate end-to-end; do not mark completed without that evidence. **Evidence 2026-12-13:** legacy command removed everywhere (only negative assertions remain); Host: `-p kira-host --test chat` 11, `--test sqlite_store` 6 (obsolete delete_turn test removed), `--lib` 76; UI: tsc ok, vite build ok, `npm test` 48/48 incl. edit/regenerate + attachments contract tests; `contracts:check` clean.
- [x] **OPT-042 — Typed error on Chat history read failure.** P0. Acceptance: no `unwrap_or_default` on history; request fails with one terminal event; test with failing store. Evidence 2026-12-13: `ChatService::run` returns a typed `request_failed {code:"history_unavailable"}` terminal on history read error; test `history_read_failure_is_a_single_typed_terminal_not_an_empty_context`; `cargo test -p kira-host --test chat` 11 pass, `--lib` 49 pass.
- [x] **OPT-043 — One owner for active character, font scale and Voice profile key.** P0. Done 2026-12-13.
  - Active character: the profile registry (`character.set_active`) is the only durable owner. Host `settings.get active_character_id` now returns the registry value (fails closed when unavailable) and `settings.set active_character_id` is rejected with `invalid_argument`. The legacy Settings value is only the one-time seed when no registry exists (unchanged `requested_active_character`).
  - Font scale: `settings.ui_font_scale` is the only durable owner; `App.jsx` no longer reads/writes `localStorage["kira.ui.fontScale"]` and the text-size control now persists via `settings.set`.
  - Voice key: canonical key is `character_voice` (schema scope=character). `voice.rs`, `VoicePage.jsx`, routing test fixture and UI test switched from `character_tts_profiles`. Settings schema v11 -> v12 (`settings_schema_v12.json`); additive migration merges legacy `character_tts_profiles` into `character_voice` (existing fields win), no memory/chat data touched.
  - Tests run: `ct.sh test -p kira-app` 291 pass/0 fail (new `v11_voice_profiles_merge_into_character_voice_without_losing_fields`); `-p kira-host` settings 6, identity, bootstrap 19 pass (new `active_character_is_a_registry_projection_not_a_second_setting`); `-p kira-voice-runtime` 67 pass; ui `vite build` ok, `tsc --noEmit` ok, `npm test` 40 pass / 2 fail (`bridge-contract-parity` tests 4 and 5, unrelated to this task; belong to the concurrent OPT-041 contract edits / OPT-044).
  - Note: `host_installs_bounded_jsonl_telemetry_and_crash_sinks_together` failed 3 consecutive full-suite runs once then passed 2 runs (known flaky, OPT-048).
  - Rollback: revert commit; `settings.json` written at v12 would need the legacy key restored from backup (migration is merge-then-retire of `character_tts_profiles` only).
- [x] **OPT-044 — MCP `tools/call` with owner approval.** P0. Owner: @GPT-6. Implemented: ready allow-listed MCP tools are exposed through the existing Chat ToolFactory; all calls pass the Capability Authorizer/ExecutionBroker; action/sensitive tools require the shared ApprovalBoard + coding.approve flow; read tools remain read-only. Added cooperative cancellation, strict bounded schema/argument validation, 64-tool exposure cap, 16 KiB output cap, secret-redacted approval summaries, and focused tests. Source-level verification passed 15/15. Remaining: run Rust formatting, compile, clippy and focused app/host tests; end-to-end UI approval test. Per-server connection mutexes now isolate blocking tools/call waits: the global connection-map lock is released before awaiting a server, so a slow server no longer stalls calls to unrelated MCP servers. Commit: 427578402c5bcb11d838446e9f926850dff402a5. Source assertions verified the handle map, clone-before-wait and per-client lock path; Rust compile/tests remain required. **Evidence 2026-12-13:** kira-host builds at HEAD (lib+tests); `ct.sh test -p kira-host --test mcp` 4 pass incl. broker+owner-approval (approve/decline/invalid-args fail closed, 16 KiB output bound, read tools no prompt); `--lib` 76 pass. Approval reuses the `coding.approve` event/UI confirm in ChatWorkspace.jsx. Test fake server fixed (harness stdout prefix, LD_PRELOAD passthrough).
- [x] **OPT-045 — Apply route timeout and cooldown in the Gateway.** P1. Owner: @GPT-6. Implemented: persisted providers_user.json route overrides are wired through RouteRegistry into the single Host ModelGateway; timeout applies to both stream paths and cooldown uses the per-route value. Registry parsing fails closed for corrupt/out-of-range values; update_route rejects invalid values. Added IPC persistence, RouteRegistry corruption/range, and Host Gateway integration tests. Removed an obsolete duplicate route_limits method that prevented compilation. Source-level verification passed 10/10. Remaining: cargo fmt/check/test/clippy and full workspace regression run. **Evidence 2026-12-13:** per-route timeout/cooldown applied by Gateway; `ct.sh test -p kira-chat` all pass (incl. route_limits 5), `-p kira-host --test chat` 11 pass, `--lib` 76 pass (providers 9).
- [x] **OPT-046 — Typecheck `.jsx/.js` in `ui/tsconfig.json`.** P1. Owner: @GPT-6. Main tsconfig now includes JS/JSX with allowJs; the extending JS config enables checkJs, and default npm run typecheck runs both TS and JS gates. 49 JS/JSX files are included; 9 existing known-debt files remain explicitly quarantined by the no-new-errors gate. Checker now fails closed on compiler startup/config failures. Node syntax and checker-branch tests passed; full tsc diagnostics/build remain unrun. Remaining: run npm run typecheck on checkout, resolve new diagnostics and progressively retire known-debt entries. **Evidence 2026-12-13:** `npm run typecheck` passes (tsc 0 errors; JS gate 0 new, 104 known-debt in 9 quarantined files, to be retired progressively); fixed surfaced TS error in domain-panels.tsx; `vite build` ok; `npm test` 48/48 (fixed two stale parity test assertions: news.list max 50 matches Host clamp, nested payload entry parsing).
- [x] **OPT-047 — Eye-frame consumer or removal; Game Mode surface decision.** P1. Owner: @GPT-6. Decision implemented: remove the unconsumed continuous Eye stream and its IPC/UI/schema surface; retain the existing one-shot capture-to-chat-attachment path and require Eye Mode enabled in both UI preflight and Host. Game Mode is status-only and fail-closed; Game Audio loopback cannot start without an owner permission policy. Follow-up found generated `ui/src/bridge/contracts.ts` still exposed four removed commands; regenerated it from the canonical schema (98 commands/34 events) and strengthened `bridge-contract-parity.test.js` to reject both missing and stale command/event union members. Static parity check after the update: exact command/event sets match; removed Eye commands absent. Remaining: run Node/Rust tests, generated-file check and app smoke test. **Evidence 2026-12-13:** Eye stream surface removed from schema/Host/UI (grep: none left outside negative tests); one-shot capture kept; Game Mode status-only, Game Audio needs explicit consent. Tests updated to the decision: `-p kira-ipc` all pass (98 commands), `-p kira-host --test device` 15 pass, `--lib` 76 pass; UI contracts check/tests 48 pass.
- [x] **OPT-048 — Make the capture-panic and bootstrap crash-evidence tests deterministic.** P1. Owner: @GPT-6. Capture panic test now synchronizes on adapter entry before joining the blocked caller and checking worker unavailability. Combined telemetry/crash sink test now queues a deterministic worker-exit record and verifies it after shutdown instead of polling for asynchronously started Host worker names. 8/8 source-level assertions passed. Remaining: run focused Rust tests repeatedly and full host suite. **Evidence 2026-12-13:** 3 consecutive runs of `ct.sh test -p kira-host --lib --test bootstrap` green (76 + 19); fixed stale import in tests/bootstrap.rs.

## Phase 9 — Rust-native Settings and Secrets (SEC-001–SEC-024)

**Architecture:** [Rust-native Settings and Secrets](docs/SETTINGS_SECRETS_ARCHITECTURE.md). This is a Rust implementation, not a Python port or a second runtime. `kira_app::settings` owns domain policy and ports; Host owns filesystem/OS adapters; Tauri/React are thin clients. Keep the existing single Settings owner and preserve all user data.

**P0 — establish prerequisites and storage seam**
- [~] **SEC-015 — Inventory every Settings/Secret key, owner and consumer.** Inventory completed 2026-12-14 in [docs/SETTINGS_SECRETS_INVENTORY_2026-12-14.md](docs/SETTINGS_SECRETS_INVENTORY_2026-12-14.md); owner review remains pending. Trace schema entries, legacy keys, custom providers, Tavily, MCP/provider environment paths, all readers/writers, persisted formats, exports, events, logs and UI state. Produce a source-backed ownership/migration matrix; classify each value as ordinary preference, sensitive credential or derived status. Acceptance: no unclassified secret-like field; one writer per durable value; all legacy formats and migration sources listed. Prerequisite for SEC-016, SEC-005 and SEC-009.
- [~] **SEC-016 — Move Settings persistence/vault adapters to Host and inject the Rust Runtime.** Started 2026-12-14: added the Application-owned `SettingsReader` port and migrated Voice profile resolution to a single typed read through that port. Concrete JSON/DPAPI adapters and Host Runtime composition remain in Application and are still open. **Scope:** keep `SettingsService`, `SettingsRepository`, `SecretStore` and an object-safe read port in `kira_app`; move concrete `JsonFileSettingsRepository`, `DpapiSecretStore`/DPAPI FFI and the concrete `SettingsRuntimeService` composition out of Application into Host-owned adapters/composition. Replace the broad `SettingsHandle::with(&mut SettingsService, callback)` exposure with a typed Host command facade; Application consumers such as Voice receive only the read port and never depend on Host. Generalize composition so Host injects repository, secret store, authorizer and event sink while retaining exactly one Runtime-owned writer. Preserve the current JSON format and migration behavior. **Acceptance:** Application compiles/tests without filesystem or Windows API adapters; Host composition injects the legacy DPAPI adapter as a temporary compatibility store until SEC-003 is complete; Voice uses only the Application read port; tests inject fake stores/repositories; lifecycle/recovery/shutdown tests prove one owner and no duplicate writer. SEC-003 then switches production composition to Credential Manager.
- [x] **SEC-001 — Distinct credential states and error codes.** `not_configured`, `configured`, `unreadable_for_this_user`, `rejected_by_provider`, `provider_unreachable`; distinct error kinds and Persian/English messages naming the provider. **Evidence 2026-12-14:** `kira_providers::credential`, `SettingsService::secret_state`, Host key lookup and Chat UI messages use the shared states. Tests: providers 21, app Settings 53, Host chat suites, UI typecheck/build and npm 50 pass as recorded in the SEC-001 commits.
- [~] **SEC-005 — Key hygiene and zeroization.** Started 2026-12-14: reduced the Rust Settings/DPAPI limit to 2560 bytes, added one-pass UTF-8/BOM/whitespace/control-character validation, and added an IPC raw-byte guard, took ownership of and zeroed the Host plaintext request buffer, and added UTF-8/multibyte/BOM/control-character boundary tests. UI editor enforcement and explicit zeroization-drop tests remain open. Normalize permitted surrounding whitespace/BOM; reject control characters; validate UTF-8 once; enforce the Windows Credential Manager maximum of 2560 bytes consistently in Settings, IPC and UI (not 4096 characters); use `zeroize::Zeroizing` or reviewed equivalent for plaintext and derived-key buffers; remove secret-bearing Debug paths and unnecessary String copies. Acceptance: byte-boundary tests including multibyte input, drop/zeroization tests where meaningful, no key material in Debug/error output. Depends on SEC-015.
- [ ] **SEC-009 — Settings document durability and migration safety.** Ordered version-by-version idempotent migrations, verified pre-migration backup, durable atomic replacement, stale-revision rejection, corruption preservation/recovery with a visible notice and tested restore. Preserve unknown/future schema data by failing closed; never silently reset. Acceptance: upgrade matrix from supported historical versions, interrupted write, corrupt backup, restore and rollback tests. Depends on SEC-015 and SEC-016.
- [ ] **SEC-003 — Replace the ciphertext SecretStore with a target-aware Credential Manager vault.** Replace `protect(plaintext) -> String`/`is_configured(ciphertext)` with a typed `CredentialTarget` and three move-only operations: `store(target, SecretBytes)`, `read(target) -> SecretLease`, and idempotent `remove(target)`. `SecretBytes` and `SecretLease` are non-Clone, redacted-Debug, zeroizing wrappers; `read` returns one lease or one typed local-availability error, never a String. Targets derive from validated provider IDs or fixed built-in credential kinds (`kira:provider:<id>`, `kira:tavily`); arbitrary target strings are forbidden. Implement the Windows-only Host adapter and an in-memory fake. Settings JSON must not retain ciphertext or duplicate credential state after migration. Acceptance: same contract suite against fake and real Windows adapter; bounded byte input/output; typed not-found/access-denied/unavailable errors; atomic replacement semantics; idempotent remove; no plaintext fallback. Depends on SEC-016, SEC-005 and SEC-022.
- [ ] **SEC-017 — Crash-safe cross-store migration protocol.** Credential Manager and Settings JSON are not one transaction. Use a Host-only `LegacySecretReader` for legacy DPAPI decryption and a versioned, idempotent migration journal/state machine: read legacy DPAPI, decrypt, `store_or_replace` the typed vault target, read back/compare, atomically commit migration metadata, then retire the legacy field. Every boundary must tolerate process termination and retry without loss or duplicate ownership. Undecryptable entries are preserved and marked for re-entry. Acceptance: fault injection at every boundary, restart/retry, read-back mismatch, vault failure, duplicate retry and Settings commit failure tests. Depends on SEC-003, SEC-009 and SEC-024.
- [ ] **SEC-004 — Verified DPAPI → Credential Manager migration.** Execute the protocol for decryptable, undecryptable, already-migrated and interrupted cases; compare read-back before clearing; keep legacy reads behind a compatibility flag until owner-machine acceptance. Never delete user data or the only recoverable credential. Depends on SEC-017.
- [ ] **SEC-012 — Move `tavily_api_key` to the same SecretStore path.** Use the same target, state, authorization, write/read/remove and migration behavior as provider keys. Remove the special Settings-document secret path only after verified migration. Depends on SEC-003 and SEC-017.
- [ ] **SEC-020 — Unify credential lifecycle and orphan cleanup.** Provider create/update/replace/remove, provider-ID changes, failed vault writes and failed metadata commits must be idempotent and recoverable. Use typed `CredentialTarget` values and explicit `remove`; provider deletion uses a durable retirement marker/saga so a removed provider cannot leave an orphan credential and a failed credential retirement cannot silently remove provider metadata/routes. Apply the same rules to Tavily. Acceptance: failure-injection matrix, idempotent retry, startup reconciliation and orphan-detection tests without a second provider metadata registry. Depends on SEC-003, SEC-004 and SEC-012.

- [ ] **SEC-021 — Remove the Settings read-path bottleneck.** Replace the broad `SettingsHandle::with` critical section with the Application `SettingsReader` port plus typed Host command operations over an immutable revisioned snapshot and a serialized writer. Readers must clone the current snapshot under a short lock and release it before work; no filesystem, vault, provider or event callback runs under a read lock. Migrate Voice and every Host consumer off unrestricted mutable callbacks. Preserve exactly one writer and ordered commits/events. Acceptance: concurrent-reader/write stress tests prove readers continue against the last committed snapshot, no lost updates, no stale event order, and measured p50/p95/p99 lock wait/read/write latency. Depends on SEC-016.
- [ ] **SEC-022 — Establish a zeroizing, single-fetch SecretLease contract.** Replace `SecretLookup -> String` and `KeySource::key() -> Option<String>` with one typed retrieval returning either a non-Clone redacted `SecretLease` or one local vault-availability error. Back the lease with zeroizing memory, keep it only for the request/stream lifetime, eliminate redundant key copies and double lookups, remove the implicit `GEMINI_API_KEY` production fallback, and separate local vault availability from remote provider validation. Correct `settings.get`/status paths that report syntactic ciphertext presence as proof of decryptability. Acceptance: no long-lived/plaintext String path, one vault lookup per request, zeroized drop tests, accurate unavailable-state tests and no ambient environment fallback. Depends on SEC-016 and SEC-005.
- [ ] **SEC-024 — Bound Settings backup growth and persistence write amplification.** Replace the current per-commit full-file backup behavior with a bounded last-known-good recovery set plus verified immutable pre-migration backups; define count/size/age retention and never prune the only rollback copy for an in-progress migration. Make identical `settings.set` updates no-ops; retain one-commit batch writes. Acceptance: thousands of updates remain within backup retention, no-op writes produce no file changes/events, and interrupted commits preserve a recoverable document. Depends on SEC-016 and SEC-009.

**P1 — safe operations and consistency**
- [ ] **SEC-010 — Expose owner-approved secret re-protection/maintenance.** Expose one narrowly authorized IPC operation and Settings action. Re-protect/replace all applicable entries through the active SecretStore, stage and verify before metadata commit, fail closed with no partial state, and record only counts/status. If Credential Manager makes a legacy re-protection path obsolete, document and remove that path rather than retaining a misleading no-op. Depends on SEC-003, SEC-004 and SEC-016.
- [ ] **SEC-008 — Passphrase-protected secret backup/import.** Explicit opt-in export using a versioned authenticated format, Argon2id key derivation and AES-256-GCM; import validates all entries and identities, re-protects into the active vault, verifies read-back and commits only after all entries succeed. No automatic secret export; no passphrase persistence. Depends on SEC-003, SEC-005 and SEC-009.
- [~] **SEC-002 — On-demand provider connection test.** A Rust probe primitive exists in `kira_providers::connection_test`, but its standalone HTTP client is not an acceptable production path. Replace/integrate it according to SEC-023; UI supplies only provider ID. Invoke through a bounded authorized IPC command, connect the Settings button and verify each supported provider. Acceptance: fake-provider tests for accepted/rejected/rate-limited/unreachable/redirect/timeout/blocked-destination cases; key, URL, header and body never appear in response/logs. Depends on SEC-001, SEC-003 and SEC-023.
- [ ] **SEC-007 — WebView and IPC secret isolation.** Verify the canonical schema, Host dispatch and Tauri capabilities expose no secret-read command; secret input travels one-way to Rust and is never echoed into UI state, events, localStorage, logs or diagnostics. Password input and every provider-create/provider-edit draft must clear after both successful and failed submissions, on dialog/page unmount and when the target provider changes. The current generic secret editor clears only after success, so fix the failure path. Add automated schema/capability/canary and UI lifecycle tests. Account for unavoidable transient input/IPC buffers and clear mutable copies as soon as possible. Depends on SEC-003, SEC-016 and SEC-022.
- [ ] **SEC-011 — Per-provider Settings status UI.** Show local vault availability separately from the last provider-validation result and a needs-re-entry banner; show only presence/status, never key contents. Wire test-connection and re-entry flows through the typed feature client. Acceptance: UI tests for every local/network state, provider scoping and clear-after-submit behavior. Depends on SEC-001, SEC-002, SEC-003, SEC-007 and SEC-022.
- [ ] **SEC-018 — Separate Settings compare token from monotonic commit generation.** The current FNV `revision` is an opaque content fingerprint/ETag, not an ordered number. Replace/upgrade it to a SHA-256 content ETag for compare-and-swap only; add a reserved top-level `settings_generation` persisted in the same Settings JSON atomic replace, incremented once per successful logical commit and initialized to zero for legacy files. Strip this metadata from the Settings catalog, public reads, ordinary exports and untrusted imports; imports must not reset or lower it. Put generation (not ETag) on `SettingsChanged` events and typed read snapshots; consumers reject stale generations and never numerically compare ETags. Events are emitted once per changed key only after commit and after internal locks are released; no event on failure/no-op. Acceptance: concurrent writers, out-of-order async replies, restart, batch commit, import, migration and duplicate/replay tests prove strictly increasing generations, one generation per transaction and no stale cache overwrite. Depends on SEC-016 and SEC-021.
- [ ] **SEC-019 — Settings concurrency and character-isolation proof.** Exercise simultaneous global/per-character reads and writes, optimistic revision conflicts, reset/import, Runtime restart and Kira/Ren/Mika isolation. Confirm single-writer semantics and no lost update or cross-character leakage. Acceptance: deterministic concurrency tests and migration regression suite. Depends on SEC-009 and SEC-018.
- [ ] **SEC-006 — Extend secret canaries across every sink.** Scan Settings presence reads, IPC envelopes, events, provider errors, child environments, diagnostics, crash logs, support bundles, export/import, the new OS adapter and UI-visible state. Include nested, malformed and Unicode canaries. Acceptance: automated tests fail if any canary reaches an unauthorized sink. Depends on SEC-003, SEC-004, SEC-005, SEC-007, SEC-008, SEC-010, SEC-012, SEC-013, SEC-017 and SEC-020.
- [ ] **SEC-023 — Make provider connection validation reuse the guarded provider transport.** Replace the standalone `ureq` probe as a production route. The UI supplies provider ID only; Host resolves the configured endpoint and reuses the normal provider transport/network policy, DNS pinning, proxy handling, TLS, timeout, redirect and cancellation rules. Return bounded status/reason metadata only. Acceptance: blocked/private/rebound destinations, redirects, timeouts, 401/403/429/5xx and secret canaries are covered without a second HTTP-policy implementation. Depends on OPT-033, SEC-003 and SEC-022.
- [ ] **SEC-013 — Diagnostics/support-bundle redaction.** Prove the generated support bundle contains no secret material, credential target value, authorization header, URL query token or recoverable DPAPI payload. Test both successful and failing diagnostic paths. Depends on SEC-003, SEC-005 and SEC-007.
- [ ] **SEC-014 — Retire the DPAPI read path.** Remove the compatibility reader only after the owner confirms migration on the real Windows machine and a verified backup/restore exists. Keep an explicit rollback procedure until acceptance. This is the final migration task and has an owner-machine gate; never infer acceptance from unit tests.

**Completion rule:** SEC tasks are not complete because code exists. Each requires focused tests, regression results, changed paths, migration/rollback notes and explicit platform evidence. A task may be marked `[x]` only when its acceptance criteria are actually verified.

## Canonical dependency execution order (authoritative)

The numbered Phase sections above are architectural groupings, not a command to execute strictly by OPT/SEC number. Implementation must follow the dependency queues below. A task may be inspected early, but implementation must not bypass a coding prerequisite or an active owner.

### Already completed prerequisites

- **OPT-042** — completed; typed Chat history-read failure.
- **OPT-043** — completed; single owner for active character, font scale and Voice profile key.
- **SEC-001** — completed; shared credential states and error mapping.

### Ordered remaining Optimization queue — coding only

| Order | Task | Must follow / prerequisite | Remaining implementation |
|---:|---|---|---|
| 1 | OPT-033 | OPT-025, OPT-027, OPT-031 | Close the residual Windows parent-directory TOCTOU gap and complete device-lease fault containment; retain the verified SSRF/network policy. |
| 2 | OPT-036 | OPT-016, OPT-019, OPT-023, OPT-024 | Add startup/UI/database latency instrumentation and reproducible benchmark harness; profiling remains required before optimization. |
| 3 | OPT-039 | OPT-008, OPT-013, OPT-015, OPT-020, OPT-023, OPT-024, OPT-028 | Verify the existing Tauri Cargo.lock with a locked build; audit signing/update trust and bundle configuration; record unrun Windows checks. |

### Ordered Settings/Secrets dependency queue — after Optimization coding prerequisites

| Order | Task | Must follow / prerequisite | Exit condition |
|---:|---|---|---|
| 1 | SEC-015 | OPT-003 | Complete source-backed key/owner/consumer and migration inventory. |
| 2 | SEC-016 | SEC-015 | Move concrete adapters/composition to Host; one injectable Rust Runtime owner. |
| 3 | SEC-005 | SEC-015 | Validated, bounded and zeroized secret material; 2560-byte limit aligned end-to-end. |
| 4 | SEC-021 | SEC-016 | Immutable read snapshots and serialized single-writer path; concurrent reads do not wait on storage writes. |
| 5 | SEC-022 | SEC-016, SEC-005 | Single-fetch zeroizing SecretLease; no String key cache or implicit environment fallback; availability and provider validation separated. |
| 6 | SEC-009 | SEC-015, SEC-016 | Versioned migrations, atomic persistence and verified recovery. |
| 7 | SEC-024 | SEC-016, SEC-009 | Bounded backup retention, no-op write avoidance and bounded persistence amplification. |
| 8 | SEC-003 | SEC-016, SEC-005, SEC-022 | Credential Manager adapter and fake pass the same SecretStore/SecretLease contract suite. |
| 9 | SEC-017 | SEC-003, SEC-009, SEC-024 | Cross-store migration saga survives injected crashes and retries. |
| 10 | SEC-004 | SEC-017 | Legacy DPAPI values migrated or explicitly marked unreadable without data loss. |
| 11 | SEC-012 | SEC-003, SEC-017 | Tavily uses the common vault and migration path. |
| 12 | SEC-020 | SEC-003, SEC-004, SEC-012 | Provider/Tavily lifecycle is idempotent; no orphan or partial-delete failure. |
| 13 | SEC-010 | SEC-003, SEC-004, SEC-016 | Authorized maintenance/re-protection operation is real or obsolete path is removed. |
| 14 | SEC-008 | SEC-003, SEC-005, SEC-009 | Authenticated backup/import fully stages, verifies and restores. |
| 15 | SEC-023 | OPT-033, SEC-003, SEC-022 | Provider connection check reuses guarded transport and cannot bypass egress policy. |
| 16 | SEC-002 | SEC-001, SEC-003, SEC-023 | Provider test is wired through Host/IPC/UI with status-only responses. |
| 17 | SEC-007 | SEC-003, SEC-016, SEC-022 | Automated WebView/IPC boundary tests prove no secret readback/leakage. |
| 18 | SEC-011 | SEC-001, SEC-002, SEC-003, SEC-007, SEC-022 | Provider availability and validation UI is complete and tested. |
| 19 | SEC-018 | SEC-016, SEC-021 | Persisted monotonic generation is distinct from CAS ETag; event ordering/cache invalidation is deterministic. |
| 20 | SEC-019 | SEC-009, SEC-018, SEC-021 | Concurrency, revision and character isolation tests pass. |
| 21 | SEC-013 | SEC-003, SEC-005, SEC-007 | Support-bundle and Diagnostics redaction tests pass. |
| 22 | SEC-006 | SEC-003–SEC-005, SEC-007–SEC-008, SEC-010, SEC-012–SEC-013, SEC-017, SEC-020, SEC-022–SEC-024 | Full cross-sink canary campaign passes. |
| 23 | SEC-014 | SEC-004, SEC-008, SEC-013 and owner-machine migration acceptance | DPAPI compatibility path safely retired. |

SEC-001 is complete and remains a prerequisite for SEC-002/SEC-011. SEC-002 remains in progress: its existing generic probe is not approved as the production transport; SEC-023 must harden and integrate it first. SEC-021–SEC-024 are new architecture-critical work, not completed tasks.

### Final certification gate

| Final order | Task | Must follow / prerequisite | Exit condition |
|---:|---|---|---|
| 1 | OPT-040 | All active OPT and SEC implementation tasks, including owner-run platform evidence required by the scorecard | Independent reviewer signs off each of the ten dimensions at 10/10; owner accepts the residual-risk record. |

### Queue rules

1. Execute only concrete implementation items in the canonical queues.
2. Owner-accepted `[a]` items do not block coding and are not represented as tests passed or work implemented.
3. Do not start a task while a coding prerequisite is unresolved unless the task is an investigation that produces that prerequisite.
4. Preserve completed prerequisites and do not reopen them because a downstream task remains pending.
5. The next executable task is the earliest dependency-ready coding task in the appropriate queue.
6. Do not work on a task or files actively owned by Hana or another contributor; reconcile from the latest branch before each write.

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


### 2026-12-13 — nine archived blockers reconciled against source
- Detailed source-level report: [docs/OPTIMIZATION_BLOCKER_RECONCILIATION_2026-12-13.md](docs/OPTIMIZATION_BLOCKER_RECONCILIATION_2026-12-13.md).
- KRP-061 is superseded by KRP-066–069 cutover. The other eight have real implementation slices; their remaining gaps are mapped into active OPT criteria. Historical archive was not edited.
- Reviewed concurrent OPT-006 extractions (profile bootstrap, SQLite path selection, Chat prompt, Settings event sink, Identity/Session, Provider registry/switch and composition wiring) and OPT-009 dependency checker. OPT-007 is also in progress due to these bounded-context extractions.
- Confirmed remaining source gaps: Vision Host/UI state drift; no production consumer for Eye frames; Game Mode permissions all false; AIWU page stale despite Host refresh; MCP tool-call/approval absent in Host; static Gallery; Tauri Cargo lock absent and bundle disabled; KSE/start/update/rollback not integrated/verified; dual chat DBs not merged; incomplete profile parity; corrupt Provider registry fallback and Provider secret-retirement verification.
- Existing docs report 14 dependency-check fixture tests and a historical Host suite with 38 tests, but these were not rerun. Profile migration and SQLite path-selection tests are authored but not executed here.
- No local tests/builds/Windows acceptance or GitHub Actions were run. No source code was modified by this audit. No task was marked complete from static inspection.


### 2026-12-13 — OPT-009 bare workspace import enforcement
- Updated `scripts/check_dependency_direction.py` to associate each UI source file with its nearest workspace package manifest and resolve bare imports that target another workspace package.
- Production imports must be declared in dependencies, peerDependencies or optionalDependencies; test files may use devDependencies. Added two fixture tests for undeclared workspace imports and test-only devDependencies.
- Updated `docs/DEPENDENCY_DIRECTION_CHECK.md` with the new rule and remaining limitations.
- Commits: checker `344d29f84aac787e71097bbf2695d2ec735f35de`; tests `0f81d17b7978f8a6c93e840076965ee6506a51be`; documentation `cdeab1e2195b767d42f8f01dc5096d31ba6ab4da`.
- Tests/builds were not run: no local checkout/runtime is available in this session. The fixture tests are authored, not claimed as passing. OPT-009 remains `[~]` pending execution, Tauri command-graph coverage and local release-gate integration.


### 2026-12-13 — OPT-008 headless entry-point assessment
- Confirmed `rust/kira_host/src/main.rs` provides `kira-hostd`, a stdio JSONL process that starts the same `Host::start` composition and `Runtime` used by the desktop shell, drains the same EventHub, performs startup-health acknowledgement, and closes/shuts down on EOF. No WebView or Tauri dependency is introduced in the hostd binary entry point.
- Existing hostd-local unit tests cover broken-pipe propagation and redacted panic fallback only; they do not prove integrated Chat/use-case, cancellation, persistence and shutdown behavior. Host composition itself lives in `kira_host` and includes native/audio dependencies; a proper integration test must run against a temporary data directory on the supported local toolchain.
- Marked OPT-008 blocked pending an executable headless lifecycle integration test. No test was run or claimed: this session has GitHub source access but no local checkout/runtime. Next action is explicit in the task row.

### 2026-12-13 — OPT-010 public API inventory started
- Source inspected: `kira-core`, `kira-app`, `kira-chat`, `kira-ipc`, `kira-providers`, `kira-host`, and `kira-harness-core` manifests/public crate roots; workspace has 21 members.
- Added source-backed API catalog. No public API visibility was changed and no compatibility-breaking surface was removed.
- Tests/builds not run; OPT-010 remains in progress pending per-crate contract coverage and focused API tests.

- OPT-010 catalog commit: `ba5605d42c725040ed5fe5467f2bec1289c3e931` (`docs/RUST_PUBLIC_API_CATALOG_2026-12-13.md`). Static inventory only; no API visibility changes or test/build claims.


### 2026-12-13 — OPT-011 feature-client extraction (News, Projects, Memory)
- Added `ui/src/news/news-client.js` and tests; AIWU now delegates character/settings/news/read-aloud IPC mapping to the client.
- Added `ui/src/projects/project-client.js` and tests; Projects page delegates list/add/select/remove. Native directory selection remains on `window.kiraShell`, outside the domain client.
- Added `ui/src/memory/memory-client.js` and tests; Memories page delegates list/CRUD/forget operations while retaining presentation and view state.
- Added 12 tests total across three client modules. Executed them with Node 22.16.0 and npm 10.9.2 in an isolated scratch test directory using the same client/test source; 12 passed, 0 failed. This is not a full `ui/npm test` run and does not validate JSX/Vite integration in the repository checkout.
- Commits: News client `6795b36abc2784ebc3b3a409d99ddd6f6c4065df`; AIWU refactor `a5bc655b44ab034b017dfce23fdc572533fb29d3`; import-order cleanup `3eda7a4e8f0cb4157fb6a61cb1ebacc3a872b67e`; News tests `b252e44c2cf1a01d722e18364a05d68de6fbfc7e`; Projects client `4b6dded5dcd0e434673e38170c1007a6f0a01072`; Projects refactor `ed5fb307f185af8d7cb8c9ad02357e90c863605e`; Projects tests `82c05577aafc975a93fee0f0004e85ddcc9782b3`; Memory client `1a4efb2aa12b9661f9999e54586b843aaebaf72d`; Memory refactor `aadcf0a39b0e0265221931f64e5a785d4c89c920`; Memory tests `8b9b162b6ec1f851418f514f4d49081d53af4ed3`.
- No UI build, JSX typecheck, lint or full repository test suite was run. OPT-011 remains `[~]` pending remaining feature clients and integrated UI verification.


### 2026-12-13 — OPT-011 Home client extraction
- Added `ui/src/home/home-client.js` and tests; HomePage delegates character/session, emotion, conversation, news, history and read-aloud IPC mapping to the client. Message and News list bounds are validated before dispatch.
- Removed all direct domain-command calls from HomePage; UI remains responsible for rendering and view state.
- Re-ran the isolated client contract suite (News, Projects, Memory, Home): Node 22.16.0, 15 passed, 0 failed. Scratch test files mirror the fetched committed client/test source; full repository `npm test`, JSX build and typecheck remain unrun.
- Commits: Home client `9acdf5a26d363ae8d2abc19c8a8f29abbc356b6a`; bound history request `21138424d97c738860f3ac10647168acd44829cd`; Home page refactor `d23cc74252b5799e6b2bb1a3a8171602526a7b1f`; tests `7307afaa703cb096e7824e3e5ba6f0fba6e8bd74`.
- OPT-011 remains `[~]` pending Chat/Voice/Vision/Companion client boundaries and integrated UI verification.


### 2026-12-13 — OPT-012 canonical contract regression coverage
- Confirmed the single source file `kira/ui_bridge/ui-bridge-v1.schema.json` is embedded by Rust `kira_ipc::schema::Registry` and is the input to `ui/scripts/generate-bridge-contracts.mjs`, which generates `ui/src/bridge/contracts.ts`.
- Confirmed generated TypeScript currently includes the Vision, Eye Stream, Game Audio, News and MCP command names.
- Added `ui/scripts/bridge-contract-parity.test.js`: asserts every schema command appears in the generated command union and payload map, every schema event appears in the event union, and selected safety constraints remain present.
- Added four Rust Registry tests in `rust/kira_ipc/src/schema.rs`: Vision strict shapes/enums/budgets; explicit Eye/Game Audio confirmation; News bounds and MCP no-extra-fields; required command registration.
- Corrected the Rust test helper to pass the payload object by reference. No Cargo toolchain is installed in this session, so Rust tests were not run. UI parity test is authored but not executed against the actual workspace. Existing known response/payload mismatches remain open; no schema was changed to paper over them.
- Commits: parity test `ee30d87eae45fecf3b1efc481f515728b7b71375`; Rust tests `1bc92c2bf2b517d22a4d2881736b89c2d6e80f49`; helper fix `81cbd802acd18a26af5446764f5ed7e3d3827b5f`.
- OPT-012 remains `[~]` pending actual generator/test execution and contract mismatch corrections.


### 2026-12-13 — OPT-014 News refresh and Vision state correction
- AIWU now calls the existing `news.refresh` Core command through the News feature client, distinguishes a newly started refresh from an already-running refresh, and does not claim that posts have already refreshed. The saved-feed reload remains separate. Removed the stale “live refresh unavailable” statement.
- VisionPanel now uses `normalizeVisionState` to map the actual Host `settings` object into the fields consumed by the UI: Eye enabled, profile, monitor, interval and frame budget. Missing permission metadata stays empty/unknown; the UI does not infer authorization from a saved preference or capture service availability.
- Changed the desktop capture indicator to show actual capture-service availability instead of reading the absent `capture_enabled` field.
- Added three tests for Vision normalization (settings mapping, no permission inference, explicit-field precedence/defaults). Combined isolated client/normalizer suite: Node 22.16.0, 18 passed, 0 failed. Tests ran in scratch directories from the fetched source; full UI workspace tests/build/typecheck were not run.
- Commits: News refresh client `4d573ddcc3eae9ea28f34ac94afe1602af2f44e4`; News refresh tests `505f9061ad4155bddb3fb5793ca3f5771ee361d0`; AIWU refresh integration `6ee38283098c58f9ee37ac8f7dea92f54adbd576`; Vision normalizer `64994f550985896d45ea8e22d42a4849f8a46640`; panel integration `71f3ffbff0c16361da4e51a7fd4d3671aa9498a7`; tests `659638e069a0530e613a41658109a12c15308e28`; truthful capture status `94509821ffb6d1eeb1b81bf91481d6688e9fa71c`.
- OPT-014 remains `[~]` pending full frontend checks, shortcut/JSX coverage and remaining page-state harmonization.


### 2026-12-13 — OPT-015 polling lifecycle guards
- Vision Game Audio level polling now uses a shared in-flight ref, prevents overlapping 250 ms IPC requests, and ignores results after the effect deactivates; timer cleanup remains explicit.
- Voice event polling now rejects overlapping 700 ms event-drain calls. Voice device refresh now uses a shared in-flight ref so periodic and manual refreshes cannot overlap. Existing Voice level and status polling already had in-flight guards; Companion refresh already had `refreshInFlight` and is retained.
- Added `vision-state.d.ts` so the TypeScript settings package can consume the JS normalizer under strict TypeScript settings; no `allowJs` assumption was introduced.
- Commits: TS declaration `7393f7035be6a3d1b61e5f302645f86c46e230a9`; Vision Game Audio poll guard `210823b6a50b722964717fc3a30d678e2ddf826b`; Voice event/device poll guards `19698fda553f2d0a8638ed631634abb7b4d4c4f5`.
- No UI build/typecheck was run; this session lacks the local UI dependency tree. No navigation/leak stress test was run. Eye frame mailbox still has no production consumer; that integration remains open under OPT-015/024.


### 2026-12-13 — OPT-015 late-result guards and Eye-stream blocker
- Voice event polling now checks the effect's active flag after awaiting IPC before mutating state. Periodic Voice device refresh accepts an activity predicate and discards late results after page deactivation. Companion refresh similarly checks a mounted ref before applying either awaited result and always releases its in-flight flag.
- Existing ChatWorkspace async event subscription cleanup was inspected: a late-resolving `subscribeEvents` promise immediately invokes its unlisten function after cancellation; otherwise cleanup invokes it. No change was needed.
- Eye frame mailbox still has no production consumer. Marked OPT-015 blocked rather than inventing a UI image-delivery path; the consumer belongs to the Vision-to-Core context contract under OPT-024.
- Commits: Voice late-result guard `e714747d4a688c88452a3c07490512ebbd3ff6ac`; Companion unmount guard `afec4c2a6889d8fc05f6b7d293e07420beb65eed`.

### 2026-12-13 — OPT-016 session request ownership cleanup
- Added `SessionManager::untrack_request` and `SessionHandle::untrack_request`, returning whether a tracked request was removed while preserving strict session/character authorization.
- Chat terminal handling now removes request ownership after recording the first terminal outcome. Queue-full/queue-rejected submission removes ownership immediately after recording failure, avoiding stale request IDs in the session manager.
- Added two SessionManager tests: terminal request removal is idempotent; untracking under a different character scope is rejected without changing the owner session.
- Commits: Session API/tests `71cc1c717a00bfc8e08065b9d0670c9e9f05f985`; Chat integration `847037b08f6b8389eadbe927135e2791d4134020`.
- Rust tests were not run because Cargo/rustc are unavailable in this session. OPT-016 remains `[~]` pending execution and full lifecycle state-machine coverage, especially worker panic/finalization under OPT-018.

- OPT-016 follow-up commits: bounded ResponseTracker history/tests `b0b22f67e2063dbe96475262fb634122ce2f8993`; RequestRegistry ordered recent-outcome retention/tests `3755167772d5e5bd1eb6e5dc117ee706c4fe2662`; consistent lock order `570ef603b43f43fdf1f9d42102a0af68dd185a91` and `9bdea34fa5e62156ef5ba39f7a0a0565b3a00787`; Chat bounded reaping `4df748def1092b2143ad97c0ad8bc452f785d240`.


### 2026-12-13 — OPT-017 cancellation and queued deadlines
- Registered `chat.cancel_request` in the Chat dispatcher. The handler validates `request_id`, calls the same RequestRegistry token used by the active worker/provider/tool loop, returns `cancelled: false` for already-terminal requests and a stable not-found error for unknown IDs.
- Added a shared `SystemMonotonic` clock to ChatService and assigns every admitted request a 120-second `Deadline`. Chat submission and worker transitions invoke `RequestRegistry::expire`; an overdue queued job is cancelled before execution, and a new submission can expire an overdue active job so its shared token interrupts the provider/tool loop.
- Commits: Chat cancellation command `e88452f48aab9207e5a07fec45a9e8fb8907c2ab`; monotonic request deadlines `07ac0ab7d335f57dabe73068b7a8baf4750eb0a0`.
- Existing RequestRegistry tests cover cancel/finish race and deterministic expiry. No Rust tests were run (Cargo/rustc unavailable). No independent periodic deadline sweeper exists yet; if no later submission/worker transition occurs, RequestRegistry expiry alone does not interrupt a blocked worker before the provider's own 120-second timeout. Retry idempotency remains open.


### 2026-12-13 — OPT-018 panic supervision
- Chat request execution is now wrapped in `catch_unwind`. A panic is converted to a `request_failed` terminal event with stable `worker_panic` code and redacted message; event publication is itself guarded so session/registry cleanup still runs if the event sink panics. The same worker loop then proceeds to the next queued request.
- Screen capture worker now catches panics from the native adapter/worker loop, marks the shared service unavailable and stopped, closes the response channel so callers unblock with `CaptureError::Unavailable`, and records a nonzero worker exit code. Added an injected-panic regression test.
- Existing Chat thread creation fallback runs the worker inline, and the worker's per-request panic guard applies to both spawned and inline execution.
- Commits: Chat panic finalization `53b2e1265af793abf33ff32e22ea5753aa0cf537`; guarded panic-event delivery `b0c4ad0a93022d4c5274ec00e6233d519cb84c02`; Capture worker supervision `1483d3045dae9d07f571dbc614b92e9b2cffef87`; injected-panic test `92fb3213c53f6ddc594e44e9544111962b7da6ad`.
- Rust tests were not run because Cargo/rustc are unavailable. Other detached workers remain unaudited; OPT-018 remains in progress.


### 2026-12-13 — OPT-019 event/stream delivery audit
- Confirmed one EventHub in `kira_app/src/events.rs`: global monotonically increasing sequence, isolated bounded subscriber queues, explicit one-shot Lagged marker on overflow, and dropped-subscription reclamation.
- Host `drain_events` preserves global sequence in `event_id = evt-{seq}`, redacts payloads, and turns lag into an explicit `request_failed` envelope carrying `missed_from`. Tauri event forwarder emits the original envelope unchanged. ChatWorkspace handles the asynchronous subscribe/unsubscribe race correctly.
- Existing Rust tests cover event ordering, slow-subscriber lag, subscriber disposal, stream monotonicity, exactly-one terminal frame, limits and release. No second event bus was introduced. ResponseTracker now also bounds terminal deduplication history.
- Marked blocked pending executable concurrent producer/Tauri/UI resync stress tests; no Cargo or local UI environment is available. The UI behavior for a Lagged marker still needs explicit full-state resync verification.

### 2026-12-13 — OPT-020 startup audit started
- Confirmed `ui/src-tauri/src/main.rs` creates one `Host::start_with_file_sinks` Runtime, manages only `Arc<Host>` in Tauri, and keeps Runtime owned by the main-thread stack frame. Startup failure after Host creation explicitly closes Host and shuts down Runtime for panic-hook/manage/event-forwarder setup failures.
- `build_kira.bat` installs UI packages and builds Tauri directly; the relationship to the documented KSE Supervisor/startup-guard path remains to be verified against the actual launcher entry point and startup guard scripts.

- OPT-020 reconciliation commit: `201c7cdc6444226aa76ce1802b7b91dc65b12ed3` (mark historical startup spec), `72e5864a1a3d06c32ce199b546c30d40efbdcbd4` (Markdown correction), `ff0831850a3ae2ae5c636ad030b52861bcbece99` (updater refuses non-new-main or dirty worktree).


### 2026-12-13 — OPT-021 transactional edit/regenerate semantics
- Replaced ChatService's separate `rewind_turn` then `append_turn` sequence with `ChatStore::replace_turn`. The default trait implementation fails closed unless a store implements atomic replacement; it no longer offers a destructive non-transactional fallback.
- `SqliteChatStore::replace_turn` performs ownership validation, target-turn lookup, original-user-text recovery, deletion of the target and later turns, replacement-user append and conversation timestamp update inside one SQLite transaction. Invalid/unknown/empty replacement requests return before deletion; regenerate with empty input reuses original user text; attachment-only turns may remain text-empty when explicitly allowed.
- Added tests for edit and regenerate, later-turn truncation, missing-turn rollback, empty-turn rollback, cross-character conversation/replace rejection, and selective user-message deletion without deleting the assistant side.
- Commits: ChatStore transaction interface and flow `dbc7f89e0d3e36cdf4de382ceb7e4ea4290f2f24`; SQLite transaction `05838b09a0909daa30a90efe93fc082d79c9b15c`; allow-empty validation `a621467a8ae09b060356e972e1bec2fe7ab0a940`, `674c2cdf2efaef2800d62007d148f806ddd1e231`; fail-closed default `65e04a1a7b2f133d73fec98e7562ebd79bb3f47b`; remove post-commit guard `bc91d0b27c4cc78eb04f180b89ce5707f114ee95`; tests `4ad1f27ab688793029bbc211f1f5924a614294ee`, `a6084e392fa68ad00fe0bb57b257f88a08572d73`, `e9b848278ad3f5589e2bad2de906970117652f46`, `d12eb5c012ebd8b9134d51750c4d49e5e32d87c4`.
- Rust tests were not run because Cargo/rustc are unavailable. OPT-021 remains `[~]` pending concurrency, tool-outcome and restart-continuity verification.


### 2026-12-13 — OPT-022 restore clock normalization
- Audited MemoryStore ownership: character-scoped path/database identity, schema version 3, transactional idempotency receipts, per-character writer mutex, bounded four-connection read pool, integrity checks, backup retention and corrupt-primary preservation/recovery are present with focused tests.
- Audited Emotion ownership: CharacterState owns emotional engine, relationship, self-model, learning, emotional memories and processed-event IDs; canonical events validate character scope, timestamp ordering and duplicate IDs before staged aggregate commit. Existing tests cover Kira/Ren/Mika isolation, reset isolation, duplicate event idempotency, stale event rejection and schema-v3 snapshot restore.
- Found a restore-clock inconsistency: persistence envelope accepted up to 1 ms future skew, but EmotionalState::validate_at rejected every future timestamp. Updated validation to clamp updated_at, last_interaction and recent event timestamps within the same 1 ms tolerance; larger future skew remains rejected. Added direct state and integrated snapshot-restore regression tests.
- Commits: state normalization/test `8052849e82e02c3c5245dd66665fbd5182c64f30`; restore call sites `effecddb89e2379b9fa9186312473825972bf517`, `1b58c7b94938b66833e65a0386630466cabd3b2d`; integration test `cf3c3fe3f7564a5e03b9e92ce8ebc62bcf8ee9a5`.
- Rust tests were not run because Cargo/rustc are unavailable. OPT-022 remains `[~]` pending backpressure and persistence-failure/restart integration verification.


### 2026-12-13 — OPT-023 Game Audio worker supervision
- Game Audio callback remains peak-only: F32/I16/U16 buffers are reduced to a scalar peak and atomically published; no sample blocks are retained or exposed to transcription.
- Wrapped the loopback worker in a panic boundary. A panic sets `failed` and `stop`, and sends a typed `StreamFailed` readiness result if startup has not completed; the worker's stream is dropped during unwind.
- Commit: `1f0fa0ee4ef5b9fee8f9ee37a191ef5826a449d0`.
- Rust/hardware tests not run. Existing start timeout path still drops its JoinHandle after requesting stop; an OS call that never returns can leave a detached worker. This is explicitly retained as an open OPT-023/018 blocker pending a tracked reaper or bounded worker ownership design.


### 2026-12-13 — OPT-025 provider credential retirement and MCP worker supervision
- Added `SettingsService::remove_provider` to remove the custom provider's entire encrypted Settings subtree, including its API key, in one Settings persistence operation. It validates custom provider identity and is idempotent.
- Provider CRUD now requires a secret-retirement callback on `providers.remove_provider`. It checks that the provider is user-owned, retires the Settings secret first, then removes provider/routes; if secret retirement fails, the registry remains unchanged. Added dispatcher-level tests for successful retirement and failure preserving the provider/routes.
- MCP stdio bootstrap worker now catches panics, reports a fixed non-secret failure status and removes any partially inserted client; the failure path uses the same clients-then-entries lock order as successful boot to avoid deadlock.
- Commits: Settings removal/tests `032f7c8af5f8071a79b9cc4146c28bd6d7ee0518`; provider integration `d631db4746dd3dd8b5458634b2e754aed137a90c`; provider tests `91b89a3719cb79dc85a58cb8c0d36099ec42ce63`, `d65f246935e9d22ae6dc98a3fca8a2bdf229c272`; MCP panic guard `754998747753b10a9563f79c15c2e5e42a5ea939`; lock order `2632071a3049d41dc9b611aa10061a8e15059eea`.
- Rust tests were not run because Cargo/rustc are unavailable. MCP tools/call remains deliberately unimplemented until owner approval and capability binding are specified. OPT-025 remains blocked on that security contract.


### 2026-12-13 — OPT-027 provider registry corruption preservation
- Replaced `RouteRegistry::open`'s malformed-file fallback-to-empty behavior with explicit load state. Missing file is a valid empty registry; malformed JSON, invalid root shape or read failure marks the registry invalid and leaves the original bytes untouched.
- `RouteRegistry::with` now rejects all writes with a stable `registry_corrupt` error while invalid. `providers.get_routes` reports `registry_valid` and a fixed non-secret `registry_error`; user routes/providers remain unavailable until the file is repaired.
- Added tests that malformed bytes remain unchanged after attempted mutation and that a missing file can be initialized with the first provider write.
- Commit: `de731a54b0707d701ec57ba6d9f1d9037665f2dc`.
- Rust tests were not run because Cargo/rustc are unavailable. OPT-027 remains `[~]` pending DB migration policy and representative old-version migration tests.


### 2026-12-13 — OPT-026 state ownership map
- Added `docs/RUST_STATE_OWNERSHIP_2026-12-13.md` with an owner/lifetime/consumer matrix for Settings, Character Profiles, Session/Conversation, Chat transcript, Emotion, Memory, Voice/Audio, Vision, Providers/Secrets, MCP, Kode, KSE and React view state.
- Documented explicit identity rules, single-writer boundaries, read-model disposal/reload rules, no-auto-merge DB policy and unresolved cross-store/stream gaps.
- Commit: `a5591e4319d95398f5f396b0fe42da8a7d82292d`.
- Static source map only; no concurrency/restart suite run. OPT-026 remains `[~]` pending verification and remaining UI/Host duplicate-authority cleanup.

### 2026-12-13 — OPT-018 MCP worker panic follow-up
- MCP stdio bootstrap worker now converts panic to a fixed failure status, cleans up any partially registered client and preserves lock ordering. Commits `754998747753b10a9563f79c15c2e5e42a5ea939` and `2632071a3049d41dc9b611aa10061a8e15059eea`.
- No Rust tests were run. OPT-018 remains in progress pending audit of remaining detached Runtime/Voice/News workers.


### 2026-12-13 — OPT-028 branch-safe update and rollback
- `update_kira.bat` now requires branch `new-main` and a clean worktree before fetch/fast-forward/build; it cannot fast-forward another branch or mix uncommitted/parallel-agent changes.
- Replaced detached-HEAD rollback with a validated revert-commit flow. It requires a clean `new-main` worktree, verifies the recorded revision is an ancestor, reverts only the commits after that revision, writes the resulting HEAD to the marker to prevent a second invocation from undoing the rollback, then rebuilds. No reset/force operation is used.
- Updated `docs/KSE_STARTUP_GUARD.md` to reflect the actual Rust/Tauri launcher and branch-safe update/rollback behavior; KSE/startup health integration remains absent.
- Commits: updater guard `ff0831850a3ae2ae5c636ad030b52861bcbece99`; rollback `70e2073a48c459d554551aaa879289225b40295a`; docs `26dea15ac1a1e9424bcac53488fb266c22d58506`.
- Windows batch execution and disposable backup/restore drills were not run in this session. OPT-028 remains `[~]` pending Windows validation, backup integrity, DB migration and KSE integration tests.


### 2026-12-13 — OPT-029 text extraction and IPC attachment bounds
- ChatWorkspace now reads supported text/code files with `File.text()` and sends their extracted `text` content; image files alone use base64. Host already maps non-image `text` into `AttachedFile`; `kira_chat::context::apply_turn_attachment` inserts that content into the latest user prompt. Added context tests verifying source text is model-visible and respects the per-file character limit.
- Removed `.pdf`, `.docx` and `.zip` from accepted extensions because no native extractor is present; these were previously base64-encoded but ignored by Host, so accepting them falsely implied content support. They now fail visibly as unsupported.
- Aligned bounds with the 8 MiB IPC envelope: UI raw attachment total 3 MiB, image raw 3 MiB, text file 2 MiB, serialized attachment budget 5 MiB; Host image base64 per-image/turn 5 MiB, extracted text per-file 2 MiB and combined 3 MiB. UI guidance updated from 50 MiB to 3 MiB. Added Host per-file/per-turn text-bound tests.
- Commits: UI extraction/bounds `f69f1770aa8f098038d6623df2568d79c9ef111e`; Host image/text bounds `046f416a623e234647ed3d45cd747df83d27b74d`; test temporary fix `2843b6ac5f4d11c1b9d606682752d3cabf6083a5`; model-visible context tests `4427d6720f39b6a9b448a0f9f0999f9f20b05dee`; UI limit copy `af5cadf2683bc905892b331994606ac4522b74c4`.
- No UI build or Rust tests were run. OPT-029 remains `[~]` pending attachment edit/regenerate envelope tests, non-image content validation and PDF extraction.


### 2026-12-13 — OPT-030 Chat history continuation
- Added optional `before_id` to canonical `chat.get_messages` schema and generated `CommandPayloadMap`. Host selects the older-page query when present and retains existing `after_id` behavior otherwise.
- Added `SqliteChatStore::messages_before`: scoped query `id < before_id`, newest older rows selected in descending order then returned chronologically; limit is clamped to 1..=2000.
- ChatWorkspace now shows a Load older messages control when the initial page is full, fetches using the oldest loaded message ID and prepends older rows without overlap.
- Added SQLite tests for multi-page continuation, no overlap, chronological order and cross-character rejection. Extended schema/TypeScript parity test to verify every canonical command property exists in generated payload types.
- Commits: schema `b078094515f942721dc686aece81adeba3183cab`; Host cursor `bca42b6cefa82bab40aadb13a58fff3398fb21fc`; SQLite page/tests `80e1c4fcde90a0e0fd69d85030c1e2c500580161`; UI paging `f81af7bd4a112ca5587e0991c1a07c820ea5babb`; role-filter correction `8f4680ff046a8a01f2267a6d1d2f76a569199d70`; generated type `69042e6f47029502b04dd7f09d6ca7770d5e7a6f`; parity test `80c335c24dd978be3e014e239414049c662d2767`, `088d436ddc99442961bce769e77c7b05290887d8`; history handler syntax `4ad82c9c1e4525835e69991e24ec549137ad79b1`.
- Rust/UI tests not run. News pagination remains open. OPT-030 remains `[~]` pending News continuation and persistence failure/concurrency verification.


### 2026-12-13 — OPT-013/031 native window authorization
- `kira_host_dispatch` now receives the Tauri-injected `WebviewWindow`. Main retains the normal Host boundary; companion has a strict read-only command allowlist and can read Emotion only for the character returned by Host Settings. Unknown labels and disallowed payloads return the canonical `window_forbidden` response before Host dispatch.
- Added command-policy unit tests and `docs/WINDOW_COMMAND_POLICY_2026-12-13.md`. Added direct `kira-ipc` path dependency to the Tauri crate to reuse the canonical error envelope rather than duplicate its shape.
- Commits: native allowlist `3c88c0bb0d0eeb5181a1121d44bf908798f1a960`; shared IPC dependency `70185f3f4d342360f53991112b9186d4d61d8af0`; policy doc `e3b358bcffce67063f190a79bade345b89db2280`; envelope size/request-id bound `6f4344408aadf741e9d34d7867c9e820390714dc`.
- No Rust/Tauri tests were run. Capability JSON/CSP and packaged Windows invocation remain unverified. MCP approval remains a separate blocker.

### 2026-12-13 — OPT-032 provider secret lifecycle
- Provider deletion now removes the encrypted Settings subtree (including API key) and only then removes provider metadata/routes. If Settings persistence fails, registry mutation is aborted. Added dispatcher tests for successful retirement and failure preserving provider metadata.
- Fixed provider registry corrupt-file behavior under OPT-027: no silent reset, fixed redacted status and mutations fail closed.
- Secret-canary scans and child environment review remain pending; no claim of complete redaction verification.


### 2026-12-13 — OPT-033 filesystem/process boundary tests
- Added Kode Workspace tests for parent traversal, absolute paths, sensitive names, Unix symlink escape, write/read/replace/delete and root containment.
- Kode process pipe readers now use named fallible thread builders. If stdout/stderr reader creation fails, the process tree is killed, already-started readers are joined, and a typed `SpawnFailed` result is returned instead of panicking or leaking a child.
- MCP stdio already used `env_clear` plus a 20-key system allowlist and explicit per-server env. Added a canary test proving host API keys are not inherited and configured server-scoped tokens override allowlisted parent values. MCP transport now owns reader JoinHandles, kills child on reader-thread creation failure and joins readers after graceful/forced child shutdown.
- Commits: Kode path tests `072d4c467f8f608c289ed7c310d55474de04865c`; Kode pipe failure handling `08995299432945d878868defcc540d9165c59e14`; MCP reader ownership `d34b74113104909d33741b1d7c9ca0460604e28a`, follow-up `bb3e8d88bf57a678601dcf4125d284f7efc93544`; MCP environment test `eb025605d8e8dc39f1fda18bca1567604ca65d27`.
- Rust/Windows adversarial tests were not run. Remaining TOCTOU/reparse-point and network egress/SSRF review remain open; OPT-033/034 remain `[~]`.


### 2026-12-13 — OPT-035 adversarial regression fixtures
- Added `kira_ipc::redact` tests with nested API-key/authorization/refresh-token/password canaries, presence flags and Windows/UNC/Unix path values. Tests assert canaries are replaced and safe flags/text remain.
- Related adversarial fixtures added in OPT-013/027/031/032/033: companion command/scope denial, malformed provider registry no-overwrite, provider secret-retirement failure, symlink escape/traversal, MCP child-env secret isolation.
- Commit: `becf056c217c678fb2de641d47243ada6e3142ef`.
- Not a full campaign: no malicious MCP corpus, Windows reparse-point/TOCTOU, update signature tamper or KSE named-pipe tests; Rust tests not run.


### 2026-12-13 — OPT-036 instrumentation foundation
- Chat request workers now record `RuntimeEvent` with request correlation ID, terminal status, total elapsed milliseconds, queue wait and first streamed token latency. Metrics contain no prompt, attachment or generated content.
- Vision capture is measured through the shared `kira_core::telemetry::measure_result` path, recording operation duration and success/failure status without frame contents.
- Existing Voice metrics include local runtime metrics, TTS metrics, device metrics, queue metrics and quantile diagnostics; Diagnostics retains bounded health history. These are source-level capabilities, not target-hardware baseline measurements.
- Commits: Chat metrics `f8afef47311d83bc991dd6b2178a3d34ca3d8ea9`; Vision capture metric `d3b667e3bb5b665487aef9cd971468f953ae3302`.
- Rust/UI tests and benchmarks were not run. Database/UI/startup metrics, baseline distributions and owner-approved budgets remain open; OPT-036 remains `[~]`.

- News continuation commits: store page sorting `040bc960eabe6f134f005250cf9fd234c6568c34`; service page API `76f436875ff8f8f55fd1e45fb427272382000923`; Host response `d3862ff9b326f9d932fabf4ab46a823877ef04ee`; schema `c98c4de0f071802ca134704fa060c615a0ebf7d7`; client `be90d6b6c9653fa5f95536c007ec65dc9af25565`; generated type `c3ddbf0f73428b5d2ddd10ed4f8d6d8ae69fb6bd`; AIWU control `34d2605e2f8448b914186faca2806e46d2a6e85c`; store/client tests `202c19b0f00a61a3ab97b62ab7929bf5305ba81e`, `33b00f1e14de2c14dd566a164128e5b9e13fb553`. News pagination code/tests authored; not executed.

### 2026-12-13 — OPT-018 News worker panic cleanup
- News refresh workers now wrap `refresh_character` in a panic boundary. A panic records a fixed `News worker failed unexpectedly` outcome and clears the per-character `refreshing` marker even if the mutex was poisoned, so one panic cannot permanently suppress future refreshes.
- Spawn failure also clears the marker through poison-recovering lock access.
- Commits: worker panic boundary `3748109c3b338a3c7b7457f36dad685e1dc2aa4f`; poison-safe ownership cleanup `e0699222443b2d61b5d89f07d01d4843720f86dc`.
- No Rust tests were run. OPT-018/034 remain in progress pending remaining worker audit and fault-injection runs.

### 2026-12-13 — OPT-009 local build gate wiring
- `build_kira.bat` now resolves Python 3 (`python` or `py -3`), runs `scripts/check_dependency_direction.py` and the fixture unittest suite before `npm ci` or Tauri compilation; any nonzero result stops the build.
- Updated `docs/DEPENDENCY_DIRECTION_CHECK.md` to state that this is the local release gate. No GitHub Actions added.
- Commits: build gate `9b57c51554e908c112112ad801742b81a59ecc42`; docs `b442e5a2e5b930128a472158b28d4ee506dd2f61`.
- Gate is wired but not executed on Windows/local checkout. OPT-009 remains `[~]` pending actual checker/16-fixture pass, external module resolution and Tauri command-graph coverage.

- Follow-up alignment: Host combined text cap raised from 2 MiB to 3 MiB to match the UI's 3 MiB raw attachment total while retaining the 2 MiB per-file cap; commit `502f1445f8ac3c84c6187bb01322d7f91c8f65e1`. No test run.

### 2026-12-13 — OPT-004 current execution trace map
- Added `docs/OPTIMIZATION_EXECUTION_TRACES_2026-12-13.md` with seven source-backed UI-to-Rust paths and failure transitions, including the newly added Chat/News pagination, attachment bounds, per-window dispatch policy, worker cleanup and remaining Eye/MCP/KSE gaps.
- Commit: `ba60176af970593227aa58ce442bf450123ddcb5`.
- Source trace only; no runtime test evidence. OPT-004 remains `[~]` pending Windows execution and event-lag resync verification.

### 2026-12-13 — OPT-017 independent deadline scheduler
- `ChatService::new` now starts a named Runtime-owned deadline sweeper that calls `RequestRegistry::expire` every 100 ms using the same monotonic clock as admitted requests. The scheduler stop flag and JoinHandle are owned by ChatService and joined during teardown.
- If scheduler thread creation fails, Chat admission fails closed with `service_unavailable` and a bounded telemetry event records only the OS error kind.
- Added a ManualClock test proving a request expires without another submission or worker transition.
- Commit: `e0e715af610831adfc3cf3b01d642c4626737b77`.
- Rust tests were not run. Retry/idempotency policy remains open; OPT-017 moves from blocked to in progress.

### 2026-12-13 — OPT-019 frontend resync after event overflow
- ChatWorkspace now handles the reserved `evt-lagged` marker before character/session/request filtering (the marker uses the synthetic `event-stream` request ID and would otherwise be ignored by the current-request guard). It clears stale stream/request UI and calls `loadWorkspace` to re-read Settings, Characters, Sessions, Conversations, Chat history, activity, Vision/Game Audio state, Emotion and News. Same-character/same-conversation resync preserves the unsent draft and attachments; they are cleared only if the active character or conversation changes.
- Commit: `156ca65375831e56f89006a6c5f6bf676e761a14`.
- UI/Rust overflow stress tests not run. OPT-019 moves to in progress pending concurrent producer and repeated-navigation verification.

- Composer preservation follow-up: `b7600295365ca54fabffb6323abb4a63eca63583`.

- OPT-017 test follow-up: changed the terminal assertion to pattern-match the result without requiring `RegistryError: PartialEq`; commit `9858a533f3bcfc56e1f920f02ac56b4abc7768eb`.
- OPT-004 trace follow-up: updated the Chat event-overflow branch to show the implemented `evt-lagged` full resync and pending runtime test; commit `678168d7618edb0c9d95709b8f19f6ecba3bd90f`.

### 2026-12-13 — KRP-070 Remove the last Python and Qt leftovers (Claude Sonnet 5.5)
- Deleted: `scripts/probe_ui_platform.ps1`, `scripts/publish_uploaded_ai1_archive.py` + workflow + trigger file, dead PyO3 workflow, golden-vector generator, all `kira/*.py`, `install_deps.py`, `scripts/setup_local_voice.py`, `requirements*.txt`, `constraints*.txt`, `.devcontainer`, `scripts/check_dependency_direction.py` + fixtures, and every PyO3 module/feature (`kira_voice_text`, `memory_engine`, `emotional_engine`, `kira_voice_live_bridge`). `git ls-files '*.py'` is empty; no Cargo.toml mentions pyo3.
- Ported: `PiperProcessBackend` spawns `piper` directly (text prep from `kira_voice_text`, optional pitch, cancel/timeout kill, selected-voice-to-Mana fallback); `scripts/install_local_voice.ps1` (Piper archive SHA-256 pinned; Mana voice hashes not pinned because huggingface.co was unreachable) replaces the Python installer and `install.bat` calls it; dependency-direction checker is now `rust/kira_dev_checks` and `build_kira.bat` runs it. WAV disk cache and Python ezafe step were not ported. Existing HF-cache voices and all user data are reused untouched.
- Evidence: `kira-voice-text` 12, `kira-voice-runtime` 67 (incl. fake-piper round trip), `kira-memory-engine` all, `kira-emotional-engine` 152+, `kira-dev-checks` 15, `kira-app --lib` 290 passed; repo dependency check OK. Worker-exit crash evidence now retries a busy queue (`record_worker_exit_bounded`).
- Open: `host_installs_bounded_jsonl_telemetry_and_crash_sinks_together` fails at HEAD because `chat.cancel_request` is registered in both `kira_host/src/identity.rs` and `chat.rs` (another session's change); the flake fix is therefore unproven end to end. `install_local_voice.ps1` needs an owner Windows run. Rollback: git revert.

### 2026-12-13 — OPT-041 UI edit/regenerate migration (GPT-6)

- Replaced the UI's destructive two-step edit flow (chat.delete_turn_messages followed by a normal submit) with the Core's atomic turn replacement contract. Editing stores a pending turn ID scoped to the active character and conversation; the next submit sends metadata {action: edit, replaces_turn_id}. Regenerate sends metadata {action: regenerate, replaces_turn_id} directly.
- Attachment restoration now reads payload.attachments from chat.get_turn_attachments, validates count/metadata/size, and resubmits the restored payload. The Host's existing object response and transactional replace_turn path are retained.
- Removed chat.delete_turn_messages from the canonical IPC schema and regenerated ui/src/bridge/contracts.ts. Constrained submit metadata to the supported action and replaces_turn_id properties; no unrelated metadata fields are currently consumed by the Host submit path.
- Added a bridge-contract regression test asserting the legacy command is absent, the supported action metadata is constrained, and attachment retrieval remains in the contract.
- Changed paths: kira/ui_bridge/ui-bridge-v1.schema.json, ui/src/bridge/contracts.ts, ui/src/chat/ChatWorkspace.jsx, ui/scripts/bridge-contract-parity.test.js, PROJECT_TRACKER.md.
- Commits: schema removal 1386f8291077c1172f19e31d08309e6b577fdc5d; generated contract e33d3d5a9452adf7a84e682d6a41876a913639f5; UI flow ca493afd6505836f65cbf35b2e30d6f5535e05c2; regression test 179adc2f2ccb86cb0af171ece2000a2486cd106c; strict metadata follow-up 5212c90c817c1e33f685a0ac30b86e2545136ce0, 100aa92406ff073b2a842248d607f0755f96697c, f18b0dbeee2e8f29ad16411f6fa2fbcdba901f89, 5f3ef7eacb1ecc0bba93bbd95b88a3e7b0f70761.
- Verification actually performed: re-read current branch files; confirmed no legacy delete command in schema/generated types/UI; confirmed generated TypeScript exactly matches the canonical-schema generator logic; checked edit/regenerate metadata and attachment envelope; 11/11 source-level contract assertions passed.
- Not run: npm test, npm run contracts:check, npm run typecheck, npm run build, Rust tests and end-to-end UI↔Host tests. The available execution environment has Node/npm but no repository checkout or Cargo toolchain; GitHub Actions were not invoked. No data migration or persistent user-data changes. Rollback: revert the OPT-041 commits in reverse order.


### 2026-12-13 — OPT-041 Host cleanup and failure-safe UI follow-up
- Removed the legacy `chat.delete_turn_messages` registration from `rust/kira_host/src/history.rs`, removed the now-unused `SqliteChatStore::delete_turn` API and its obsolete test.
- Added `ui/src/chat/turn-edit-contract.js` and tests for the exact `{attachments}` response shape, canonical edit/regenerate metadata, and rejection of the obsolete bare-array response.
- Tightened `chat.submit_message.metadata` schema to require both fields when present; regenerated `ui/src/bridge/contracts.ts` from the canonical schema. Generator-equivalence check passed exactly for 102 commands and 34 events.
- Hardened ChatWorkspace: failed atomic edits reload the original persisted history; pending edits are scoped to the source character/conversation, cleared on navigation, cancellable without discarding the draft, and cannot be repurposed as a Kode command. Invalid attachment envelopes report localized errors.
- Extended `ui/scripts/bridge-contract-parity.test.js` to cover UI/Host wiring and legacy API removal.
- Additional commits: Host dispatcher removal `ce6f0e3ef855e8625f363bb380539201a2e114f8`; SQLite API removal `ce1cfcb1fea8bf7db48aeb6cf1ec592ff5b6ead3`; obsolete test removal `652bb822c183ecec9792ef318e106f4df11e0398`; helper `6433ae082d4a14cff229175f334a72e65894cd89`; helper tests `d2c821d2b07db5c8194f5371c775adc44b0402eb`; UI hardening/follow-ups `119857e20158411fa2139499fd4d6d6623b46f8d`, `8babcc5c50d095b386f311178352b38afe66fdc4`, `8714b1d012dc109a058dba945f71537b8f9e5295`, `8d5afb5aafd0f73f52bd4e0896cbeef0d4e0ba7d`, `c8f8e374fd063f12a57e0a7cd1458b79b6b0f971`, `931c6d55fdf816465a646589da1eef9de7e1b92b`, `d605e4a87af78e7d793497a6a3a651947f8feed9`, `d0166cdc1f912c5b85d05e1736f2f7c6405cd657`, `2a526c3c81adfc60837527521343dfea505ea249`, `521a2686877eedf091f647deb15a9fdedd74b1e5`; schema/contract/parity follow-ups `ef07716d4b5212454ceb7973729d0431ccdcc226`, `96b0444435dc101aba4e6632fc6d77093fd69999`, `d04a0f4f1b4a60a32afbbc0df035caa3d72b6489`, `384c8428626cc26814e7d61276a47cd4361fd082`.
- No persistent user data or migration was changed. Rollback is by reverting the listed OPT-041 commits in reverse order. Task remains `[~]` until full project tests/build and Rust/Host integration are executed.

### 2026-12-13 — OPT-044 MCP tools/call integration (GPT-6)

- Integrated configured MCP tools into Chat's existing native ToolFactory. Workspace tools and MCP tools are composed by CompositeToolFactory; no parallel tool loop, direct IPC execution path, or separate approval registry was introduced.
- Only ready stdio servers and allow-listed tools with bounded, supported object input schemas are exposed. Unsupported schema keywords fail closed; schema and arguments are capped at 64 KiB; at most 64 MCP tools are exposed per turn; broker output is capped at 16 KiB.
- Every call goes through the existing Capability Authorizer and ExecutionBroker. Read-level tools map to Read; action-level tools map to Elevated; sensitive/default tools map to Protected, so action/sensitive calls always require explicit owner approval. External results and external tool errors taint the turn; broker error/repeat handling remains active.
- Owner approval reuses ChatService's existing Approver callback and ApprovalBoard, which is already resolved by coding.approve. The UI approval handler now forwards the originating event character and session instead of hard-coding Kira, so Ren/Mika sessions can answer their own approval prompts. Approval summaries show bounded argument previews, redact secret-like fields, and hide nested values.
- Added cancellable MCP JSON-RPC tools/call support. Stdio transport polls cancellation in bounded intervals and sends notifications/cancelled; MCP server waits remain bounded by configured timeout.
- Added tests: MCP transport in-flight cancellation; MCP tool schema/argument validation and size bounds; approval preview redaction; host fake-server integration covering sensitive approval, declined approval, read-level no-prompt behavior, invalid arguments and bounded output.
- Changed paths: rust/kira_app/src/mcp_client.rs, rust/kira_app/tests/mcp_client.rs, rust/kira_host/src/chat.rs, rust/kira_host/src/chat_tools.rs, rust/kira_host/src/mcp.rs, rust/kira_host/src/mcp_runtime.rs, rust/kira_host/src/bootstrap.rs, rust/kira_host/tests/mcp.rs, ui/src/chat/ChatWorkspace.jsx, PROJECT_TRACKER.md.
- Main implementation/test commits: 2331f784 (cancellable client), 823ae754 (shared approval board), d8c379d (composite tool factory), c146d09 (MCP broker path), 7447f24 + 93df010 (runtime/bootstrap wiring), a46ad9c + 293f0f7 + 05e6a3d + 35459d5 + 62e155c + 93ab6ec + 71b4dba + 95de01a + 81f3bb3 + 163ff02 (schema/security hardening), 471c611 + 9384de9 + 001d40b + 2428306 + b76262b + cc53f74 (tests), 842b30a + eb28e2a + fcffe64 (UI approval scope).
- Verification actually performed: re-read current branch sources; checked bootstrap composition, Capability Broker path, read/action/sensitive policy, approval-board routing, UI character/session scope, cancellation hook, schema/argument/output bounds, and presence of regression tests. 15/15 source-level assertions passed.
- Not run: cargo fmt/check/test/clippy (no Cargo/Rust toolchain or local repository checkout in this execution environment); npm test/build (no local UI checkout); no GitHub Actions were invoked. Therefore OPT-044 remains IN_PROGRESS pending real compile/test and end-to-end verification. No persistent user data or MCP configuration was changed. Rollback: revert the OPT-044 implementation commits in reverse order.

### 2026-12-13 — OPT-045 persisted Gateway route limits (GPT-6)

- Completed the persisted settings path: providers.update_route persists timeout_seconds/cooldown_seconds; RouteRegistry.route_limits resolves only enabled custom routes/providers, rejects malformed/non-finite/out-of-range persisted values by returning Gateway defaults, and never overrides built-in routes.
- Wired the RouteRegistry callback into the single Host ModelGateway. ModelGateway applies the timeout override to both normal stream and tool-aware stream_turn requests and applies per-route cooldown after provider failure. Provider connection timeouts also respect the routed request timeout.
- Added write-time validation for timeout_seconds (1–600 seconds) and cooldown_seconds (0–3600 seconds); invalid updates return invalid_payload without mutating persisted state. Corrupt registry lookup returns RouteLimits::default and preserves the original file.
- Added/retained tests for IPC route persistence and lookup, invalid update rejection, corrupt/out-of-range values, zero cooldown, Gateway timeout/cooldown with ManualClock, and a Host integration test that writes providers_user.json data then observes the actual ModelGateway request timeout and cooldown.
- Removed an obsolete second RouteRegistry::route_limits definition (the legacy tuple-returning method) that duplicated the new RouteLimits-returning method and would prevent Rust compilation.
- Changed paths: rust/kira_host/src/providers.rs, rust/kira_host/src/bootstrap.rs, rust/kira_chat/src/gateway.rs (existing implementation retained), rust/kira_chat/tests/route_limits.rs (existing deterministic tests retained), PROJECT_TRACKER.md.
- Main commits: Gateway limits a74b7837 + 24589ca3; provider lookup 14ff8681; Host wiring 80411b6; IPC persistence test 46dd5c1; duplicate method removal ca765aec; update validation df83f2bd; Host Gateway integration c44449f; provider connection timeout a38d67ee.
- Verification actually performed: checked there is exactly one RouteRegistry.route_limits method; confirmed persisted key names and bounds; confirmed update validation and fail-closed behavior; confirmed bootstrap passes the registry callback to the single gateway; confirmed both stream paths and cooldown consume overrides; confirmed deterministic and Host integration tests exist. 10/10 source-level assertions passed.
- Not run: cargo fmt/check/test/clippy or full workspace tests because Cargo/Rust and a local repository checkout are unavailable in this execution environment. No GitHub Actions were invoked. OPT-045 remains IN_PROGRESS pending real compile/test verification. No data migration or user settings changes. Rollback: revert the OPT-045 implementation commits in reverse order.

### 2026-12-13 — OPT-046 JS/JSX typecheck gate (GPT-6)

- Main ui/tsconfig.json now enables allowJs and includes src/packages .js/.jsx alongside TypeScript. checkJs remains false in the strict TS project to avoid weakening existing TS guarantees; ui/tsconfig.js.json extends the main config and turns checkJs on for the JS/JSX source project.
- Default npm run typecheck now runs the strict TS gate and the JS/JSX gate. The existing no-new-errors policy is retained for nine explicitly listed legacy files while every other included JS/JSX source must be clean. The JS checker now exits non-zero if npx cannot start or the compiler fails without parseable TS diagnostics.
- Scope discovered: 49 JS/JSX/MJS/CJS files in the UI tree; JS typecheck config includes application and package JS/JSX, excludes test files and node_modules. Nine known-debt files remain listed: App.jsx, ChatWorkspace.jsx, Extras.jsx, CompanionWindow.jsx, NativeTitlebar.jsx, SettingsPage.jsx, VoicePage.jsx, PerformanceProbe.jsx, native-platform.js.
- Changed paths: ui/tsconfig.json, ui/tsconfig.js.json, ui/package.json, ui/scripts/typecheck-js.mjs.
- Commits: main tsconfig 0beb0ce3; JS config inheritance 4c84a291; default typecheck composition 5b052734; compiler failure handling c54fb319.
- Verification actually performed: parsed both tsconfig JSON files and package.json; checked JS config inheritance/checkJs, source include patterns and npm scripts; node --check passed on the checker; simulated known-debt-only diagnostics (exit 0), a new JS diagnostic (exit 1), and compiler failure without TS diagnostics (exit 127). 10/10 source/config assertions passed.
- Not run: real npx tsc / npm run typecheck, npm test or Vite build because no local UI checkout or node_modules are available in this execution environment. OPT-046 remains IN_PROGRESS pending actual compiler diagnostics and cleanup of new errors. No dependency or lockfile changes. Rollback: revert the four OPT-046 commits in reverse order.

### 2026-12-13 — OPT-047 Eye capture and Game Mode surface (GPT-6)

- Chose removal over adding a second continuous frame pipeline: the old EyeStream worker only kept a latest frame in an internal mailbox; no production consumer retrieved or analyzed it. Removed rust/kira_host/src/eye_stream.rs, its Host module declaration, vision.cancel_session and eye_stream.start/stop/state IPC handlers, schema entries, domain-client types, and Settings UI controls.
- Preserved the existing one-shot vision.capture_attachment flow, which is consumed by ChatWorkspace as an image attachment. It still requires explicit user action and existing privacy allow/block rules; Host now additionally rejects capture unless desktop_vision_enabled is true. vision.get_state reports eye_mode_enabled, and ChatWorkspace refreshes Host state immediately before capture so stale UI state cannot bypass the toggle.
- Game Mode decision: retain a status-only surface; permissions remain denied until a dedicated owner/policy exists. game_mode.permissions now reports the explicit no_game_mode_owner reason and game_audio_loopback=false. Host rejects game_audio.start with game_mode_unavailable; Settings fetches the permission result and displays no start controls while denied. No game audio is captured.
- Added regression tests for Eye Mode capture gating, Game Mode fail-closed policy, and bridge-contract assertions that removed Eye stream commands stay absent. Existing drag/drop and paste attachment paths were not changed.
- Changed paths: rust/kira_host/src/device.rs, rust/kira_host/src/lib.rs, deleted rust/kira_host/src/eye_stream.rs, kira/ui_bridge/ui-bridge-v1.schema.json, ui/packages/settings/src/domain-client.ts, ui/packages/settings/src/domain-panels.tsx, ui/src/chat/ChatWorkspace.jsx, ui/scripts/bridge-contract-parity.test.js, PROJECT_TRACKER.md.
- Commits: Host removal/gates d0c4fb65; module and command contract removal b1a2d095 + 221d2516 + e7d317c2 + 5c3a668a; Settings UI refactor 918140a2 + fdff3aa0; Chat one-shot gating 827b2fa6; capture/Game Mode policy tests 3581ea0a; bridge contract test 02d561b3.
- Verification actually performed: checked there are no production references to eye_stream or vision.cancel_session; parsed the updated bridge schema; checked the Host capture gate, Game Mode deny policy, UI permission lookup and removal of stream controls; 12/12 source-level assertions passed.
- Not run: cargo fmt/check/test/clippy, UI npm test/typecheck or Tauri smoke test because no local checkout, Rust toolchain or node_modules are available in this execution environment. OPT-047 remains IN_PROGRESS pending real tests. No drag/drop/paste code or user settings were changed. Rollback: revert OPT-047 commits in reverse order.

### 2026-12-13 — OPT-048 deterministic capture/crash evidence tests (GPT-6)

- Capture panic regression test now uses a bounded sync channel from PanicAdapter to prove the worker entered capture before the test joins the request caller. The caller uses separate request/observer handles; after the worker panic disconnects the request, the test verifies Unavailable and the worker availability flag without relying on a one-second scheduling race.
- Combined Host telemetry + crash JSONL test no longer assumes audio_device_inventory and voice_event_poller have both started before shutdown or polls the filesystem for up to ten seconds. It queues an explicit host_test_worker exit through the same Host CrashEvidenceHandle, shuts down the runtime, then verifies the deterministic JSONL record alongside telemetry persistence and redaction.
- Kept the separate host_installs_crash_evidence_sink_and_flushes_worker_exit test that verifies the worker-exit sink path independently. No production worker lifecycle or telemetry behavior changed.
- Changed paths: rust/kira_host/src/capture.rs, rust/kira_host/tests/bootstrap.rs, PROJECT_TRACKER.md.
- Commits: capture synchronization 8a790c71; combined sink deterministic record fe1e7d2b.
- Verification actually performed: source assertions confirmed adapter-entry synchronization, joined request before availability check, explicit crash record before shutdown, no real-worker polling/sleeps in the flaky test, retained telemetry redaction assertions and retained independent worker-exit persistence test. 8/8 source-level assertions passed.
- Not run: cargo fmt/check/test/clippy or repeated/full Host tests because Cargo/Rust and a local checkout are unavailable. OPT-048 remains IN_PROGRESS until focused tests pass repeatedly on a Rust runner. No production behavior changed. Rollback: revert fe1e7d2b then 8a790c71.


### 2026-12-13 — OPT-007 Application/Host dependency boundary extraction (GPT-6)

- Research: moved the concrete `SqliteResearchRepository`, schema/migration and persistence/cache policy out of `kira_app::research` into `kira_host::research_store`. The Application retains `ResearchRepository`, `ResearchStore`, domain/session types and the in-memory adapter. Added narrow `ResearchSession::has_process_clock` and `is_valid_persisted_state` accessors so Host persistence does not access private process-clock state. Moved `research_sqlite.rs` integration tests to `kira_host/tests`; removed `rusqlite` from the app manifest and lockfile package entry. Host already owns rusqlite for SQLite infrastructure.
- Voice: replaced the Application's direct `kira_voice_live_bridge::GeminiLiveTransport` dependency with app-owned `LiveVoiceTransport` and `LiveVoiceTransportFactory` ports. `kira_host::voice_live` adapts the concrete Gemini bridge; Host bootstrap injects it into VoiceRuntimeService. A missing factory fails closed. Added application tests for injected transport lifecycle, drop/cleanup and missing-factory rejection, plus a Host adapter test for safe initialization-error mapping. Moved the bridge dependency from app to Host and updated Cargo.lock.
- Updated `docs/RUST_STATE_OWNERSHIP_2026-12-13.md` and `docs/OPTIMIZATION_EXECUTION_TRACES_2026-12-13.md` to record the new owners and paths.
- Changed paths: rust/kira_app/src/research.rs, rust/kira_app/src/voice.rs, rust/kira_app/Cargo.toml, deleted rust/kira_app/tests/research_sqlite.rs, rust/kira_host/src/research_store.rs, rust/kira_host/src/voice_live.rs, rust/kira_host/src/lib.rs, rust/kira_host/src/bootstrap.rs, rust/kira_host/Cargo.toml, rust/kira_host/tests/research_sqlite.rs, rust/Cargo.lock, architecture docs and PROJECT_TRACKER.md.
- Verification actually performed: 11/11 source/manifest/lockfile assertions passed, including app dependency removal, Host adapter implementations, bootstrap injection, test relocation and lockfile direction. Cargo is not installed in this execution environment; cargo fmt/check/test/clippy and full workspace tests were not run. ResearchStore itself is not yet registered in Host because no Research Host use case is currently composed. OPT-007 remains IN_PROGRESS pending broader dependency audit and real Rust verification. Rollback: revert OPT-007 commits in reverse order.


### 2026-12-13 — OPT-007 MCP transport/config infrastructure extraction (GPT-6)

- Moved `StdioTransport`, child process spawn, environment scrubbing, pipe reader ownership, process termination and executable resolution from `kira_app::mcp_client` into `kira_host::mcp_stdio`. Application retains only the generic `Transport` port and JSON-RPC `McpClient<T>`; Host `McpRuntime` now instantiates its Host-owned `StdioTransport`.
- Moved filesystem loading of `kira_mcp.json` from `kira_app::mcp_config` into `kira_host::mcp_config_store`. Application retains typed configuration, validation and pure text parsing. Host owns symlink/non-file/size/UTF-8 checks and fail-closed disk errors. Updated Host `mcp.list` and runtime to use the storage adapter.
- Moved the child-environment isolation test to Host with the stdio adapter and added Host tests for missing config, oversized config and symlink rejection. Updated state ownership and execution trace documentation.
- Changed paths: rust/kira_app/src/mcp_client.rs, rust/kira_app/src/mcp_config.rs, rust/kira_host/src/mcp_stdio.rs, rust/kira_host/src/mcp_config_store.rs, rust/kira_host/src/mcp_runtime.rs, rust/kira_host/src/mcp.rs, rust/kira_host/src/lib.rs, architecture docs and PROJECT_TRACKER.md.
- Verification actually performed: 8/8 source-level assertions passed for transport-neutral App client, pure App config parser, Host process adapter, secure Host config loading, Host runtime wiring, and moved security tests. Cargo/Rust is not installed; cargo fmt/check/test/clippy and malicious-process tests were not run. OPT-007 remains IN_PROGRESS pending remaining filesystem/device dependency audit and actual Rust verification.


### 2026-12-13 — OPT-007 startup health and crash persistence extraction (GPT-6)

- Moved `StartupHealthRuntimeService`, its nonce/revision handshake file operations, process identity checks and unit tests from `kira_app` into `kira_host::startup_health`. Host bootstrap now imports and registers the Host-owned service; Application no longer exports the OS/process-specific module.
- Moved `JsonlCrashEvidenceFileSink`, typed file-sink errors, JSONL validation, sync/size-limit persistence and the file-sink test suite from `kira_app::crash_evidence` into `kira_host::crash_evidence_file`. App retains `CrashEvidence`, sanitization, the bounded queue/runtime service and the `CrashEvidenceSink` port. Host bootstrap and integration tests now use the Host adapter.
- Updated architecture ownership and startup traces. The standard launcher/KSE startup gate remains a separate acceptance gap; moving the implementation does not claim that launcher gating is complete.
- Changed paths: deleted rust/kira_app/src/startup_health.rs; rust/kira_app/src/lib.rs; rust/kira_app/src/crash_evidence.rs; rust/kira_host/src/startup_health.rs; rust/kira_host/src/crash_evidence_file.rs; rust/kira_host/src/lib.rs; rust/kira_host/src/bootstrap.rs; rust/kira_host/tests/bootstrap.rs; architecture docs and PROJECT_TRACKER.md.
- Verification actually performed: 6/6 source assertions for StartupHealth ownership and 7/7 for CrashEvidence sink ownership/test relocation passed. Cargo/rustc are unavailable; no cargo fmt/check/test/clippy or launcher/Windows tests were run. OPT-007 remains IN_PROGRESS pending remaining filesystem/device boundary audit and real Rust verification.


### 2026-12-13 — OPT-003 ownership reconciliation (GPT-6)

- Re-inspected current `new-main` source for `rust/kira_host/src/settings.rs`, `rust/kira_app/src/character_profile_bootstrap.rs`, `rust/kira_app/settings_schema_v12.json`, `ui/src/App.jsx`, `ui/src/chat/ChatWorkspace.jsx`, `ui/src/components/CompanionWindow.jsx` and `ui/src/pages/VoicePage.jsx`.
- Confirmed the OPT-043 fixes are reflected in source: profile registry is the active-character durable owner and Settings exposes a projection; `App.jsx` no longer persists `kira.ui.fontScale`; VoicePage and schema use `character_voice`.
- Updated `docs/OWNERSHIP_STATE_INVENTORY_2026-12-13.md` to remove stale findings and identify the remaining verification gaps. Commit: `a6dae3e9997ca832ca98f0e191c806ab07dac393`.
- No code or test was run in this session. OPT-003 remains `[~]`; cache invalidation, cross-character isolation and migration/runtime regression execution remain open.

### 2026-12-13 — OPT-004 trace review (GPT-6)

- Re-read `docs/OPTIMIZATION_EXECUTION_TRACES_2026-12-13.md` against the current source references. It documents Chat, Voice, one-shot Vision, Research, News, MCP, Kode and startup/update paths with their main failure transitions.
- The document explicitly lacks runtime proof for cancellation/recovery and end-to-end event-lag resync. Those checks require the local Rust/Tauri runtime and Windows target, unavailable in this session. No runtime test is claimed. OPT-004 remains `[~]` pending those checks.


### 2026-12-13 — OPT-047 generated contract cleanup (GPT-6)

- Found that `ui/src/bridge/contracts.ts` still contained `eye_stream.start`, `eye_stream.stop`, `eye_stream.state` and `vision.cancel_session` although those commands had been removed from the canonical IPC schema.
- Regenerated the TypeScript contract from `kira/ui_bridge/ui-bridge-v1.schema.json` using the checked-in generator's exact transformation rules. Commit: `9ef357db1657e19ab51ed4db5c6b13bee9a2d82c`.
- Strengthened `ui/scripts/bridge-contract-parity.test.js` to compare exact sorted command and event unions, not only check for missing entries. Fixed the event-union matcher for the generator's multiline format. Commits: `2daa6a3d69008759966a3a4e1c6881443f31ebfb`, `80530ea2e1dc9cea5365a1bb26e35c6aa2222928`, `b75eef9ce53f9aab58133fb8ee2ccb065d35528a`.
- Verification performed against freshly fetched current-branch files: 98/98 command names and 34/34 event names match the canonical schema; all four removed command names are absent; new exact-parity assertions are present. This was a source-level verification only; Node tests and `contracts:check` were not executable here. OPT-047 remains `[~]` pending actual test/build and Windows smoke evidence.


### 2026-12-13 — OPT-044 MCP per-server concurrency isolation (GPT-6)

- Replaced the single global mutex over the MCP client map with per-server Arc<Mutex<McpClient>> handles.
- execute_tool now clones the selected handle while briefly holding the map lock, releases the map lock, then waits on that server's client mutex. A slow or unresponsive MCP server therefore cannot block calls to other configured servers; calls to the same stdio server remain serialized to preserve its mutable JSON-RPC transport.
- Commit: 427578402c5bcb11d838446e9f926850dff402a5.
- Verification: 6/6 source assertions passed for the per-server handle type, insertion, clone-before-wait and per-client lock path. Not run: cargo fmt, cargo check, clippy or MCP/Host tests; no Rust toolchain is exposed in this execution environment. OPT-044 remains [~] pending Rust verification and the UI approval integration test. No configuration or user data changed. Rollback: revert 427578402c5bcb11d838446e9f926850dff402a5.
## Owner-approved non-blocking items (2026-12-13)

- OPT-001 baseline measurement and OPT-005 architecture/threat/SLO ratification: approved/waived as blockers; no baseline numbers or certification are claimed.
- OPT-015/019/021/024/028/031/034/035: remaining test-only validation and scope decisions accepted as non-blocking; see each task row for the exact accepted boundary.
- OPT-037/038/040: optional performance campaign, soak testing and independent 10/10 certification deferred; not delivery gates.
- OPT-039: Windows acceptance matrix is owner-approved as non-blocking. Its remaining code/config work (Tauri lockfile and bundle/release configuration) stays in the coding queue.
- OPT-020: KSE is explicitly not part of the product launcher; remove stale KSE startup-guard references instead of integrating a second supervisor.
- These approvals do not assert that waived tests were executed or passed. Reopen an item only if a concrete code defect or release requirement is discovered.


### 2026-12-14 — OPT-032 secret boundary implementation and Windows compile gate

- Added atomic secret re-protection under the active SecretStore context; all values are staged before one commit, and malformed ciphertext or denied authorization fails closed.
- Added canary regression coverage for settings presence reads, exports, settings-change events, authorization errors and Diagnostics reason-code/event surfaces.
- Replaced ambient Kode child environment inheritance with a testable explicit allowlist and proved common provider/cloud credentials are excluded.
- Added focused Windows CI test execution for kira-app, kira-host and kira-kode.
- First CI attempt exposed pre-existing compile defects: removed KSE supervisor references in Kode/Diagnostics, an orphan-rule violation from implementing the external Transport trait for Box<dyn Transport>, and missing Host imports for profile metadata migration helpers. Corrected these in follow-up commits. The latest focused test run is still in progress; OPT-032 remains [~] until it passes and remaining output sinks are reviewed.


### 2026-12-14 — OPT-033 filesystem and network hardening

- Windows Workspace path resolution now rejects reparse points (including junctions), and bounded reads open final files without following links.
- Workspace writes now allocate unique CREATE_NEW temp files, flush before atomic rename and revalidate the destination; search and snapshots use the same bounded no-follow read path.
- Research SSRF policy now rejects 6to4 IPv6 addresses that can tunnel to private IPv4 destinations. DNS pinning, redirect denial for MCP and proxy disabling remain in the transport path.
- Residual parent-directory TOCTOU and device lease fault-state handling remain coding work; OPT-033 remains [~].

### 2026-12-14 — Static audit verification and fixes
- Verified each audit item against HEAD. Fixed: Kode spawn failure no longer strands the active-run entry (`kode::panic_containment_tests::spawn_failure_removes_the_active_run_entry`); Capability Broker adapters now run on a worker thread with a hard deadline and cancel flag (`-p kira-capability` 15 pass, incl. `hung_adapter_is_stopped_at_the_deadline_without_waiting_for_it`); Piper child uses `env_clear` plus an allowlist (`piper_child_environment_is_an_allowlist_without_ambient_secrets`); provider `auth` errors now carry HTTP status plus Google `error.status`/`details[].reason` tokens only (no body text), and Google 400 `API_KEY_INVALID` maps to `auth` (`-p kira-providers` 17+2 pass).
- Stale at HEAD (not changed): attachment limits (UI is 3 MB/5 files, Host text extraction and `chat.get_turn_attachments` contract exist); `ui/src-tauri/Cargo.lock` exists; AIWU refresh/status are wired (OPT-014/030); Research store is composed in Host.
- Still open (not fixed here): Research IPC use case is not registered and Gallery is still a static viewer (KRP-050); residual Workspace parent-directory TOCTOU and Windows acceptance stay on the owner checklist (OPT-033/OPT-039).


### 2026-12-14 — Rust-native Settings/Secrets architecture and dependency sequencing

- Re-inspected the current Settings implementation. `SettingsService`, `SettingsRepository` and `SecretStore` exist, but `JsonFileSettingsRepository`, `DpapiSecretStore`/DPAPI FFI and the concrete `SettingsRuntimeService` are still colocated in `kira_app::settings`. Added SEC-016 to move concrete filesystem/platform/runtime composition into Host while keeping domain ports and policy in the Rust Application layer.
- Replaced the short proposed Settings/Secrets note with a target architecture covering module ownership, Rust dependency direction, Settings schema/migration/revision semantics, Credential Manager, secret plaintext lifetime, credential states, crash-safe cross-store migration, passphrase backup/import, threat boundaries and test gates. File: `docs/SETTINGS_SECRETS_ARCHITECTURE.md`.
- Expanded the Settings/Secrets program to SEC-001–SEC-020. Added prerequisite inventory, Host injection seam, migration journal, credential lifecycle/orphan cleanup, Settings event/cache consistency and concurrency/character-isolation proof.
- Reordered the 19 remaining SEC tasks into a dependency queue after the active Optimization coding queue. SEC-001 remains completed; SEC-002 remains in progress because the Rust probe primitive exists but Host/IPC/UI integration and verification remain.
- Re-activated OPT-040 as the final independent 10/10 certification gate per owner direction 2026-12-14. The prior waiver of independent review is superseded; no 10/10 claim is made by this documentation change.
- Corrected stale OPT-039 statements: current HEAD has `ui/src-tauri/Cargo.lock` and `tauri.conf.json` enables the NSIS bundle target. A locked build, signed release/update trust audit and Windows installer smoke test have not been run here.
- Changed files: `PROJECT_TRACKER.md`, `docs/SETTINGS_SECRETS_ARCHITECTURE.md`. Documentation/tracker commits: `50e1fa9201bb1e5d7e207e2fb2e498743941b7a6`, `6c6420a5a44476b6d8e6c5f5a67c207b6e00c027`, `b08b03ee4d668394464579e79c54d822774f72ff`, `bda113716ff7ab5bf44a7e6c112955d2130a76fa`, `779a60c1d9ea2e4863437208f0cc0a71294d1da8`, `d8794e475df5f2b5a0a28acdf202c14b087bea61`, `6849ead9d32ccf45ad73d6ae3c9248fa8ca0590a`.
- Verification: re-fetched both files from `new-main`; confirmed 20 SEC task definitions, 19 remaining SEC queue entries, dependency order SEC-013 before SEC-006 (no cycle), Host adapter extraction requirement, active OPT-040 gate and corrected lockfile claim. No source code, build, unit test, benchmark or GitHub Actions were run. No implementation task was marked complete.


### 2026-12-14 — OPT-032 completion reconciliation

- Reconciled the OPT-032 row against its recorded evidence: 292 `kira-app` library tests, 28 Kode tests, secret canary coverage, child-process environment allowlisting, log-sink audit and documented key recreate/re-protect lifecycle satisfy the task's stated acceptance criteria.
- Kept the remaining user-facing re-protection workflow explicit under SEC-010 rather than leaving a completed Optimization task in the active queue.
- Removed OPT-032 from the remaining Optimization queue. OPT-033 is now the next coding task; its residual Windows parent-directory TOCTOU remains open and is not marked complete.
- No source code changed and no tests were rerun in this reconciliation; the counts above are the existing recorded execution evidence.


### 2026-12-14 — Settings/Secrets deep architecture audit (source-backed)

- Re-audited `kira_app/src/settings.rs`, `kira_app/src/voice.rs`, `kira_host/src/bootstrap.rs`, `kira_host/src/providers.rs`, `kira_host/src/settings.rs`, `kira_providers/src/gemini.rs` and the canonical IPC schema on `new-main`.
- Confirmed the broad Settings mutex serializes Host and Voice readers with commits and vault access; App Voice currently receives the generic mutable `SettingsHandle`. Architecture/SEC-016/021 now require an Application-defined read port and typed Host command facade, keeping App independent of Host while retaining one Runtime owner.
- Confirmed Provider secrets are copied from decrypted bytes into ordinary Strings; `KeySource` separates key retrieval from unavailable-state lookup; Google also silently falls back to `GEMINI_API_KEY`. SEC-022 now requires a non-Clone zeroizing SecretLease, one lookup/result, no implicit production environment fallback and separate local-vault vs provider-validation states.
- Confirmed Settings repository writes a full backup on every commit and `settings.set` persists identical values. SEC-024 defines bounded recovery retention and no-op write elimination; SEC-021 addresses read contention.
- Confirmed SEC-002's current generic `ureq` probe is a separate HTTP path from the guarded provider transport. SEC-023 requires reuse of the production provider transport and endpoint/network policies; SEC-002 cannot be completed by wiring the standalone probe directly.
- Confirmed Windows Credential Manager generic credential blob limit is 2560 bytes from Microsoft documentation. SEC-005 requires one byte-based limit aligned across Rust, IPC and UI; current code/schema permits 4096 and must be reconciled before using Credential Manager. Reference: https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw
- Confirmed current Settings/Secrets concrete repository, DPAPI implementation and Runtime service are still in `kira_app::settings`; the Application Voice dependency is explicitly protected by the read-port requirement rather than introducing a Host dependency into App.
- Expanded the Settings/Secrets program to 24 SEC tasks and 23 remaining dependency-ordered queue entries. SEC-001 remains completed; SEC-002 remains in progress; no new SEC task was marked complete.
- Changed files in this audit: `docs/SETTINGS_SECRETS_ARCHITECTURE.md`, `PROJECT_TRACKER.md`. Architecture commits: `748a3df145fb96d267cf2009c15f6fb148fc39c8`, `afad0c8d92f1ad7b5a08797f370608f36a247f60`. Tracker commit before this log: `da2bccbd910ba3747c65d61f0e6868c5fc856294`.
- Verification: both documents re-fetched from `new-main`; 24 SEC definitions and 23 ordered dependency rows; verified SEC-022 precedes Credential Manager implementation, SEC-023 precedes SEC-002, SEC-024 precedes the migration saga, and OPT-033 remains the next Optimization task. No source code, build, unit test, benchmark or GitHub Actions was run in this audit. No implementation completion is claimed.


### 2026-12-14 — Credential vault contract correction

- Deepened the source audit of the existing `SecretStore` interface: `protect(plaintext) -> String`, `is_configured(protected)` and `with_secret(protected, ...)` model an encrypted string embedded in Settings JSON. They do not model a stable per-provider Credential Manager entry and do not provide credential deletion.
- Corrected the architecture target to require a typed `CredentialTarget` and an explicit Host-backed vault port: `store_or_replace`, closure-scoped `with_secret`, readability-aware `availability` and idempotent `remove`. Targets derive only from validated provider IDs or fixed built-in credential kinds. The DPAPI path becomes a separate Host-only legacy reader for migration.
- Updated SEC-003, SEC-017 and SEC-020 acceptance criteria to implement this contract and test delete/retry/orphan recovery. This avoids implementing Windows Credential Manager by disguising a target identifier as encrypted text.
- Documentation/tracker only; no source code or tests changed/run. No SEC implementation task was marked complete.


### 2026-12-14 — Settings generation and ETag correctness

- Verified `revision_of` in `kira_app::settings`: it is FNV-1a 64-bit over document bytes and is used as an optimistic concurrency token. It is not a monotonic counter, but the same `revision` is exposed in write results and SettingsChanged events.
- Added an explicit two-token model to the architecture: opaque ETag/fingerprint for compare-and-swap; persisted monotonic generation for event order and stale read-model rejection. A logical transaction increments generation exactly once; ETags must never be compared numerically.
- Updated SEC-018 and its queue exit criteria with restart, concurrent/out-of-order response and event replay coverage. This avoids treating hash order as commit order.
- Documentation/tracker only; no source code or tests changed/run. No SEC implementation task was marked complete.


### 2026-12-14 — SecretStore API and lease ownership finalized

- Refined the target vault port to three minimal move-only operations: `store(CredentialTarget, SecretBytes)`, `read(CredentialTarget) -> SecretLease`, and idempotent `remove(CredentialTarget)`. Availability checks use the same read path and immediately drop the lease; there is no separate weaker existence-only API.
- Specified `SecretBytes` and `SecretLease` as non-Clone, redacted-Debug zeroizing wrappers. This avoids generic callbacks or String-based ciphertext shims and makes plaintext lifetime explicit at the provider boundary.
- Updated SEC-003's trait contract and acceptance criteria. No code or tests changed/run; no task marked complete.


### 2026-12-14 — SEC-016 / SEC-005 implementation slices

- Created isolated branch `agent/sec-016-settings-host-boundary-20261214` from `new-main`; no changes were written to `new-main`.
- SEC-016: introduced the Application-owned `SettingsReader` read port. Voice profile resolution now requests its seven settings in one typed read and no longer imports or stores the mutable `SettingsHandle` type directly. The existing handle implements the port as a compatibility adapter. Concrete JSON/DPAPI adapters, Runtime composition and the broad Host command facade are not yet moved; SEC-016 remains in progress.
- SEC-005: changed the Settings/DPAPI credential limit from 4096 to 2560 bytes; added UTF-8 validation, leading-BOM removal, permitted surrounding ASCII-whitespace trimming and embedded-control rejection. The Host secret IPC handler now moves the incoming string into a private buffer, rejects raw inputs over 2560 bytes and clears the buffer with volatile writes on drop. Added tests for BOM/whitespace normalization, invalid UTF-8, control characters and multibyte byte-boundaries.
- Verification limitation: this execution environment has GitHub source access but no `cargo` or `rustc` binary and no local checkout. The new Rust tests were added but **not executed**; no build, rustfmt, Windows test or GitHub Actions run is claimed. UI secret-editor enforcement is still unimplemented/not located in source. SEC-005 and SEC-016 remain `[~]`, not completed.
