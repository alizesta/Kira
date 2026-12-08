# Kira Platform Rebuild Tracker

**Active branch:** new-main only.  
**Baseline inspected:** alizesta/Kira new-main HEAD 79a70167e884635fa6f169b3acec4edcdac78a64 — 2026-12-08.  
**Target architecture:** [Kira Platform Rebuild Architecture](../docs/PLATFORM_REBUILD_ARCHITECTURE.md).  
**Harness history:** [Archived 150-task Harness tracker](../docs/HARNESS_IMPLEMENTATION_TRACKER_ARCHIVE_2026-12-08.md).  
**UI history:** [Archived UI tracker](../docs/UI_TRACKER_ARCHIVE_2026-12-03.md) · [UI Inventory](../docs/UI_INVENTORY.md) · [UI Visual Specification](../docs/UI_VISUAL_SPEC.md).

> This is the only active implementation tracker. The former Harness tracker is preserved in documentation with its original task rows/status marks. Harness engineering decisions are now part of the one Rust Core plan, not a separate active project. The final product contains one React UI, one Tauri host and one Rust application core; no Qt UI, legacy UI fallback or Python application core remains.

## Mission and non-negotiable end state

1. Rebuild the application core around a high-quality, modular Rust architecture with explicit ownership, acyclic dependencies, typed contracts, deterministic lifecycle, security and testable domain boundaries.
2. Complete the existing React/TypeScript Web UI as the only UI architecture. Consolidate the UI workspaces; do not build a parallel frontend.
3. Use Tauri 2 + WebView2 as the only final Windows desktop host.
4. Completely remove Qt/PySide6/QWebEngine/QWebChannel/Qt Widgets/QML and all old Qt UI components, dependencies, startup paths, hidden controllers and fallbacks from production.
5. Remove the Python application core from the final runtime. Python may remain only for developer-only tools or a narrowly approved external adapter that does not own application policy, state or lifecycle.
6. Preserve Kira, Ren and Mika features and isolation, user data, provider behavior, voice, vision, Game Mode, coding tools and system integrations. No feature is accepted as complete merely because a UI route or adapter exists.

"10/10" is an engineering objective, not a status label. It is earned only by meeting the architecture and acceptance gates in the target architecture document.

## Current baseline and known gaps

- ui/ contains React/TypeScript packages for tokens, glass, icons, i18n and Settings.
- ui-spike/ contains the current WebShell app, Vite bundle, Qt host harness and a Tauri scaffold. The product app and shared packages are not yet one canonical workspace.
- kira/ui/web_shell.py currently hosts the web bundle inside PySide6/QtWebEngine.
- kira/ui_bridge contains transitional Python/QWebChannel bridge code.
- Rust already owns shared primitives, parts of Harness Run state, Memory, Emotion, Voice and trusted Supervisor recovery.
- Python still owns substantial app lifecycle, UI composition, provider integration and domain/application behavior.
- Some product routes are previews or are not yet proven against real services.
- The older UI tracker and Qt-hosted spike documents are historical records. The new owner direction supersedes their former host recommendation and reopens UI work for completion under Tauri/Rust.

## Status semantics

- [ ] NOT STARTED.
- [~] IN PROGRESS — @Agent (claim one task before editing).
- [x] IMPLEMENTED AND VERIFIED — exact commands, test counts and evidence recorded; owner-only Windows/hardware/visual gates remain separate.
- [!] BLOCKED — exact blocker and safe next action recorded.

Documentation, code presence, a test authored, a successful frontend build or a Linux smoke test alone do not prove full acceptance. Every task must record changed paths/commit, API and data impact, exact commands and tests actually run, failures, rollback and the next task.

## Execution rules

1. Work only on new-main unless the owner explicitly changes the branch. Never commit to main or کیرا-rust.
2. Before every write, inspect the current branch HEAD and target blob. Never force-push, reset destructively or overwrite concurrent work.
3. One primary implementation task at a time; read-only inspection can be batched. One writer per source tree.
4. Do not trigger or rerun GitHub Actions unless the owner explicitly requests it. Preserve Actions quota.
5. Preserve every feature and data owner until replacement behavior, parity, migration and rollback are proven.
6. Extend the existing Rust Harness/Core. Do not add a second runtime, scheduler, registry, policy engine, event bus or RunStore.
7. The final production application core is Rust. No Python service graph or Python bridge process may be required to launch or operate the product.
8. Tauri commands are thin, typed transport adapters. React pages never contain domain policy, direct DB access, credential handling or device ownership.
9. There is one canonical React app/design system/page registry. No second frontend, legacy widget UI or architectureless screen remains in production.
10. **Per-slice Qt deletion is mandatory.** Whenever a Qt-owned responsibility is replaced by its Rust/Tauri/Web implementation and its behavior-level parity/failure tests pass, delete that exact Qt implementation, its Qt-only adapters/tests/dependencies and its old call sites in the same task/commit. Never keep the replaced Qt implementation as a fallback or parallel path. Qt host infrastructure shared by still-unmigrated slices may remain temporarily, but must be deleted as soon as its final real caller is gone.
11. No mock actions, fabricated status, placeholders or preview routes in the shipped product.
12. Rust production code must avoid unwrap()/expect(); use typed errors and safe failure behavior.
13. All data migrations are versioned, idempotent, backed up and reversible. Never replace a store with a second uncontrolled writer.
14. Focused local tests are mandatory at each task; phase gates include the wider supported test suites, formatting, lint and integration checks.
15. Each handoff names the exact files, public contracts, data/compatibility impact, failure/rollback, tests authored/run, Windows acceptance and next task.

## Incremental migration and immediate deletion rule

Every migration task that touches a Qt-owned capability is a vertical-slice cutover, not a side-by-side rewrite:

1. Map the exact Qt responsibility, callers, state and persisted data.
2. Implement the replacement in the correct target owner: Rust for domain/application/device logic, Tauri for native OS/window capabilities, React for presentation.
3. Add and run behavior-level parity, failure, cancellation, lifecycle and data-compatibility tests for that slice.
4. Switch all production callers to the new owner.
5. **In the same task/commit, delete the replaced Qt class/widget/controller/worker/signal-slot code, its old wiring, Qt-only tests and now-unused dependency/imports.** The replaced slice must not remain available as a fallback.
6. Verify the removed implementation has zero remaining production references and that unrelated Qt-dependent slices still start correctly during the staged migration.

Do not wait for KRP-067 or a final cleanup phase to delete a component whose migration is already complete. KRP-067 removes only residual shared Qt host/runtime infrastructure after its last unmigrated caller is gone. A shared Qt runtime dependency may remain only while a specific not-yet-migrated feature still requires it; record that exact caller and deletion trigger.

A migration task is not complete if the new path works but the corresponding old Qt path remains in production.

## Ordered execution

1. Baseline and architecture freeze: KRP-000–KRP-005.
2. Rust application core/runtime and domain migration: KRP-010–KRP-029.
3. Tauri host and typed native integration: KRP-030–KRP-035.
4. One complete production Web UI: KRP-040–KRP-053.
5. Qt and Python-runtime retirement: KRP-060–KRP-069.
6. Data, security, regression, Windows and release acceptance: KRP-080–KRP-085.

---

## Phase 0 — Baseline and architecture (KRP-000–KRP-005)

- [x] **KRP-000 — Capture exact source baseline and ownership evidence.** Pinned `new-main` commit/tree, tracked file inventory, key Git blob hashes, runtime/import ownership evidence and owner-only test limits. Evidence: [Rebuild Source Baseline](../docs/REBUILD_SOURCE_BASELINE_2026-12-08.md). Source-only; no local Windows worktree, untracked-file inventory or executable test result was available. KRP-005 remains blocked.
- [x] **KRP-001 — Complete the end-to-end feature and UI inventory.** Reconciled the legacy Qt inventory, Python/React page registries, WebShell pages/bridge, shared Settings packages, dialogs, tray/companion/window actions and user workflows. Evidence: [Platform Feature/UI Inventory](../docs/PLATFORM_FEATURE_UI_INVENTORY_2026-12-08.md). Source-only verification completed against `new-main` HEAD `853bc5cfa11698a07ddb1e4d370f685bdf1fe2e2`; no runtime, visual, hardware or Windows test was run, and those gates remain open.
- [x] **KRP-002 — Map every production runtime dependency and lifecycle.** Completed a source-backed trace of Windows launch/install/update/rollback, Python composition root and 24-module dependency graph, Qt controller/page registries, QWebChannel bridge, Rust workspace/13 crates, Tauri scaffold, workers/timers/audio/capture, persistence stores, providers/network and shutdown paths. Evidence: [Runtime Dependency and Lifecycle Map](../docs/PLATFORM_RUNTIME_DEPENDENCY_LIFECYCLE_MAP_2026-12-08.md). Source-only inspection; no runtime trace or tests were run. Follow-up test risks include Harness shutdown callback ordering, duplicate MoodStateService construction, NewsFeed startup rollback and lazy-module readiness semantics.
- [x] **KRP-003 — Freeze the target architecture and ADR.** Frozen bounded-context ownership, starting crate responsibilities, inward dependency direction, one Tauri/Rust composition root and Runtime, ports/adapters, IPC/security model, data ownership, and Qt/Python retirement rules. Evidence: [Architecture Decision Record](../docs/PLATFORM_ARCHITECTURE_DECISION_RECORD_2026-12-08.md), aligned with [target architecture](../docs/PLATFORM_REBUILD_ARCHITECTURE.md). Source-level consistency reviewed against bootstrap, feature registration/lifecycle, Rust manifests and Tauri/UI inventory. Documentation-only: no code/runtime tests, Actions or Windows acceptance were run. Exact Cargo graph remains KRP-010; IPC wire schemas remain KRP-004.
- [x] **KRP-004 — Define versioned Rust ↔ Tauri ↔ TypeScript contracts.** Frozen v1 request/response, event and stream semantics; command allowlist/payload validation; request/event/stream correlation; cancellation races; character/session authorization scope; typed errors; compatibility rules; and recursive secret/path redaction. Evidence: [IPC Contract v1](../docs/PLATFORM_IPC_CONTRACT_V1.md). Reused the existing canonical JSON Schema and its generator for Python/TypeScript outputs (`python -m kira.ui_bridge.codegen --check`). Rust serde DTO implementation/fixtures remain KRP-011/012; Tauri command/event adapter remains KRP-030. Source-reviewed schema, generator, generated outputs, parser, dispatcher and event hub. Generator/test/typecheck/build commands were not run; no Actions.
- [!] **KRP-005 — Record an executable regression baseline.** BLOCKED: source inventory, reproducible command matrix and an agent-runner capability check are recorded in [Regression Baseline](../docs/REGRESSION_BASELINE_2026-12-08.md). This runner has no Kira checkout or Rust toolchain, and shell access to GitHub fails at DNS resolution; no project tests/builds/codegen/typechecks were executed and no pass/fail counts can be claimed. GitHub Actions were not run. Resume by executing the documented Python, bridge/codegen, Rust workspace, canonical UI and UI-spike commands on the owner’s supported local environment; append exact versions, counts, logs and failures before marking complete.

## Phase 1 — Rust application core and runtime (KRP-010–KRP-029)

- [x] **KRP-010 — Audit and consolidate the Rust workspace.** Source audit in [Rust Workspace Audit](docs/RUST_WORKSPACE_AUDIT_KRP-010_2026-12-08.md): 13 manifests, acyclic path graph, no safe consolidation proven, so no merges. Verified here: `cargo metadata --locked` ok; `cargo test --no-run` builds kira-core, emotional, memory and harness crates. Not verifiable on Linux: voice crates (need alsa) and `cargo fmt --all --check` shows pre-existing formatting drift in `emotional_engine` (left untouched). Owner-run Windows baseline stays with KRP-005.
- [x] **KRP-011 — Establish the small shared Kernel contract.** Implemented `rust/kira-core/src/kernel.rs` (exported as `kira_core::kernel`): distinct opaque IDs `RequestId`(≤256), `SessionId`(≤128), `RunId`, `CorrelationId`, `EventId` validated on construction and on deserialize; injectable `Clock`/`MonotonicClock` with `SystemClock`, `SystemMonotonic` and deterministic `ManualClock`; `Deadline` (child never outlives parent); bounded `ErrorEnvelope` (code, safe message, retryable, correlation); immutable `EventEnvelope<P>` that rejects unsupported version, bad type and negative time. `CharacterId`, `PolicyVersion` and existing DTOs unchanged. Evidence: `cargo test -p kira-core` 11 passed; `cargo clippy -p kira-core --all-targets` clean; dependents (emotional, memory, harness core) build with tests. Changed: kira-core/src/{kernel,lib}.rs, kira-core/Cargo.toml (dev-dep serde_json, already locked), Cargo.lock. Rollback: revert the commit. Windows gates remain owner-only. Next: KRP-012.
- [x] **KRP-012 — Establish application/domain boundaries.** Added `kira_core::boundary`: `BoundedContext` (12 contexts, `character_scoped()`), `IntoEnvelope` error-translation rule (CoreError implemented; sources never leak), `ScopedKey` + `Repository` port (a character is always explicit, no active-tab inference) and a test that the kernel manifest has no tauri/network/pyo3/OS/domain dependencies. Evidence: `cargo test -p kira-core --all-features` 16 passed; clippy clean. Next domain crates implement `Repository`/`IntoEnvelope` as they migrate (KRP-017+). Rollback: revert commit. Next: KRP-013.
- [x] **KRP-013 — Implement one Rust composition root and application lifecycle.** New crate `rust/kira_app` (workspace member): `RuntimeBuilder` registers `Service`s once and validates duplicates, missing dependencies and cycles; `Runtime::start` runs `recover` for every service before any `start`, starts in dependency order, rolls back already-started services on failure, reports `Ready` only after all started; `shutdown`/`Drop` stop in reverse order, idempotently; `AppError` translates through `IntoEnvelope`. No globals, no UI/Tauri dependency (depends only on kira-core). Evidence: `cargo test -p kira-app` 5 passed; clippy clean. Concrete domain services register here as KRP-014+ land. Rollback: remove crate and workspace entry. Next: KRP-014.
- [~] **KRP-014 — Consolidate the existing Harness into the one Rust runtime.** [x] Rust loop: `rust/kira_harness_core/src/engine.rs` (`Engine`, ports `ModelPort`/`ActionPort`, `Ports{cancel}`) ports Python `HarnessRuntime`: admission (empty input, policy version, budgets), model/action turns, one action per turn, RepeatGuard, durable transitions via `RunStore::apply` only, approval pause with SHA-256 ticket bound to run/tool/exact args/policy/expiry/nonce/capability, one-shot take_pending, resume revalidation (declined/tampered/expired never execute), idempotent claim for approved effects, unknown outcome → recovery_required (never retried), cancel (model abort = stop, not failure), turn and active-time budgets (approval wait not counted), SafeStop, Failed with reason. Evidence: `cargo test -p kira-harness-core` 13 unit + 14 `tests/engine_loop.rs` passed; clippy clean; new dep sha2 0.10 (already locked). [x] Also done: capability scope `allowed` (out-of-scope and empty scope fail closed), triage/escalate, checkpoint + `Engine::restore` (restored Run never executes on load, keeps remaining turns/active time, secret-bearing or >256 KB checkpoints are not restorable); `tests/engine_loop.rs` now 14 tests. [ ] Remaining before Python deletion: handoff between profiles, native tool-call turns, verifiers, subscribers/metrics, then switch `ChatHarnessTurn`/background/plan/Kode to this engine and delete `kira/harness/runtime.py` (rule 10). Python HarnessRuntime stays the production loop until then.
- [ ] **KRP-015 — Complete the durable RunStore and state migration.** Persist Run/Plan/Step/checkpoint/approval/lease/budget/idempotency/recovery state transactionally. Migrate TaskStore/Kode execution state safely; never absorb transcript, Memory, Emotion or Settings ownership into the RunStore. Read-only preflight: [RunStore Migration Preflight](RUNSTORE_MIGRATION_PREFLIGHT_KRP-015_2026-12-08.md). Implementation remains ordered after KRP-011–014 and gated by KRP-005.
- [x] **KRP-016 — Implement lifecycle events, streams and cancellation.** In `rust/kira_app`: `cancel.rs` (`CancelToken` tree — parent cancels children and late children, child never cancels parent; `RequestRegistry` — bounded, duplicate/unknown errors, one terminal outcome, completion that wins the race stays completed, deadline `expire` on the injected monotonic clock, `reap`), `events.rs` (`EventHub` — global monotonic sequence, bounded per-subscriber queues, a slow subscriber is cut off with an observable `Lagged{missed_from}` and never blocks producers or others, dropped subscriptions released; `StreamRegistry` — per-stream monotonic sequence, exactly one terminal frame (done/failed/interrupted), bounded chunk size and stream count, release after terminal). `CancelToken::flag()` plugs straight into the Harness engine's `Ports.cancel`. Evidence: `cargo test -p kira-app` 16 passed; clippy clean. Model/tool/worker adapters adopt these tokens as KRP-018/019/022 migrate them. Rollback: revert commit. Next: KRP-015.
- [ ] **KRP-017 — Move character, session and conversation authority to Rust.** Bind identities explicitly; preserve Kira/Ren/Mika separation through every use case and prohibit active-tab/global inference. Read-only preflight: [Character/Session Authority Preflight](CHARACTER_SESSION_AUTHORITY_PREFLIGHT_KRP-017_2026-12-08.md). Implementation remains ordered after KRP-011–013 and gated by KRP-005.
- [ ] **KRP-018 — Move Chat, ContextBuilder and provider routing to Rust.** Preserve transcript history, persona/context precedence, streaming, edit/regenerate semantics, model/provider support, route ordering, quota cooldowns, native calls, cancellation and safe failover. Read-only preflight: [Chat/Context/Provider Preflight](CHAT_CONTEXT_PROVIDER_PREFLIGHT_KRP-018_2026-12-08.md). Implementation remains ordered after KRP-011–017 and gated by KRP-005.
- [ ] **KRP-019 — Move capability registry, ACI, authorization and execution broker to Rust.** One catalogue and dispatcher for built-in/native/text/MCP/plugin/UI actions; one ALLOW/DENY/REQUIRE_APPROVAL authority; validated arguments, taint/provenance, idempotency and bounded execution. Read-only preflight: [Capability/ACI/Broker Preflight](CAPABILITY_ACI_BROKER_PREFLIGHT_KRP-019_2026-12-08.md). Implementation remains ordered after KRP-011–017 and gated by KRP-005.
- [ ] **KRP-020 — Move Settings and configuration ownership to Rust.** Preserve existing keys and scopes; add typed validation, secret vault access, atomic writes, versioned migration, import/export redaction and per-character configuration. Read-only preflight: [Settings/Secret Ownership Preflight](SETTINGS_SECRET_OWNERSHIP_PREFLIGHT_KRP-020_2026-12-08.md). Implementation remains ordered after KRP-011–013 and gated by KRP-005.
- [ ] **KRP-021 — Integrate existing Rust Memory and Emotion owners.** Preserve durable recovery, learning/relationship semantics and character isolation via current Rust contracts. Reuse implementations; do not rewrite them without measured evidence. Read-only preflight: [Memory/Emotion Runtime Preflight](MEMORY_EMOTION_RUNTIME_PREFLIGHT_KRP-021_2026-12-08.md). Implementation remains ordered after KRP-011–013 and gated by KRP-005.
- [ ] **KRP-022 — Consolidate Voice into Rust ownership.** Integrate ASR/TTS/Live bridges, audio device lifecycle, route selection, sentence streaming, per-character profiles, cancellation and telemetry with exactly one microphone/speaker owner. Read-only preflight: [Voice Runtime Preflight](VOICE_RUNTIME_PREFLIGHT_KRP-022_2026-12-08.md). Implementation remains ordered after KRP-011–013 and gated by KRP-005.
- [ ] **KRP-023 — Move Vision, Eye Mode and Game Mode authority behind Rust contracts.** Enforce capture consent, foreground identity, privacy, freshness, bounded frames, OCR policy and safe actions; do not persist raw screen/audio data without explicit authorization. Read-only preflight: [Vision Runtime Preflight](VISION_RUNTIME_PREFLIGHT_KRP-023_2026-12-08.md). Implementation remains ordered after KRP-011–018 and gated by KRP-005.
- [ ] **KRP-024 — Move Research, Search, News, Skills and MCP application behavior to Rust.** Preserve source provenance, freshness, cancellation, character preferences and shared installable skills. External network clients are adapters, not business-policy owners. Read-only preflight: [Research/News/Skills/MCP Preflight](RESEARCH_NEWS_SKILLS_MCP_PREFLIGHT_KRP-024_2026-12-08.md). Implementation remains ordered after KRP-011–019 and gated by KRP-005.
- [ ] **KRP-025 — Consolidate Kode and code execution.** Use the one execution broker, bounded process/workspace isolation, patch validation, approval, cancellation, output limits and recovery. No second shell runner. Read-only preflight: [Kode Execution Preflight](KODE_EXECUTION_PREFLIGHT_KRP-025_2026-12-08.md). Implementation remains ordered after KRP-011–019 and gated by KRP-005.
- [ ] **KRP-026 — Consolidate diagnostics, tracing and Supervisor integration.** Add correlation IDs, redaction, health reporting and audit for sensitive side effects. Keep kse-supervisor as the sole trusted recovery/activation boundary. Read-only preflight: [Diagnostics/Supervisor Preflight](DIAGNOSTICS_SUPERVISOR_PREFLIGHT_KRP-026_2026-12-08.md). Implementation remains ordered after KRP-011–013 and gated by KRP-005.
- [ ] **KRP-027 — Remove Python application-core authority.** Port remaining business rules, lifecycle, persistence decisions, model/action loops and policy from Python to Rust or approved narrow adapters. Prove each former production call site has one owner.
- [ ] **KRP-028 — Prove domain parity and character isolation.** Add behavior-level contract/integration tests covering success, failure, timeout, cancellation, recovery and Kira/Ren/Mika cross-session isolation.
- [ ] **KRP-029 — Meet Rust reliability and performance gates.** Run format, clippy, unit/integration/property/fault tests; measure startup, memory, latency, streaming, queue bounds and long-session stability on supported hardware.

## Phase 2 — Tauri desktop host and native capabilities (KRP-030–KRP-035)

- [ ] **KRP-030 — Promote Tauri 2 into the only production desktop host.** Move the scaffold into the canonical UI workspace, define the single Rust composition root and deliver a Windows/WebView2 target that starts the actual Rust runtime.
- [ ] **KRP-031 — Replace QWebChannel/Python bridge with typed Tauri IPC.** Implement allowlisted commands, versioned payloads, typed errors, scoped events and cancellable streams. No unrestricted Rust/filesystem access from JavaScript.
- [ ] **KRP-032 — Replace all Qt window and OS services.** Implement titlebar, resizing, tray/menu, notifications, clipboard, shortcuts, file dialogs, drag/drop, DPI and shutdown using Tauri/Rust capabilities.
- [ ] **KRP-033 — Replace Qt audio, capture, worker and timer ownership.** Move device/capture lifecycle, hot-plug, frame queues, background work and stop semantics to Rust/platform adapters with exclusive ownership and fault recovery.
- [ ] **KRP-034 — Rebuild companion, overlay and multi-window behavior.** Preserve always-on-top, edge/focus/positioning, companion controls and per-character presentation without Qt widgets or a hidden legacy controller.
- [ ] **KRP-035 — Harden Tauri capabilities and release plumbing.** Apply least privilege, restrictive CSP, signed asset paths, secret isolation, verified update metadata, explicit permissions and recoverable update/rollback.

## Phase 3 — One complete production Web UI (KRP-040–KRP-053)

- [ ] **KRP-040 — Consolidate one canonical frontend workspace.** Merge ui-spike application source with ui/packages into ui/. Produce one manifest, one lockfile, one Vite build, one route system and no competing frontend workspace.
- [ ] **KRP-041 — Complete the shared design system.** Finalize semantic tokens and Kira/Ren/Mika palettes; ship working glass/refraction tiers or remove inaccurate labels; centralize typography, spacing, icons, motion and accessible primitives.
- [ ] **KRP-042 — Implement the single desktop app shell and navigation.** One responsive shell, route/page registry, character/session switching, page lifecycle, status/toast/error presentation and persisted layout preferences.
- [ ] **KRP-043 — Finish Chat feature parity.** Real sessions/conversations/history, streaming, Stop, edit/regenerate, attachments, search/image/web commands, read-aloud, export, archive/trash and every message action through Rust.
- [ ] **KRP-044 — Finish Home/Dashboard and all character surfaces.** Kira/Ren/Mika profiles, mood/bond/status, proactive cards and dashboard actions use live Core state and remain character-scoped.
- [ ] **KRP-045 — Finish every Settings workflow.** Provider/model/route, secrets through secure commands, character configuration, language/appearance, Eye/Vision, news, skills/MCP, diagnostics and structured editors with persistence/migration.
- [ ] **KRP-046 — Finish Voice and Voice Call UI.** Device/hot-plug, mic/speaker tests, ASR catalogue/install/cancel, TTS, Local/Gemini Live, per-character voice, call lifecycle and typed status/telemetry.
- [ ] **KRP-047 — Finish Eye Vision, Perception and Game Mode UI.** Source/monitor selection, privacy, capture, freshness, game detection/audio, safe action feedback and real runtime status.
- [ ] **KRP-048 — Finish AIWU, News and Journal.** Character-aware feeds, source freshness, pagination, article details, region settings, refresh/read-aloud and established character content boundaries.
- [ ] **KRP-049 — Finish Kode, tools, projects and diagnostics.** Workspace/project selection, approval, safe progress/output, task state, logs, searchable redacted diagnostics and authorized export.
- [ ] **KRP-050 — Complete Memory, Gallery and all remaining product routes.** Replace every Preview/Coming Soon route with a functional page connected to its real capability, or remove it only through explicit owner-approved product scope. No fake feature pages ship.
- [ ] **KRP-051 — Complete Persian-first localization and accessibility.** Persian RTL, English LTR, mixed-direction paths/model names, keyboard navigation, focus restoration, screen readers, contrast, reduced motion/transparency and scaling.
- [ ] **KRP-052 — Meet frontend rendering and interaction budgets.** Virtualize long lists, batch streams, cap expensive glass areas, suspend hidden pages, bound caches and measure startup/idle/scroll/stream performance.
- [ ] **KRP-053 — Make the Web UI deterministic, reproducible and offline.** Commit the canonical lockfile, pass clean install/typecheck/build, bundle required assets and enforce strict CSP/no remote scripts.

## Phase 4 — Residual shared-host and runtime retirement (KRP-060–KRP-069)

> Feature-level Qt code must already have been deleted in the same task that migrated that feature. This phase is only for residual shared host infrastructure, global launch/dependency remnants and proving zero references.

- [x] **KRP-060 — Produce the exhaustive Qt/Python removal manifest.** Completed a source-backed removal manifest covering all 84 tracked `kira/ui` Python paths, Qt symbol-bearing host/controllers/pages/workers, QWebChannel bridge, standalone `ui-spike/qt_host.py`, feature-level Qt imports in Voice/Game Audio/Desktop Capture, Qt stylesheet/appearance/shortcuts, dependency/build/install/update/rollback paths and Qt test impact candidates. Evidence: [Qt/Python Retirement Manifest](../docs/qt-python-retirement-manifest-krp-060.md). Source-only; no code was deleted and no runtime/import scan of the owner's local Windows environment, installed package or untracked files was possible. Per-slice deletion remains mandatory in the owning migration tasks; KRP-069 performs final absence proof.
- [ ] **KRP-061 — Close any remaining unmigrated legacy UI slice.** For each remaining screen/dialog/workflow, implement its Web/Tauri/Rust replacement, run parity/failure tests, switch callers and delete its Qt widget/controller and Qt-only tests in the same task/commit. No migrated screen may remain as an alternate.
- [ ] **KRP-062 — Migrate all remaining Python application services.** Replace production business logic, service graph, state owners and persistence orchestration with Rust modules or explicit, isolated external adapters. Eliminate Python as a required runtime.
- [ ] **KRP-063 — Remove Qt and Python bridge transports.** Delete QWebChannel, old UIBridgeRuntime transports and compatibility glue after all production UI traffic uses versioned Tauri IPC.
- [ ] **KRP-064 — Remove residual shared Qt platform infrastructure.** Only after each dependent feature slice has migrated and deleted its own Qt implementation, remove the final shared Qt worker/timer/signal-slot/device/window host infrastructure, remaining adapters and obsolete tests. This is not a postponement of per-feature deletion.
- [ ] **KRP-065 — Replace startup, settings switches, installer and update paths.** Tauri is the single product entry point; migrate settings and user data; remove ui_engine legacy/web switches, Python launchers and Qt fallback logic.
- [ ] **KRP-066 — Execute the one-way production cutover.** Only after parity, data migration, recovery tests and explicit owner acceptance, make Tauri/Web the sole supported UI/runtime. Rollback is a prior Tauri release, not the old Qt UI.
- [ ] **KRP-067 — Remove residual Qt packages and prove production dependency removal.** Remove the final PySide6/Qt packages, manifests, build hooks and release artifacts once KRP-064 has removed their last host caller. All feature-specific Qt source must already have been deleted alongside its migration task; preserve only clearly historical docs.
- [ ] **KRP-068 — Remove production Python application runtime.** Ensure installed app does not require Python, virtualenv, Python modules, bridge process or Python service graph. Keep only non-shipped developer/migration tooling where necessary.
- [ ] **KRP-069 — Prove there is no legacy UI/runtime left.** Static import/manifest scan, dependency graph, clean package inspection, process/module scan and launch tests confirm no Qt, old widget UI, Python core or hidden legacy fallback.

## Phase 5 — Data, security, full regression and release (KRP-080–KRP-085)

- [ ] **KRP-080 — Complete persistent-data migrations and rollback drills.** Validate settings, Chat history, tasks, Memory, Emotion, Voice and character data from real prior versions; test interruption, restore and idempotent rerun.
- [ ] **KRP-081 — Complete security and fault verification.** Test authorization/taint, secrets, IPC scope, path/network restrictions, process/device exclusivity, replay, cancellation, crash recovery and Supervisor trust boundaries.
- [ ] **KRP-082 — Complete full regression and compatibility verification.** Run Rust workspace, frontend, IPC, integration and supported application suites; triage every failure and preserve unrelated baseline failures visibly.
- [ ] **KRP-083 — Complete target-Windows acceptance.** Record Windows/WebView2 versions, DPI, Persian/English rendering, GPU/CPU/RAM, startup, streaming latency, audio, capture, tray, overlay, shutdown and long-session stability.
- [ ] **KRP-084 — Verify clean installation, update and recovery.** Install on a clean Windows profile, launch offline, update, interrupt safely, recover/rollback, preserve user data and uninstall without orphaned legacy dependencies.
- [ ] **KRP-085 — Final architecture and product acceptance.** Independent review verifies all ownership/dependency rules, every user-visible feature, no Qt/Python core/legacy UI, Kira/Ren/Mika isolation and complete evidence. Produce the release artifact only after all gates pass.

## Task handoff format

For each task, report: exact files and commit; changed contracts and ownership; data/schema compatibility; commands and test counts actually run; known failures; performance/security implications; rollback; Windows/owner acceptance status; the Qt files removed in the same task (when applicable); proof of zero production references to that slice; and the next task. Never claim a test or platform gate passed unless it was actually executed.

## Definition of complete

The project is complete only when one Rust application core owns production behavior, one React/TypeScript UI owns all product presentation, Tauri/WebView2 is the only desktop host, every shipped page and native capability works against real services, all user data and character isolation survive migration, and production source/dependencies/packages contain no Qt/PySide6, old UI implementation or required Python application runtime. All test, security, clean-install, recovery and target-Windows acceptance evidence must be recorded.