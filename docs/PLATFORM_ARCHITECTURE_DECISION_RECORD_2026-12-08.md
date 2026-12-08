# Kira Platform Architecture Decision Record — KRP-003

**Date:** 2026-12-08  
**Status:** ACCEPTED — target ownership and platform boundaries frozen by owner direction; implementation and runtime acceptance remain open.  
**Applies to:** the final Kira Windows desktop product and its supported development/runtime architecture.  
**Active implementation tracker:** [rust/PROJECT_TRACKER.md](../rust/PROJECT_TRACKER.md)  
**Target architecture:** [PLATFORM_REBUILD_ARCHITECTURE.md](PLATFORM_REBUILD_ARCHITECTURE.md)  
**Related inventory:** [PLATFORM_FEATURE_UI_INVENTORY_2026-12-08.md](PLATFORM_FEATURE_UI_INVENTORY_2026-12-08.md)

## 1. Decision

Kira will be delivered as a **modular Rust application core, one React/TypeScript frontend, and one Tauri 2 + WebView2 desktop host**. The product is one desktop application, not a collection of independently deployed services.

Rust owns application policy, lifecycle, domain behavior, authorization, orchestration, persistence coordination, device ownership and recovery decisions. React owns presentation and interaction state. Tauri owns the native desktop boundary and transports typed requests/events between the UI and the Rust application. Infrastructure implementations sit behind explicit ports.

There is one application runtime and one authoritative owner for each stateful capability. Existing Rust domain engines are reused and integrated; the existing Python/Qt implementation is retired incrementally, not retained as a permanent alternate path.

This decision freezes architecture boundaries and ownership. It does **not** claim that the current repository already implements the target, that the final Cargo dependency graph has been audited, or that Windows/runtime acceptance has passed.

## 2. Context and current evidence

The 2026-12-08 `new-main` source snapshot contains:

- `ui/` shared React/TypeScript packages for tokens, glass, icons, localization and Settings.
- `ui-spike/` with the current Vite application and a minimal Tauri scaffold.
- `kira/ui/web_shell.py` and `kira/ui_bridge/` still hosting the web experience through QtWebEngine/QWebChannel.
- `kira/main.py` delegating to `kira/ui/bootstrap.py`; the Python bootstrap currently creates the Qt application, service container, feature modules, MainWindow, UI bridge and shutdown hooks.
- `kira/app/feature_modules.py`, `ServiceModule`, `ModuleManager` and `DependencyContainer` providing a Python feature-registration and lifecycle graph.
- Existing Rust crates for shared Core primitives, Harness Run state, Memory, Emotion, Voice and the trusted KSE Supervisor.

The Tauri scaffold is not yet a production composition root. The React application and shared `ui/` packages are not yet one canonical workspace. Python remains a production application/lifecycle owner. These facts define the migration baseline, not an exception to the target.

The repository's earlier Qt-vs-Tauri spike decision is superseded by the explicit owner direction dated 2026-12-08. Tauri 2 + WebView2 is selected; Qt is not a permanent fallback.

## 3. Product topology and bounded contexts

### 3.1 Presentation and desktop host

| Boundary | Authoritative responsibility | Explicitly excluded |
|---|---|---|
| React/TypeScript application | Rendering, navigation, local form/selection state, accessibility, localization, optimistic presentation and typed IPC client | Business policy, provider routing, persistence, secret access, device ownership, direct filesystem/DB access |
| Tauri 2 + WebView2 | Window lifecycle, tray, notifications, clipboard, shortcuts, file dialogs, drag/drop, DPI, native permission mediation and command/event transport | Domain decisions, direct feature-specific SQL, model/tool orchestration, authorization policy |
| Rust desktop composition root | Construct the one application runtime and infrastructure adapters once; register Tauri command/event adapters; coordinate startup and shutdown | A second service graph per window, UI-owned services, Python service discovery |

The final canonical frontend workspace is `ui/`. KRP-040 consolidates the current `ui-spike/` application and existing `ui/packages/` into that workspace; the Tauri host source belongs to the same canonical product workspace after consolidation. Until that work is complete, `ui-spike/src-tauri/` remains a scaffold only.

### 3.2 Rust application and domain ownership

| Bounded context | Target owner | Owns | Does not own |
|---|---|---|---|
| Shared Kernel | `kira-core` | Validated identity/value primitives, contract versions, clock/deadline abstractions, neutral error/telemetry metadata and genuinely reusable low-level primitives | Product policy, UI, provider SDKs, OS policy, domain schemas or a global application service locator |
| Application Runtime / Harness | Evolve `kira-harness-core` into the one application runtime and Run authority | Admission, Run/Plan/Step lifecycle, turn coordination, checkpoints, approval pauses, cancellation/deadlines, idempotency, recovery and finalization | A second agent loop, duplicate scheduler, duplicate RunStore, domain-private persistence or provider-specific business rules |
| Chat / Conversation | A Rust Chat bounded context, initially modules where appropriate | Message/conversation use cases, context assembly, streaming semantics, history/search/transfer contracts and Chat persistence ownership | Memory/Emotion internals, UI state or Run execution state |
| Character / Session | Rust Character and Session contexts | Character identity/profile rules, explicit session binding, conversation association and per-character isolation | Active-tab inference, global mutable character selection or UI-owned identity authority |
| Memory | Existing `kira-memory-engine` | Long-term memory domain behavior, indexing/retrieval, character-scoped records, schema/recovery and its store | Chat transcript ownership, Emotion's private state or RunStore ownership |
| Emotion / Relationship | Existing `kira-emotional-engine` | Emotional state, relationship/learning rules, snapshots, events and its durable state | Chat/Memory store ownership, UI rendering or provider routing |
| Voice | Existing `kira-voice-runtime` and its text/transport adapters | Audio device/session lifecycle, ASR/TTS execution contracts, bounded PCM/work queues, voice routing and per-character voice profile application | A second microphone/speaker owner, Chat persistence or UI-specific policy |
| Vision / Perception / Game Mode | Rust Vision/Perception contexts and platform capture adapters | Consent and eligibility policy, foreground identity checks, freshness, frame budgeting, OCR/action policy and cancellation | Unbounded capture, hidden recording, UI-owned capture policy or durable raw-frame storage by default |
| Providers / Models | Rust provider/application policy with replaceable external adapters | Provider/model catalogue contracts, route selection, quota/cooldown policy, normalized errors, request budgets and usage accounting | Provider SDK ownership in the domain layer or credentials exposed to the UI |
| Research / Search / News / Skills / MCP | Rust application contexts with external protocol/network adapters | Source provenance, query planning, freshness, pagination, cancellation, installation policy and per-character behavior | Network SDKs as policy owners or arbitrary remote script execution |
| Tools / Kode / Capability execution | The one Runtime execution broker and typed capability contracts | Registry, argument validation, authorization, approval, provenance/taint, bounded execution, idempotency and audit | A second shell/tool dispatcher, unrestricted UI commands or direct domain-store mutation |
| Settings / Configuration | Rust Settings context plus secure-store/filesystem adapters | Typed keys/scopes, validation, atomic writes, protected secret references, migration and redacted import/export | Raw secrets in UI state, duplicate settings writers or ad hoc reads by unrelated domains |
| Diagnostics / Health | Runtime-owned diagnostics contracts and adapters | Correlation, health, lifecycle evidence, redacted logs and bounded metrics | Transcript/credential leakage or authority to bypass feature owners |
| Trusted recovery / activation | Existing `kse-supervisor` boundary | Independent integrity checks, trusted activation/recovery, deployment state and authenticated local control-plane IPC | Product Chat/Memory/Emotion policy, a second user-facing app runtime or unrestricted application DB access |

The exact split between crates and modules is deliberately not multiplied to make the workspace look more modular. Stable domain/lifecycle boundaries justify a crate; cohesive implementation with one owner may remain a module. KRP-010 must inspect the complete Cargo graph and public APIs before any crate split, rename or dependency migration.

### 3.3 Existing crate allocation

The following allocation is approved as the starting ownership map:

- `kira-core`: shared, domain-neutral primitives and contracts. Its current optional SQLite feature is subject to the KRP-010 dependency audit; domain-specific schemas and store policy must never move into the shared kernel.
- `kira-harness-core`: the existing Run-state and path-policy foundation evolves into the sole Runtime authority. Extend it; do not create another Harness/runtime crate or parallel orchestration loop.
- `kira-memory-engine`: retained as the Memory domain owner.
- `kira-emotional-engine`: retained as the Emotion/Relationship domain owner.
- `kira-voice-runtime` and `kira-voice-text`: retained as the Voice/audio and voice-text implementation owners. ASR, TTS and Live bridge/host crates are adapters around the shared Voice owner, not additional device owners.
- `kse-supervisor`: retained as an independently trusted recovery/activation boundary. Its process and authenticated IPC boundary must remain separate from product feature policy.
- One Tauri desktop binary crate under the canonical `ui/` workspace: the only product entry point and the sole composition root. It composes the Runtime and adapters; it does not duplicate their state or policy.

New Chat, Character, Session, Provider, Vision, Settings, Research and Diagnostics code begins in cohesive Rust modules behind stable contracts. A new crate is introduced only where KRP-010 establishes a justified dependency/lifecycle boundary. Python/PyO3 bridge crates currently present in the workspace are transitional compatibility adapters; they are not the final product transport or a license to require Python at runtime.

## 4. Dependency direction and ports/adapters

The dependency rule is **inward toward contracts and domain rules**:

```text
React / TypeScript
       |
       | versioned Tauri commands, events and streams
       v
Tauri transport adapters
       |
       v
ONE Rust composition root
       |
       v
Application Runtime / use cases
       |
       +------> Domain contexts (Chat, Character, Memory, Emotion, Voice,
       |         Vision, Providers, Research, Tools, Settings, Diagnostics)
       |                     |
       |                     v
       |              Domain/Core contracts
       |
       +------> Ports <------ Infrastructure adapters
                              (SQLite, filesystem, secrets, HTTP/provider SDKs,
                               audio devices, capture, Windows APIs, processes)
```

Rules:

1. Domain modules do not import React, Tauri, Qt, UI controllers, provider SDKs, concrete filesystem/network APIs or another domain's private store.
2. Application use cases depend on domain values and narrow ports. Ports express capabilities and typed failure semantics, not implementation details.
3. Infrastructure adapters implement ports and are composed once at the outer boundary. Adapters may depend inward on contracts; domain/application code must not depend outward on concrete adapters.
4. Tauri commands are thin, allowlisted transport adapters. They validate/decode the request envelope, call one use case, translate typed errors and return a bounded response. They contain no business policy or direct SQL.
5. React calls only the typed Tauri client. It cannot reach the database, filesystem, shell, provider SDK, secret vault or native device API directly.
6. Cross-domain behavior uses explicit application contracts/events. No domain imports another domain's internal module or writes its database.
7. The dependency graph must be acyclic. A dependency cycle is corrected at the contract/ownership boundary, not hidden behind a service locator.
8. Compatibility facades are temporary migration tools. Remove each when all callers have moved and its public contract is no longer needed.

### 4.1 Persistence and data ownership

Each domain remains the authority for its own durable data and schema. Chat history, Run/Plan/Step state, Memory, Emotion/Relationship, Settings and Supervisor recovery records must not be collapsed into one generic store. Reuse shared low-level SQLite/backup primitives where appropriate, but keep domain schemas, transactions, retention and migrations inside the owning context or its infrastructure adapter.

There must be one writer per data set. Migrations are versioned, transactional, idempotent, backed up, interruption-safe and reversible. A migration must not start a parallel writer or delete the previous owner before compatibility and rollback evidence exists. RunStore is only for execution lifecycle state; it is not a transcript, Memory, Emotion or Settings store.

### 4.2 Identity and event contracts

Every cross-boundary operation carries explicit, validated identity where relevant: `character_id`, `session_id`, `conversation_id`, `run_id`, `turn_id` and `invocation_id`. The active tab or current UI profile is never inferred as authority. Kira, Ren and Mika state, context, tools, memory, emotion, voice profiles and UI session state remain isolated.

One Runtime event authority publishes versioned, typed events. Queues and stream buffers are bounded; ordering and terminal-event semantics are explicit; subscribers are isolated from one another; long-running operations accept cancellation/deadlines. UI windows subscribe to scoped projections and cannot create another event bus or scheduler.

## 5. One composition root and runtime lifecycle

The Tauri desktop process creates one `KiraRuntime` at startup. The Tauri-managed application state holds shared handles to that runtime; multiple windows and pages call the same owner. No window, page, command handler or feature adapter constructs a second runtime or its own authoritative service graph.

Startup order:

1. Resolve the application data/configuration paths and initialize redacted diagnostics.
2. Construct infrastructure adapters and the shared Runtime once.
3. Open and validate domain-owned stores; run safe, versioned migrations and recover durable state before readiness.
4. Register domain modules and capabilities with explicit dependency order; fail closed if a required owner cannot start.
5. Register the typed Tauri command/event surface and then mark the application ready.
6. Start optional/background work only through the owning module lifecycle, with bounded workers and explicit cancellation handles.

Shutdown order:

1. Stop admitting new commands and new Runs.
2. Cancel or drain active work according to bounded deadlines; preserve checkpoints and do not replay non-idempotent side effects blindly.
3. Stop Voice, Vision/capture, process and other device/resource owners through their explicit lifecycle APIs.
4. Flush each domain's pending durable writes and diagnostics.
5. Stop modules in reverse dependency order, release adapters and close stores.
6. Finish the Tauri process shutdown only after the Runtime reports a terminal shutdown result; failures are observable and do not silently claim a clean shutdown.

There is one production scheduler/Run authority, one capability dispatcher, one authorization/approval policy, one application event authority and one device owner per exclusive device/session. `kse-supervisor` remains a separate trusted control plane and does not become a second product application runtime.

## 6. IPC, security and trust model

### 6.1 Tauri IPC

- Commands and events are explicitly allowlisted and versioned. Request/response/event schemas have stable versions and typed errors.
- Each command is associated with a defined capability and identity scope. Unknown commands, unsupported versions, invalid identifiers and invalid arguments fail closed.
- Progress and event streams are bounded, cancellable and scoped to the originating operation/session. Terminal results are emitted once.
- Commands never expose unrestricted filesystem, process, network, registry or database access to JavaScript.
- Tauri window capabilities follow least privilege. The canonical frontend uses bundled local assets, a restrictive Content Security Policy and no remotely loaded executable scripts.

### 6.2 Authorization and external actions

The Runtime's one capability execution broker is the sole authority for built-in, native, filesystem, process, MCP, plugin and UI-triggered actions. It validates schemas and bounds, checks authorization, enforces approval, records provenance/taint and audit metadata, applies deadlines/cancellation/idempotency and caps output. Frontend visibility is not authorization.

External web, document, clipboard, UI Automation and tool output is untrusted input. Provenance/taint follows data into later model/action decisions; an untrusted result cannot silently authorize a sensitive side effect. Risky or irreversible operations require the defined approval path. Denied/unknown authorization never falls back to permissive execution.

### 6.3 Secrets, data and diagnostics

- A `SecretStore`/credential port is the only application path to credentials. The Windows implementation uses a protected OS-backed store; the concrete backend is selected during implementation review without changing the domain contract.
- The UI receives only masked metadata, secret-presence state or an opaque reference. Raw credentials do not enter React state, events, normal logs, crash reports, screenshots or export files.
- Filesystem and process adapters enforce canonical path/workspace policy, regular-file constraints, bounded reads/writes, process time/output limits and explicit approval for sensitive operations.
- Provider/network adapters enforce endpoint policy, timeouts, response size limits, redirect policy and cancellation. The UI cannot submit arbitrary URLs as privileged fetch instructions.
- Correlation IDs and audit events record operation, owner, outcome and safe metadata; they do not contain transcript text, raw screen/audio content, secrets or unrestricted tool output.
- Trusted Supervisor IPC is authenticated and scoped. Application commands cannot forge trusted recovery evidence or mutate Supervisor-owned deployment state.

The final target is offline-capable for local application behavior. Network access is performed by approved Rust adapters, not by remote executable frontend resources.

## 7. Qt and Python retirement boundary

Qt/PySide6/QWebEngine/QWebChannel/QML is not part of the final production architecture. Python is not a required application runtime, composition root, policy engine, bridge process or durable state owner.

Migration is performed as vertical slices:

1. Identify the exact Qt/Python responsibility, callers, state, data and device/process ownership.
2. Implement the replacement in the correct target owner: Rust for domain/application/device logic, Tauri for native desktop capabilities and React for presentation.
3. Add and execute parity, failure, cancellation, lifecycle, security and data-compatibility tests for that slice.
4. Switch all production callers to the new owner.
5. In the **same task/commit**, delete the replaced Qt/Python implementation, its obsolete wiring, Qt-only tests/adapters and now-unused dependency/imports. A migrated feature never remains as a hidden fallback.
6. Verify zero production references to that slice and confirm unrelated unmigrated slices still work.

Shared Qt host infrastructure may remain only while a named, unmigrated capability still requires it. Record that caller and delete the shared host immediately after the final caller is migrated. KRP-064/067 are not permission to postpone feature-level deletion.

Python may remain only in developer-only tooling excluded from the shipped runtime, or a narrowly approved temporary migration adapter with a named owner, typed contract, data boundary and explicit retirement task. No Python process or virtual environment may be required to install, launch, operate, update or recover the final product. No permanent Python fallback is allowed.

Rollback is to a previously supported Tauri release/package with compatible data migration. It is not a switch back to the old Qt UI or Python service graph.

## 8. Rejected alternatives

| Alternative | Decision | Reason |
|---|---|---|
| Keep Qt/PySide6 as the permanent host or fallback | Rejected | Preserves two UI/lifecycle paths and prevents complete Qt retirement |
| Keep Python as the permanent application backend | Rejected | Leaves policy, state and lifecycle outside the single Rust owner and requires Python in the product runtime |
| Put React on top of QtWebEngine as the final host | Rejected | The existing bridge remains Qt/Python-dependent; Tauri/WebView2 is the selected host |
| Build a microservice/distributed-services architecture | Rejected | Adds deployment, IPC and failure complexity without a demonstrated scaling/operational requirement |
| Add a second Harness/runtime/scheduler/RunStore | Rejected | Splits admission, cancellation, recovery and authorization authority |
| Make a giant shared crate own all domain stores and policies | Rejected | Destroys bounded-context ownership and creates dependency concentration |
| Keep `ui/` packages and `ui-spike/` app as separate product frontends | Rejected | Produces duplicate build, lockfile, design and navigation ownership |
| Let React call databases, shell, filesystem or provider APIs directly | Rejected | Bypasses Runtime authorization, audit, identity scoping and typed contracts |

## 9. Decisions deliberately left to later evidence

The following are not architecture reversals; they are implementation details assigned to the named tracker tasks:

- **KRP-010:** exact Cargo crate graph, module-to-crate placement, public API audit, existing `kira-core` SQLite-feature disposition, bridge removal/migration order and exact dependency edges. Do not invent a crate split before the graph is inspected.
- **KRP-004:** canonical IPC schema syntax/generation, exact command/event names, wire encoding, version negotiation and compatibility fixtures.
- **KRP-005 and phase gates:** executable pre-migration baseline and regression counts.
- **KRP-030–035:** concrete Tauri plugin/native API choices, window/tray/permission implementation and signed package/update integration.
- **KRP-040–053:** consolidated frontend package graph, route migration, product-page behavior, visual/accessibility and rendering budgets.
- **KRP-060–069:** exact production Qt/Python deletion manifest and cutover proof.
- **KRP-080–085:** real data migration drills, security/fault suites, clean installation, supported Windows/WebView2/device/performance acceptance.

A later implementation task may refine a physical module/crate boundary when source evidence justifies it. It may not silently change the decisions in this ADR: one Rust application runtime, one React UI, one Tauri host, explicit ports, one authority per state/side effect, least-privilege IPC, per-slice legacy deletion and no required Python runtime.

## 10. Consequences and implementation constraints

Positive consequences:

- There is one source of truth for application state, authorization, orchestration and lifecycle.
- Domains can be tested independently and infrastructure can be replaced without moving business policy.
- UI and desktop host remain thin; character/session identity is explicit end to end.
- Existing Memory, Emotion, Voice and Supervisor implementations are reused rather than rewritten without evidence.
- Migration can proceed incrementally while preventing completed features from retaining legacy fallbacks.

Costs and constraints:

- The Runtime and Tauri IPC contracts must be designed and tested before broad UI/domain cutover.
- Current Python/Qt services must be mapped and migrated; the existing Tauri scaffold is not sufficient.
- Data ownership and migration compatibility require dedicated tests and backup/rollback procedures.
- Windows device, WebView2, tray, capture and shutdown behavior cannot be accepted by source inspection alone.
- The exact Cargo graph remains an evidence-driven KRP-010 deliverable, not an assumption embedded in this ADR.

## 11. Verification boundary for KRP-003

Source inspection was performed against `new-main` on 2026-12-08, including the current architecture document, active tracker, application bootstrap, feature registry, module lifecycle manager, dependency container, current Rust workspace manifests, existing domain crates, Tauri scaffold and UI inventory.

This is a documentation/architecture decision task. No application code, dependency manifest, runtime configuration or user data was changed by this ADR. No Rust/Python/frontend test, build, GitHub Actions workflow, Windows GUI test, WebView2 measurement, device test or runtime acceptance was run. Those checks remain assigned to the implementation and acceptance tasks above.

KRP-003 is complete when this record and the target architecture agree on all ownership and dependency decisions. Source-level consistency can be checked now; executable proof belongs to the later tracker gates.
