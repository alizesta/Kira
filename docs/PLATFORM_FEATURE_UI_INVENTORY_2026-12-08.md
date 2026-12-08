# Kira Platform Rebuild — End-to-End Feature and UI Inventory

**Snapshot date:** 2026-12-08  
**Branch:** `new-main`  
**Source baseline:** `853bc5cfa11698a07ddb1e4d370f685bdf1fe2e2` (application/source snapshot inspected before the KRP-001 claim-only commit)  
**Purpose:** Reconcile the legacy PySide6 product UI, the React/WebShell implementation, existing shared UI packages, current page registries, native dialogs/window surfaces, and the target Rust/Tauri/React ownership model.  
**Evidence class:** Source-derived inventory. No application was launched, no browser/Qt/Tauri render was inspected, and no Windows/hardware acceptance was run. Anything requiring runtime observation is explicitly marked unknown.

## 1. Executive findings

1. **The current production desktop shell is still Qt/PySide6.** The product MainWindow and its feature-controller composition live under `kira/ui/`. The React/WebShell is an opt-in UI path hosted by Qt WebEngine and receives Core operations through the Python QWebChannel bridge. The default/fallback path is still the legacy Qt UI.
2. **There are two related but not yet consolidated React areas.** `ui/` contains shared React/TypeScript packages (tokens, glass, icons, i18n and Settings) plus a visual catalogue. `ui-spike/` contains the actual Vite application shell, page registry, Chat, Voice, Memories, Gallery and Preview route components. KRP-040 must consolidate these into one canonical workspace; the present tree is not yet one production frontend.
3. **The Tauri folder is a scaffold, not the desktop host.** The inspected `ui-spike/src-tauri/src/main.rs` only starts a default Tauri Builder. It does not construct the Kira Rust application runtime, register typed commands/events, or replace the Qt host.
4. **Route presence is not feature completion.** The React `PAGE_REGISTRY` marks its six route entries as `available`, but Gallery is a static character-art view, Memories is a basic Kira-scoped note list, Home resolves to the same Chat workspace, and several other workflows are absent from dedicated routes. The Python `PageRegistry` also labels every default entry `preview=False`; neither registry is a completion certificate.
5. **Current overall UI status is mixed/partial.** Many workflows already operate through existing Python application services and some Rust subsystems, but production ownership, IPC, lifecycle, host integration and page parity remain transitional. All features must be migrated by vertical slice and their exact Qt implementation removed in the same migration task after parity tests pass.

The older [source-derived Qt UI inventory](UI_INVENTORY.md) remains useful for detailed legacy widget/controller behavior and observed settings keys. This document adds the React/WebShell reconciliation and explicit migration ownership/status map; it does not claim that visual or target-Windows behavior has been verified.

## 2. Status vocabulary

- **IMPLEMENTED (legacy):** The inspected Qt/Python implementation contains the user workflow, but it is still attached to the legacy host and is not accepted as the final architecture.
- **PARTIAL:** A meaningful implementation exists, but material workflows, cross-character scope, host integration, failure/lifecycle coverage or target parity are incomplete.
- **PREVIEW:** The route/control is present but is primarily presentational or has only a narrow subset of the promised feature.
- **MISSING:** No complete user-facing implementation was found in the inspected source snapshot.
- **DEFERRED:** The capability is intentionally postponed until its owning migration phase; it is not to be presented as complete.

A React route can be technically routable and still be PREVIEW or PARTIAL. Status applies to the whole user capability, not merely the existence of a component.

## 3. Product pages and major feature surfaces

| Feature / surface | Current Qt/Python implementation and owner | Current React/WebShell implementation | Status and evidence gap | Final owner |
|---|---|---|---|---|
| Chat / conversations | Main chat surface assembled by `VoiceSettingsController`; session/history/message lifecycle in `SessionController` and `ChatController`; calls Chat and Session application services | `ChatWorkspace` uses the real QWebChannel bridge for conversations, history, streaming, cancellation, attachments, message actions and scoped operations | **PARTIAL.** Substantial functionality exists in both paths, but WebShell is still Qt-hosted and uses transitional Python IPC; complete behavioral parity and Rust ownership are not proven | React presentation; Rust Chat/Session application and domain services; Tauri typed IPC/native file capabilities |
| Home / Dashboard | Home and Chat currently point to the existing chat tab; the three-column dashboard skin is applied around that surface | `home` and `chat` are separate registry IDs, but the app renders the same Chat workspace rather than an independent Home dashboard | **PARTIAL.** No distinct, fully functional Home route/dashboard contract was found | React Home page and shell; Rust-backed character/status/dashboard use cases; Tauri only for native shell actions |
| Characters / profiles | `CharacterSettingsController` and `CharacterService` support profile CRUD, theme, traits/personality, notes/resources, initiative and per-character voice configuration | Settings domain panels expose character list/select/create/update/delete and active-character switching through the bridge | **PARTIAL.** Dedicated character-management page/surfaces and complete Kira/Ren/Mika end-to-end isolation are not proven in WebShell; Memories currently hardcodes Kira | React character/profile pages; Rust Character/Profile and identity scope; Tauri file/art selection |
| Appearance / theme | Qt Appearance page applies background, brightness, glow, transparency and Acrylic/Mica/off through the appearance runtime and window adapter | Shared tokens/glass packages plus Settings Appearance group; WebShell exposes UI language/text scale; native DWM effects remain host work | **PARTIAL.** Shared design foundation exists, but actual Windows material effects, per-character parity and final WebView rendering are unverified | React design system/presentation; Rust validated settings/theme state; Tauri native window effects |
| General Preferences / localization | Qt Preferences page includes language, web-search depth/fallback, design-guidance, history and memory actions, About/version | WebShell exposes Persian/English and text scale; Settings package defines broader groups, but the active Settings page hides some groups | **PARTIAL.** The active Settings composition does not expose every declared settings group and command | React preferences/localization UX; Rust settings validation/persistence; Tauri OS integration only where needed |
| Provider / model / route settings | `ProviderSettingsController` handles providers, credentials, model catalogue/import, Ollama, route/failover, benchmarks and network policy | Settings domain panels cover provider/route workflows through QWebChannel; credentials use dedicated secret-write calls | **PARTIAL.** UI is bridged to Python/Core, and full secret, provider lifecycle, offline and failure parity is not proven through Tauri IPC | React settings forms; Rust provider/routing/policy services; Tauri secure OS/vault integration |
| Voice / audio settings | `VoiceSettingsController` plus `RuntimeController`, `VoiceApplicationService` and ASR management own Voice page, devices, models, tests and live listening | Core-backed Voice page exposes route, devices/hot-plug, mic test/levels, ASR catalogue/install/cancel, WAV transcription, TTS test, Gemini Live settings, backend diagnostics | **PARTIAL.** Broad UI exists, but the bridge remains QWebChannel and the device/lifecycle owner is not yet exclusively Rust/Tauri | React Voice UI; Rust Voice runtime and device/session authority; Tauri native audio/device notifications |
| Voice Call (dedicated call experience) | Legacy inventory marks Voice Call navigation as a coming-soon placeholder; chat Call action mirrors the live toggle when available | Voice page can start/stop a voice conversation, but no independent, complete Voice Call product surface was found | **MISSING / DEFERRED.** Do not equate Voice settings or a start/stop control with a finished call surface | React call experience; Rust call/session/Voice orchestration; Tauri audio lifecycle |
| Eye / Vision | `AttachmentsVisionController` and `EyeVisionPage` cover attachment and capture workflows, monitor/profile/budget, visual session, OCR and privacy checks | Settings Eye/Vision domain controls, vision commands, monitor/budget controls and explicit privacy-gated capture are exposed through the bridge | **PARTIAL.** Capture authority and foreground/privacy behavior still depend on transitional host/services; real device/permission parity is unverified | React controls; Rust vision policy/session/frame authority; Tauri capture/monitor/permission adapters |
| Game Mode / Game Audio | Game Mode application service plus Qt controllers handle game profiles, desktop context, audio listener, commentary and highlights | WebShell exposes Game Audio state/error events and bounded status, Eye/Game settings and safe feedback; raw transcripts are intentionally not mirrored | **PARTIAL.** Full audio/capture ownership and all Game Mode workflows are not migrated to the target architecture | React Game Mode UI; Rust policy, game context and bounded event processing; Tauri capture/audio/native integration |
| News / Journal / AIWU | `NewsFeedService` and `NewsFeedPanel` render region-aware feeds inside the chat/dashboard shell | WebShell has a Journal/News sheet with refresh and manual region confirmation; region is Core-backed | **PARTIAL.** It is a sheet/surface rather than a complete standalone route; content, pagination and character boundaries need parity evidence | React feed/article/journal pages; Rust news/research application services; Tauri notifications if required |
| Memories | Qt Memory dialog and existing Rust Memory subsystem; legacy dialog is a separate surface from the main page registry | `MemoriesPage` calls `memory.list`, `memory.add_note` and `memory.delete_item`; those calls hardcode `character_id: "kira"` | **PARTIAL.** Basic note operations exist, but this page is not character-selectable and is insufficient proof of complete Memory search/learning/forget/recovery workflows | React Memory pages; Rust `memory_engine` and application services; no direct UI persistence |
| Gallery | Character profile/art selection exists in Qt settings; no complete standalone gallery workflow identified | `GalleryPage` renders three character avatar images and a local expand/collapse selection; no gallery service or asset-management contract is called | **PREVIEW.** Static character-art display only; no real collection, import, persistence or gallery actions | React Gallery UI; Rust metadata/index/persistence; Tauri file selection and safe asset access |
| Skills | General/Skills Qt page uses the shared-skills service for list/install/enable/disable/uninstall | Settings package has Skills domain panel and bridge operations for list/enable/uninstall; shared skill behavior is Core-backed | **PARTIAL.** Install/import and shared capability behavior need complete parity, permissions and Kira/Ren/Mika scope tests | React Skills management; Rust shared skill registry/installer/authorization; Tauri file picker |
| MCP / integrations | Provider/AI settings exposes MCP registry integration through existing services | Settings domain panel provides MCP listing/configuration surfaces via Core bridge | **PARTIAL.** Full lifecycle, authorization, secret handling and typed native/Core contracts are not accepted yet | React integration UI; Rust registry/authorization/dispatch; Tauri secure storage as adapter |
| Kode / coding tools / projects | Existing coding-agent service and Qt project/approval dialogs own selection and approvals; execution is not a UI-only concern | WebShell mirrors bounded Kode progress/output and a Kira-scoped stop command; generated markup is converted to text | **PARTIAL.** Project selection and approval dialogs remain native Qt; full execution broker and authorization migration is outstanding | React project/task/output UI; Rust Kode/execution broker and approval policy; Tauri process/workspace native adapter |
| Logs / diagnostics / Supervisor | Optional Qt Logs page plus existing diagnostic/log-capture and Supervisor paths | Settings/diagnostics and searchable redacted console snapshot/clear commands are present in WebShell | **PARTIAL.** Optionality, redaction, audit, failure behavior and all diagnostic ownership need consolidation | React diagnostics UI; Rust tracing/diagnostics and Supervisor contracts; Tauri process/OS health adapter |
| Help / About | Qt Help and About/version rows exist under General/Preferences | Settings workspace includes a Help group | **PARTIAL.** Content and update/version actions have not been verified as a complete migrated workflow | React Help/About pages; Rust version/update metadata; Tauri updater/OS integration |
| Notifications / clipboard / shortcuts / drag-and-drop | Qt window boundary and controllers install shortcuts, drag/drop, clipboard, notifications and window actions | WebShell exposes explicit host actions for notifications, clipboard and tray/window toggles; Chat handles attachment payloads | **PARTIAL.** Current host calls cross the Qt bridge and must be replaced with allowlisted Tauri capabilities | React intent/presentation; Tauri OS commands; Rust authorization and validation where side effects are sensitive |
| Companion / overlay / multi-window | Qt companion window/bubble, always-on-top, edge/focus/positioning, tray and animation services are current owners | WebShell exposes companion toggle/control actions but does not replace the native companion/overlay implementation | **PARTIAL (legacy implemented).** Native behavior remains Qt-owned; no production Tauri multi-window implementation found | React companion surfaces; Tauri windows/tray/positioning; Rust lifecycle, character scope and policy |
| Window frame / system tray / native effects | Custom Qt frame, minimize/close-to-tray, DWM Mica/Acrylic, window flags, resize and shutdown paths | Browser shell runs inside Qt WebEngine; it intentionally delegates native titlebar/tray/DWM behavior to host | **IMPLEMENTED (legacy) / MISSING (target host).** WebShell host actions do not constitute a Tauri desktop host | Tauri native window/OS capabilities; Rust lifecycle; React frameless titlebar and accessible controls |
| Dialogs / pickers | Existing Qt memory/model-picker dialogs plus Kode project/approval and native file/dialog workflows | Shared glass package supplies reusable Dialog/Sheet primitives; Settings has custom domain dialogs; host file/approval dialogs remain Qt | **PARTIAL.** A reusable visual primitive is not equivalent to migrating each workflow and its cancellation/error lifecycle | React in-app dialogs; Tauri native file/OS dialogs; Rust approval and validation |
| Search / research / image search | ChatController, ChatSearchApplicationService and WebSearchService handle search intents; preferences control web/image search | Chat command parser and Core-backed preferences retain `/web` and `/img` flows | **PARTIAL.** Search/source provenance, freshness, cancellation, fallback and policy ownership have not moved to Rust | React result/source presentation; Rust research/search policy and orchestration; network clients as adapters |

## 4. Registry and workspace reconciliation

### React route registry

Source: `ui-spike/src/navigation/pageRegistry.js` and `ui-spike/src/App.jsx`.

| Registry ID | Declared label/status | Actual current behavior | Inventory status |
|---|---|---|---|
| `chat` | `available` | Core-backed ChatWorkspace via QWebChannel | PARTIAL |
| `home` | `available` | Resolves to the same Chat workspace; not a separate Home dashboard | PARTIAL |
| `memories` | `available` | Basic list/add/delete note page, currently hardcoded to Kira | PARTIAL |
| `gallery` | `available` | Static Kira/Ren/Mika avatar cards | PREVIEW |
| `voice` | `available` | Core-backed Voice controls through QWebChannel | PARTIAL |
| `settings` | `available` | Core-backed SettingsWorkspace through QWebChannel; visible-group filter limits actual pages | PARTIAL |

The string `available` means only that the route is registered/renderable. It must not be used as a feature-completion signal. The generic `PreviewPage` is the fallback for an unresolved page and explicitly states that no functionality is simulated.

### Legacy Python page registry and tabs

Source: `kira/ui/page_registry.py`, `kira/ui/main_window_composition.py` and `docs/UI_INVENTORY.md`.

The Python `PageRegistry.DEFAULT_PAGES` lists chat, memories, home, gallery, voice and settings with `preview=False`. This is metadata/lifecycle state, not evidence that each page has a corresponding implemented screen. The actual Qt tab surfaces found in the source inventory are:

- Chat (including dashboard/Journal centre-surface switching).
- Characters.
- Appearance.
- General, containing Preferences, Skills and Help.
- AI/provider/model/route settings.
- Voice.
- Eye/Vision.
- Logs, only when the console-log capture service is injected.

The legacy inventory identifies Memories, Gallery and Voice Call as coming-soon navigation placeholders in the older dashboard, even though Memory is also available through a separate dialog and the WebShell now has a narrow Memories page. The discrepancy is resolved by treating each distinct workflow separately rather than inferring completion from a registry entry.

### React workspace split

- `ui/` holds shared packages: `@kira/tokens`, `@kira/glass`, `@kira/icons`, `@kira/i18n`, `@kira/settings`, and the local visual catalogue.
- `ui-spike/` holds the actual Vite app shell, route registry, Chat, Voice, Memories, Gallery, Preview, CSS, QWebChannel adapters and Tauri scaffold.
- `ui/packages/settings` declares groups for appearance, assistant, characters, connections, eye, news, preferences, skills and voice. The active WebShell `SettingsPage` filters visible groups to appearance, characters, connections, eye, skills and help, and separately renders language/text scale. Therefore assistant, news, preferences and voice settings are not all surfaced through that one SettingsWorkspace even though group/domain code exists; Voice is provided through a separate route.
- The package boundary is therefore **shared UI foundations plus a separate application**, not yet one canonical frontend workspace. This is the explicit purpose of KRP-040.
- `ui-spike/src-tauri` is not wired to the product runtime: the inspected entry point is only a default Tauri Builder and the scaffold has no typed Kira command/event composition. KRP-030/031 remain required.

## 5. Cross-cutting legacy surfaces and user actions

| Surface / action | Current evidence and owner | Status | Target ownership |
|---|---|---|---|
| Conversation sidebar actions (new, switch, rename, pin, share/export, archive, trash/delete) | SessionController and ChatApplicationService; QWebChannel ChatWorkspace commands and scoped bridge calls | PARTIAL | React rendering; Rust conversation application/domain contracts |
| Message actions (copy, edit, regenerate, speak) | ChatController/SessionController and Voice service; WebShell supports attachment-aware edit/regenerate and read-aloud | PARTIAL | React interaction; Rust Chat/Voice operations; Tauri clipboard |
| File/image attach, paste, drop and capture | Qt attachment adapters and vision controller; WebShell caps attachment count/size and uses Core attachment management | PARTIAL | React composer; Rust validation/authorization; Tauri file picker/clipboard/capture |
| Character switch and per-character state | CharacterService, SessionApplicationService, MoodService and profile settings; web has character commands but some page flows hardcode Kira | PARTIAL | Rust is identity authority; React holds presentation-only selection |
| Save/apply/restart/close-to-tray | LifecycleController and RuntimeSettingsApplicationService | IMPLEMENTED (legacy) | Rust application lifecycle plus Tauri OS/window adapter |
| Microphone/speaker lifecycle, model download and cancellation | VoiceApplicationService, ASR manager, workers; Rust voice crates exist but are not the sole production owner | PARTIAL | Rust exclusive device/voice owner; Tauri device integration; React status and controls |
| Screen capture, monitor selection and foreground privacy | AttachmentsVisionController, Vision/DesktopContext/GameMode services; WebShell explicit capture permissions | PARTIAL | Rust permission/freshness/frame authority; Tauri capture adapter; React consent/status |
| Tray/companion/overlay/window movement | Qt native frame, companion/window controller and platform effects | IMPLEMENTED (legacy) | Tauri windows, tray, positioning and notifications; Rust policy/lifecycle |
| Kode project selection and approval | Legacy Qt dialogs and coding-agent application service | PARTIAL | Rust authorization/approval/execution broker; React project UI; Tauri process/workspace integration |
| Runtime logs and diagnostic export | Optional console-log capture; WebShell redacted console snapshot and clear-visible action | PARTIAL | Rust diagnostics/audit; React diagnostics; Tauri process metadata |
| UI language, mixed-direction text and accessibility | Existing fa/en UI support in Qt and React i18n; actual host rendering has no target proof | PARTIAL | React i18n/accessibility; Rust stores validated preferences; Tauri provides scale/DPI integration |

## 6. Current ownership graph versus target ownership

### Current implementation ownership (observed)

- **Qt/Python presentation and host:** `kira/ui/main_window.py`, `main_window_composition.py`, feature controllers, page modules, dialog modules, custom frame, companion/window, shortcuts, Qt workers and QWebEngine host.
- **Python application services:** Chat, Session, Character, Provider, Settings, Voice, Vision, Desktop Context, Game Mode, News, Skills, Kode and lifecycle workflows are still connected through the Python application/service graph.
- **Transitional Web transport:** `kira/ui_bridge`, `window.kiraBridge`, QWebChannel and the `kira-qt-bridge-ready` event connect the React WebShell to Python/Core services.
- **React presentation:** `ui-spike/src` owns the WebShell application/routes; `ui/packages` owns shared presentation/settings primitives. No domain policy or direct database ownership should be added here.
- **Existing Rust subsystems:** `rust/kira-core`, `rust/kira_harness_core`, `rust/memory_engine`, `rust/emotional_engine`, `rust/kira_voice_runtime` and `rust/kse-supervisor` already contain reusable primitives or domain/runtime capabilities. Their presence does not mean they are yet the single production application composition root.

### Required target ownership

| Responsibility | Sole target owner | Must not own it |
|---|---|---|
| Domain invariants, application use cases, persistence decisions, character/session identity, provider policy, authorization, Harness Run lifecycle, Voice/Vision/Game/Memory/Emotion/Kode orchestration | Rust Core/application/domain crates | React components, Tauri command handlers, Python app services |
| Window, tray, notifications, clipboard, shortcuts, file dialogs, OS audio/capture/window APIs, multi-window and WebView2 hosting | Tauri 2 native adapters with narrowly scoped Rust platform services | React domain code, legacy Qt, Python UI host |
| Routes, pages, forms, chat rendering, accessible interactions, RTL/LTR, design system, toasts and visual state | One React/TypeScript application | Qt widgets, Rust domain code, direct DB/secret access |
| Cross-boundary commands, events and streams | Versioned typed Rust ↔ Tauri ↔ TypeScript contracts | QWebChannel compatibility bridge or untyped arbitrary command dispatch |
| External network/model/search/MCP integrations | Explicit Rust-owned application ports with isolated provider/client adapters | React components or a second hidden Python policy engine |

Character identity and session scope are Rust-owned data contracts. React may present the active selection but may not infer authority from a global tab or silently hardcode a character. Skills remain shared installable capabilities with explicit per-character authorization/association; Kira, Ren and Mika must use the same capability catalogue without leaking profile/session state.

## 7. Inventory of relevant source locations

**Legacy application shell and pages**
- `kira/ui/main_window.py`, `kira/ui/main_window_composition.py`
- `kira/ui/page_registry.py`, `kira/ui/pages/`
- `kira/ui/main_window_chat.py`, `main_window_session.py`, `main_window_voice_settings.py`, `main_window_provider_settings.py`, `main_window_attachments_vision.py`, `main_window_runtime.py`
- `kira/ui/dialogs/memory.py`, `kira/ui/dialogs/model_picker.py`
- `kira/ui/companion_session.py`, `kira/ui/custom_window_frame.py`, `kira/ui/window_feature_controller.py`
- `docs/UI_INVENTORY.md`, `docs/UI_VISUAL_SPEC.md`

**React application and shared packages**
- `ui-spike/src/App.jsx`, `navigation/pageRegistry.js`, `chat/ChatWorkspace.jsx`
- `ui-spike/src/pages/{Settings,Voice,Memories,Gallery,Preview}Page.jsx`
- `ui-spike/src/bridge/{call.js,contracts.ts}`
- `ui/packages/{tokens,glass,icons,i18n,settings}/`
- `ui/catalogue/`

**Host and backend boundaries**
- `ui-spike/src-tauri/Cargo.toml`, `ui-spike/src-tauri/src/main.rs`
- `kira/ui_bridge/` (transitional QWebChannel bridge)
- `rust/Cargo.toml` and the existing Rust crates listed in Section 6

## 8. Known unknowns and non-claims

- No actual Qt, WebView2, Tauri or browser runtime was launched for this inventory.
- No target-Windows screenshot, DPI, GPU, input-latency, native window-effect, audio device, monitor/capture permission, tray, overlay or long-session check was run.
- A source-declared route, setting, command or page component does not prove its backend command succeeds in a packaged product.
- Static image paths in Gallery do not establish an asset-management workflow.
- Presence of Rust crates does not prove those crates are wired into the production composition root.
- Current UI visual details and known source-level discrepancies should be cross-checked against [UI Visual Specification](UI_VISUAL_SPEC.md) and [UI Inventory](UI_INVENTORY.md). No visual approval is implied.

## 9. KRP-001 completion boundary and next tasks

KRP-001 is complete as a **source-backed inventory and ownership map** when this document is reviewed alongside the detailed legacy [UI Inventory](UI_INVENTORY.md), the current React sources listed above and the platform target architecture. Runtime screenshots, behavior parity, security tests and target-Windows acceptance remain independent gates and must not be claimed by an inventory task.

Recommended next sequence:
1. KRP-000 — capture the immutable source/test baseline, including owner-only local/Windows test limits.
2. KRP-002 — trace runtime dependencies, lifecycle, state/device owners and Python/Qt/Rust call graphs.
3. KRP-010 — audit every Rust Cargo manifest, public API and crate dependency edge before adding Kernel or composition-root code.
4. KRP-040 and KRP-030 remain the frontend workspace and Tauri-host milestones; neither should be mistaken for already completed by the existing spike.

