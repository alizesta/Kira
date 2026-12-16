# Consolidated Architecture Reference

> Consolidated from the architecture and platform design documents listed below. Original section headings and technical detail are retained; use the current as-built sections as authoritative and treat explicitly dated/historical material as decision history. Do not infer implementation from target-state proposals.


---

# Source: `docs/ARCHITECTURE.md`

# Kira — As-Built Architecture

**Source of truth:** `new-main` source tree, reviewed 2026-12-15.  
**Active plan:** [PROJECT_TRACKER.md](../PROJECT_TRACKER.md)  
**Approved target:** [Platform rebuild](PLATFORM_REBUILD_ARCHITECTURE.md) · [Unified Harness](KIRA_HARNESS_ARCHITECTURE.md)

This document describes the production composition visible in the current Rust/Tauri/React source. It is not a claim that every architecture target is complete or that the latest Windows build has passed.

## 1. Product composition

| Layer | Current implementation | Primary responsibility |
|---|---|---|
| Web UI | `ui/` | React/TypeScript presentation, navigation, interaction state, localization and feature clients. |
| Desktop host | `ui/src-tauri/` | Tauri 2 window lifecycle, WebView2, native plugins, OS integration and installer packaging. |
| Application Host | `rust/kira_host/` | Production composition root, IPC dispatcher, OS/persistence adapters, provider/device services and event delivery. |
| Application runtime | `rust/kira_app/` | Application use cases, lifecycle coordination, typed ports, settings and Memory/Emotion orchestration. |
| Shared Rust contracts | `rust/kira-core/` | Cross-crate IDs, clock/kernel primitives, credentials and shared contracts. The crate still contains concrete SQLite/telemetry utilities; their extraction is recorded as architectural debt, not treated as already complete. |
| UI/Core contract | `kira/ui_bridge/ui-bridge-v1.schema.json` | Canonical versioned command/event schema; generated TypeScript lives in `ui/src/bridge/contracts.ts`. |

The production desktop package is `ui/src-tauri/Cargo.toml` (`kira-desktop`). It depends on `kira-host`, `kira-app` and `kira-ipc`; the UI is built from the single `ui/` workspace. The former Qt/WebShell and Python application runtime are not the production entry point.

## 2. Runtime composition and request path

At startup, the Tauri entry point in `ui/src-tauri/src/main.rs` creates the data root, starts `kira_host::bootstrap::Host`, and keeps the non-thread-safe Application `Runtime` on the startup thread for its lifetime. The thread-safe `Arc<Host>` is registered as Tauri managed state. Host composition builds and starts the single Application Runtime, registers the service handlers and adapters, and retains the dispatcher and event hub.

The normal request path is:

`React feature client → typed bridge call → Tauri command → Host dispatcher → application use case / domain port → owning adapter or store → typed response`.

The canonical command schema is `kira/ui_bridge/ui-bridge-v1.schema.json`. Run `npm run contracts:generate` from `ui/` after intentional schema changes; `npm run contracts:check` verifies generated TypeScript parity.

The current Tauri command `kira_host_dispatch` calls `Host::handle` synchronously. This is a known main-thread responsiveness issue tracked as BUG-030; it must not be described as already asynchronous. Event forwarding is also a known follow-up: the current Tauri forwarder polls the Host event queue at a fixed interval, tracked as BUG-031.

## 3. Rust workspace and ownership

The Rust workspace is declared in `rust/Cargo.toml`. Its major product areas include:

- `kira_host`: production composition and outer adapters.
- `kira_app`: use cases, lifecycle and injected application services.
- `kira-ipc`: command/event envelopes, validation and dispatcher contracts.
- `kira_chat`: Chat request coordination, streaming and queue contracts.
- `kira_providers`: provider definitions, guarded transport and credential-facing interfaces.
- `kira_voice_runtime`, `kira_voice_live_bridge`, `kira_voice_text`, ASR host/protocol crates: local and live voice runtime boundaries.
- `memory_engine` and `emotional_engine`: separate long-term Memory and character Emotion domains.
- `kira_news`: guarded News feed processing.
- `kira_kode`: workspace file operations and code/tool capabilities.
- `kira_harness_core` and `kira_capability`: execution authority, capability and approval primitives.
- `kira_research`: a workspace/default-member crate whose product registration and ownership remain under review (BUG-028).
- `kse-supervisor`: independent prototype workspace member, excluded from Rust `default-members`; it is not a second production runtime.

The Application Runtime is the lifecycle owner. Domain crates must not create a second application runtime, duplicate store or parallel scheduler. Host owns concrete platform and storage adapters; UI talks through the versioned bridge rather than reaching into Rust internals.

## 4. Persistence and data ownership

Chat transcript persistence is owned by `SqliteChatStore` in `rust/kira_host/src/sqlite_store.rs`; it owns the legacy-compatible schema, transactional turn operations and bounded history paging/export. Memory owns its per-character stores and backfill watermark; Chat remains the transcript source of truth. Emotion owns its separate per-character journal/checkpoint store. Settings persistence and the OS credential adapter are composed by Host around Application ports. These stores are intentionally not collapsed into one database or one mutable state owner.

The current code includes recovery, backup and retention policies, but OS-specific durability, Credential Manager migration and owner-machine data acceptance still have separate gates in the tracker. Never infer user-data migration success from unit tests alone.

## 5. Approved target versus current limitations

The approved target is one React UI, one Tauri desktop host, one Rust application core and one Harness run authority. These are architectural constraints, not permission to claim all extraction work is complete.

Known gaps explicitly retained in the current tracker include:

- Synchronous Host dispatch and polled event forwarding (BUG-030/031).
- Research product registration and the ownership of safe fetch/network policy (BUG-028).
- Concrete SQLite/telemetry infrastructure still present in the shared core crate (BUG-029/042).
- Large cohesive modules with extraction work recorded under BUG-032–043.
- Windows Credential Manager migration and full end-to-end regression evidence (SEC tasks and OPT-040).

Historical Python/PySide6 architecture records remain available for migration context. They are not authoritative for current paths, crate names or ownership. See [Architecture Master](ARCHITECTURE_MASTER.md), [Module Ownership](MODULE_OWNERSHIP.md) and [Architecture Roadmap](ARCHITECTURE_ROADMAP.md) for dated historical snapshots.

## 6. Verification boundary

Source presence, a commit, and a test definition are not test results. Record separately whether Rust tests ran, UI contracts/typecheck/tests ran, the Windows NSIS installer built, and the owner-machine desktop/audio/credential/data migration checklist passed. The active tracker is the sole status record.


---

# Source: `docs/ARCHITECTURE_FA.md`

# معماری پیاده‌سازی‌شدهٔ Kira

**مرجع وضعیت موجود:** درخت کد شاخهٔ `new-main`، بازبینی‌شده در ۱۵ دسامبر ۲۰۲۶.  
**برنامهٔ فعال:** [PROJECT_TRACKER.md](../PROJECT_TRACKER.md)  
**معماری هدف مصوب:** [بازسازی پلتفرم](PLATFORM_REBUILD_ARCHITECTURE.md) · [Harness یکپارچه](KIRA_HARNESS_ARCHITECTURE_FA.md)

این سند ترکیب فعلی محصول را بر اساس کد Rust/Tauri/React توصیف می‌کند. وجود معماری هدف به معنی تکمیل همهٔ بخش‌ها یا موفقیت آخرین بیلد ویندوز نیست.

## ۱. ترکیب محصول

| لایه | پیاده‌سازی فعلی | مسئولیت اصلی |
|---|---|---|
| رابط وب | `ui/` | نمایش React/TypeScript، ناوبری، وضعیت تعامل، بومی‌سازی و Clientهای قابلیت‌ها. |
| میزبان دسکتاپ | `ui/src-tauri/` | چرخهٔ پنجره در Tauri 2، WebView2، افزونه‌های Native، یکپارچگی سیستم‌عامل و بسته‌بندی Installer. |
| Host برنامه | `rust/kira_host/` | نقطهٔ ترکیب Production، Dispatcher مربوط به IPC، Adapterهای سیستم‌عامل و Persistence، سرویس‌های Provider/Device و تحویل Event. |
| Runtime برنامه | `rust/kira_app/` | Use Caseها، هماهنگی Lifecycle، Portهای تایپ‌شده و هماهنگی Settings و Memory/Emotion. |
| قراردادهای مشترک Rust | `rust/kira-core/` | شناسه‌ها، Clock/Kernel، Credentialها و قراردادهای مشترک. ابزارهای Concrete مربوط به SQLite/Telemetry هنوز در این Crate وجود دارند و استخراجشان بدهی معماری ثبت‌شده است. |
| قرارداد UI/Core | `kira/ui_bridge/ui-bridge-v1.schema.json` | Schema مرجع و نسخه‌دار Command/Event؛ TypeScript تولیدشده در `ui/src/bridge/contracts.ts` قرار دارد. |

بستهٔ دسکتاپ Production در `ui/src-tauri/Cargo.toml` با نام `kira-desktop` تعریف شده و به `kira-host`، `kira-app` و `kira-ipc` وابسته است. UI از Workspace واحد `ui/` ساخته می‌شود. Qt/WebShell و Runtime برنامهٔ Python مسیر اجرای Production نیستند.

## ۲. ترکیب Runtime و مسیر درخواست

در زمان شروع، ورودی Tauri در `ui/src-tauri/src/main.rs` مسیر داده را آماده و `kira_host::bootstrap::Host` را اجرا می‌کند. Runtime غیر Thread-safe برنامه در Thread شروع‌کننده و برای تمام طول عمر برنامه نگه داشته می‌شود؛ `Arc<Host>` که برای مدیریت Tauri ثبت می‌شود، وضعیت Thread-safe میزبان را نگه می‌دارد. Host، Runtime واحد برنامه را می‌سازد و شروع می‌کند و Handlerها و Adapterها را ثبت می‌کند.

مسیر معمول درخواست چنین است:

`React Feature Client → Typed Bridge Call → Tauri Command → Host Dispatcher → Application Use Case / Domain Port → Adapter یا Store مالک → Typed Response`

Schema مرجع Commandها و Eventها در `kira/ui_bridge/ui-bridge-v1.schema.json` قرار دارد. پس از تغییر عمدی Schema، از داخل `ui/` فرمان `npm run contracts:generate` اجرا می‌شود و `npm run contracts:check` برابری TypeScript تولیدشده را کنترل می‌کند.

فرمان فعلی Tauri با نام `kira_host_dispatch`، متد `Host::handle` را به‌صورت Synchronous صدا می‌زند. این یک گلوگاه شناخته‌شدهٔ پاسخ‌گویی Main Thread و در BUG-030 ثبت شده است؛ نباید آن را Async یا رفع‌شده توصیف کرد. Forward کردن Eventها نیز هنوز با Polling ثابت انجام می‌شود و در BUG-031 ثبت شده است.

## ۳. Workspace Rust و مالکیت

Workspace در `rust/Cargo.toml` تعریف شده است. بخش‌های مهم محصول عبارت‌اند از:

- `kira_host`: ترکیب Production و Adapterهای بیرونی.
- `kira_app`: Use Caseها، Lifecycle و سرویس‌های Application تزریق‌شونده.
- `kira-ipc`: Envelopeهای Command/Event، اعتبارسنجی و قرارداد Dispatcher.
- `kira_chat`: هماهنگی درخواست Chat، Stream و Queue.
- `kira_providers`: تعریف Provider، Transport محافظت‌شده و رابط‌های Credential.
- `kira_voice_runtime`، `kira_voice_live_bridge`، `kira_voice_text` و Crateهای ASR: مرزهای اجرای صدای محلی و زنده.
- `memory_engine` و `emotional_engine`: دامنه‌های مجزای حافظهٔ بلندمدت و Emotion کاراکتر.
- `kira_news`: پردازش Feedهای News با کنترل دسترسی شبکه.
- `kira_kode`: عملیات فایل Workspace و قابلیت‌های کدنویسی/ابزار.
- `kira_harness_core` و `kira_capability`: Primitiveهای اجرای کنترل‌شده، Capability و Approval.
- `kira_research`: Crate عضو Workspace و default-members است؛ اتصال آن به مسیر Production و مالکیت Safe Fetch هنوز در BUG-028 بررسی می‌شود.
- `kse-supervisor`: عضو مستقل Workspace است اما از `default-members` کنار گذاشته شده؛ Runtime دوم Production نیست.

Application Runtime مالک Lifecycle است. Crateهای Domain نباید Runtime برنامه، Store یا Scheduler موازی بسازند. پیاده‌سازی Concrete سیستم‌عامل و Persistence در Host قرار می‌گیرد؛ UI فقط از قرارداد نسخه‌دار Bridge استفاده می‌کند.

## ۴. مالکیت Persistence و داده

مالک Transcript چت، `SqliteChatStore` در `rust/kira_host/src/sqlite_store.rs` است؛ این بخش Schema سازگار با نسخهٔ قبلی، عملیات تراکنشی Turn و Paging/Export محدودشده را مدیریت می‌کند. Memory مالک Store و Watermark جداگانهٔ هر شخصیت است و Chat مرجع اصلی Transcript باقی می‌ماند. Emotion Journal و Checkpoint مجزای هر شخصیت را نگه می‌دارد. Persistence تنظیمات و Adapter Credential سیستم‌عامل در Host و بر اساس Portهای Application ترکیب می‌شوند. این Storeها عمداً در یک Database یا یک مالک State ادغام نشده‌اند.

کد فعلی Recovery، Backup و Retention دارد، اما پایداری مخصوص سیستم‌عامل، مهاجرت Credential Manager و پذیرش داده روی دستگاه مالک هنوز Gate مستقل دارند. موفقیت Unit Test را معادل موفقیت مهاجرت دادهٔ واقعی تلقی نکنید.

## ۵. معماری هدف در برابر محدودیت‌های فعلی

هدف مصوب شامل یک UI مبتنی بر React، یک Host مبتنی بر Tauri، یک Core مبتنی بر Rust و یک مرجع اجرای Harness است. این‌ها قید معماری هستند، نه مدرک تکمیل همهٔ Extractها.

شکاف‌های فعلی ثبت‌شده در Tracker عبارت‌اند از:

- Dispatch هم‌زمان Host و Polling برای Eventها (BUG-030/031).
- اتصال Research به Product و مالکیت Safe Fetch/Network Policy (BUG-028).
- باقی‌ماندن ابزار Concrete SQLite/Telemetry در Shared Core (BUG-029/042).
- ماژول‌های بزرگ و کار استخراج مسئولیت‌ها در BUG-032 تا BUG-043.
- مهاجرت Windows Credential Manager و شواهد کامل Regression انتهابه‌انتها (تسک‌های SEC و OPT-040).

اسناد Python/PySide6 برای زمینهٔ مهاجرت حفظ شده‌اند، اما برای مسیرها، نام Crateها و مالکیت فعلی مرجع نیستند. [Architecture Master](ARCHITECTURE_MASTER.md)، [Module Ownership](MODULE_OWNERSHIP.md) و [Architecture Roadmap](ARCHITECTURE_ROADMAP.md) Snapshotهای تاریخی تاریخ‌دارند.

## ۶. مرز تأیید

وجود Source، Commit یا تعریف Test به معنی اجرای Test نیست. باید اجرای تست Rust، قراردادها/typecheck/test رابط، ساخت Installer ویندوز و پذیرش دستی Desktop/Audio/Credential/Data Migration جداگانه گزارش شوند. Tracker فعال تنها مرجع وضعیت کارهاست.


---

# Source: `docs/ARCHITECTURE_MASTER.md`

# KIRA ARCHITECTURE MASTER ROADMAP

**Historical snapshot — not the current as-built source.** Use [the current Rust/Tauri architecture](ARCHITECTURE.md) and the [active root tracker](../PROJECT_TRACKER.md). The following material is retained as a dated Python/PySide6 migration baseline.

> **Migration-baseline notice (2026-12-08):** This document describes the former Python/PySide6 implementation and remains useful as a map of existing behavior during migration. It is not the final architecture. The approved target is [one Rust application core + one React Web UI + Tauri/WebView2](PLATFORM_REBUILD_ARCHITECTURE.md), tracked in [the active platform rebuild tracker](../PROJECT_TRACKER.md). The final product contains no Qt/PySide6 UI, legacy widget screen or required Python application runtime.


**Historical snapshot date:** 2026-11-19  
**Current synchronization:** 2026-12-01; reviewed `new-main` HEAD `33d17f440385ce6f3ab9e80b33606d4759abe6ab`. Historical audit dates, counts and branch-specific notes below remain unchanged.  
**Merged application-architecture deltas (2026-11-24 snapshot):** PRs #239 (startup deferral), #240 (topic-scoped tool schemas), #243 (inactive Session/service deferral), and #246 (Chat/UI import boundaries, history facade and SQLite schema manager) were recorded as merged at that snapshot.  
**Historical pending-acceptance note (2026-11-24):** PR #248 (idle avatar/render and worker-import optimization) and PR #250 (lazy voice settings toggle guard) were open at that snapshot. This is not a statement of their current PR status. Their tests and Windows runtime/CPU/memory measurements were not accepted in that historical record. Workflow jobs with empty step lists are infrastructure failures, not test passes.
**Repository:** `alizesta/Kira`  
**Base branch:** `new-main`  
**Historical source baseline SHA:** `0a84bbdc3d47afb1728ff314a056b49e6e56848b`  
**Historical evidence:** TASK 015 static audit; TASK 013+014 integration PR #48; TASK 017–020 source work and handoff; source at the historical baseline SHA; and PR #98 (merge commit `0a84bbdc3d47afb1728ff314a056b49e6e56848b`) correcting stale Chat event test contracts and CI path filters.  
**Verification boundary:** Source and documentation were statically inspected. PR #98 merged the stale Chat event test-path/assertion fixes and added the test file to the lifecycle workflow path filter. Its GitHub Actions jobs still completed without an assigned runner (`runner_id=0`, `steps=[]`) and logs were unavailable (`BlobNotFound`). No Python test, import, compile or desktop runtime pass is claimed from those jobs.

> This is the canonical detailed architecture reference, linked from the root `ARCHITECTURE.md` index. It distinguishes the repository state observed at this snapshot from the desired migration direction. A planned boundary is not evidence that the boundary is already implemented.

## 1. Executive architecture summary

Kira is a modular-monolith PySide6 desktop application. The Python entry point (`kira/main.py`) delegates to the single production Composition Root (`kira/ui/bootstrap.py`), which constructs the dependency container, shared EventBus, typed Chat event publisher and ModuleManager, registers the application service/factory graph through `kira/app/feature_modules.py`, and injects those services into the desktop composition. The application and Chat layers remain toolkit-independent; Qt worker/signal/device translation lives in `kira/ui/application_adapters.py`, behind explicit ports. The production window is a thin `QMainWindow` shell composed with eight window-scoped Feature Controllers. `FeatureControllerRegistry` owns controller membership and Qt event routing, while `WindowPresentationContext` exposes allowlisted state, services, adapters and views; arbitrary MainWindow attribute forwarding has been removed. The 5,634-line legacy `kira/oldmain.py` and its 322 MainWindow methods have been removed from the runtime. Chat and Voice application composition receives typed ports rather than a concrete MainWindow. Qt orchestration, worker/resource lifecycle, dialogs and rendering stay in the owning UI controllers; application policy stays in injected services.

The Chat domain is the most clearly separated feature area. All fourteen Chat task modules are present on `new-main` after PR #48 merged TASK 013 and TASK 014 together. The Chat core services are designed to be Qt-free and communicate through injected contracts. Persistence remains the durable storage boundary. Runtime Session state is separate from durable Conversation state. The EventBus broadcasts notifications; it is not a general-purpose service-call router. ToolAgent's transient caches, permission taint/grants, confirmations, cancellation and task-control bookkeeping are isolated by character Session. WebIntel's resumable research data is persisted in a per-character namespace, and its process-wide worker cancellation facade is activated for only one serialized research owner at a time. Brain reply hints, turn counters and Reflection rate limits are also per character; the legacy Kira brain file remains backward-compatible, while the optional Memory Writer cursor remains global to the shared history stream.

The ModuleManager and DependencyContainer are used by Bootstrap to register the application-wide service/factory graph, including Memory, Mood, Character Profile, Chat History, Conversation Lifecycle/Organization/Search/Transfer, Web Search, Shared Skills, Game Mode, Provider, Coding Agent, Runtime Settings, Vision, Chat, Session and Voice. Concrete Chat/Session/Voice runtime instances and Qt-bound workers remain window-scoped where their callbacks and resource lifetimes require it; they are not converted into application-wide singletons.

## 2. Evidence and status interpretation

TASK 015 audited TASK 001–014 against `new-main` at `b5d386fac1423b1b0cd07199426aef4f214e4d97`. Its final recorded counts were **12 DONE / 2 PARTIAL / 0 NOT DONE / 0 BLOCKED / 0 UNVERIFIED**, with a decision of **NOT READY FOR TESTING**. TASK 010 was corrected to DONE after its production wiring was traced through `MainWindow.__init__ → _install_chat_commands() → ChatApplicationService.set_command_registry()`.

At the audit snapshot, TASK 013 and TASK 014 were PARTIAL because their branches had not yet reached `new-main`. They were subsequently integrated together by merged PR #48. The current `new-main` HEAD is the merge commit above, and the two modules and their shared event/public exports are present in the current tree. This is a post-audit integration delta; it does **not** rewrite the historical TASK 015 counts or constitute runtime acceptance.

The original NOT READY FOR TESTING decision is retained as the historical audit result. The PR merge resolves its stated integration blocker. The subsequent source delta implements the missing Session application orchestration and the main Provider/Vision/Coding Agent/Runtime Settings/Character policy boundaries on `new-main`; this updates source status only, not runtime acceptance. No test or compile pass is claimed because GitHub Actions did not assign a runner.

Status labels in this document:
- **Implemented / statically present:** source and contracts exist in the inspected branch.
- **Partial:** an implementation exists, but a stated integration or architecture boundary is incomplete.
- **Not established:** no implementation was confirmed in the inspected source; do not infer it from a roadmap item.
- **Runtime unverified:** static evidence is insufficient to claim behavior under real execution.

### 2.1 Current synchronization delta — 2026-11-19

- The current `new-main` baseline for this document is `0a84bbdc3d47afb1728ff314a056b49e6e56848b`.
- PR #98 is merged. It updates `tests/test_chat_events.py` to inspect the current `ChatApplicationService.submit_message()` event publication contract and points the composition-root source assertion at `kira/ui/bootstrap.py`. It also includes that test file in the Chat Session Lifecycle workflow path filter.
- The PR's follow-up workflow executions still produced failed jobs with empty step lists and no retrievable logs. This is an infrastructure/runner execution failure signal, not evidence that the test assertions passed or failed at runtime.
- `kira/ui/bootstrap.py` is the only production Qt Composition Root. Older statements in historical documents that name `kira/app/bootstrap.py` are superseded and must not be used as current architecture facts.

### 2.2 Historical startup deferral implementation snapshot — 2026-11-23 (subsequently merged as PR #239)

- Implementation branch: `codex/startup-lazy-loading-2026-11-23`, created directly from `new-main` at `3d69726aee718c2405d51bd1f4cf9785b44fe5ee`; this line records the pre-merge state; the change was subsequently merged by PR #239.
- The tool package now exposes public components lazily. Importing `kira.tools.protocol` no longer imports `ToolAgent`, the built-in tool registry, Windows app catalog, or Hybrid AI provider implementation as package side effects. `ThinkFilter` is owned by provider-neutral `kira/think_filter.py`.
- Bootstrap supplies a `LazyToolAgent` facade instead of importing/constructing the agent before showing the window. ToolAgent/registry, app-catalog warm-up and MCP installation are deferred; explicit task-history clearing still realizes the owner so durable history is not skipped.
- Settings tabs retain stable indexes and navigation but replace eager page construction with first-visit builders. Piper warm-up, MusicWatcher and provider model-catalog refresh are also deferred until after initial display or until the relevant page/capability is requested.
- Focused tests are added in `tests/test_startup_deferred_loading.py`. No Python test, compile/import suite, Windows GUI run, startup timing or RAM measurement is claimed for this branch; acceptance remains pending runtime evidence.

### 2.3 Historical topic-scoped tool schema snapshot — 2026-11-23 (subsequently merged as PR #240)

- Implementation branch: `codex/tool-schema-pruning-2026-11-23`, stacked on `codex/startup-lazy-loading-2026-11-23`; this was the pre-merge status recorded when the implementation branch was inspected.
- `ToolPlan.categories` remains the wider runtime/safety availability set. The new `schema_categories` is the model-visible scope used for both native function schemas and the text tool catalog. Auto mode exposes the categories detected in the current request; tools tagged with multiple categories are included when any selected category matches. Explicit Always mode retains all categories.
- Unknown wording stays on the compact capability index regardless of native-function support. The local tool catalog is restored only after explicit model escalation; external MCP/Agent capability groups remain opt-in.
- Registry adds explicit selected-category projections where an empty selection returns no tools. ToolAgent enforces that per-session scope again before dispatch, so unexposed registered tools are denied before handlers run. Competitive Safe applies its web-only intersection to both scopes.
- Regression cases are added to `tests/test_task_triage.py`. Python tests, live provider calls, token/latency measurements and Windows runtime are not executed or claimed in this source review.

### 2.4 Current synchronization — 2026-11-23

The following source changes are now merged into `new-main` and supersede the pre-merge status in sections 2.2–2.3:

- **PR #239 — startup deferral:** lazy ToolAgent facade and tool exports, first-visit settings pages, delayed Piper/MusicWatcher/provider-catalog work, and deferred app-catalog/MCP setup.
- **PR #240 — topic-scoped tool schemas:** Auto mode projects request-relevant categories into native function schemas and text catalogs; selected scope is enforced centrally before a tool handler executes. Always mode and explicit MCP/Agent opt-in remain intact.
- **PR #243 — Session/service deferral:** inactive character Sessions and their routers/views/history are created on selection; optional Web Search, Skills, conversation services and ToolAgent are deferred; task status checks use a lightweight store.
- **PR #246 — architecture stabilization:** lazy Chat package exports and feature-controller factories; optional service imports remain cold; Chat history/conversation lifecycle delegates through `ChatHistoryFacade`; additive SQLite schema creation/backfill belongs to `SqliteSchemaManager`; startup phase/memory telemetry is recorded in `DATA_DIR/logs/startup-performance.jsonl`.

**Follow-up implementation status:** the idle-avatar and deferred-worker-import patch originally prepared as PR #248 was reapplied on the current `new-main` base in PR #252. It adds visibility-aware avatar cadence (60 FPS visible / 5 FPS hidden), shared avatar transform caching, mood-indicator caching and deferred worker imports. The lazy voice-toggle guard originally proposed in PR #250 is carried on the current base in PR #253. It updates the main voice button immediately and synchronizes the settings checkbox only after that page/control exists, restoring each widget's prior signal-blocking state. Regression tests cover unopened, initialized and partially initialized page states. Executable Qt/runtime acceptance is still pending; the avatar timer policy alone does not establish real CPU savings.

**Verification boundary:** source changes and regression tests are present, but the associated GitHub Actions jobs inspected for these changes completed without executable steps/logs. No full Python suite, Qt desktop smoke test, target-Windows startup/RAM baseline or measured CPU improvement is claimed. See `docs/STARTUP_PERFORMANCE.md` for the required measurement protocol.

### 2.5 Companion bubble and Tray shutdown synchronization — 2026-11-24

- CompanionBubble is a transient preview surface beside the avatar: passive mode renders only the newest chat item and expires after 10 seconds. The avatar's pencil control opens the composer; Escape closes the composer and restores the timed preview.
- Tray Exit follows a two-stage Qt lifecycle. The initial close request starts cancellation and worker draining while retaining the Tray entry point. _exit_application hides Tray and ends the event loop only after closeEvent accepts the close. An ignored close must leave the process recoverable.
- The bubble's session marker prefers the Session's native session_id, with a legacy fallback to (cid, conversation_id). Lifecycle checks and history restoration share this helper.
- tests/test_companion_tray_shutdown_contracts.py guards shutdown ordering, the Escape shortcut, preview expiry and legacy identity without importing Qt. These are source-level regression checks; real PySide6 and Windows Tray interaction remains runtime-unverified.

## 3. High-level architecture

```mermaid
flowchart TD
    Entry["kira/main.py<br/>entry point"] --> Boot["kira/ui/bootstrap.py<br/>composition root"]
    Boot --> DI["DependencyContainer"]
    Boot --> Bus["EventBus"]
    Bus --> Publisher["ChatEventPublisher"]
    Boot --> Modules["ModuleManager"]
    Modules --> Services["Memory / Mood / Character / Chat History services"]
    Boot --> Sessions["SessionManager"]
    Boot --> Factory["Chat service factory"]
    Factory --> ChatApp["ChatApplicationService"]
    Boot --> Window["Thin MainWindow + 8 Feature Controllers"]
    Window --> ChatApp
    Window --> UI["kira/ui pages, components, dialogs, workers"]
    ChatApp --> ChatCore["Coordinator / Context / Response / Attachments / Commands"]
    ChatApp --> Persistence["ChatPersistence / SQLite repository"]
    ChatCore --> Search["Search & Retrieval"]
    ChatCore --> Transfer["Export & Import"]
    ChatCore --> Lifecycle["Conversation Lifecycle"]
    ChatCore --> Organization["Conversation Organization"]
    Publisher -. "notifications" .-> Bus
```

The diagram is a bounded view of the production startup and Chat composition. It does not imply that every capability in the repository is registered with ModuleManager or that all MainWindow policy has moved into services.

### 3.1 Application entry and composition

| Element | Current responsibility | Status / boundary |
|---|---|---|
| `kira/main.py` | Exposes `main()`, imports and calls `run_application()`; retains a lazy compatibility export of `MainWindow` from `kira.ui.main_window`. | Implemented thin entry point; compatibility export remains. |
| `kira/ui/bootstrap.py` | Creates QApplication, dependency container, EventBus, ChatEventPublisher, ModuleManager, required services, SessionManager, Chat and Session factories, Provider/Vision/Coding Agent/Runtime Settings services, WebSearch/Voice/Game Mode services and MainWindow; connects shutdown. | Actual Composition Root. |
| `kira/app/dependency_container.py` | Instance/factory registration, lazy resolution and unregister. | Implemented; explicit DI container, not proof that every dependency uses it. |
| `kira/app/module_manager.py` | Module registration, dependency ordering, start/stop/enable/disable/unregister/dispose and failure isolation. | Implemented engine; production service/factory graph is registered through `kira/app/feature_modules.py`. |
| `kira/app/event_bus.py` | In-process publish/subscribe notifications and typed event delivery support. | One shared application bus. |
| `kira/ui/main_window.py` + `main_window_composition.py` + eight Feature Controllers + `window_presentation_context.py` | Thin QMainWindow shell, explicit controller registry, strict presentation namespaces, and Qt/widget composition. | Eight window-scoped controllers own presentation workflows; application policy stays in injected services; no generic host attribute forwarding. |

Bootstrap registers the complete application service/factory graph through `register_application_modules()` and `ModuleManager`, including Memory, Mood, Characters, Chat History, Conversation Lifecycle/Organization/Search/Transfer, Web Search, Shared Skills, Game Mode, Provider, Coding Agent, Runtime Settings, Vision, Chat, Session and Voice. It starts the registered modules before constructing the window, rejects any module that does not reach STARTED, injects the resolved services and retains the container, bus, publisher, SessionManager and ModuleManager on the window for application lifetime. The Chat factory receives the shared Chat History persistence adapter and ChatEventPublisher; the Session factory shares the publisher and is injected with SessionManager plus ChatApplicationService. `WebSearchApplicationService` is injected into MainWindow and owns search-provider/query/request/evidence policy. `VoiceApplicationService` is injected through a factory and owns microphone worker lifecycle, speech/stream/file-playback delegation and wake/sleep/stop transcript decisions. `GameModeApplicationService` owns capability permissions, command restrictions, and game-audio alert classification/cooldowns. Speaker and Listener remain injected device adapters; Qt signals and UI presentation remain at the UI boundary.

### 3.2 Capability inventory

| Capability | Current source/owner evidence | Current status |
|---|---|---|
| Chat | `kira/chat/*`, `kira/app/chat_composition.py` | Fourteen task boundaries statically present; see module matrix. Runtime not verified. |
| Persistence | `kira/chat/persistence.py`, Chat History service adapter, existing SQLite storage | Chat durable storage boundary exists. Other legacy stores still exist; do not assume all application data has migrated here. |
| Characters | `kira/services/character_service.py`, `kira/characters`, CharactersPage | CharacterProfileService owns profile create/update/delete, preference/resource normalization and personality mutation; UI renders forms and coordinates Qt pages/session changes. |
| Memory | `rust/memory_engine`, `kira/services/memory_service.py`, `kira/memory_migration.py`, `kira/evidence_memory_embeddings.py`, `kira/memory.py` | Rust is the sole long-term memory authority for per-character storage, extraction, evidence policy, retrieval, prompt blocks, lifecycle and recovery. The Python MemoryServiceAdapter is the only consumer-facing contract; migration is read-only, embeddings are provider-only, and `kira/memory.py` remains chat-history compatibility only. ModuleManager stops Memory after its consumers; shutdown drains workers and requests a verified per-character native checkpoint/backup. Owner runtime acceptance remains pending. |
| Voice | `kira/core/interfaces/voice_service.py`, `kira/app/voice_application.py`, `kira/app/voice_composition.py`, `kira/voice.py`, `kira/listener.py`, `kira/local_voice.py` | `VoiceApplicationService` implements the VoiceService contract; owns microphone lifecycle, speech/stream/file playback delegation and wake/sleep/stop transcript policy. Speaker/Listener are injected device adapters; Qt signal relay and presentation remain in MainWindow. |
| Avatar & emotion | `kira/face.py`, `kira/vrm_avatar.py`, `kira/companion.py`, `kira/emotion/*`, `kira/body.py`, `kira/rig.py` | Rendering/emotion capability exists; not an independently managed application module. |
| Tools & commands | `kira/tools/*`, `kira/actions.py`, `kira/chat/commands.py`, `kira/chat/command_adapters.py` | Chat command registry/adapter contracts exist and are installed by MainWindow; general tool execution remains in capability/legacy integration code. |
| Coding Agent | `kira/app/coding_agent_application.py`, `kira/chat_code.py`, `kira/auto_agent.py`, `kira/code_agent.py` | CodingAgentApplicationService owns eligible handoff, attachment bypass and stop delegation; the existing execution engine and its UI/worker adapters remain separate. It is not a ModuleManager feature module. |
| Game Mode & game audio | `kira/app/game_mode_application.py`, `kira/game_audio_policy.py`, `kira/game_mode_policy.py`, `kira/game_audio.py` | `GameModeApplicationService` owns profile permissions, command restrictions and game-audio alert/cooldown policy; the loopback worker remains a Qt/device adapter. |
| Web Research | `kira/app/web_search.py`, `kira/websearch.py`, `kira/webintel/*`, discovery/search adapters | `WebSearchApplicationService` owns provider credentials, follow-up rewriting, web/image options and evidence merging. SearchWorker lifecycle and result presentation remain in the UI adapter. |
| Vision | `kira/app/vision_application.py`, `kira/vision_pipeline.py`, `kira/vision_ocr.py` | VisionApplicationService owns capture eligibility, cadence/frame gating, duplicate-result suppression and result policy; Qt screen capture, timers and workers remain UI adapters. It is injected directly, not ModuleManager-managed. |
| UI | `kira/ui/pages`, `components`, `dialogs`, `workers.py`, `main_window.py`, `main_window_composition.py`, eight controller modules, `feature_controller_registry.py`, and `window_presentation_context.py` | MainWindow is a thin QMainWindow shell. Eight feature controllers have explicit registry ownership and share only allowlisted state/services/adapters/views; ChatSession carries per-session request/worker state. Qt widget state, worker/timer lifecycle, dialogs and response rendering remain at the UI boundary. |
| Shared Skills | `kira/skills/registry.py`, `kira/skills/service.py`, `kira/app/shared_skills_application.py`, `kira/ui/pages/skills_page.py`, `docs/SHARED_SKILLS.md` | Shared installable Skills registry/service and application/UI integration are present in this source baseline; installation and cross-character enablement have focused regression coverage, while runtime acceptance remains pending. |

## 4. Chat architecture

The fourteen Chat modules and their public contracts are indexed in [MODULE_OWNERSHIP.md](MODULE_OWNERSHIP.md). Their intended production flow is:

```mermaid
flowchart TD
    UI["MainWindow / UI intent"] --> App["ChatApplicationService"]
    App --> Session["SessionManager<br/>runtime Session identity"]
    App --> Coord["ChatCoordinator<br/>per-session FIFO"]
    Coord --> Adapter["Injected provider dispatch adapter"]
    Adapter --> Provider["Provider worker / callbacks"]
    Provider --> Handler["ResponseHandler"]
    App --> Context["ContextBuilder"]
    Context --> Provider
    App --> Persist["ChatPersistence"]
    Persist --> DB[("SQLite repository")]
    App --> Attach["AttachmentManager / content processor"]
    App --> Commands["CommandRegistry / adapters"]
    App --> Search["ChatSearchService"]
    App --> Transfer["ChatTransfer"]
    App --> Life["ConversationLifecycleService"]
    App --> Org["ChatOrganizationService"]
    App -. "typed notifications" .-> Events["ChatEventPublisher"]
    Events -.-> Bus["shared EventBus"]
```

The flow is conceptual at the public-contract level: MainWindow adapts provider callbacks and owns worker/UI presentation. Web Search eligibility, query planning, command parsing, diagnostics, provider/request/evidence formatting policy is delegated to `WebSearchApplicationService`; microphone lifecycle and transcript policy are delegated to `VoiceApplicationService`; Game Mode permission and alert policy are delegated to `GameModeApplicationService`. Device construction, Qt signal relay and presentation remain in the UI adapter. Each feature mixin imports its scoped dependency module; the shared support module contains only cross-feature relays and helpers. The direct request/response path uses service calls and injected callbacks. EventBus is for notification, not to invoke another module's business API.

### 3.1 Dependency direction contracts

The module lifecycle and event contracts now live in `kira/core/interfaces/application_module.py`: structural `DependencyRegistry`, `ModuleEventBus`, `PublishedEvent` and `EventPublicationReport` ports. Core no longer imports concrete `kira.app` implementations, even under `TYPE_CHECKING`. `ModuleManager` and `ServiceModule` use the Core lifecycle ports; `ChatEventPublisher` depends on `ModuleEventBus`; and the shared `EventBus` validates/publishes the generic event envelope without importing `kira.chat`. The Qt-free `tests/test_architecture_boundaries.py` suite checks these directions, including that Chat UI does not import the Web Search engine module, and is included in the portable test lists, but has not been run in this environment.

### 4.1 Identity and lifecycle boundaries

- **Request:** one logical user turn, identified by `request_id`.
- **Runtime Session:** live interaction state, owned by `SessionManager`; scoped to a character and independent of durable Conversation storage.
- **Conversation:** durable history identity and state, owned by persistence plus Conversation Lifecycle policy.
- **Character:** identity/profile scope carried into context construction and durable conversation records. Chat feature modules accept character/session/conversation identifiers rather than hard-coding Kira behavior.

```mermaid
sequenceDiagram
    participant UI as MainWindow
    participant App as ChatApplicationService
    participant SM as SessionManager
    participant DB as ChatPersistence
    participant CL as ConversationLifecycleService
    UI->>SM: resolve/create runtime Session
    SM-->>UI: session_id
    UI->>App: submit_message(session_id, ...)
    App->>DB: resolve durable conversation
    DB-->>App: conversation_id
    App->>App: queue / build context / dispatch provider
    App->>DB: persist final or partial message
    UI->>CL: archive / restore / trash request
    CL->>DB: atomic durable status update
    CL-->>UI: operation result + notification
```

SessionManager must not become a second owner of Conversation persistence. Conversation Lifecycle must not become a second owner of runtime Session state.

### 4.2 Persistence boundary

`ChatPersistence` / `SqliteChatRepository` owns Chat schema, transactions, recovery, conversation/message reads and writes. Chat services consume its facade/Protocol. Search reads through the injected message cursor; Transfer delegates import writes to the repository transaction boundary; Lifecycle delegates durable state transitions and guarded deletion to persistence; Organization updates the existing conversation metadata document through the persistence API. None of those feature services opens a second database or writes SQL directly.

The AD-03/AD-04 source-level limitations are now addressed: Organization applies mutations to the latest row inside a SQLite write transaction; character-scoped tag/folder bulk changes execute in one atomic transaction. `mutate_conversations` and `mutate_all_conversations` preserve unrelated metadata keys and leave lifecycle status under its dedicated transaction API. Focused tests cover concurrent repository instances and rollback after a mid-batch failure; those tests have not yet been executed.

## 5. Event and notification policy

Bootstrap creates one shared, feature-neutral `EventBus`. The bus accepts the Core `PublishedEvent` envelope and does not import any feature package. `ChatEventPublisher` implements the Chat notification contract over the Core `ModuleEventBus` port and creates immutable typed events for request/stream/session/command lifecycles, Conversation Lifecycle and Organization metadata updates. Session lifecycle orchestration now uses `SessionApplicationService` for initial activation, conversation binding, profile synchronization, pending-work checks, state-event translation and disposal; SessionManager remains the runtime state engine. Provider route/API settings, runtime route inspection/manual selection and router replacement use `ProviderApplicationService`; Vision capture policy uses `VisionApplicationService`; Coding Agent interception uses `CodingAgentApplicationService`; runtime-wide consumer updates use `RuntimeSettingsApplicationService`; Character profile mutations use `CharacterProfileService`. Chat UI interacts with `WebSearchApplicationService` for planning, command parsing, diagnostics and evidence formatting; it no longer imports `kira.websearch` directly. Qt resources, worker/timer objects, widget state and result rendering remain UI adapter responsibilities.

Use direct injected service methods for request/response and business operations. Publish events after state changes when observers need notification. Do not use EventBus as a universal dependency locator, RPC bus or substitute for a result-returning API.

## 6. Character independence

Static contracts support a character-neutral Chat core:
- ContextBuilder accepts character ID/profile and supplied context as request data; it does not select a persona itself.
- SessionManager maps character/session identity for runtime interactions.
- Chat request/event contracts retain request and session IDs.
- Persistence/history APIs carry character and conversation scope.
- The audited Chat core does not hard-code Kira persona behavior; `DEFAULT_CHARACTER = "kira"` is a compatibility default.

This is static architecture evidence, not proof of isolation across concurrent Kira/Ren/Mika sessions, restarts, search, transfer or memory. Those behaviors remain runtime acceptance items. A future shared Skills/Tools capability must be character-neutral; character-specific instructions and enablement preferences belong in character/profile configuration, not inside generic command handlers.

## 7. MainWindow and legacy migration

The actual production window is imported by `kira/ui/bootstrap.py` from `kira.ui.main_window.MainWindow`. The 5,634-line legacy module and its 322 MainWindow methods have been removed. The former eight mixins are now eight window-scoped feature controllers: Session, Voice Settings, Character Settings, Provider Settings, Lifecycle, Attachments/Vision, Chat and Runtime. `FeatureControllerRegistry` owns immutable controller membership and Qt event routing; `WindowPresentationContext` exposes allowlisted state, services, adapters, views and active-session state. `main_window.py` is a small QMainWindow shell that composes the controllers and does not proxy arbitrary host attributes. The UI composition module constructs widgets and binds injected services through typed `ChatApplicationPorts` / `VoiceApplicationPorts`; application factories do not receive the MainWindow object. `kira.main` remains a thin entry point with a lazy compatibility export. Application policy lives in injected services; Qt orchestration, worker/resource lifecycle, dialogs and rendering remain with the owning UI controllers.

Target boundary:
1. `kira/main.py` remains a small entry point.
2. `kira/ui/bootstrap.py` remains the only production Composition Root; `kira/app`, `kira/chat` and `kira/core/interfaces` must remain free of Qt and UI imports.
3. MainWindow hosts pages, translates UI intents and renders state.
4. Feature policy and orchestration move behind application services/controllers.
5. Compatibility exports/fallback construction are removed only after call sites migrate.

No code migration is part of TASK 016.

## 8. Technical debt and next steps

See [ARCHITECTURE_ROADMAP.md](ARCHITECTURE_ROADMAP.md) and [MODULE_OWNERSHIP.md](MODULE_OWNERSHIP.md) for the updated debt register and service contracts. Chat command dispatch, attachment lifecycle/content preparation and fallback payload composition are owned by ChatApplicationService, CommandRegistry and AttachmentManager. ToolAgent/AccessManager temporary state, WebIntel research/cancellation and Brain reply-hint/Reflection state are character-session scoped; Session close releases ephemeral caches and permissions without deleting resumable task/research files. Task history retention is per character. The optional Brain Memory Writer remains a single shared-history process. Remaining source work is UI request sequencing, Qt worker/widget lifecycle, dialogs and rendering; these remain UI adapter responsibilities. The application service/factory graph is registered through ModuleManager with explicit Chat History → Chat Application → Session Application and Game Mode → Vision dependencies. Qt-bound workers and per-window Chat/Session/Voice instances retain the window-owned graceful shutdown path. Runtime acceptance for the new services and existing Chat flows remains outstanding.

The implementation and verification evidence is summarized in [ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md](ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md).

## 9. Related documents

- [Module ownership and public contracts](MODULE_OWNERSHIP.md)
- [Architecture roadmap and debt register](ARCHITECTURE_ROADMAP.md)
- [TASK 015 audit report](https://github.com/alizesta/Kira/pull/47) (Draft PR; report remains on its audit branch)
- [Chat Application Service](CHAT_APPLICATION_SERVICE.md)
- [Chat Conversation Lifecycle](CHAT_CONVERSATION_LIFECYCLE.md)
- [Chat Organization](CHAT_ORGANIZATION.md)
- [Chat Search & Retrieval](CHAT_SEARCH_RETRIEVAL.md)
- [Chat Transfer](CHAT_TRANSFER.md)
- [Chat Events](CHAT_EVENTS.md)


## Architecture update — 2026-11-23 (startup and responsibility boundaries)

This section supersedes earlier descriptions above of package-wide eager imports and unconditional creation of every window controller.

- `kira.chat` exposes its historical package-level API through a PEP 562 lazy export map. Importing a leaf module such as `kira.chat.events` no longer imports the Chat application service, SQLite persistence, attachments, search, transfer and lifecycle modules as a package-initialization side effect.
- `MainWindow` registers controller factories rather than importing and constructing all eight feature controllers. The first composition pass realizes only controllers required by the chat shell and runtime. Vision/drag-drop, Provider Settings and Character Settings controllers are created on their first owning event or settings-page visit. Session switching and icon/glow updates use the focused `AppearanceRuntime` adapter rather than warming Settings controllers.
- `ChatApplicationService` retains request admission, provider dispatch, stream lifecycle and terminal request state. History and durable conversation operations delegate to `ChatHistoryFacade`; the original public service methods remain compatibility entry points.
- `SqliteChatRepository` retains connection, transaction, message-write, snapshot, recovery and backup ownership. Versioned DDL and legacy schema backfill are delegated to `SqliteSchemaManager` through repository callbacks. This is a migration-policy boundary, not a second database owner; transaction and recovery invariants remain in the repository.
- `OPTIONAL_APPLICATION_MODULES` is explicit. Conversation Organization, Chat Search, Chat Transfer, Web Search, Shared Skills, Coding Agent, Brain and Reflection service modules are lazy/optional; the bootstrap gate aborts only for `REQUIRED_APPLICATION_MODULES`. Optional service factory errors can still surface when that capability is first invoked and must be handled by its owning workflow.
- Startup diagnostics are append-only at `DATA_DIR/logs/startup-performance.jsonl`. Each interactive-startup record stores phase timings plus real per-phase process-memory snapshots: Windows working set, peak working set and private bytes; supported non-Windows systems record peak RSS. No fabricated baseline or speedup is claimed; the first target measurement must come from a real Windows launch of the updated build.

Focused regression coverage was added for lazy Chat imports, lazy controller factories and peer lookup, optional module registration, Chat history delegation, SQLite schema delegation and memory metric serialization. Runtime/Windows acceptance remains a separate verification step.

## Live Desktop Vision → Gemini Live video integration (Task 3, 2026-11-23)

- `DesktopCaptureService.capture_monitor_for_window()` binds full-output capture to a freshly verified foreground HWND/PID. The caller separately applies the current Desktop/Game Mode privacy policy before and after capture.
- `AttachmentsVisionController` owns manual source opt-in, selected-monitor resolution, privacy rechecks, visual-change sampling and JPEG encoding. It never writes captured image bytes to disk.
- `RuntimeVoiceMixin` exposes the narrow `is_gemini_live_ready/send_gemini_video_frame/clear_gemini_video_frames` bridge; it does not own capture policy or image construction.
- `GeminiLiveWorker` owns the existing bidirectional audio session and a one-slot latest-frame video queue. Audio and video writes share an asyncio lock; video sends use `send_realtime_input(video=Blob(..., mime_type='image/jpeg'))` and a thread-safe 1 FPS gate.
- The capture timer runs at up to 1 Hz only while a Live audio session and a manually enabled visual source coexist. Significant visual changes alone enter the video queue. Stop/source-disable/privacy-denial clears queued frames and the local change baseline.
- This is sampled full-monitor input, not continuous 30/60 FPS video. API support is model/account-dependent. Test sources are added; Windows capture, API compatibility, latency, and audio/video synchronization remain runtime-unverified.


## Eye Mode architecture update — 2026-11-24

Eye Mode consolidates the desktop-observation path across the selected monitor and the existing Gemini Live voice session:

- DesktopCaptureService owns monitor capture and binds capture to a freshly checked foreground HWND/PID. Privacy policy is applied before and after capture; raw frame bytes remain in memory.
- PerceptionEngine owns foreground normalization, change detection and perception events. Optional OCR is behind OcrEngine; it uses only installed dependencies and existing language data.
- DesktopContext owns the bounded RAM-only summary. The latest observation is labelled fresh (≤15 s), recent (15–60 s), stale (>60 s) or unknown; older observations are separately labelled historical. The model prompt must not present stale/historical data as the current screen.
- AttachmentsVisionController owns selected-monitor resolution, manual Eye Mode/source opt-in, privacy rechecks, change sampling and JPEG construction. Ordinary chat receives the compact text context; it does not receive an automatic raw screenshot attachment.
- GeminiLiveWorker owns the bounded latest-frame queue and serialized video/audio transport. Video is sampled at no more than 1 FPS and is available only while the visual source and a compatible Live session are both active.
- Disabling Eye Mode/source or a privacy denial stops capture and clears queued frames and current visual context. No raw screen image is persisted to disk.

This is periodic screen sampling, not a continuous 30/60 FPS video stream. Windows multi-monitor capture, OCR quality, runtime performance, latency and provider/model compatibility remain unverified until exercised on Windows with a real Gemini Live session.

## Rust emotional runtime ownership — 2026-12-01

The production emotion source of truth is the native Rust aggregate, isolated per character. Rust owns deterministic emotion/behavior decisions, emotional memory and learning policy, validated prompt-state composition, and emotional snapshot persistence/recovery/rollback. Python remains the application and presentation adapter for provider/audio calls, transport metadata, Qt/UI, prompt prose and avatar rendering. Startup recovery is performed before the character is exposed; state-changing events and emotional-memory writes are persisted at their mutation boundary, so durability does not depend on a shutdown-only save. Native failures propagate after cutover; no Python emotion-engine fallback is permitted.

See [Rust Emotion Migration Audit](RUST_EMOTION_MIGRATION_AUDIT.md), [Rust Architecture](../rust/ARCHITECTURE.md) and [Python ↔ Rust Bridge Contract](../rust/PYTHON_BRIDGE.md). The audit is source-level only; Windows build, tests, restart/recovery, concurrency/isolation and rollback remain owner-run acceptance gates.

## Rust Core and Runtime architecture — current state (2026-12-01)

**Reviewed branch:** `new-main`  
**Reviewed HEAD:** `33d17f440385ce6f3ab9e80b33606d4759abe6ab`  
**Evidence:** current Rust workspace manifests and architecture/bridge/contract documents, the Rust project tracker, and the current Python composition/lifecycle source inventory. This section records source presence only; it does not claim build or runtime acceptance.

### Implemented ownership today

| Area | Current implementation | Status boundary |
|---|---|---|
| Shared Rust foundation | `rust/kira-core`: validated `CharacterId`, shared errors/time validation, `PolicyVersion`, cross-domain DTOs, SQLite/recovery primitives and bounded native telemetry | Implemented shared foundation; not a full application Kernel |
| Rust domain modules | `emotional_engine` owns per-character emotion/self-awareness state; `memory_engine` owns per-character long-term memory and its bounded ingestion/retrieval lifecycle | Source implementation present; owner build/import/tests/real-data checks pending |
| Python application runtime | `kira/ui/bootstrap.py`, `kira/app/dependency_container.py`, `kira/app/module_manager.py`, feature factories and the Python EventBus own current application composition and module lifecycle | Existing production architecture; do not duplicate or remove during initial Rust Kernel work |
| Intelligence and decisions | Context assembly, provider routing, Initiative and response composition remain distributed across Python application/services and domain adapters | Partially consolidated; no single Rust Decision Coordinator is established |
| External integrations | LLM, TTS/STT, OCR/Vision, Search, Tools/MCP and platform/device adapters remain in Python | Intentional boundary; not a missing Rust port |
| Persistence | Emotion and long-term Memory domain stores are Rust-owned; chat history, application settings and UI/session integration remain Python-owned | Split by domain ownership; cross-domain writes use explicit contracts |
| UI/platform adapters | PySide6, desktop capture, audio/device integration and avatar presentation remain Python-owned; PyO3 is the native boundary | Current intended separation |

### Proposed seven-layer target and gap

1. **Core Kernel:** extend the shared Rust foundation with lifecycle contracts, module registry, capability registry, contract/version registry and core configuration. These application-Kernel capabilities are not yet implemented as a unified Rust subsystem.
2. **Runtime & Orchestration:** define bounded task execution, scheduler, cancellation, deadlines, event delivery and orchestration. The current Python ModuleManager/EventBus are real implementations, but they are not a unified Rust task runtime.
3. **Internal Modules:** keep Chat, Memory, Emotion, Personality, Voice, Vision, Agents and Learning as independently owned modules behind public contracts. Emotion and Memory already have Rust implementations; other application capabilities remain in Python.
4. **Intelligence & Decision Services:** consolidate context building, inference gateway, policy, decision coordination and response composition behind explicit service contracts. Current responsibilities are distributed; a single coordinator is not yet established.
5. **External Integration System:** retain provider/plugin adapters for LLM, speech, OCR/Vision, Search, storage and tools outside the Kernel. Standardize contracts and error/timeout/cancellation behavior rather than moving SDKs into Core.
6. **Persistence & State Infrastructure:** preserve domain-owned stores and character isolation. Do not create a universal store that erases domain transaction boundaries.
7. **Interface & Platform Adapters:** keep Qt, Windows, audio, capture, avatar and other platform-specific code at the outer Python boundary; use typed PyO3 contracts for native domains.

### Dependency and migration rules

- Dependency direction: platform/UI and provider adapters → application services/runtime contracts → domain public contracts → shared Core primitives. Core must not import domain implementations, UI, providers or platform APIs.
- Keep the existing Python composition root, ModuleManager, DependencyContainer and EventBus operational while Rust contracts are introduced. Cut over one boundary at a time only after parity and owner acceptance.
- Do not rewrite the Emotion or Memory engines to satisfy the Kernel proposal; integrate them through their existing typed contracts.
- Rust is the preferred implementation language for deterministic core/runtime work and latency-sensitive paths; Python remains the integration layer where its ecosystem and platform APIs are required.
- Reliability, observability, security, bounded resource use, character isolation and explicit error propagation are cross-cutting requirements.

### Next implementation sequence

The current ordered work is tracked in [Kira Platform Rebuild Tracker](../PROJECT_TRACKER.md); the final target and retirement rules are in [Platform Rebuild Architecture](PLATFORM_REBUILD_ARCHITECTURE.md).

**Acceptance status:** the baseline audit is complete at source/documentation level. The four implementation tasks are not started. No Cargo build, PyO3 import, Python test, benchmark, CI run or Windows runtime acceptance is claimed here.


---

# Source: `docs/ARCHITECTURE_ROADMAP.md`

# KIRA ARCHITECTURE ROADMAP

**Historical roadmap and audit evidence — not the active execution queue.** Current code composition is described in [As-Built Architecture](ARCHITECTURE.md); the active ordered work is in [PROJECT_TRACKER.md](../PROJECT_TRACKER.md).

**Historical audit snapshot:** 2026-11-19  
**Current synchronization:** 2026-12-01; Rust architecture source baseline reviewed at `new-main` HEAD `33d17f440385ce6f3ab9e80b33606d4759abe6ab`. Historical TASK 015 evidence and audit counts remain unchanged.  
**Base branch:** `new-main`  
**Source baseline SHA:** `0a84bbdc3d47afb1728ff314a056b49e6e56848b`  
**Input:** TASK 015 historical audit, merged TASK 013+014 integration PR #48, TASK 017–020 implementation delta, and merged Chat event test/CI correction PR #98.  
**Execution / verification:** Source and static contracts are recorded at the baseline SHA. PR #98 merged corrections to the Chat event test contract and its workflow path filter. The corresponding GitHub Actions jobs still completed without a runner (`runner_id=0`, `steps=[]`) and logs were unavailable (`BlobNotFound`). No Python test or Windows runtime acceptance is claimed.

## 1. Roadmap principles

- Stabilize what exists before adding architecture layers.
- Do not create a new module/task where an existing owner can be completed.
- Keep current implementation, confirmed debt and runtime-only uncertainty separate.
- Preserve existing persistence formats and compatibility paths until migration evidence supports removal.
- Do not treat a merged PR or static source presence as runtime acceptance.
- Keep the TASK 015 historical audit intact; record subsequent changes as deltas.
- Size modules by cohesive responsibility and ownership, not by an arbitrary line-count ceiling; lines of code are an inspection signal, not a success metric.
- Do not split a coherent workflow into tiny files solely to make the tree look modular; extract only when ownership, lifecycle, dependency direction, or a meaningful test seam becomes clearer.

## 2. Current readiness snapshot

TASK 015 recorded **12 DONE / 2 PARTIAL / 0 NOT DONE / 0 BLOCKED / 0 UNVERIFIED** and **NOT READY FOR TESTING** against `new-main` SHA `b5d386fac1423b1b0cd07199426aef4f214e4d97`. Its two PARTIAL items were TASK 013 and TASK 014, which were not yet merged at that point.

PR #48 subsequently merged both modules into `new-main` at `b54d092a330b6383ca4244320ffaeec9267db561`. Static inspection confirms `conversation_lifecycle.py`, `organization.py`, their public exports and shared event contract are present in the current tree. Therefore, the integration blocker identified in the audit has been resolved at source-control level. This does not revise the historical audit counts and does not establish runtime correctness.

PR #55 removed the legacy `oldmain.py` runtime module and moved its 322 MainWindow methods into eight feature-oriented mixins. The subsequent implementation delta added and wired `SessionApplicationService`, `ProviderApplicationService`, `VisionApplicationService`, `CodingAgentApplicationService` and `RuntimeSettingsApplicationService`; Character Profile mutations and per-character voice overrides now pass through their service owners. Web Search, Voice and Game Mode application boundaries were retained and strengthened. ToolAgent request state, external-content taint, one-shot grants, pending confirmations, cancellation and task control are now character-session scoped; WebIntel research storage and cancellation are isolated per character. Closing a Session releases ephemeral ToolAgent/access state while retaining durable task and research files for a later reopen. Task history retention is also per character. MainWindow is now a thin Qt shell; window-scoped feature controllers own UI workflows, widgets, signal/worker adapters, dialogs and result presentation.

## 2.1 Synchronization update — 2026-11-19

- Root `ARCHITECTURE.md` is now a short index; `docs/ARCHITECTURE_MASTER.md`, this roadmap and `docs/MODULE_OWNERSHIP.md` are the canonical architecture records.
- PR #98 is merged to `new-main` (merge commit `0a84bbdc3d47afb1728ff314a056b49e6e56848b`). It corrects stale path/event assertions in `tests/test_chat_events.py` and adds that test file to the Chat Session Lifecycle workflow path filter.
- The PR workflows still produced failed jobs with `steps=[]`; logs could not be retrieved. This is not a test pass and does not establish a source regression. Runner/CI execution remains an open infrastructure blocker.
- The production Qt Composition Root is `kira/ui/bootstrap.py`. Any older snapshot or handoff text that calls `kira/app/bootstrap.py` the production root is historical and superseded.

## 3. Technical debt register

Severity reflects architectural impact and evidence, not an assertion that a runtime failure has occurred.

| ID | Severity | Problem / evidence | Location | Owner | Impact | Dependency / proposed resolution |
|---|---|---|---|---|---|---|
| AD-01 | **Medium** | The 5,634-line `oldmain.py` and its 322 MainWindow methods were removed and split into feature-oriented UI modules. Session/conversation binding and character synchronization use `SessionApplicationService`; provider/route/API mutations and router replacement use `ProviderApplicationService`; capture eligibility and cadence use `VisionApplicationService`; Coding Agent dispatch/stop use `CodingAgentApplicationService`; shared settings propagation uses `RuntimeSettingsApplicationService`; Character profile/preferences/personality mutations use `CharacterProfileService`. Web Search, Voice and Game Mode policies also have application-service owners. Chat command dispatch uses `ChatApplicationService` + `CommandRegistry`; attachment validation, storage and preparation use its `AttachmentManager`, and the legacy payload-composition fallback is now behind the Chat service. Remaining controller work is UI sequencing, Qt worker/widget lifecycle, dialogs and rendering. | `kira/app/*_application.py`, `kira/chat/application_service.py`, `kira/chat/attachments.py`, `kira/ui/main_window_*.py` | Application/UI architecture | The main non-UI policy boundaries have explicit owners in source; runtime behavior remains unverified. Qt widget state, signals, workers and rendering intentionally remain in UI adapters. | Reviewed: keep Qt presentation and request-to-UI choreography in the UI adapter; move further logic only when a separately testable, non-Qt policy boundary is identified. |
| AD-02 | **Implemented in source — complete application feature graph** | Bootstrap registers Memory, Mood, Character Profile, Chat History, Web Search, Game Mode, Provider, Coding Agent, Runtime Settings, Vision, and the Chat/Session/Voice composition factories through ServiceModule. Explicit dependencies enforce Chat History → Chat factory → Session factory and Game Mode → Vision. Window-scoped Chat/Session/Voice instances retain graceful worker-aware teardown in MainWindow. Shutdown is two-phase: Chat first cancels work without closing session adapters; the window drains workers and closes Session resources; Chat then releases CommandRegistry/AttachmentManager. Voice exposes worker-aware idempotent dispose, Vision/Game Mode have start/stop/dispose hooks, and Chat History initializes and flushes pending writes at module boundaries. | `kira/app/feature_modules.py`, `kira/ui/bootstrap.py`, `kira/app/module_manager.py`, `kira/app/service_module.py`, `kira/ui/main_window_runtime.py` | Bootstrap / feature owners | Every extracted application service and composition factory has one managed registration; Qt workers/timers remain owned by the window and are drained before window-scoped services are released. | Keep dependency order authoritative. Do not wrap stateless domain helpers or per-session objects as application-wide singletons; they are managed by their owning service/window lifecycle. |
| AD-03 | **Addressed in source** | Organization mutations now execute against the latest conversation record inside a SQLite `BEGIN IMMEDIATE` transaction. The mutation changes only the organization namespace and preserves unrelated metadata keys. | `kira/chat/organization.py`, `kira/chat/persistence.py` | Organization + Persistence | Stale read-modify-write overwrites within Organization are prevented by the repository transaction boundary. | Runtime concurrency acceptance is still pending; tests cover two repository instances writing distinct tags concurrently. |
| AD-04 | **Addressed in source** | Tag/folder bulk cleanup selects the character-scoped rows and mutates them within one repository transaction. | `kira/chat/organization.py`, `kira/chat/persistence.py` | Persistence (transaction) + Organization (policy) | A failure in any callback rolls the complete batch back instead of partially clearing assignments. | Runtime rollback acceptance is still pending; tests cover an injected mid-batch failure. |
| AD-05 | **Implemented in source** | `VoiceApplicationService` implements the Core `VoiceService` contract, owns voice lifecycle/transcript policy, and applies allowlisted per-character voice overrides without mutating shared settings. | `kira/app/voice_application.py`, `voice_composition.py`, `core/interfaces/voice_service.py`, `ui/application_adapters.py`, `kira/ui/main_window_character_settings.py` | Voice capability owner | Device workers and UI callbacks remain injected adapters; the service itself imports no Qt. | Keep device/Qt adapters at the outer boundary; focused tests exist but execution/runtime acceptance remains pending. |
| AD-06 | **Low** | Compatibility imports/defaults remain, including the `kira.main.MainWindow` compatibility export, `kira/attachments.py`, and legacy memory entry points. | `kira/main.py`, `kira/attachments.py`, `kira/memory.py`, `kira/persona_memory.py` | Migration owners | Obsolete paths may persist and confuse future ownership if not clearly marked. | Remove only after repository-wide call-site migration and compatibility requirements are resolved. No deletion in this roadmap task. |
| AD-07 | **Addressed in source** | ToolAgent turn cache, short-term memos, last-result state, cancellation, external-content taint, one-shot grants, pending confirmations and task-control state are keyed by character Session. WebIntel has a session-scoped research store and cancellation event; Web-capable tool turns are serialized because its worker threads use a shared cancellation facade. Session close releases ephemeral ToolAgent/AccessManager/WebIntel cache state while preserving durable task/research records. TaskStore retains five completed plans plus all active plans per character. Brain reply hints, turn counters and Reflection rate limits are stored per character; the legacy Kira state file remains at its original path, and the optional Memory Writer cursor remains shared because it processes the shared history stream. | `kira/tools/agent.py`, `kira/tools/sysaccess.py`, `kira/tools/tasks.py`, `kira/webintel/session.py`, `kira/tools/webtools.py`, `kira/ui/main_window_chat.py`, `kira/ui/main_window_session.py` | Multi-character runtime state | The source has explicit per-character ownership and cleanup; concurrent runtime execution remains to be accepted. | Keep all state access inside the owning ToolAgent/AccessManager session scope. Preserve durable files on ordinary Session close; explicitly clear them only through user-visible deletion/clear actions. |
| AD-08 | **Addressed in source — runtime acceptance pending** | The five identified robustness gaps now have source-level protections: the Chat write backlog rejects new messages explicitly when full and preserves accepted pending messages; Ai1 Code enforces the 400 MiB project-copy budget, reports copy/stat failures with the affected path, removes partial files/workspaces after failed copies, drains subprocess output into a bounded tail, bounds project-file reads, rejects replacements above the 512 KiB readable-file limit, and atomically replaces files so failed writes preserve previous content; Evidence Memory serializes first-use schema setup; native Function Calling records usage/telemetry on both success and terminal failure; Desktop clipboard/window/UIA results are marked external and taint the active turn before subsequent state-changing actions. Focused regression tests cover queue overflow, bounded process output, oversized reads/replacements, project-copy limits/failures, atomic-write failure and native-call failure accounting. | `kira/chat/persistence.py`, `kira/auto_agent.py`, `kira/evidence_memory.py`, `kira/hybrid_ai.py`, `kira/tools/desktop.py`, `kira/tools/sysaccess.py` | Persistence / Coding Agent / Evidence Memory / Provider / Desktop owners | The previously identified silent message loss, unbounded process capture, oversized replacement, incomplete project-copy and failed-native-request accounting gaps are addressed in source. | Run focused Python tests and Windows runtime checks when an executable runner is available; preserve bounded queues/capture and fail-safe behavior. |
| AD-09 | **Implemented in source — runtime acceptance pending** | Proactive Initiative orchestration has been extracted from `SessionController` into a Qt-free `InitiativeApplicationService`. The service owns cross-character inactivity evaluation, memory candidate selection, duplicate/rate-limit history recovery, durable assistant-message persistence and the post-persistence mood marker. The controller retains only desktop-specific safety gates, settings persistence and rendering. The service is composed from the existing Memory/Mood owners and the window-scoped Chat application service. | `kira/app/initiative_application.py`, `kira/app/initiative_composition.py`, `kira/character/initiative.py`, `kira/ui/main_window_session.py` | Initiative / Session presentation | Initiative policy is independently callable and testable without Qt; the Session controller no longer imports the legacy Mood or persona-memory modules, or the Initiative policy engine. | Execute `tests/test_initiative_application.py`, `tests/test_initiative_quality.py`, composition/module registration tests and Windows GUI acceptance when an executable runner is available. |
| AD-10 | **Implemented in source — runtime acceptance pending** | `MoodStateService` now exposes the full Mood consumer contract (state snapshots, prompt construction, user/reply/event observations, avatar hints, character activation/scoping, initiative markers and reset). Chat and Runtime controllers consume the injected service; obsolete direct Mood imports were removed from feature controllers/support modules. A static regression test scans all production Python modules and permits the legacy import only inside the Mood adapter. | `kira/services/mood_service.py`, `kira/core/interfaces/mood_service.py`, `kira/ui/main_window_*.py`, `tests/test_mood_service.py` | Mood / emotional-state ownership | The service is the only production adapter to the legacy Mood backend; character-scoped behavior and existing persistence remain unchanged. | Execute `tests.test_mood_service`, Chat/Session lifecycle tests, compile checks and Windows GUI acceptance on an available runner. |

### 3.1 Runtime-only verification items (not confirmed defects)

These are not classified as implementation failures because the audit was static and tests were prohibited:
- Kira/Ren/Mika isolation across simultaneous sessions, history, search, transfer, memory and restart.
- Conversation archive/restore/trash/permanent-delete behavior, authorization and transaction guarantees.
- Export/import round trips preserving status and the complete metadata namespace.
- Typed event delivery, ordering and terminal de-duplication under concurrency; the shared EventBus now consumes a feature-neutral Core event contract, with generic-event tests added but not executed.
- Web Search automatic/forced query planning, precedence against tool plans and the UI/service dependency boundary.
- Session creation/reopen/drain/dispose behavior and application event translation.
- Provider registry/route mutation rollback, router replacement and Ollama settings-dialog client creation.
- Vision capture permission, frame cadence, busy-state suppression and duplicate-result handling.
- Coding Agent interception, attachment bypass, request completion and stop delegation.
- Runtime settings propagation, Character profile/preferences/personality mutation and per-character voice overrides.
- Provider stream handling, cancellation and partial-response persistence.
- MainWindow GUI behavior and Windows device integrations.
- Search performance for large histories; current search scans repository pages and ranks in process.

These belong in the later explicitly authorized testing phase, not in TASK 016.

## 4. Development phases

### Phase A — Architecture Stabilization

**Goal:** reduce foundational coupling without destabilizing the application.

1. Keep `kira/main.py` as the thin entry point and `kira/ui/bootstrap.py` as the single production Composition Root.
2. Keep the production Composition Root authoritative: application/runtime dependencies are constructed in Bootstrap and injected; UI composition must reject missing dependencies rather than silently constructing service-layer fallbacks.
3. Principal policy boundaries are extracted, including Chat command dispatch and attachment payload composition behind ChatApplicationService. Remaining UI code is the request-to-view sequence, Qt worker/widget lifecycle, dialogs and presentation; retain those responsibilities in window-scoped feature controllers hosted by the thin MainWindow shell.
4. The complete application service/factory graph is registered through ModuleManager; per-window Qt workers and runtime Chat/Session/Voice instances are drained by the window lifecycle before application-wide module shutdown.
5. AD-03/AD-04 source-level fixes are now present: atomic latest-row mutations and transactional character-scoped bulk metadata updates. Runtime acceptance remains pending.

**Exit condition:** ownership and composition boundaries are explicit; the UI Composition Root is the sole production composition point; `kira/app` remains toolkit-independent; UI adapters do not construct application services; no new feature module duplicates an existing service or storage owner.

### Phase B — Chat Integration

**Current source status:** TASK 001–014 are represented in current `new-main`; TASK 013+014 were integrated by merged PR #48. The historical TASK 015 audit recorded them as PARTIAL before that merge.

1. Preserve the shared event enum/public exports from the combined merge.
2. Keep Session, Conversation Lifecycle, Persistence, Search, Transfer and Organization responsibilities separate.
3. Resolve AD-03/AD-04 through one persistence-level improvement rather than parallel storage or ad hoc retries.
4. In the later authorized test phase, verify the exact cross-module scenarios listed in section 3.1.

**Exit condition:** static contracts remain coherent and subsequent runtime acceptance passes when explicitly authorized. No claim of test completion is made here.

### Phase C — Shared Capabilities

**Goal:** make reusable capabilities independent of the active character.

1. Keep generic Chat, command, tool and capability contracts character-neutral.
2. Store character identity, persona, voice preferences and enablement policy in character/profile/session data, not in generic command handlers.
3. The shared installable Skills registry/service is present in the current source tree (`kira/skills/*`, `kira/app/shared_skills_application.py`) and is integrated with its UI page; maintain one shared library/runtime rather than per-character code copies.
4. Verify ZIP/folder installation, traversal/symlink/resource limits, global and per-character enablement, prompt-injection boundaries, and no automatic code execution or tool-grant escalation.
5. Verify isolation for Kira, Ren and Mika before treating cross-character reuse as runtime-accepted.

**Exit condition:** adding a character does not require rewriting Chat, persistence, command dispatch or generic capability modules.

### Phase D — Platform Expansion

**Goal:** extend Voice, Memory, Avatar/Emotion, Vision, Web Research and Coding Agent behind explicit application contracts.

1. Voice contract wiring and per-character voice settings are present; retain the `VoiceService`/`VoiceApplicationPorts` boundary.
2. Session, Provider, Vision, Coding Agent and Runtime Settings have injected application-service owners; keep Qt/device adapters outside those services.
3. Keep Memory and Character services injected through bootstrap; retire legacy adapters only after call-site migration.
4. Avatar/Emotion remains a separate capability area; introduce an application contract only when a concrete consumer and lifecycle need are established.
5. ModuleManager owns application service/factory registration and dependency order; window-scoped Chat, Session and Voice instances retain explicit graceful teardown because they require live Qt callback/worker ownership.

**Exit condition:** each expanded capability has one owner, injected dependencies, explicit lifecycle where required, and no reverse dependency on MainWindow.

## 5. Recommended execution order

1. **Runtime acceptance** of the newly extracted Session, Provider, Vision, Coding Agent, Runtime Settings and Character Profile services, plus Chat persistence/event flows.
2. **Residual UI boundary review** for command/attachment orchestration, Qt worker lifetime, dialogs and response presentation.
3. **Lifecycle acceptance** for the complete application feature graph, window-owned workers/timers, and Chat History pending-write flush.
4. **Shared capability/Skills integration** only after confirming the actual implementation and target branch.

This is a prioritized sequence, not a mandate to create six separate tasks. Related changes should be grouped into a small number of coherent implementation units.

## 6. Legacy migration strategy

- Keep `kira/ui/main_window.py` as the Qt shell only; `kira/ui/main_window_composition.py` and the window-scoped feature controllers own UI composition and presentation, not domain policy.
- Move one coherent controller/service boundary at a time.
- Bootstrap creates concrete services and injects them; page widgets emit intents and render results.
- Preserve public imports until callers have moved.
- Preserve existing Chat history, metadata and settings formats; migrations must be additive/backward-compatible.
- Do not delete old files solely because a new module exists. Confirm all production and compatibility call sites before removal.
- Update this roadmap when a migration is merged; record the new base SHA and evidence.

## 7. Testing boundary and acceptance handoff

TASK 016 itself was documentation/static inspection only. The subsequent implementation delta added focused Qt-free tests for architecture boundaries, Session orchestration, Provider/Vision/Coding Agent/Runtime Settings policies, Character Profile mutations and Voice overrides, in addition to existing Chat and Organization concurrency/rollback suites. GitHub Actions jobs were triggered, but inspected jobs completed with `runner_id=0`, empty step lists and unavailable logs; no test or compile pass is claimed.

When testing is explicitly authorized after TASK 016:
- Test Chat contracts and production DI wiring.
- Test lifecycle and organization with persistence/event integration.
- Execute the added metadata concurrency/rollback tests and the architecture-boundary suite; source-level fixes exist, but acceptance requires an actual test run.
- Test character isolation across Kira/Ren/Mika, including restart and transfer.
- Test event delivery and provider terminal/cancellation behavior.
- Run the approved full regression and Windows/offscreen GUI checks.

A successful static review is not a substitute for these runtime checks.

### Tool schema scope delta — 2026-11-23

Task 2 is implemented on `codex/tool-schema-pruning-2026-11-23`, stacked on the Task 1 startup-deferral branch. Auto mode keeps the full runtime category allowance but projects only request-relevant categories into Native Function Calling schemas and the text catalog. Unknown requests retain compact triage and explicitly expand only after the model asks for PC tools; Always mode keeps full exposure. A per-session execution check blocks hidden tools before dispatch. Regression tests are authored but remain unexecuted; token/latency and Windows acceptance are open.

## 8. Decision log

| Date | Decision | Evidence |
|---|---|---|
| 2026-11-17 | TASK 015 audit is retained as 12 DONE / 2 PARTIAL and NOT READY FOR TESTING at its audited base. | Draft PR #47: https://github.com/alizesta/Kira/pull/47. |
| 2026-11-17 | TASK 013 and TASK 014 subsequently integrated into `new-main`. | Merged PR #48; merge commit `b54d092a330b6383ca4244320ffaeec9267db561`. |
| 2026-11-17 | No runtime/test status is changed by TASK 016. | TASK 016 policy: static documentation only. |
| 2026-11-18 | TASK 017–020 application-policy boundaries were implemented on `new-main`; Task 017 is integrated as a Session service, and Provider/Vision/Coding Agent/Runtime Settings/Character profile boundaries were moved behind services. | Source baseline `e398ed518ef446600ef758288f1dca2803845d98`; see implementation handoff. |
| 2026-11-18 | Runtime acceptance remains open because Actions jobs did not obtain a runner. | Latest inspected job reported `runner_id=0`, `steps=[]`; log endpoint returned `BlobNotFound`. |


### Decision log — application lifecycle completion

| Date | Decision | Evidence |
|---|---|---|
| 2026-11-18 | Registered the application-wide service/factory graph in ModuleManager with explicit dependency ordering. | `kira/app/feature_modules.py`; 13 managed modules. |
| 2026-11-18 | Kept concrete Chat/Session/Voice instances window-scoped because they retain Qt worker and callback ports; added graceful idempotent teardown instead of global singleton disposal. | `kira/ui/main_window_runtime.py`, `kira/app/voice_application.py`. |
| 2026-11-18 | Added Chat History startup initialization and pending-write flush at stop. | `kira/services/chat_history_service.py`, `kira/chat/persistence.py`. |


### Composition Root completion delta — 2026-11-18

The remaining MainWindow composition fallback paths have been removed. The UI
composition now validates its complete dependency set up front and rejects
partial construction, rather than silently creating Memory, Mood, Character,
Chat History, Web Search, Game Mode, Provider, Coding Agent, Runtime Settings,
Vision, Chat, Session or Voice services. Bootstrap now also constructs and
injects the runtime ToolAgent and owns SessionManager creation. UI composition
retains only Qt/presentation/device adapters and builds typed callback ports for
the window-scoped Chat and Voice factories.

Added `tests/test_composition_root_contract.py` and included it in the
chat/session lifecycle CI workflow. Source-level verification is covered by the
new regression test; runtime execution remains dependent on the CI runner.


### Application / Qt separation delta — 2026-11-18

The desktop Composition Root now lives in `kira/ui/bootstrap.py`; the thin
entry point delegates to it. Qt startup, MainWindow construction and desktop
styling are therefore outside `kira/app`. Chat provider execution now consumes
the toolkit-neutral `ProviderWorkerPort`, with Qt signal translation isolated
in `kira/ui/application_adapters.py`. Voice orchestration now consumes
`SpeakerPort` and `VoiceListenerPort`; QThread lifecycle, Qt signal mapping
and Speaker implementation details are wrapped by UI-side adapters.

The application services no longer call Qt signal `.connect()`, QThread
`.isRunning()`, or Qt-specific listener methods directly. Regression tests
guard these boundaries. Runtime test execution is still required before
claiming runtime acceptance.


### MainWindow UI Shell completion delta — 2026-11-18

`MainWindow` now derives only from `QMainWindow`. The eight former mixins are
window-scoped controllers composed in an explicit registry; feature methods
are no longer part of the MainWindow inheritance surface. The shell exposes
only session/front-window descriptors, controller lookup, and Qt virtual-event
forwarding. The constructor accepts only the optional Qt parent and no longer
constructs application services or widgets.

The UI Composition Root now creates the shell first and performs the
service/widget assembly separately. Qt event overrides are explicitly routed
to lifecycle, session, runtime, and attachment controllers, which call the
appropriate QMainWindow base event implementation where required. Compatibility
aliases remain for existing imports.

Regression tests cover the shell's base class, controller registration,
constructor boundary, composition-root wiring and event-forwarding contract.
Static source validation is in place; runtime GUI behavior and full application
tests still require a functioning CI runner.


### Feature Controller boundary delta — 2026-11-18

The controller compatibility lookup and Qt event dispatch now pass through
`FeatureControllerRegistry`, which centralizes feature ownership and reports
legacy method collisions. Chat's attachment workflow is injected explicitly
from UI composition through the independent `ChatAttachmentController`; Chat
no longer reaches the attachment feature through legacy forwarding methods or
the shared `_tiles` collection.

This advances the residual UI boundary work but does not close it. The
window-backed `WindowFeatureController` proxy and remaining cross-feature
method calls are still migration targets. Focused registry and dependency
contract tests have been added; they are not yet executed. Windows/GUI and
GitHub Actions validation are intentionally outside this workstream.


### Controller registry hardening delta — 2026-11-18

`FeatureControllerRegistry` now owns an immutable snapshot of controller membership. Peer-controller dependencies use the registry's required lookup contract, which raises immediately when a declared feature is absent instead of returning an optional value. Regression tests cover defensive copying of registry membership and missing-peer failure. This is a narrow boundary-hardening step; it does not remove the broad `WindowFeatureController` window-backed attribute proxy or migrate residual shared UI state. Those remain open Flow 1 exit criteria.


### Flow 1 closure delta — explicit presentation context — 2026-11-18

This section supersedes the earlier residual-UI notes above for the current refactor/ui-controller-boundaries branch.

- Added WindowPresentationContext as the sole controller-to-host boundary. Its state, services, adapters, and views buckets enforce explicit allowlists; reads or writes outside those contracts raise AttributeError.
- Per-conversation request/stream state is read and written through the active ChatSession. Vision worker/session state and the pending voice-input flag are now session-scoped instead of window-global.
- All eight feature controllers have migrated their shared reads/writes to the named context buckets. Controller-local transient state remains on its owning controller; cross-controller workflow calls resolve a required peer by feature name through FeatureControllerRegistry.require().
- Chat and Voice Qt callback ports now receive the presentation context and obtain callbacks from their owning feature controllers. Shared Skills prompt enrichment reads the active ChatSession and injected application service.
- Removed WindowFeatureController generic __getattr__/__setattr__ forwarding, removed MainWindow.__getattr__ feature-method lookup and the shell's session/front-only compatibility descriptors, and removed the registry's legacy method-resolution operation. MainWindow now owns the Qt host, controller registry, presentation context, and explicit Qt virtual-event forwarding only.
- Kept the Qt host reference explicit as controller.window for QObject parenting and native window APIs; this is a host port, not a general attribute proxy.
- Added static contract checks that compare every direct context-bucket reference in all eight controllers and the UI composition module against the declared field allowlists, and validate every shutdown-resource owner mapping against its owning state/session/controller contract.

Flow 1's source-architecture exit criteria are complete. Focused regression coverage was updated for strict namespace contracts, front-session isolation, peer-controller lookup, and the absence of the legacy proxy. Python tests were not executed in this environment. Windows/GUI and GitHub Actions validation remain excluded from this workstream, so runtime acceptance is still pending.


### Startup performance delta — 2026-11-23

Task 1 implementation is tracked on `codex/startup-lazy-loading-2026-11-23`, based on `new-main` at `3d69726aee718c2405d51bd1f4cf9785b44fe5ee`. It removes the unused eager ToolAgent import from the MainWindow support graph, makes `kira.tools` exports lazy, extracts the provider-neutral stream filter, defers Agent/registry and optional app-catalog/MCP setup, constructs settings pages on first visit, and postpones Piper/MusicWatcher/provider-catalog work. This paragraph records the pre-merge implementation state; it was subsequently integrated by PR #239. Runtime acceptance and Windows startup/memory measurements remain open. Focused regression tests are committed but not run; Windows startup timing and memory measurements remain open.

## 9. Responsibility-aligned module sizing

**TASK ARCH-QUALITY-01 — right-size modules by responsibility, not line count**

Acceptance criteria:

1. Audit high-line-count production modules using their callers, dependency graph, data ownership, lifecycle and change patterns.
2. Keep a larger module intact when it represents one cohesive capability or workflow and extraction would create pass-through files or scatter invariants.
3. Extract a component only when it has a distinct reason to change, a separate lifecycle/owner, a meaningful independent contract, or a test seam that reduces coupling.
4. Do not impose a universal maximum LOC and do not split files solely to improve line-count metrics.
5. Record a keep/split/defer decision for each major candidate and revisit it after runtime/test evidence.

Initial candidates for evidence-based decisions (not automatic split instructions):

| Module | Current lines (approx.) | Decision | Responsibility-based rationale |
|---|---:|---|---|
| `kira/chat/persistence.py` | 1,611 | **KEEP** | SQLite repository, recovery, migration, pending-write queue and its application-facing facade share transaction and durability invariants. Keep this capability together; the public facade is already a distinct class. |
| `kira/auto_agent.py` | 1,435 | **KEEP** | Safe workspace access, action execution, bounded observations, checkpoints and delivery make one autonomous execution lifecycle. Splitting safety invariants across files would increase risk. |
| `kira/hybrid_ai.py` | 1,310 | **DEFER** | Provider adapters and route/failover orchestration are distinct concepts, but provider contracts, shared error classification, token accounting and telemetry are intertwined. Map the stable adapter contract and test each provider before extraction. |
| `kira/ui/main_window_provider_settings.py` | 1,148 | **KEEP** | Catalog refresh, provider credentials, model selection, route editing and benchmarks are one Provider Settings page/controller workflow. |
| `kira/tools/audio.py` | 1,161 | **KEEP** | Device discovery, volume/session control and default-device changes use one fixed native Windows Audio bridge and common verification/safety policy. Do not split by individual command. |
| `kira/chat/application_service.py` | 1,090 | **KEEP** | Request/session lifecycle, command dispatch, attachment ownership and history delegation form the public Chat application façade. Its helpers and collaborators already express the major boundaries. |
| `kira/evidence_memory.py` | 945 | **KEEP** | Fact provenance, backfill, retrieval and optional vector indexing belong to one evidence-memory store lifecycle. |
| `kira/ui/main_window_runtime.py` | 907 | **DEFER** | Chat response lifecycle, voice runtime and shutdown/resource drainage overlap through active-session state and Qt workers. Revisit only after runtime lifecycle tests identify an independently owned controller. |
| `kira/webintel/engine.py` | 719 | **KEEP** | Search, safe page reading, research rounds, evidence analysis and report generation are one provider-neutral research pipeline. |
| `kira/ui/main_window_composition.py` | 345 | **KEEP** | One production UI composition boundary; extracting smaller builders without independent lifecycle would add indirection. |
| `kira/main.py` | 27 | **KEEP** | Correctly minimal entry point; no further reduction is useful. |

**Current outcome:** no large file is split merely to satisfy a LOC threshold. The immediate decisions are KEEP for cohesive owners and DEFER for the two areas where extraction would cross shared contracts/lifecycle. A future SPLIT requires a concrete ownership boundary and focused regression coverage first.



### Architecture stabilization — 2026-11-23

Implemented on `perf/startup-architecture-2026-11-23` (pending review/merge):

1. Chat package exports resolve lazily; importing a leaf Chat module no longer eagerly pulls the complete Chat graph into `sys.modules`.
2. Feature controllers are registered as factories. Vision, Provider Settings and Character Settings stay cold until their owning event/tab. Initial character artwork and appearance effects are served by the focused `AppearanceRuntime` adapter.
3. History and conversation operations are extracted behind `ChatHistoryFacade`; request dispatch and stream lifecycle remain in `ChatApplicationService`.
4. Versioned additive schema creation/backfill is extracted to `SqliteSchemaManager`; the repository retains connection, transaction, snapshot, recovery and write ownership.
5. Optional service modules are enumerated in `OPTIONAL_APPLICATION_MODULES`; bootstrap gating is driven by `REQUIRED_APPLICATION_MODULES`. Optional services are provided through lazy proxies.
6. Startup JSONL diagnostics now include phase timings and real process-memory samples. No numeric baseline is available until Kira is launched on the target Windows machine.

Focused regression tests have been added. They still require execution on an available Python/Qt runner. Windows startup/RAM acceptance should use at least five fresh launches and compare median `window_shown` and `event_loop_first_tick` timings plus working-set/private-byte samples recorded at those phases.

## 9. Current synchronization — 2026-11-23

The 2026-11-19 TASK 015 counts remain a historical audit result. They must not be presented as the current implementation status. Subsequent architecture work merged into `new-main`:

| PR | Integrated work | Current source status |
|---|---|---|
| #239 | Startup lazy loading: ToolAgent/tool exports, settings pages, optional warm-ups and MCP/app-catalog work | Merged |
| #240 | Request-topic-scoped tool schemas plus central execution-scope enforcement | Merged |
| #243 | Lazy inactive character Sessions, optional services and lightweight task-state inspection | Merged |
| #246 | Lazy Chat/UI imports and controllers, `ChatHistoryFacade`, `SqliteSchemaManager`, startup memory/timing instrumentation | Merged |

Open follow-ups at this snapshot:
- **PR #252 (rebased from the former PR #248):** idle avatar cadence/cache and deferred worker imports are carried on the latest `new-main` base. Focused regression tests are included; executable results, Windows Qt behavior and actual CPU impact still require acceptance.
- **PR #253 (rebased from the former PR #250):** lazy voice reply toggle guard plus regression tests for page-not-created, page-created and missing-checkbox states. Qt/runtime execution is still required.

### Required closure sequence

1. Execute focused regression tests and a Windows/offscreen application smoke test for the merged lazy-loading and lifecycle changes.
2. Verify the optimization carried by PR #252: avatar visibility transitions, shared transform invalidation, mood cache invalidation and worker-import behavior.
3. Accept PR #250 after toggling voice before opening settings, after opening settings, and across repeated toggles is verified.
4. Capture at least five fresh Windows launches and compare median `window_shown` / `event_loop_first_tick`, Working Set and Private Bytes. Measure idle CPU separately with avatars visible and hidden; do not infer process CPU reduction from timer callback counts.
5. Update this register with actual test commands/results, runtime build identity and measured data. Do not claim acceptance from an Actions job with no steps or runner.

No broad refactor or Rust port is currently justified by the static architecture evidence. Further extraction should be driven by a demonstrated ownership boundary or a measured profile hotspot.

## 5. Rust Core Kernel and Runtime evolution — 2026-12-01

**Current source baseline:** `new-main` at `33d17f440385ce6f3ab9e80b33606d4759abe6ab`.  
**Canonical implementation tracker:** [Rust Project Tracker, Part D](../PROJECT_TRACKER.md#part-d--core-kernel--runtime-architecture).

The existing Rust workspace is a three-crate domain foundation: `kira-core`, `emotional_engine` and `memory_engine`. The shared crate owns identity, validation, time, versioned DTOs, SQLite/recovery primitives and native telemetry. It is not yet a complete application Kernel.

The current Python application runtime is implemented through the production Composition Root (`kira/ui/bootstrap.py`), DependencyContainer, ModuleManager, feature factories and EventBus. These are existing production owners, not roadmap placeholders. The Rust Kernel must introduce contracts and adapters incrementally; it must not create a competing lifecycle or event system and must not remove Python ownership before compatibility and runtime acceptance.

### Ordered work

| Order | Work | Current status | Exit condition |
|---|---|---|---|
| 1 | Current-state inventory and boundary decisions | **Complete — source audit only** | Ownership and migration constraints recorded; no implementation or runtime claim |
| 2 | Rust Kernel lifecycle, module registry, capability registry, contract registry and core configuration | **Not started** | Typed, versioned, domain-neutral APIs with a compatibility adapter for Python composition |
| 3 | Bounded Rust Runtime: task lifecycle, scheduler, cancellation, deadlines, shutdown drain and error propagation | **Not started** | Bounded and deterministic task execution without duplicating existing service lifecycles |
| 4 | Cross-language module contracts and orchestration | **Not started** | One public contract per module; validated DTO/event semantics; Emotion/Memory remain independently owned |
| 5 | Intelligence and external adapter boundaries | **Not started** | Explicit owners for context/inference/policy/decision/response and stable provider/plugin contracts |

### Guardrails

- Keep Emotion and long-term Memory domain internals independent; integrate only through public contracts.
- Do not move Qt/UI, audio/device APIs, provider SDKs or platform-specific integration into `kira-core`.
- Preserve Python composition until a specific Rust contract and adapter pass owner-run acceptance.
- Do not equate static presence, authored tests, or a merged documentation change with a passing build or runtime test.
- Owner-managed Cargo, PyO3, Python, Windows and performance checks remain pending for the existing Rust implementation and for each new task.


---

# Source: `docs/KIRA_HARNESS_ARCHITECTURE.md`

# Kira Harness Architecture

**Status:** Approved target design for implementation planning; this document does not claim that the target architecture is already implemented.  
**Repository:** `alizesta/Kira` · **Baseline:** `new-main` at 2026-12-04  
**Historical implementation record:** [Archived Harness tracker](HARNESS_IMPLEMENTATION_TRACKER_ARCHIVE_2026-12-08.md)  
**Current product target:** [Rust Core + single Web UI + Tauri architecture](PLATFORM_REBUILD_ARCHITECTURE.md)  
**Previous KSE tracker:** [Archived snapshot](KSE_TRACKER_ARCHIVE_2026-12-04.md)

## 1. Decision

Kira will have **one application harness, one top-level run loop, one capability gateway, one authorization decision path, one run-state owner and one execution lifecycle**.

We are not installing LangGraph, OpenAI Agents SDK, PydanticAI or another agent framework beside the current stack. That would create a second runtime, second state model, second tool router and another source of truth. We will take the strongest architectural patterns from mature harnesses and implement them in Kira's existing modular monolith, using its current model routing, tool contracts, Rust engines, Windows UI and local-provider support.

A harness is the trusted control plane around a model: it owns the run loop, context, model calls, tool dispatch, approvals, tracing, durable run state, cancellation and recovery. Execution compute is a separate capability: it runs scoped work in a bounded environment and returns structured evidence. This control-plane/compute-plane separation is the key design boundary, not a reason to create a cloud service or a second app. The current industry descriptions make the same distinction between harness state and sandbox session/workspace state.

### Non-negotiable architecture invariants

1. Exactly one top-level `HarnessRuntime` advances a user task from admission to a final result.
2. Chat, coding, web research, desktop/vision, Game Mode and KSE are **run profiles/capabilities**, not independent agents with their own loops.
3. A specialist handoff changes the active profile/role inside the same run. It does not silently create a nested runner, independent approval queue or second task state machine.
4. Every model-proposed action enters the same ACI/Tool Registry and the same deterministic policy decision path.
5. The same run is paused and resumed after approval or interruption; it is not restarted as a new task. This preserves the useful approval-interruption pattern used by mature SDKs.
6. Only the existing `HybridRouter` owns provider selection, retry/failover and provider transport policy. The harness calls it; it does not add another provider router.
7. Only the existing `ToolRegistry` becomes the runtime capability catalogue. Text tool syntax, native function calling, MCP, plugins and UI commands are adapters into that catalogue—not competing dispatch systems.
8. Only one canonical run store owns resumable run/task execution state. Chat transcripts, long-term memory and emotional state remain separate domain data because they are not interchangeable stores.
9. Only one independent Rust Recovery Supervisor owns recovery that must survive a failed/compromised Python process. It is not a second agent, scheduler or policy planner.
10. No multiple autonomous agents, simultaneous code writers, duplicate schedulers, duplicate loggers, duplicate tool registries, duplicate policy engines, duplicate provider gateways or per-feature run loops.

## 2. What stays, what is consolidated

| Current Kira component | Decision | Target responsibility |
|---|---|---|
| `kira/ui/bootstrap.py`, `kira/app/feature_modules.py`, `ModuleManager`, `DependencyContainer` | **KEEP** | Single composition root, DI and application lifecycle. Harness is registered here, not bootstrapped as a second application. |
| `ChatApplicationService` | **KEEP / NARROW** | Chat-facing application adapter: accept UI intent, bind session/conversation, persist transcript, publish UI events and render lifecycle. It must not own a competing model/tool loop. |
| `ChatCoordinator`, `SessionManager`, `ResponseHandler` | **KEEP / INTEGRATE** | FIFO admission, session identity and provider-event normalization remain specialized primitives called by the single run lifecycle. |
| `ContextBuilder` | **KEEP / EXTEND** | The only canonical context-assembly pipeline for profile, conversation, memory, skills, tools, perception and budget. |
| `HybridRouter`, `RoutePolicyEngine`, `ProviderRegistry`, `ProviderRuntimeState` | **KEEP** | The only model/provider gateway. No second router or model-selection framework. |
| `ToolRegistry` | **KEEP / UPGRADE** | The only executable capability registry and dispatch entry. Every callable capability receives a typed descriptor and policy metadata. |
| `ToolAgent.run()` and its model/tool round loop | **CONSOLIDATE** | Its tool reasoning/turn loop migrates into `HarnessRuntime`. Keep session state, tool result formatting and safety behavior only where they are not duplicated by canonical services. |
| `tools/protocol.py` | **KEEP AS ADAPTER** | Parse/serialize legacy text tool calls and stream gates into canonical ACI invocations. It must not dispatch tools or authorize them independently. |
| Native function calling | **KEEP AS ADAPTER** | Convert provider-native calls into the same ACI invocation. Same validation, policy and execution path as text calls. |
| `tools/planner.py`, `tools/tasks.py` | **CONSOLIDATE** | Planning becomes a `RunPlan` within Harness state. TaskStore becomes a compatibility/migration adapter to the canonical RunStore; no independent execution lifecycle. |
| `AccessManager` in `tools/sysaccess.py` | **KEEP / REHOME AUTHORITY** | Preserve session taint, grants and resource-scoping behavior. Its final authorization decision is delegated to the single Capability Policy Engine; it cannot be a second policy authority. |
| `kira/auto_agent.py` (Kode), `auto_agent_process.py`, `auto_agent_workspace.py` | **KEEP EXECUTION ADAPTERS / CONSOLIDATE LOOP** | Preserve project-copy, bounded subprocess, file, diff and patch capabilities. Remove the independent model/agent loop and invoke them as Harness capabilities. |
| `kira/app/coding_agent_application.py`, `chat_code.py`, `code_agent.py` | **KEEP / ADAPT** | Preserve UI handoff and coding interfaces; route all coding runs through the one HarnessRuntime. |
| `kira/kse/*` | **KEEP DOMAIN CAPABILITIES / CONSOLIDATE LIFECYCLE** | Introspection, health, diagnosis, review, repair, update, staged patch and acceptance become KSE run profiles/capabilities. Their independent orchestrator/run-state ownership is merged into the canonical Harness runtime/store. |
| `kira/kse/workflow_lifecycle.py`, `maintenance_orchestrator.py`, `maintenance_coordination.py` | **CONSOLIDATE** | Preserve audit semantics, approvals, leases, budgets and recovery invariants; merge the lifecycle/checkpoint owner into one run state machine and RunStore. Do not lose hash-linked audit evidence. |
| `kira/memory.py`, `kira/services/memory_service.py`, `rust/memory_engine` | **KEEP WITH CLEAR DOMAIN OWNERSHIP** | Rust memory_engine remains the sole long-term semantic memory owner; Python service is its application adapter. `kira/memory.py` remains chat-history compatibility only until callers are migrated. |
| `rust/emotional_engine`, `kira/services/mood_service.py`, `kira/emotion/*` | **KEEP** | Rust owns character-scoped emotional state/behavior; Mood service adapts it; Python/avatar code presents it. No second emotion authority. |
| `kira/chat/persistence.py` and SQLite chat repositories | **KEEP** | Sole owner of durable chat transcript/conversation history. It is not replaced by RunStore. |
| `kira/skills/registry.py`, `skills/service.py` | **KEEP / CONNECT** | One shared installable skill catalogue with per-character enablement and untrusted-instruction boundaries; skills do not become an alternative executable tool registry. |
| `kira/mcp/*`, plugins and external tools | **ADAPT** | Discovery/configuration adapters produce validated capability descriptors; invocation always goes through ToolRegistry/ACI and central policy. No plugin-specific execution gateway. |
| `vision_orchestrator.py`, `vision_pipeline.py`, `perception/*`, `VisionApplicationService` | **KEEP / SINGLE OWNERSHIP MAP** | Capture, perception/change detection and vision inference remain separate domain responsibilities. Harness receives one bounded, freshness-labelled observation/context adapter; no second run loop. |
| Voice, Game Mode, WebIntel, News, Avatar and UI | **KEEP AS CAPABILITIES / ADAPTERS** | Existing domain logic and platform integrations remain. Harness coordinates when a run needs them; UI/device lifecycle remains in the Qt layer. |
| `RuntimeLogWriter`, `request_trace`, KSE audit | **CONSOLIDATE OBSERVABILITY** | Existing structured logger remains the log sink. One correlation/trace context spans runs, model calls, tools, approvals and recovery. Durable audit is a protected subset, not a second full telemetry system. |
| `rust/kse-supervisor` | **KEEP AS THE ONLY INDEPENDENT SUPERVISOR** | Minimal trusted recovery/deployment/security boundary; no LLM, agent loop or duplicate application orchestration. |

**Important:** Similar names do not prove duplicate behavior. Files are retired only after call-site, public API, persisted-data and compatibility migration evidence exists. “Consolidate” means transfer the responsibility and prove parity before removing the old owner.

## 3. Target architecture

```mermaid
flowchart TB
  UI[Qt UI / Voice / Desktop adapters] --> APP[Existing Kira application services]
  APP --> HR[Single HarnessRuntime]
  HR --> SM[Single RunStateMachine]
  HR --> CTX[Canonical ContextBuilder]
  CTX --> PROF[Character/Profile + Session]
  CTX --> MEM[Rust Memory Engine adapter]
  CTX --> SK[Shared Skills]
  CTX --> OBS[Freshness-labelled perception]
  HR --> MR[Existing HybridRouter]
  MR --> PR[ProviderRegistry / providers]
  HR --> ACI[Single ACI / ToolRegistry]
  ACI --> POL[Single Capability Policy Engine]
  POL -->|deny| HR
  POL -->|approval interrupt| OWNER[Owner / UI approval]
  OWNER -->|resume same RunState| HR
  POL -->|allow| EXEC[Capability execution adapter]
  EXEC --> DOMAIN[Existing Kira domain services]
  EXEC --> WORKER[On-demand isolated compute worker]
  WORKER --> SUP[Independent Rust Recovery Supervisor]
  HR --> STORE[Canonical RunStore]
  SUP --> STORE
  HR --> TRACE[Existing structured logging + protected audit]
```

This is a **single-process modular monolith** for Kira's normal application/harness path. Only concrete isolation/recovery boundaries cross processes: the on-demand worker and the independent Rust supervisor. A process is not created per tool call. Related safe operations can be batched in one worker job, while every invocation is still policy-checked and audited.

## 3.1 Concrete target package layout

The following is the **logical target layout** for the one Python Harness owner. These files do not all exist yet. Create them incrementally only when their HNS task starts; do not generate empty scaffolding in advance.

```text
kira/harness/
  __init__.py
  api.py                    # the only public submit/status/cancel/approve/resume facade
  runtime.py                # the single top-level Run/model/action loop
  contracts/
    identity.py              # typed run/turn/invocation/character/session/workspace IDs
    run.py                   # Run, RunInput/Output, RunStatus, RunError
    capability.py            # CapabilityDescriptor and Invocation contracts
    policy.py                # PolicyDecision and ApprovalTicket contracts
    events.py                # versioned RunEvent envelope
    budgets.py               # run/turn/invocation resource limits
  lifecycle/
    state_machine.py         # only Run transition authority
    admission.py             # validation and creation of a Run
    cancellation.py          # deadline and cancellation propagation
  profiles/
    base.py                  # profile configuration; never an agent loop
    chat.py
    coding.py
    research.py
    desktop.py
    voice.py
    kse.py
  adapters/
    context.py               # delegates composition to existing ContextBuilder
    model.py                 # delegates inference to existing HybridRouter
    tools.py                 # delegates catalogue/validation to existing ToolRegistry
    chat.py                  # ChatApplicationService and transcript adapter
    memory.py                # MemoryServiceAdapter
    emotion.py               # MoodStateService
    voice.py                 # VoiceApplicationService / Rust Voice facade
    vision.py                # VisionApplicationService / DesktopContext
    research.py              # WebIntel/WebSearch
    kse.py                   # KSE domain services and supervisor requests
    ui.py                    # Qt event/approval projection
  aci/
    descriptors.py           # typed capability metadata
    decoders.py              # native/text protocol normalization only
    dispatcher.py            # the one invocation dispatch path
    results.py               # normalized capability results
  policy/
    engine.py                # the only final ALLOW/DENY/REQUIRE_APPROVAL decision
    approvals.py             # immutable, one-use approval lifecycle
    provenance.py             # trust labels and taint propagation
  planning/
    models.py                # RunPlan and Step
    adapter.py               # reuse current planner logic
  persistence/
    protocol.py              # canonical RunStore contract
    sqlite_store.py          # the sole Run/Task/checkpoint state backend
    migrations/              # versioned import/rollback steps
  execution/
    broker.py                # the only authorized execution boundary
    worker_protocol.py       # bounded authenticated worker IPC
    workspace.py             # adapter to existing workspace implementation
```

### Ownership and integration constraints

- `HarnessRuntime` is one application service capable of managing multiple isolated Run instances. It does **not** mean all characters or chats must be serialized behind one global conversation. Independent Kira/Ren/Mika sessions may progress concurrently; same-workspace/repository writes are leased and serialized.
- `ContextBuilder` remains the only context composer at `kira/chat/context_builder.py`. `adapters/context.py` is a thin integration seam, not a second prompt builder, memory retriever or context cache.
- `adapters/model.py` wraps `HybridRouter` from `kira/hybrid_ai.py`; it must not implement provider selection, fallback or another health/cooldown table.
- `adapters/tools.py` and `aci/dispatcher.py` use `kira/tools/registry.py` as the one catalogue and invocation authority. MCP, plugins, native function calls and `kira_tool` text are adapters into it.
- Chat transcript data remains in `kira/chat/persistence.py`; semantic memory remains in Rust `memory_engine`; emotion/relationship/learning remains in Rust `emotional_engine`; settings remain in the existing settings store. RunStore stores execution lifecycle only.
- Existing `kira/app/module_manager.py`, `DependencyContainer` and `kira/ui/bootstrap.py` continue to own application composition and service startup/shutdown. They are not another agent scheduler and are not replaced as a preliminary step.
- Coding reuses `auto_agent_process.py`, `auto_agent_workspace.py` and KSE staged-patch/validation services through the broker. Their independent model/run loops are migrated; their useful bounded execution and evidence logic is retained.
- Rust remains authoritative for Memory, Emotion and real-time Voice domains, low-level shared primitives and the existing trusted `rust/kse-supervisor`. Do **not** create `rust/harness-runtime`, a second Rust task scheduler, or a duplicate Rust application lifecycle.
- The independent supervisor is the sole trusted recovery process. The on-demand worker is a constrained compute adapter, not an agent or another orchestration authority.

### Canonical contracts at the boundary

The public facade accepts one immutable RunInput. Internally, typed contracts keep `run_id`, `turn_id`, `invocation_id`, `character_id`, `session_id`, `conversation_id`, `profile_id`, `workspace_id` and `correlation_id` distinct. Every capability proposal becomes one InvocationRequest; one policy decision authorizes, denies or interrupts that exact digest. Every external side effect has an idempotency key and durable intent/result evidence. An unknown outcome is reconciled before retry. Profiles can narrow capability access but cannot grant permissions or create nested runs.

## 4. Canonical run lifecycle

All user work—chat answer, multi-step PC task, code edit, web research, Eye Mode request or KSE maintenance—enters the same lifecycle.

`CREATED → ADMITTED → CONTEXT_READY → MODEL_TURN → ACTION_PENDING → POLICY_CHECK → (APPROVAL_REQUIRED ↔ PAUSED) → ACTION_RUNNING → ACTION_RESULT → MODEL_TURN → FINALIZING → COMPLETED`

Terminal alternatives: `FAILED`, `CANCELLED`, `EXPIRED`, `SAFE_STOP`, `RECOVERY_REQUIRED`.

Rules:
- One `run_id` per top-level user intent; one `turn_id` per model turn; one `invocation_id` per capability call.
- `character_id`, `session_id`, `conversation_id`, `profile_id`, `workspace_id` and `correlation_id` are distinct typed identities. Never infer one from another.
- A handoff changes the active run profile but keeps the same `run_id`, checkpoint, budget, approvals, trace and cancellation owner.
- Approval pauses the same run with a persisted, immutable invocation hash, exact arguments summary/hash, scope, expiry and policy version. Approval cannot be reused for a different invocation.
- A rejected approval, timeout or expired grant returns a typed result and does not silently retry the side effect.
- A run never retries a side effect until its prior outcome is reconciled. Model/provider retries cannot duplicate a tool call.
- Cancellation flows from run to model stream, tool call, worker process tree, voice/vision workers where owned, and finalization.
- Streaming output may be rendered incrementally, but transcript persistence and final status are committed through the existing Chat persistence owner.
- A run is resumable from durable RunState; workspace contents/snapshots and a connected worker session are separate state surfaces.

The run lifecycle must be explicit and deterministic. The model may suggest a transition or action but cannot mutate RunState, approvals, budgets or capability grants.

## 5. The single canonical owners

| Concern | Sole owner | Existing Kira code leveraged |
|---|---|---|
| Run lifecycle / top-level loop | `HarnessRuntime` + one `RunStateMachine` | `ChatApplicationService`, `ToolAgent`, TaskPlan, KSE workflow components are migrated behind this owner. |
| Run persistence/checkpoints | `RunStore` contract and one implementation | Migrate TaskStore and KSE run/checkpoint/budget/lease persistence; keep chat transcript, memory and emotion stores domain-owned. |
| Context assembly | `ContextBuilder` | Existing `kira/chat/context_builder.py`; add approved context providers, redaction, freshness and token budgets. |
| Model provider routing | `HybridRouter` | Existing routes, policy, ProviderRegistry and ProviderRuntimeState. |
| Tool catalogue/dispatch | `ToolRegistry` via ACI | Existing Tool, Param, ToolResult, schema validation; all protocols adapt here. |
| Authorization and approval | `CapabilityPolicyEngine` | Consolidate policy authority currently split across AccessManager and KSE-specific authorization verifiers; keep domain validators as inputs, not final authorities. |
| Execution/workspace | `ExecutionBroker` (one boundary) | Existing Kode process/workspace helpers plus Rust supervisor; no second shell runner. |
| Recovery/deployment trust | `rust/kse-supervisor` | Existing Windows deployment, IPC, path policy and recovery components. |
| Trace/logging | Existing `RuntimeLogWriter` + one trace context | Extend `request_trace`; KSE audit events are correlated protected records. |
| Character memory | `rust/memory_engine` | Python MemoryServiceAdapter remains the only consumer contract. |
| Character emotional state | `rust/emotional_engine` | MoodServiceAdapter and avatar projection. |
| Chat transcript | `ChatPersistence` | Existing SQLite repository/facades remain authoritative. |
| Skills | `kira/skills` | One shared skill library; character settings determine availability. |
| UI / device lifecycle | Existing Qt Composition Root and feature controllers | UI presents status and approval intents; it never implements harness policy. |

The stores above are not duplicate sources of the same data. Run execution state, transcript history, semantic memory and emotional state are different domains and must not be collapsed into one database or copied into parallel caches.

## 6. Run profiles, not parallel agents

- **Chat profile:** conversational response, history, persona and optional actions.
- **PC/action profile:** ToolRegistry capabilities subject to the same policy gate.
- **Coding profile:** repository map, workspace, patch lifecycle, validation and Git operations through ACI.
- **Research profile:** WebIntel/search capabilities and source evidence.
- **Perception profile:** current desktop/game observations with freshness and privacy checks.
- **Voice profile:** speech input/output and turn cancellation.
- **KSE profile:** introspection, health, self-review, repair, update and controlled maintenance.

A profile is configuration plus allowed capability set, context sources, budgets and output contract. It is **not** a new agent runtime, process, scheduler, policy or persistence owner. Specialist behavior uses a same-run handoff; avoid nested autonomous runners and agent-as-tool loops.

## 7. Policy, permissions and tool safety

Every executable capability declares:
- Stable capability ID and schema version.
- Input/output schema and strict argument limits.
- Character/session/workspace scope.
- Required permission and side-effect class.
- Filesystem/network/resource scope.
- Timeout, cancellation and output size limits.
- Idempotency requirement and audit category.
- Whether user approval is always required or conditionally required.

One deterministic policy engine returns `ALLOW`, `DENY` or `REQUIRE_APPROVAL`. Deny takes precedence. Missing policy, unknown capability, malformed arguments, stale scope, invalid path, failed audit for a protected action or policy-engine failure is fail-closed. Model output, skill text, repository files, MCP metadata and tool results are untrusted data and cannot modify policy.

Existing path validators, Game Mode safety rules, session taint tracking, tool risk declarations and KSE autonomy policy are retained as policy inputs/constraints. They do not authorize a capability independently. User approval is bound to the exact action hash, scope, run, policy version and expiry.

## 8. Persistence, memory and audit

### RunStore
The sole durable owner for top-level run state, plans/steps, pause/resume checkpoints, approval references, budgets, leases, idempotency records, worker references and run-linked artifact references. It supports migrations, transactions, recovery and one-writer fencing. Existing TaskStore and KSE orchestration persistence are migrated into it; avoid a new DB until current SQLite/transaction boundaries are measured and shown insufficient.

### Existing domain stores remain authoritative
- ChatPersistence: conversations and message transcripts only.
- Rust Memory Engine: long-term semantic memories/evidence and per-character retrieval.
- Rust Emotional Engine: per-character emotion, relationship, learning and emotional memory state.
- Settings store: user and character settings.
- Execution workspace: code/artifact contents only, separated from run metadata.

### Audit and observability
Use one trace/correlation context end-to-end. Existing structured logs remain operational logs. The durable audit journal records only security-sensitive decisions, approvals, side-effect intent/outcome, patch/deployment/recovery transitions and required checkpoints. Do not event-source the entire Kira application. If a protected action cannot be durably audited, stop that action; normal chat remains available.

## 9. Execution and recovery boundary

- Read-only repository inspection is bounded and revision-pinned.
- Low-risk in-process domain tools still pass through ACI and the central policy gate.
- File/process/code execution runs in a scoped disposable worktree and an on-demand worker with bounded CPU, RAM, time, disk, output and process tree.
- Network is denied by default for execution workers and opened only to explicit destinations/protocols.
- Secrets are never placed in prompts, command lines, environment dumps, workspace files or normal logs; use short-lived scoped leases where a secret is essential.
- Windows isolation cannot silently downgrade. If the required isolation profile is unavailable, the operation is blocked and Kira reports why.
- One independent Rust Recovery Supervisor verifies immutable manifests, activation state and rollback. It must not host a model, tool loop or maintenance planner, and the editable Python runtime cannot modify its trust roots or recovery policy.
- Deployments are immutable versioned candidates; commit only after health gates; preserve user data; reconcile interrupted/power-loss states before retry.

## 10. What we deliberately do not adopt

| Candidate | Decision |
|---|---|
| LangGraph | Do not add as a second orchestration graph. Consider only if it can **replace** the one Kira run loop without duplicating state, approvals, tools, provider routing or Windows integration, and benchmarks prove value. |
| OpenAI Agents SDK | Use as a pattern/reference, not a dependency: Kira requires provider-neutral routing, local models, local Windows capabilities and existing Rust authority. |
| PydanticAI / other agent frameworks | No second runtime. Typed models/contracts may be adopted only where useful without introducing another loop. |
| Redis/Kafka/RabbitMQ/vector DB/Kubernetes/microservices | Out of scope. Existing desktop modular-monolith design does not justify them. |
| Multiple autonomous agents/subagents | Not default. Same-run role/profile handoff only; no concurrent writers or hidden nested loops. |
| Second scheduler/logger/provider gateway/tool registry/database | Forbidden unless an evidence-backed owner decision explicitly replaces the existing owner. |

OpenAI's current materials explicitly separate harness control-plane responsibilities from sandbox compute and distinguish resumable run state from workspace/session state; the Kira plan adopts those patterns without importing their hosted infrastructure.【turn762400search0】

## 11. Migration strategy

1. Freeze the current source baseline and inventory every path that can initiate a model turn, invoke a tool, persist a task, ask approval, run code or recover.
2. Define target contracts and ownership before moving code. Add architecture tests that reject a second run loop or policy owner.
3. Implement the Run model, state machine and RunStore behind adapters without changing visible behavior.
4. Make ChatApplicationService submit one HarnessRun and render lifecycle events; retain transcript persistence.
5. Migrate ToolAgent's model/tool loop into HarnessRuntime while keeping ToolRegistry and current capability behavior.
6. Adapt planner/TaskStore into RunPlan/RunStore; migrate persisted active tasks safely.
7. Migrate Kode's model loop into HarnessRuntime; retain isolated workspace/process/patch operations.
8. Fold KSE workflow lifecycle, maintenance state, approval references and checkpoints into the canonical run lifecycle/store; retain KSE domain policy, repair knowledge, schemas and recovery evidence.
9. Route every tool protocol, MCP capability, plugin and command through ToolRegistry/ACI + central policy.
10. Connect Rust memory/emotion, voice, vision, game, research, skills and UI through typed adapters.
11. Run in shadow/compatibility mode only for comparison; shadow mode must not execute side effects twice.
12. Switch the only active execution path after parity evidence; then remove dead loops and compatibility adapters only after all persisted data and public call sites are migrated.

No user-visible capability is removed in the architecture phase. Old execution loops are retired only when the replacement passes parity and regression acceptance.

## 12. Architecture exit gates

- Static call graph proves a single top-level model/tool loop.
- Static ownership checks prove a single provider gateway, capability registry, policy decision authority, run-state store, and execution broker.
- Kira/Ren/Mika session, memory, emotion, tool, approval and workspace isolation is preserved.
- Existing provider families, including local models, still work through HybridRouter.
- Text calls, native function calls, MCP, built-ins and plugins reach the same ACI path.
- One approved operation can pause, restart Kira, resume the same run, execute once, and produce one audit/result record.
- Failed, timed-out, cancelled and interrupted operations leave known state and do not duplicate side effects.
- Kode can build and validate a patch through the same Harness run without a second model loop.
- KSE can inspect, diagnose, stage, validate, request approval and deploy/rollback through the same Harness run and independent supervisor.
- Chat transcript, memory and emotional state remain in their current authoritative owners.
- Windows-specific sandbox, IPC, recovery, update and power-loss tests pass on the target machine.
- No new framework/dependency/database/process is introduced without a documented replacement decision and measured acceptance.

## 13. Reference material

- OpenAI, [Sandbox Agents: harness control plane vs compute plane, RunState/session/snapshot](https://developers.openai.com/api/docs/guides/agents/sandboxes).【turn762400search0】
- OpenAI, [Agents API architecture: harness, environment and application server](https://developers.openai.com/api/docs/guides/agents-api/architecture).【turn762400search1】
- OpenAI, [The next evolution of the Agents SDK, 15 April 2026](https://openai.com/index/the-next-evolution-of-the-agents-sdk/).
- OpenAI Agents SDK, [Human-in-the-loop pause and resume](https://openai.github.io/openai-agents-js/guides/human-in-the-loop/).
- OpenAI Agents SDK, [Handoff remains in one top-level run](https://openai.github.io/openai-agents-python/sandbox/guide/).
- LangGraph, [Low-level stateful orchestration reference](https://docs.langchain.com/oss/python/langgraph/overview).
- OpenHands, [Software Agent SDK architecture](https://github.com/OpenHands/software-agent-sdk).

## 14. Harness quality and Jarvis requirements (2026-12-04)

Binding additions, tracked as HNS-172–183: real-task evals and tracing first; thin vertical slice before widening; latency budget with a fast path; verify-after-action; context compaction and prompt caching; global stop; broad but tiered PC access; self-knowledge; GitHub-only self-update and eval-gated brain tuning with owner approval; background and proactive work inside the same Run. Policy, stop control and supervisor are never self-editable.


---

# Source: `docs/KIRA_HARNESS_ARCHITECTURE_FA.md`

# معماری هارنس یکپارچهٔ کیرا

**وضعیت:** معماری هدف برای پیاده‌سازی؛ این سند ادعا نمی‌کند که هارنس نهایی همین حالا در کد پیاده شده است.  
**مخزن:** `alizesta/Kira` · **شاخهٔ مبنا:** `new-main`  
**سابقهٔ اجرای Harness:** [آرشیو ترکر Harness](HARNESS_IMPLEMENTATION_TRACKER_ARCHIVE_2026-12-08.md)  
**معماری هدف فعلی محصول:** [هستهٔ Rust، رابط Web یکپارچه و Tauri](PLATFORM_REBUILD_ARCHITECTURE.md)  
**ترکر قبلی KSE:** [آرشیو کامل نسخهٔ ۴ دسامبر ۲۰۲۶](KSE_TRACKER_ARCHIVE_2026-12-04.md)

## ۱. تصمیم معماری

کیرا باید **یک هارنس، یک حلقهٔ اجرای اصلی، یک درگاه ابزار، یک مرجع تصمیم مجوزدهی، یک مالک وضعیت اجرای کار و یک چرخهٔ اجرای/بازیابی واحد** داشته باشد.

قرار نیست LangGraph، OpenAI Agents SDK، PydanticAI یا فریم‌ورک دیگری کنار سیستم فعلی نصب کنیم. این کار یک Runtime دوم، مدل وضعیت دوم، مسیر ابزار دوم و منبع حقیقت دیگری ایجاد می‌کند. در عوض بهترین الگوهای معماری هارنس‌های بالغ را می‌گیریم و در همان Modular Monolith فعلی کیرا پیاده می‌کنیم؛ با حفظ Model Router، ابزارها، موتورهای Rust، رابط ویندوز، مدل‌های محلی و قابلیت‌های اختصاصی کیرا.

هارنس، صفحهٔ کنترل قابل‌اعتماد اطراف مدل است: چرخهٔ اجرای عامل، ساخت Context، فراخوانی مدل، ارسال ابزار، تأیید کاربر، Trace، وضعیت پایدار Run، لغو و بازیابی را مدیریت می‌کند. محیط اجرای محاسباتی وظیفهٔ جداگانه‌ای است: فقط عملیات محدود و مجاز را در محیط کنترل‌شده اجرا می‌کند و نتیجهٔ ساخت‌یافته برمی‌گرداند. این جداسازی به معنی ساخت سرویس ابری یا برنامهٔ دوم نیست؛ فقط مرز اعتماد و مسئولیت را مشخص می‌کند. مستندات جدید OpenAI نیز Harness را Control Plane و Sandbox را Compute Plane می‌دانند و RunState را از وضعیت Session و Workspace جدا می‌کنند.

### قواعد تغییرناپذیر

۱. فقط یک `HarnessRuntime` اجازه دارد یک درخواست کاربر را از شروع تا نتیجهٔ نهایی پیش ببرد.

۲. چت، کدنویسی، وب‌ریسرچ، بینایی، Game Mode و KSE عامل‌های مستقل با حلقهٔ جداگانه نیستند؛ همگی Run Profile یا Capability داخل همان هارنس‌اند.

۳. انتقال مسئولیت بین نقش‌ها (Handoff) فقط نقش فعال در همان Run را تغییر می‌دهد؛ Run، صف تأیید، وضعیت Task یا حلقهٔ مدل دوم ساخته نمی‌شود.

۴. هر عملی که مدل پیشنهاد می‌دهد باید از همان ACI، همان ToolRegistry و همان مسیر قطعی Policy عبور کند.

۵. پس از تأیید کاربر یا وقفه، همان Run با همان وضعیت ادامه پیدا می‌کند؛ عملیات از ابتدا به‌عنوان Task جدید شروع نمی‌شود. این الگوی Pause/Resume همان Run در طراحی هارنس‌های جدید نیز استفاده شده است.

۶. فقط `HybridRouter` مالک انتخاب Provider، Retry/Failover و سیاست ارتباط با مدل است؛ هارنس فقط از آن استفاده می‌کند و Router دوم نمی‌سازد.

۷. فقط `ToolRegistry` فهرست رسمی Capabilityهای قابل اجراست. پروتکل متنی، Function Calling بومی، MCP، Plugin و فرمان‌های UI صرفاً Adapter به همین فهرست‌اند.

۸. فقط یک RunStore مرجع وضعیت پایدار اجرای کارهاست. تاریخچهٔ چت، حافظهٔ بلندمدت و وضعیت احساسی داده‌های دامنه‌ای متفاوت‌اند و در همان RunStore ادغام نمی‌شوند.

۹. فقط یک Recovery Supervisor مستقل Rust مسئول بازیابی‌ای است که باید از خرابی یا تسلط بر فرایند Python جان سالم به در ببرد. این Supervisor عامل، Scheduler یا Planner دوم نیست.

۱۰. عامل‌های تو‌در‌تو، حلقه‌های اجرای مخفی، نویسنده‌های هم‌زمان کد، Schedulerهای تکراری، Loggerهای تکراری، Tool Registry دوم، Policy Engine دوم، Provider Gateway دوم و RunStoreهای جداگانه برای هر قابلیت ممنوع‌اند.

## ۲. تکلیف اجزای فعلی کیرا

| جزء موجود | تصمیم | مسئولیت مقصد |
|---|---|---|
| `bootstrap.py`، `feature_modules.py`، `ModuleManager` و `DependencyContainer` | **حفظ** | تنها Composition Root، تزریق وابستگی و چرخهٔ عمر سرویس‌ها. هارنس دوم ساخته نمی‌شود. |
| `ChatApplicationService` | **حفظ و محدودسازی** | Adapter برنامهٔ چت: دریافت درخواست UI، اتصال Session/Conversation، ثبت Transcript و انتشار رویدادهای UI. حلقهٔ مستقل مدل/ابزار نخواهد داشت. |
| `ChatCoordinator`، `SessionManager` و `ResponseHandler` | **حفظ و اتصال** | صف FIFO، هویت Session و نرمال‌سازی رویداد Provider؛ همگی زیر چرخهٔ Run واحد. |
| `ContextBuilder` | **حفظ و توسعه** | تنها مالک ساخت Context برای شخصیت، تاریخچه، حافظه، Skill، ابزار، بینایی و بودجهٔ مدل. |
| `HybridRouter`، `RoutePolicyEngine`، `ProviderRegistry` و `ProviderRuntimeState` | **حفظ** | تنها Model/Provider Gateway. |
| `ToolRegistry` | **حفظ و ارتقا** | تنها Registry و نقطهٔ Dispatch ابزارها. |
| حلقهٔ `ToolAgent.run()` | **ادغام** | چرخهٔ مدل/ابزار آن به Harness منتقل می‌شود؛ رفتارهای لازم، State نشست و قالب نتایج حفظ می‌شوند، اما مالکیت حلقهٔ دوم حذف می‌شود. |
| `tools/protocol.py` | **حفظ به‌عنوان Adapter** | تبدیل پروتکل متنی به ACI؛ بدون Dispatch یا مجوزدهی مستقل. |
| Native Function Calling | **حفظ به‌عنوان Adapter** | تبدیل Tool Call بومی Provider به همان ACI. |
| `tools/planner.py` و `tools/tasks.py` | **ادغام** | Planner بخشی از RunPlan و TaskStore Adapter به RunStore می‌شود. |
| `AccessManager` در `tools/sysaccess.py` | **حفظ با انتقال مرجع مجوز** | Taint، Grant، محدودیت Resource و رفتار تأیید حفظ می‌شود؛ تصمیم نهایی فقط با Capability Policy Engine است. |
| `auto_agent.py` و `auto_agent_process.py` (Kode) | **حفظ قابلیت اجرا، ادغام حلقه** | کپی پروژه، ابزار فایل، Diff، Patch و Subprocess محدود حفظ می‌شود؛ Model Loop مستقل حذف و به Harness منتقل می‌شود. |
| `CodingAgentApplicationService`، `chat_code.py` و `code_agent.py` | **حفظ به‌عنوان Adapter** | رابط UI و تحویل درخواست کدنویسی را حفظ می‌کنند؛ هر Run کدنویسی با Harness اجرا می‌شود. |
| `kira/kse/*` | **حفظ قابلیت‌های دامنه، ادغام چرخهٔ اجرا** | Introspection، Health، Diagnose، Review، Repair، Update و Acceptance به پروفایل KSE در هارنس تبدیل می‌شوند. |
| `workflow_lifecycle.py`، `maintenance_orchestrator.py` و `maintenance_coordination.py` | **ادغام مالکیت** | Audit، Approval، Lease، Budget و Recovery حفظ می‌شوند؛ مالک Run/Checkpoint با هارنس و RunStore واحد خواهد بود. |
| `rust/memory_engine` | **حفظ** | تنها مرجع حافظهٔ معنایی بلندمدت؛ Python فقط Adapter برنامه است. |
| `rust/emotional_engine` | **حفظ** | تنها مرجع وضعیت احساسی، رابطه و Learning شخصیت؛ Mood Service و Avatar مصرف‌کننده‌اند. |
| `ChatPersistence` و مخزن SQLite چت | **حفظ** | تنها مرجع Transcript و Conversation. جایگزین RunStore نیست. |
| `kira/skills` | **حفظ و اتصال** | تنها کتابخانهٔ مشترک Skill با Enablement جداگانه برای هر شخصیت؛ Skill مجوز ابزار ایجاد نمی‌کند. |
| `kira/mcp` و Pluginها | **Adapter** | Discovery و Configuration به Descriptor معتبر تبدیل می‌شوند؛ اجرا فقط از ToolRegistry/ACI و Policy واحد عبور می‌کند. |
| Vision، Perception و `VisionApplicationService` | **حفظ با مرزبندی روشن** | Capture، تشخیص تغییر و Inference مسئولیت‌های دامنه‌ای مستقل‌اند؛ هارنس یک Observation محدود و زمان‌دار دریافت می‌کند. |
| Voice، Game Mode، WebIntel، News، Avatar و UI | **حفظ** | قابلیت‌ها و اتصال‌های فعلی باقی می‌مانند؛ هارنس فقط چرخهٔ کار را هماهنگ می‌کند. |
| `RuntimeLogWriter` و `request_trace` | **یکپارچه‌سازی مشاهده‌پذیری** | Logger موجود حفظ می‌شود و یک Trace Context همهٔ Run، Model Call، Tool، Approval و Recovery را به هم مرتبط می‌کند. |

شباهت نام دو فایل دلیل کافی برای حذف یکی نیست. هر فایل فقط پس از بررسی همهٔ Call Siteها، API عمومی، داده‌های ذخیره‌شده و سازگاری و پس از اثبات Parity بازنشسته می‌شود.

## ۳. معماری مقصد

```mermaid
flowchart TB
  UI[رابط Qt و Adapterهای Voice/Desktop] --> APP[سرویس‌های فعلی برنامه]
  APP --> HR[HarnessRuntime واحد]
  HR --> SM[RunStateMachine واحد]
  HR --> CTX[ContextBuilder واحد]
  CTX --> PROF[شخصیت و Session]
  CTX --> MEM[Adapter حافظهٔ Rust]
  CTX --> SK[Skills مشترک]
  CTX --> OBS[Perception با برچسب تازگی]
  HR --> MR[HybridRouter فعلی]
  MR --> PR[Providerها]
  HR --> ACI[ACI و ToolRegistry واحد]
  ACI --> POL[Capability Policy Engine واحد]
  POL -->|رد| HR
  POL -->|نیازمند تأیید| OWNER[تأیید مالک]
  OWNER -->|ادامهٔ همان Run| HR
  POL -->|مجاز| EXEC[Adapter اجرای Capability]
  EXEC --> DOMAIN[سرویس‌های دامنه‌ای کیرا]
  EXEC --> WORKER[Worker ایزولهٔ موردنیاز]
  WORKER --> SUP[Recovery Supervisor مستقل Rust]
  HR --> STORE[RunStore واحد]
  SUP --> STORE
  HR --> TRACE[Logger فعلی و Audit محافظت‌شده]
```

مسیر عادی هارنس داخل همان Modular Monolith برنامه اجرا می‌شود. فقط Worker ایزوله و Recovery Supervisor از مرز Process عبور می‌کنند. برای هر Tool Call یک Process جدید نمی‌سازیم. عملیات امن مرتبط می‌توانند در یک Job گروه‌بندی شوند، اما تک‌تک Invocationها همچنان Policy و Audit خود را دارند.

## ۳.۱ ساختار واقعی پکیج هارنس

ساختار زیر **چیدمان منطقی مقصد** برای تنها مالک Python در هارنس است. همهٔ این فایل‌ها هنوز وجود ندارند؛ هرکدام فقط هنگام شروع تسک HNS مربوط ساخته می‌شود. از قبل فایل خالی و اسکلت نمایشی تولید نمی‌کنیم.

```text
kira/harness/
  __init__.py
  api.py                    # تنها رابط submit/status/cancel/approve/resume
  runtime.py                # تنها حلقهٔ سطح‌بالای Run/Model/Action
  contracts/
    identity.py              # شناسه‌های مستقل و نوع‌دار
    run.py                   # Run، ورودی/خروجی، وضعیت و خطا
    capability.py            # قرارداد Capability و Invocation
    policy.py                # PolicyDecision و ApprovalTicket
    events.py                # رویداد نسخه‌دار Run
    budgets.py               # محدودیت منابع Run/Turn/Invocation
  lifecycle/
    state_machine.py         # تنها مرجع انتقال وضعیت Run
    admission.py             # اعتبارسنجی و پذیرش درخواست
    cancellation.py          # مهلت و لغو یکپارچه
  profiles/
    base.py                  # فقط تنظیمات پروفایل، نه حلقهٔ Agent
    chat.py
    coding.py
    research.py
    desktop.py
    voice.py
    kse.py
  adapters/
    context.py               # اتصال به ContextBuilder فعلی
    model.py                 # اتصال به HybridRouter فعلی
    tools.py                 # اتصال به ToolRegistry فعلی
    chat.py                  # ChatApplicationService و Transcript
    memory.py                # MemoryServiceAdapter
    emotion.py               # MoodStateService
    voice.py                 # VoiceApplicationService و Rust Voice
    vision.py                # VisionApplicationService و DesktopContext
    research.py              # WebIntel/WebSearch
    kse.py                   # سرویس‌های KSE و درخواست به Supervisor
    ui.py                    # نمایش رویداد و Approval در Qt
  aci/
    descriptors.py           # فرادادهٔ تایپ‌شدهٔ Capability
    decoders.py              # فقط یکسان‌سازی پروتکل Native/Text
    dispatcher.py            # تنها مسیر Dispatch ابزار
    results.py               # نتیجهٔ یکپارچهٔ Capability
  policy/
    engine.py                # تنها مرجع ALLOW/DENY/REQUIRE_APPROVAL
    approvals.py             # چرخهٔ تأیید یک‌بارمصرف و تغییرناپذیر
    provenance.py             # برچسب اعتماد و انتقال Taint
  planning/
    models.py                # RunPlan و Step
    adapter.py               # استفاده از منطق Planner فعلی
  persistence/
    protocol.py              # قرارداد یگانهٔ RunStore
    sqlite_store.py          # تنها ذخیره‌ساز وضعیت Run/Task/Checkpoint
    migrations/              # مهاجرت نسخه‌دار و مسیر Rollback
  execution/
    broker.py                # تنها مرز اجرای مجاز
    worker_protocol.py       # IPC محدود و احراز هویت‌شده
    workspace.py             # Adapter به Workspace فعلی
```

### مرز مالکیت و قواعد اتصال

- `HarnessRuntime` یک سرویس واحد برنامه است که چند Run مستقل و ایزوله را مدیریت می‌کند؛ منظور این نیست که همهٔ چت‌ها و شخصیت‌ها باید پشت یک صف جهانی سری شوند. Sessionهای مستقل Kira/Ren/Mika می‌توانند هم‌زمان پیش بروند؛ نوشتن روی یک Repository/Workspace با Lease و قفل تک‌نویسنده کنترل می‌شود.
- `ContextBuilder` در `kira/chat/context_builder.py` تنها سازندهٔ Context باقی می‌ماند. `adapters/context.py` فقط پل اتصال است، نه Prompt Builder یا Memory Retriever دوم.
- `adapters/model.py` از `HybridRouter` در `kira/hybrid_ai.py` استفاده می‌کند و اجازهٔ پیاده‌سازی Route Selection، Failover یا Health/Cooldown دوم ندارد.
- `adapters/tools.py` و `aci/dispatcher.py` از `kira/tools/registry.py` به‌عنوان تنها Registry و مرجع فراخوانی استفاده می‌کنند. MCP، Plugin، Function Calling بومی و پروتکل متنی `kira_tool` همگی Adapter همین مسیرند.
- Transcript در `kira/chat/persistence.py`، حافظهٔ معنایی در Rust `memory_engine`، Emotion/Relationship/Learning در Rust `emotional_engine` و تنظیمات در Store فعلی خودشان می‌مانند. RunStore فقط وضعیت اجرای کار را نگه می‌دارد.
- `kira/app/module_manager.py`، `DependencyContainer` و `kira/ui/bootstrap.py` همچنان مالک Composition و Startup/Shutdown سرویس‌های برنامه‌اند؛ این‌ها Agent Scheduler دوم نیستند و نباید در ابتدای کار جایگزین شوند.
- Coding از `auto_agent_process.py`، `auto_agent_workspace.py` و سرویس‌های Patch/Validation فعلی استفاده می‌کند. حلقهٔ مستقل مدل/Run مهاجرت می‌کند؛ قابلیت اجرای محدود و شواهد مفید آن حفظ می‌شود.
- Rust مالک دامنه‌های Memory، Emotion و Voice بلادرنگ، Primitiveهای مشترک و `rust/kse-supervisor` مورداعتماد باقی می‌ماند. **نباید** `rust/harness-runtime`، Scheduler دوم Rust یا Application Lifecycle موازی بسازیم.
- Supervisor تنها Process بازیابی مورداعتماد است. Worker موردنیاز، Adapter اجرای محدود است؛ نه Agent و نه مرجع Orchestration دیگر.

### قراردادهای مرزی

رابط عمومی فقط یک RunInput تغییرناپذیر می‌پذیرد. شناسه‌های `run_id`، `turn_id`، `invocation_id`، `character_id`، `session_id`، `conversation_id`، `profile_id`، `workspace_id` و `correlation_id` مستقل و نوع‌دارند. هر پیشنهاد ابزار یک InvocationRequest می‌شود و یک Policy دقیقاً همان Digest را مجاز، رد یا متوقف می‌کند. هر Side Effect باید Idempotency Key و شواهد پایدار Intent/Result داشته باشد؛ نتیجهٔ نامعلوم قبل از Retry بررسی می‌شود. پروفایل‌ها فقط دسترسی را محدودتر می‌کنند؛ اجازهٔ ساخت Run تو‌در‌تو یا اعطای Permission ندارند.

## ۴. چرخهٔ واحد اجرای کار (Run Lifecycle)

همهٔ کارهای کاربر، از پاسخ چت تا کدنویسی، تحقیق وب، Eye Mode، کنترل کامپیوتر و نگهداری KSE، وارد همین چرخه می‌شوند:

`CREATED → ADMITTED → CONTEXT_READY → MODEL_TURN → ACTION_PENDING → POLICY_CHECK → APPROVAL_REQUIRED / PAUSED → ACTION_RUNNING → ACTION_RESULT → MODEL_TURN → FINALIZING → COMPLETED`

وضعیت‌های نهایی دیگر: `FAILED`، `CANCELLED`، `EXPIRED`، `SAFE_STOP` و `RECOVERY_REQUIRED`.

قواعد:

- هر Intent سطح بالا یک `run_id` دارد؛ هر نوبت مدل `turn_id` و هر فراخوانی ابزار `invocation_id` جداگانه دارد.
- `character_id`، `session_id`، `conversation_id`، `profile_id`، `workspace_id` و `correlation_id` هویت‌های مستقل‌اند.
- Handoff فقط پروفایل فعال را تغییر می‌دهد و Run، Checkpoint، بودجه، Approval، Trace و Cancellation همان می‌مانند.
- تأیید به Hash همان Invocation، Scope، Run، نسخهٔ Policy و زمان انقضا مقید است.
- نتیجهٔ مبهم یک Side Effect نباید کورکورانه Retry شود؛ ابتدا باید وضعیت آن Reconcile شود.
- لغو Run به Stream مدل، Tool، Process Tree و Workerهای تحت مالکیت آن منتقل می‌شود.
- خروجی می‌تواند به‌صورت Stream نمایش داده شود، اما ثبت Transcript و وضعیت نهایی همچنان در مالک فعلی Chat Persistence انجام می‌شود.
- RunState، وضعیت Worker Session و Snapshot فایل‌های Workspace سه نوع وضعیت متفاوت‌اند.

مدل می‌تواند پیشنهاد بدهد، اما اجازه ندارد RunState، Approval، Budget یا Grant را مستقیم تغییر دهد.

## ۵. مالکیت قطعی هر مسئولیت

| مسئولیت | تنها مالک | کد فعلی مورد استفاده |
|---|---|---|
| چرخهٔ اجرا و حلقهٔ سطح بالا | `HarnessRuntime` و `RunStateMachine` | مسئولیت‌های تکراری Chat، ToolAgent، TaskPlan و KSE به این مالک منتقل می‌شوند. |
| وضعیت و Checkpoint اجرای کار | `RunStore` | TaskStore و State اجرایی KSE مهاجرت می‌کنند؛ Transcript/Memories/Emotion در مالک دامنهٔ خود می‌مانند. |
| ساخت Context | `ContextBuilder` | `kira/chat/context_builder.py` |
| Provider Gateway | `HybridRouter` | RoutePolicy، ProviderRegistry و ProviderRuntimeState |
| Registry و Dispatch ابزارها | `ToolRegistry` از مسیر ACI | Tool، Param، ToolResult و اعتبارسنجی فعلی |
| مجوز و تأیید | `CapabilityPolicyEngine` | سیاست AccessManager و Verifierهای مستقل KSE یک مرجع نهایی خواهند داشت. |
| اجرا و Workspace | `ExecutionBroker` | قابلیت‌های Kode و Worker فعلی با Supervisor Rust |
| اعتماد، Deployment و Recovery | `rust/kse-supervisor` | مؤلفه‌های فعلی Windows deployment، IPC، Path Policy و Recovery |
| Log و Trace | `RuntimeLogWriter` و Trace Context واحد | توسعهٔ `request_trace` و اتصال Audit محافظت‌شده |
| حافظهٔ بلندمدت | `rust/memory_engine` | MemoryServiceAdapter |
| احساسات شخصیت | `rust/emotional_engine` | MoodServiceAdapter و Avatar Projection |
| Transcript چت | `ChatPersistence` | Repository و Facade فعلی |
| Skills | `kira/skills` | کتابخانهٔ مشترک و تنظیمات فعال‌سازی شخصیت |
| رابط و چرخهٔ Device | Composition Root و Controllerهای Qt | UI فقط Intent می‌فرستد، وضعیت نمایش می‌دهد و Approval دریافت می‌کند. |

این Storeها داده‌های تکراری نیستند: Run State، تاریخچهٔ پیام، حافظهٔ معنایی و حالت احساسی چهار دامنهٔ متفاوت‌اند. ادغام بی‌دلیل آن‌ها کیفیت معماری را پایین می‌آورد.

## ۶. پروفایل‌ها به‌جای ایجنت‌های موازی

- **Chat:** پاسخ مکالمه‌ای، Persona، History و Actionهای مجاز.
- **PC/Action:** قابلیت‌های ToolRegistry و محدودیت‌های Policy.
- **Coding:** Repository Map، Workspace، Patch، Validation و Git.
- **Research:** WebIntel، Search و شواهد منابع.
- **Perception:** وضعیت فعلی Desktop/Game با کنترل تازگی و حریم خصوصی.
- **Voice:** ورودی و خروجی گفتار و لغو چرخهٔ مکالمه.
- **KSE:** Introspection، Health، Self-Review، Repair، Update و Maintenance.

پروفایل فقط تنظیمات، مجموعهٔ Capabilityهای مجاز، منابع Context، Budget و قرارداد خروجی است؛ ایجنت، Process، Scheduler، Policy یا RunStore جدید نیست. نقش متخصص در همان Run فعال می‌شود. Nested Agent Loop و اجرای موازی چند نویسنده پیش‌فرض نیست.

## ۷. Policy، مجوز و ایمنی ابزار

هر Capability باید شناسهٔ پایدار، نسخهٔ Schema، ورودی/خروجی معتبر، Scope شخصیت و Session، سطح Side Effect، محدودیت فایل/شبکه/منابع، Timeout، Cancellation، سقف خروجی، Idempotency و نوع Audit داشته باشد.

یک Policy Engine قطعی فقط یکی از سه نتیجه را می‌دهد: `ALLOW`، `DENY` یا `REQUIRE_APPROVAL`. رد بر مجوز مقدم است. نبود Policy، Capability ناشناخته، آرگومان خراب، Path نامعتبر، Scope منقضی یا شکست ثبت Audit برای اقدام حساس باید به رد منتهی شود.

دادهٔ مدل، Skill، فایل مخزن، متن صفحهٔ وب، Metadata مربوط به MCP و خروجی ابزار، ورودی غیرقابل‌اعتماد است و هرگز مجاز نیست Policy یا Permission را عوض کند.

## ۸. Persistence، Memory و Audit

### RunStore

تنها مالک ذخیرهٔ Run، Plan/Step، Checkpoint، Approval Reference، Budget، Lease، Idempotency، Worker Reference و Artifactهای وابسته به Run. باید Transaction، Migration، Recovery و قفل تک‌نویسنده داشته باشد. داده‌های TaskStore و وضعیت اجرایی Workflowهای KSE به آن منتقل می‌شوند. تا وقتی SQLite موجود برای این نیازها کافی است، Database جدید اضافه نمی‌شود.

### Storeهای دامنه‌ای موجود حفظ می‌شوند

- ChatPersistence: فقط Conversation و Transcript.
- Rust Memory Engine: حافظهٔ بلندمدت معنایی و Evidence هر شخصیت.
- Rust Emotional Engine: Emotion، Relationship، Learning و Emotional Memory هر شخصیت.
- Settings Store: تنظیمات کاربر و شخصیت.
- Workspace: محتوای فایل‌ها و Artifactهای کار کدنویسی.

### Audit و Observability

Trace Context واحد است. Logger ساخت‌یافتهٔ فعلی همچنان منبع Log عملیاتی می‌ماند. Audit پایدار فقط Decisionهای امنیتی، Approval، Intent/Outcome اقدامات جانبی، Patch/Deployment/Recovery و Checkpointهای حساس را نگه می‌دارد. کل برنامه Event-Sourced نمی‌شود.

اگر Audit یک اقدام حساس قابل ثبت نباشد، همان اقدام متوقف می‌شود؛ مکالمهٔ عادی نباید بی‌دلیل متوقف شود.

## ۹. مرز اجرای کد و بازیابی

- بازرسی Read-only مخزن محدود و مقید به Revision مشخص است.
- ابزارهای دامنه‌ای کم‌خطر هم از ACI و Policy مرکزی عبور می‌کنند.
- اجرای کد، Shell و تغییر فایل در Worktree موقت و Worker محدود انجام می‌شود.
- CPU، RAM، زمان، دیسک، خروجی و Process Tree سقف دارند.
- شبکه به‌صورت پیش‌فرض بسته است و فقط مقصد/پروتکل مجاز باز می‌شود.
- Secret داخل Prompt، Command Line، فایل Workspace یا Log عادی قرار نمی‌گیرد.
- اگر Isolation لازم روی Windows در دسترس نباشد، اجرا Block می‌شود و به سطح ضعیف‌تر پنهانی تنزل نمی‌کند.
- Recovery Supervisor مستقل Rust Manifest و وضعیت Activation را بررسی می‌کند و Rollback انجام می‌دهد؛ مدل، Tool Loop یا Planner در آن قرار نمی‌گیرد.
- نسخهٔ فعال Immutable است و نسخهٔ جدید پس از Health Gate پذیرفته می‌شود. بازیابی نباید دادهٔ کاربر را بازنویسی کند.

## ۱۰. چیزهایی که عمداً اضافه نمی‌کنیم

| گزینه | تصمیم |
|---|---|
| LangGraph | به‌عنوان Orchestration دوم اضافه نمی‌شود؛ فقط در صورتی قابل بررسی است که بتواند کامل جایگزین حلقهٔ فعلی شود و Store/Policy/Router/Tool دوم نسازد. |
| OpenAI Agents SDK | الگوهای Harness، Approval و Sandbox مرجع طراحی‌اند، نه وابستگی اجرایی؛ کیرا به مدل‌های محلی، Providerهای متعدد و Windows integration فعلی متکی است. |
| PydanticAI و فریم‌ورک‌های مشابه | Runtime دوم ممنوع؛ استفاده از مدل‌های Typed به‌تنهایی مجاز است، مشروط بر اینکه Loop دوم نسازند. |
| Redis/Kafka/RabbitMQ/Vector DB/Kubernetes/Microservices | فعلاً خارج از محدوده و فاقد توجیه عملی برای برنامهٔ دسکتاپ تک‌کاربره. |
| چند ایجنت خودمختار و Nested Loop | پیش‌فرض نیست؛ Handoff نقش در همان Run کافی است. |
| Scheduler/Logger/Provider Gateway/Tool Registry/Database دوم | ممنوع، مگر مالک فعلی رسماً جایگزین شود و این جایگزینی با اندازه‌گیری و Rollback ثابت شود. |

مستندات رسمی OpenAI جداسازی Harness از Compute و Resume کردن Run پس از Approval را به‌عنوان الگو شرح می‌دهند. ما این الگوها را بدون وابستگی به زیرساخت میزبانی‌شدهٔ آن‌ها در معماری داخلی کیرا پیاده می‌کنیم.【turn762400search0】

## ۱۱. ترتیب مهاجرت

۱. تثبیت Snapshot مخزن و ثبت مسیرهای همهٔ Model Loopها، Tool Callها، Approvalها، Taskها و Recoveryها.  
۲. تعریف Contract و مالکیت پیش از جابه‌جایی کد.  
۳. پیاده‌سازی Run Model، State Machine و RunStore پشت Adapterها بدون تغییر رفتار ظاهری.  
۴. تبدیل ChatApplicationService به ورودی/نمایش‌دهندهٔ Run واحد؛ Transcript همچنان در ChatPersistence می‌ماند.  
۵. انتقال حلقهٔ مدل/ابزار ToolAgent به Harness و حفظ ToolRegistry و قابلیت فعلی ابزارها.  
۶. تبدیل Planner/TaskStore به RunPlan/RunStore و مهاجرت امن Taskهای ذخیره‌شده.  
۷. انتقال حلقهٔ مدل Kode به Harness؛ Workspace، اجرای Process و Patch حفظ می‌شوند.  
۸. ادغام Workflow، Approval، Budget و Checkpoint در KSE با Run Lifecycle/Store واحد.  
۹. انتقال تمام مسیرهای Text، Native، MCP، Plugin و Command به ToolRegistry/ACI و Policy مرکزی.  
۱۰. اتصال Memory، Emotion، Voice، Vision، Game Mode، Research، Skills و UI از طریق Adapterهای Typed.  
۱۱. Shadow Mode فقط برای مقایسه استفاده می‌شود و حق اجرای Side Effect دوباره را ندارد.  
۱۲. پس از اثبات Parity تنها یک مسیر اجرای Production فعال می‌ماند؛ Loopها و Writerهای قدیمی بعد از مهاجرت Call Site و داده بازنشسته می‌شوند.

در مرحلهٔ طراحی هیچ قابلیت کاربر حذف نمی‌شود. حلقهٔ قدیمی فقط وقتی کنار می‌رود که مسیر جایگزین تمام رفتارهای قبلی را پوشش دهد.

## ۱۲. معیار پذیرش معماری

- Call Graph نشان دهد فقط یک حلقهٔ سطح‌بالای Model/Tool وجود دارد.
- فقط یک Model Gateway، Tool Registry، Policy Authority، RunStore و Execution Broker فعال باشد.
- جداسازی Kira/Ren/Mika در Run، Memory، Emotion، Approval، Context، Tool و Workspace حفظ شود.
- مدل‌های محلی و ابری از HybridRouter فعلی پشتیبانی شوند.
- Text، Native Function Calling، MCP، Plugin و Built-in Tool همگی به یک ACI برسند.
- یک عملیات تأییدشده بتواند Run را Pause کند، پس از Restart ادامه دهد، دقیقاً یک‌بار اجرا شود و یک نتیجهٔ Audit داشته باشد.
- Failure، Timeout، Cancellation و Crash باعث تکرار ناخواستهٔ Side Effect نشوند.
- Kode بتواند یک Patch را از همان Harness آماده و Validate کند.
- KSE بتواند از طریق همان Run بازرسی، تشخیص، Patch، Approval، Deployment و Rollback را انجام دهد.
- مالکیت Transcript، Memory و Emotion تغییر نکند.
- تست‌های Windows مربوط به Sandbox، IPC، Supervisor، Update و Power-loss روی سیستم هدف پاس شوند.
- وابستگی، Framework، Database یا Process جدید فقط با شواهد و تصمیم جایگزینی مجاز باشد.

## منابع معماری

- [OpenAI — Sandbox Agents: جداسازی Harness و Compute و انواع State](https://developers.openai.com/api/docs/guides/agents/sandboxes)
- [OpenAI — Agents API Architecture](https://developers.openai.com/api/docs/guides/agents-api/architecture)
- [OpenAI — تکامل جدید Agents SDK، ۱۵ آوریل ۲۰۲۶](https://openai.com/index/the-next-evolution-of-the-agents-sdk/)
- [OpenAI Agents SDK — Human-in-the-loop و ادامهٔ همان Run](https://openai.github.io/openai-agents-js/guides/human-in-the-loop/)
- [OpenAI Agents SDK — Handoff در همان Run سطح بالا](https://openai.github.io/openai-agents-python/sandbox/guide/)
- [LangGraph — مرجع Orchestration پایدار و Stateful](https://docs.langchain.com/oss/python/langgraph/overview)
- [OpenHands — Software Agent SDK](https://github.com/OpenHands/software-agent-sdk)

## ۱۴. الزامات کیفیت هارنس و جارویس (2026-12-04)

موارد الزامی (HNS-172 تا 183): اول ارزیابی با کارهای واقعی و ردگیری؛ اول یک مسیر کامل باریک و بعد گسترش؛ بودجهٔ تأخیر و مسیر سریع؛ تأیید نتیجه بعد از هر اقدام؛ فشرده‌سازی کانتکست و prompt caching؛ توقف سراسری؛ دسترسی گسترده ولی سطح‌بندی‌شده به PC؛ خودشناسی؛ خودآپدیت فقط از گیت‌هاب و تنظیم مغز با ارزیابی و تأیید مالک؛ کارهای پس‌زمینه و پیش‌دستانه داخل همان Run. سیاست، دکمهٔ توقف و supervisor توسط خود کیرا قابل تغییر نیستند.


---

# Source: `docs/PLATFORM_REBUILD_ARCHITECTURE.md`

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


---

# Source: `docs/PLATFORM_IPC_CONTRACT_V1.md`

# Kira Platform IPC Contract — Version 1 (KRP-004)

**Status (2026-12-13):** The v1 schema remains canonical. The active production bridge is now Tauri 2 → `kira_host_dispatch` → Rust `Host` / `Dispatcher`; the Qt WebChannel references below are historical migration context, not the production transport. Current frontend bridge: [tauri-ipc.js](../ui/src/bridge/tauri-ipc.js). Current native adapter: [main.rs](../ui/src-tauri/src/main.rs). Current Rust validation/dispatch: [envelope.rs](../rust/kira_ipc/src/envelope.rs) and [dispatch.rs](../rust/kira_ipc/src/dispatch.rs).  
**Canonical machine-readable source:** [ui-bridge-v1.schema.json](../kira/ui_bridge/ui-bridge-v1.schema.json)  
**Current generator:** [generate-bridge-contracts.mjs](../ui/scripts/generate-bridge-contracts.mjs); the Python generator is retained as historical/legacy tooling.  
**Generated TypeScript:** [contracts.ts](../ui/src/bridge/contracts.ts)  
**Generated Python models:** [generated.py](../kira/ui_bridge/generated.py)  
**Runtime validation and redaction:** Rust [schema.rs](../rust/kira_ipc/src/schema.rs), [envelope.rs](../rust/kira_ipc/src/envelope.rs), [dispatch.rs](../rust/kira_ipc/src/dispatch.rs), and [redact.rs](../rust/kira_ipc/src/redact.rs). The Python files are legacy compatibility implementation, not the active desktop Host path.

## 1. Authority and generation

The JSON Schema is the canonical v1 source. Do not hand-edit generated files. Update the schema, regenerate both language outputs, and run the generator in check mode in the same change.

From the repository root, run the current UI contract generator:

```powershell
cd ui
npm run contracts:generate
npm run contracts:check
```

The check command must exit 0 and print no stale-file error. TypeScript payload definitions are generated from the shared command/event schema. The active Rust Host loads the same canonical schema through `kira_ipc::schema`; Rust must not become a separately authored command registry. Python-generated models remain legacy compatibility output and are not the production desktop transport.

Historical v1 inventory on 2026-12-08: **85 allowlisted commands** and **34 named event types**. Current inventory inspected on 2026-12-13: **103 allowlisted domain commands** and **34 event definitions**. The command registry and payload property constraints live under `x-kira-commands`; event names live under `x-kira-events`. The current counts are source inventory only until `npm run contracts:check` and Rust contract tests are executed on the current commit.

## 2. Wire envelopes

All messages are UTF-8 JSON objects. Unknown top-level fields are rejected. `protocol_version` is the integer `1`; booleans, strings, missing versions and unknown versions are not coerced.

### 2.1 Command request

Required fields: `protocol_version`, `request_id`, `command`, `payload`. Optional identity scope: `character_id`.

- `request_id` is a non-empty, stable correlation ID (maximum 256 characters). A retry of the same logical operation must reuse the ID only when the operation is idempotent; non-idempotent operations require explicit idempotency semantics at the use-case boundary.
- `command` must be one of the schema's allowlisted command names.
- `payload` is an object validated against the exact command-specific schema. Unknown payload properties are rejected.
- `character_id` is explicit scope, never inferred from the active tab. When the payload also contains a character ID, the transport/application boundary must reject disagreement; the use case must authorize ownership rather than trusting either value alone.
- Session-bound commands carry `session_id` in their command-specific payload today. Session identity must be validated against the supplied character and conversation before any read or mutation.

### 2.2 Command response

Required fields: `protocol_version`, `request_id`, `ok`, `payload`.

- The response `request_id` must exactly match the request.
- A successful response has `ok: true` and no `error`.
- A failed response has `ok: false` and a required typed `error`.
- `error.code` is stable machine-readable classification; `error.message` is safe user-facing text; `recoverable` indicates whether a retry or user correction may succeed; optional `details` contains only redacted diagnostic metadata.
- Internal exceptions, stack traces, filesystem paths, provider response bodies and credentials must never be copied into an error response.

### 2.3 Event envelope

Required fields: `protocol_version`, `event_id`, `event_type`, `timestamp`, `payload`. Optional scope: `character_id`, `session_id`, `request_id`.

- `event_id` is unique per published event. Consumers may deduplicate repeated delivery by this ID.
- `timestamp` is ISO-8601 with an explicit timezone; UTC is preferred.
- Events are observations, not commands. Receiving an event never grants authorization.
- Character/session/request scope is included whenever the source operation has that scope. A consumer must not attach an unscoped event to whichever character happens to be active.
- Event names must be registered in `x-kira-events`; unknown event types are rejected by typed consumers rather than silently interpreted as a known event.

### 2.4 Stream chunks

A stream is correlated by `stream_id` and, when request-triggered, `request_id`. Chunks are numbered from zero or one consistently by the producer (the current event hub starts at one); each stream has monotonically increasing sequence numbers. Exactly one terminal chunk is emitted with `done: true`; after it, no more chunks may be emitted for that stream. Empty terminal chunks are valid. A failed/interrupted stream must also publish its terminal lifecycle event so consumers can close their state.

The current event hub transports stream data in a delivery wrapper with `kind: "stream"`; event data uses `kind: "event"`. The inner event/stream objects are the typed envelopes. Tauri transport work must preserve these delivery semantics or version the transport explicitly; it must not silently flatten or rename them.

### 2.5 Cancellation

Cancellation is a command, not a local UI-only state change. `chat.cancel_request` targets the original `request_id`; it does not create a new logical request. Cancellation is best-effort and race-safe:

1. The caller retains the original request ID and sends the cancel command.
2. The owner checks that the target request exists and belongs to the caller's authorized character/session scope.
3. The owner signals the operation's cancellation token; it does not blindly terminate unrelated work.
4. The original request produces one terminal outcome: completed, failed, cancelled or interrupted. A completion that wins the race remains completed.
5. The UI stops waiting only after the terminal outcome or a bounded transport timeout; it must not fabricate a successful cancellation response.

Cancellation is cooperative for provider calls, streams, model work, audio/capture and tool execution. Non-idempotent side effects are not automatically replayed after cancellation.

## 3. Identity and authorization

Identity is a security boundary, not UI metadata.

- `character_id` scopes character-owned conversations, memory, emotion, voice profile, skills and settings.
- `session_id` identifies one live interaction session and must be bound to exactly one character.
- `conversation_id` must be owned by the same character/session policy before history access or mutation.
- `request_id` correlates one request lifecycle; `event_id` identifies one event; `stream_id` identifies one stream; `turn_id` identifies the turn being changed. These identifiers are not interchangeable.
- The active character, selected route, current page or renderer-provided label is never an authorization source.
- Missing identity on a command that requires it is rejected before the application service is called.
- The UI receives only the minimum identity metadata needed to render scoped state.

The Rust use case remains the authorization authority. Schema validation proves shape and bounds only; it does not prove that the caller owns a character, session, conversation, file or capability.

## 4. Errors and compatibility

Stable error codes include the current classes: `invalid_request`, `feature_unavailable`, `invalid_argument`, `internal_error` and `bridge_closed`. New codes may be added compatibly. A code's meaning must not be repurposed after release.

V1 compatibility rules:

1. Do not change the meaning, type, requiredness or bounds of an existing field in v1.
2. Do not remove or rename a command/event or narrow a previously valid enum in v1.
3. Additive optional fields are permitted only when all v1 consumers ignore unknown optional fields safely; the current strict top-level envelope schema rejects undeclared fields, so update the canonical schema and regenerate both clients atomically.
4. A breaking change requires a new protocol version and an explicit adapter/migration. Never silently reinterpret v1 data.
5. Unsupported versions fail closed with a safe protocol error; no implicit downgrade.
6. Contract fixtures must cover both valid and invalid examples for every envelope and every command payload.

The current protocol parser enforces exact version equality. There is no negotiated downgrade path. Until a future negotiated protocol is explicitly implemented, the desktop host and bundled UI must ship as a matched protocol version.

## 5. Secret and privacy boundary

Requests may legitimately contain a secret only for an explicitly secret-writing command (currently `settings.set_secret`). Such values are transient input to the trusted Core and must not be logged, echoed, placed in events, included in diagnostics, or retained in renderer state longer than required to submit the operation.

All response payloads, error details, events and diagnostics pass through recursive secret redaction. Credential-like keys include API keys, authorization, access/refresh tokens, passwords, secrets, credentials and private keys, including normalized suffix variants. Redaction must happen before serialization/fan-out, not only in the UI renderer.

Additional rules:

- Secret reads return presence/masked metadata or opaque references, never the secret value.
- Raw local paths are not returned; path values are represented by safe labels or `[LOCAL_PATH]`.
- Raw audio, screen frames, transcripts, attachment bytes and unrestricted tool output are not broadcast as diagnostics/events.
- Redaction is defense in depth, not permission to accept secrets in arbitrary payloads. Secret-bearing commands remain explicitly allowlisted.
- Logs record command name, correlation ID, outcome and safe metadata only.

## 6. Transport independence and Tauri mapping

The command dispatcher and event hub are transport-neutral application-boundary components. Qt WebChannel is only the current transport adapter. Tauri must call the same application use cases through a Rust-owned composition root and expose only a thin, allowlisted command/event adapter.

The Tauri implementation must not:
- duplicate the command registry or authorization policy in JavaScript;
- create a second application Runtime per window;
- let the frontend access databases, secrets, filesystem, shell, provider SDKs or device APIs directly;
- treat a successful IPC send as successful command completion;
- emit events after the owning Runtime has shut down;
- permit an event from one character/session to update another character/session's UI.

Rust DTOs should use explicit serde names matching the snake_case wire format, deny unknown fields for envelope types, validate IDs/version/bounds before dispatch, and map typed application errors to the v1 error envelope. Do not serialize internal Rust error/debug representations to the renderer.

## 7. Known implementation boundary and follow-up

The current repository already contains the canonical v1 JSON Schema, a Python runtime validator/dispatcher, event/stream hub, recursive redaction, and a generator for TypeScript and Python payload types. This task freezes their contract semantics; it does not claim that Tauri or the Rust production composition root is wired.

The current generated TS `CommandRequest` / `CommandResponse` types and Rust serde DTOs must remain aligned with the canonical schema as the Rust/Tauri host is implemented. Concrete Rust types and cross-language fixtures belong to KRP-011/012 and Tauri integration belongs to KRP-030. The legacy Qt transport remains until the Tauri cutover task proves parity; it is not the final host.

## 8. Verification

Source-level review on `new-main` inspected the canonical schema, generator, generated TypeScript/Python files, protocol parser, dispatcher, event hub and current Tauri scaffold. The generator provides the reproducible check:

`python -m kira.ui_bridge.codegen --check`

No test suite, generator command, frontend typecheck, Rust build, Tauri launch, WebView2 test or GitHub Actions workflow was run during this documentation task. Those remain explicit execution gates; this record does not claim they passed.
