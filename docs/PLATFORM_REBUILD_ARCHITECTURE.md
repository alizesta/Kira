# Kira Platform Rebuild Architecture

**Owner direction:** 2026-12-08  
**Status:** Approved target architecture; implementation and acceptance are tracked separately. Current source composition is summarized in [As-Built Architecture](ARCHITECTURE.md). Section 2 is a dated 2026-12-08 baseline, not a claim about today's file tree.  
**Active tracker:** [Kira Optimization Tracker](../PROJECT_TRACKER.md)  
**Architecture decision record:** [KRP-003 — Platform Architecture Decision Record](PLATFORM_ARCHITECTURE_DECISION_RECORD_2026-12-08.md)  
**Harness history:** [Archived Harness implementation tracker](HARNESS_IMPLEMENTATION_TRACKER_ARCHIVE_2026-12-08.md)

## 1. Product outcome

Kira is to become one coherent desktop product with:

- **One UI:** React + TypeScript, with a single design system, navigation model, page lifecycle, accessibility/i18n contract and typed API. There is no legacy UI, parallel widget UI, preview-only shadow product or second page architecture in the final build.
- **One desktop host:** Tauri 2 on Windows using WebView2. Tauri owns native windowing and OS capabilities; it is not an optional side demo.
- **One application core:** a modular Rust workspace that owns application lifecycle, orchestration, domain decisions, policy, persistence contracts, provider routing and native service coordination.
- **One runtime authority:** the existing Harness responsibilities are absorbed into the one Rust application runtime. No second agent loop, scheduler, RunStore, policy engine, tool registry or event authority.
- **No Qt:** PySide6, Qt6, QtWebEngine, QWebChannel, Qt Widgets, QML, Qt-owned workers, dialogs, tray or startup paths are absent from production source, dependencies, installers and runtime.
- **No Python application core:** the delivered app does not require Python to launch or operate, and Python no longer owns business decisions or application lifecycle. Development/migration scripts may remain outside the shipped runtime; any temporary external integration must be a narrow, typed adapter with an explicit retirement/ownership decision.

The intention is not to place a new visual layer over the old application. The application architecture and every UI surface are rebuilt around explicit boundaries and one source of truth.

## 2. Baseline inspected on new-main — 2026-12-08

The repository already has valuable implementation to reuse:

- ui/ contains React/TypeScript workspaces for tokens, glass components, icons, localization and Settings.
- ui-spike/ contains the current WebShell application, Chat/Settings/Voice/Vision-related pages, a Vite bundle, a Qt host harness and a Tauri scaffold.
- kira/ui/web_shell.py still hosts the web app inside PySide6/QtWebEngine.
- kira/ui_bridge still contains QWebChannel and transitional Python bridge ownership.
- rust/kira-core provides shared Rust primitives/contracts.
- rust/kira_harness_core provides Run-state, path-policy and persistence primitives.
- Rust Memory, Emotion, Voice and Supervisor owners already exist.

These are a migration starting point, not the target architecture. The current WebShell still depends on Qt for host lifecycle and native actions; the Tauri scaffold is not yet a production application composition root. The current Python application/services still own substantial behavior. Some product routes are preview-only or not verified against real services.

## 3. Architecture quality bar

"10/10" is an engineering target, not a score to claim without evidence. The architecture is accepted only when the following properties are demonstrated:

1. **Single ownership:** every state, policy decision, lifecycle and side effect has one authoritative owner.
2. **Acyclic dependency graph:** dependencies point inward to stable contracts; domain code never imports UI, Tauri, OS APIs, network clients or persistence implementations.
3. **Modular monolith first:** bounded contexts are independently testable Rust modules/crates with explicit public contracts. Do not split into microservices or add framework infrastructure without measured need.
4. **Hexagonal boundaries:** application/domain logic depends on ports; database, provider, audio, capture, filesystem, Windows and Tauri implementations are outer adapters.
5. **Explicit composition:** one Rust composition root constructs the runtime and all domain owners. No service locator/global mutable singleton or UI-created service graph.
6. **Typed contracts:** stable newtypes for character/session/conversation/run/turn/invocation identities; versioned command/event/stream schemas; typed errors and explicit compatibility rules.
7. **Deterministic lifecycle:** cancellation, deadlines, pause/resume, backpressure, idempotency, retries and recovery have specified state transitions and executable tests.
8. **Data integrity:** domain-owned stores remain separate; schema migrations are transactional, versioned, idempotent, backed up and recoverable.
9. **Security by construction:** least-privilege capabilities, fail-closed authorization, secret isolation, provenance/taint tracking, bounded inputs/outputs, path/network policy and auditable side effects.
10. **Observable operation:** structured logs, trace/correlation IDs, health diagnostics and measurable latency/resource budgets without leaking user content or secrets.
11. **Comprehensive verification:** unit, integration, contract, property/fault, migration, packaging, restart and Windows acceptance tests cover success and failure paths.
12. **No compatibility architecture in the final product:** temporary adapters are removed after parity; no permanent "legacy" mode, parallel runtime, legacy UI or fallback host remains.

No single pattern or framework makes the system 10/10. The score is earned through clear ownership, failure containment, measured performance, security and maintainable boundaries.

## 4. Target architecture layers

### A. Presentation
React + TypeScript owns rendering, interaction state, navigation and visual accessibility. All pages use the same component system, design tokens, localization and route/page contracts. The frontend does not contain application policy, provider routing, persistence logic or device ownership.

### B. Desktop host
Tauri owns native window lifecycle, system tray, notifications, clipboard, global shortcuts, file dialogs, drag-and-drop, companion/overlay windows, DPI integration and permission prompts. Tauri commands are thin transport adapters; they call application use cases and contain no domain business rules.

### C. IPC boundary
A versioned, generated or mechanically checked contract defines commands, typed responses, errors, events and streams. Every request is scoped to the correct character/session/conversation/run. Long-running operations support cancellation and bounded progress. The frontend receives masked settings metadata, never raw credentials.

### D. Application runtime
One Rust runtime is the sole application lifecycle and orchestration authority. It performs admission, identity binding, context construction, model turn coordination, capability proposal, policy/approval, execution, persistence, checkpointing, cancellation, recovery and finalization. Harness concepts are implemented here as core runtime responsibilities, not as a second subsystem.

### E. Domain modules
Use bounded contexts with explicit contracts, including Chat/Conversation, Character/Personality, Memory, Emotion/Relationship, Voice, Vision/Perception, Game Mode, Providers/Models, Research/Search/News, Skills/MCP, Coding/Kode, Settings and Diagnostics. Each domain owns its invariants and domain data. Cross-domain behavior uses typed application services/events; no domain reaches into another domain's private store.

### F. Infrastructure adapters
SQLite, filesystem, HTTP/provider clients, audio input/output, screen capture, Windows APIs, update delivery and other infrastructure are implementations of domain/application ports. They are replaceable, tested independently and forbidden from becoming hidden policy owners.

### G. Shared kernel
Keep the shared kernel small: IDs, clock/deadline abstractions, typed errors, validated primitives, contract versions and essential event metadata. Domain-specific behavior does not accumulate in a giant "common" crate.

## 5. Rust workspace direction

The bounded-context ownership, inward dependency direction, single composition root/runtime, ports/adapters, IPC security and Qt/Python retirement decisions are frozen in the [KRP-003 Architecture Decision Record](PLATFORM_ARCHITECTURE_DECISION_RECORD_2026-12-08.md).

The exact Cargo crate graph and module-to-crate placement are finalized during **KRP-010** from the inspected dependency graph and public APIs. The approved starting ownership map is:

- Shared primitives and contracts: extend rust/kira-core; keep it domain-neutral.
- Single Run/runtime implementation: evolve rust/kira_harness_core into the sole Runtime authority; do not create a second Harness runtime, scheduler or RunStore.
- Existing domain owners: reuse emotional_engine, memory_engine and kira_voice_runtime/kira_voice_text with their existing bridges as transitional adapters.
- Trusted recovery: retain kse-supervisor as the independent authenticated recovery/activation boundary.
- New application services: begin as cohesive Rust modules and introduce crates only for stable, evidence-backed domain/lifecycle boundaries.
- Tauri composition root: one desktop application crate inside the canonical ui/ workspace; it constructs and owns the Runtime once and registers thin command/event adapters.
- Platform implementations: isolate Windows/audio/capture/filesystem/network/secret-store details behind typed ports; do not leak platform types into domain contracts.

The workspace must build with one documented toolchain, locked dependencies and an acyclic crate graph. Each public crate has a focused responsibility, README/contract and tests. Do not split into many tiny crates solely for appearance.

## 6. One complete Web UI

The final product has exactly one supported UI implementation: the React/TypeScript application under the canonical ui/ workspace.

- Consolidate the existing ui-spike application and shared ui packages into one build graph and one lockfile.
- Adopt one route/page registry and a common lifecycle contract; pages activate/deactivate cleanly and release subscriptions/timers/resources when hidden.
- Keep the existing visual direction where it is already good: dark/neon, matte frosted glass, clear readable typography, character-specific semantic tokens and refined motion.
- Finish every product page against real Rust services. Preview routes are not shipped as if functional.
- Complete Home/Dashboard, Chat, Characters, Settings, Voice/Voice Call, Vision/Eye Mode, Game Mode, AIWU/News/Journal, Skills/MCP, Kode, Memory, Gallery and Diagnostics, or record an explicit owner-approved product decision to remove a feature.
- Persian-first RTL, English LTR, mixed-direction content, scaling, keyboard/screen-reader behavior, focus handling and reduced-motion/transparency are first-class contracts.
- The frontend is fully bundled and offline-capable for local application behavior; remote resources never execute as trusted application code.
- No old Qt page, legacy widget/dialog, parallel shell, architectureless screen or direct-to-database UI feature remains.

## 7. Qt and legacy UI removal policy

Qt is not the final host and is not a permanent rollback option. During migration, existing Qt code may remain only for capabilities that have not yet been migrated.

**Mandatory same-slice deletion:** each Qt-backed feature is migrated as one vertical slice. Once its Rust/Tauri/Web replacement passes behavior-level parity, failure and lifecycle tests, the production callers switch and the exact replaced Qt implementation is deleted in the same task/commit, including its widgets/controllers/workers, signal-slot wiring, Qt-only tests, imports and now-unused dependencies. A completed slice is never kept as a Qt fallback or a parallel active implementation. Do not defer feature-level Qt deletion to the final cleanup phase.

Shared Qt host infrastructure (for example QWebEngine, QWebChannel or a common Qt application shell) may remain temporarily only while at least one explicitly identified, not-yet-migrated slice still depends on it. Delete the shared infrastructure immediately after its last dependent slice is migrated and removed.

Before deleting a specific slice, its visible behavior and data contract must have a replacement, behavior-level tests, failure handling and a data/release rollback procedure. The final cutover is not complete until:
- the Tauri/Web UI is the only supported launch path;
- every required page and native capability is available through the new architecture;
- the owner has accepted data preservation and target-Windows behavior;
- all Qt dependencies and imports are deleted from shipped and production runtime code;
- no legacy UI fallback, hidden Qt controller or dormant old UI path remains.

The final product must not ship two UIs "just in case". Rollback is a release/package rollback to a previously supported Tauri build, not a permanent Qt mode.

## 8. Python retirement policy

Python application services are transitional, not a second permanent backend. Their behavior moves into Rust domain/application services or a deliberately isolated external adapter where a required ecosystem integration has no viable native implementation.

The final installed product must start and run without a Python interpreter, Python virtual environment, PySide6, Python bridge process or import-time Python service graph. Any retained Python scripts are developer-only migration/maintenance tools, excluded from the runtime package and unable to become an alternate application core.

## 9. Migration order and invariants

1. Baseline and map every feature, UI surface, service, persistent store, device owner, permission and process lifecycle.
2. Freeze Rust domain contracts, application lifecycle and Tauri IPC schema before broad porting.
3. Build the Rust core/runtime by extending existing Rust owners; preserve one Run authority and one policy/dispatch path.
4. Build the Tauri composition root and connect it to the Rust runtime using typed commands/events/streams.
5. Consolidate the current React work into one canonical ui/ product and finish every feature/page.
6. Migrate Qt/Python-owned native, device, persistence and application capabilities behind Rust/Tauri interfaces.
7. Run feature/data parity and failure-path tests, then cut over to Tauri as the sole UI.
8. Delete the old Qt UI, Qt dependencies, QWebChannel and production Python core. Remove the old fallback and launch switches.
9. Prove from a clean package and static/runtime scans that no legacy UI/Qt/Python core is required or loaded.
10. Complete target-Windows security, rendering, performance, audio, capture, tray, update, recovery and owner acceptance.

Across all steps: no destructive data migration without backup; no second writer; no unverified "complete" labels; one primary implementation task at a time; no GitHub Actions unless explicitly authorized.

## 10. Acceptance gates

- **Architecture:** acyclic crate/module dependency graph; one composition root/runtime/policy/registry/store; no domain-to-UI or domain-to-infrastructure imports.
- **Runtime:** Rust owns production lifecycle, chat/model orchestration, Run state, business decisions, persistence coordination and cancellation.
- **UI:** every shipped page follows the same React architecture, design system, route lifecycle and typed IPC; all product actions use real Core capabilities.
- **Desktop:** Tauri/WebView2 installs, launches, restarts, updates and shuts down without Qt or Python.
- **Qt-free:** zero production imports/manifests/runtime dependencies/release files referencing PySide6, Qt6, QtWebEngine or QWebChannel; no loaded Qt modules or dormant Qt UI fallback.
- **Legacy-UI-free:** no old widget pages, old dialogs, alternate shell or architectureless feature UI remains in production.
- **Data:** settings, conversations, tasks, memory, emotion and character profiles survive migration/restart with tested rollback.
- **Character isolation:** Kira/Ren/Mika remain isolated across sessions, memory, emotion, context, voice, tools, workspaces and UI state.
- **Security and reliability:** authorization, secret handling, taint/provenance, process/device ownership, cancellation, idempotency, crash recovery and update verification pass fault tests.
- **Quality:** Rust format/lint/tests, frontend typecheck/build, IPC contract/e2e tests, clean install and target-Windows checks pass with recorded evidence.

