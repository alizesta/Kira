# Kira UI Tracker

> **Scope:** Rebuild Kira's user interface from scratch on the best-suited technology, keeping the current chat page look (or improving it) and giving every other page the same **matte frosted-glass + neon** language. Covers the architecture, tabs/navigation, settings and the Voice settings page. Companion to [`PROJECT_TRACKER.md`](PROJECT_TRACKER.md) (rules 1–18 apply; testing is owner-managed, rule 6).
> **Rule 10 is lifted only for the tasks in this file.** The 3D/animated avatar is **out of scope for now**; the UI reserves a slot for it (see A5).
> **Voice architecture:** [`VOICE_RUST_ARCHITECTURE_FA.md`](VOICE_RUST_ARCHITECTURE_FA.md).
> **Last Updated:** 2026-12-03 · **Status of this file:** implementation is underway. Completed-code, owner-validation and sequencing-waiver states are recorded separately per task.

---

# Part A — Architecture

## A1. Owner decisions (2026-12-02)

- The UI may be rewritten from scratch, in any language/stack, if that is better.
- The **chat page look is liked**: keep it faithfully, or improve it. All other pages adopt the same look.
- Theme: **neon + matte frosted glass** (reference: `github.com/0kzh/glisse`, "iOS 26 Liquid Glass for the web"; chat reference: the "Neon Companion Dashboard").
- No 3D avatar for now (a static portrait stays; a live avatar comes later).
- Reference machine: **Intel Core i5-12100F (no integrated GPU), AMD Radeon RX 6600 XT, 32 GB DDR5**; Windows version to be confirmed.

## A2. Recommendation

**Split the product into a headless Core and a thin Shell, and build the UI as a web front-end (TypeScript + React) hosted in the existing PySide6 window first, with an optional Tauri/WebView2 shell later.**

```
┌────────────────────────── Kira UI (TypeScript + React, bundled, offline) ─────────────────────────┐
│ design system (tokens · @kira/glass · neon icons) · pages · settings framework · i18n/RTL         │
└──────────────────────────────▲──────────── typed commands · events · streams ────────────────────┘
                               │  KiraBridge (one schema, two transports)
        QWebChannel (in-process, phase 1)  |  loopback WebSocket + per-launch token (Tauri, later)
┌──────────────────────────────┴───────────────────────────────────────────────────────────────────┐
│ Kira Core (Python services + Rust runtimes): chat/session · characters/emotion · memory ·        │
│ providers/routes · voice (U1 facade → Rust runtime) · vision · news · game mode · skills/MCP ·   │
│ settings store · diagnostics                                                                      │
└───────────────────────────────────────────────────────────────────────────────────────────────────┘
Shell (phase 1): PySide6 window + QWebEngineView (window frame, tray, hotkeys, DWM Mica/Acrylic via winfx)
Shell (optional later): Tauri 2 + WebView2, same UI, same schema, WebSocket transport
```

**Why this is the best fit (reasoned from the code and the owner's goals):**

1. **Visual ceiling.** Liquid-glass quality (blur + edge refraction + rim light + press physics) is native to a browser compositor. `glisse` (MIT) already implements it for the web; Qt Widgets can only fake it with CPU-baked pixmaps and cannot blur live siblings. Chromium-based hosts (QtWebEngine, WebView2) satisfy glisse's Chromium-only refraction path.
2. **Persian-first.** Chromium has first-class Arabic-script shaping, BiDi and RTL via CSS logical properties. Several Rust-native UI toolkits have weak or unverified RTL/Persian shaping — a high risk for this app.
3. **Future avatar.** The owner's Live2D/3D plans have far richer web tooling than Qt (Live2D and VRM/three.js ecosystems), and the UI slot can host a WebGL canvas without a second UI stack.
4. **Architecture.** The voice runtime already moves to typed commands/events (A9/A11). Making the **whole UI** talk to Core through the same kind of contract removes the 0.8 MB of Python widget glue (`kira/ui`, ≈ 60 modules, estimated from file sizes) from the application layer, keeps the existing `kira/app` services, and lets any shell attach.
5. **Risk control.** The new UI runs behind `ui_engine = legacy_qt | web`; the legacy Qt UI stays until owner acceptance (rule 13). The decision is gated by a measured spike (UI Task G0) on the reference machine.

**Costs and risks (honest):**
- It is a large rewrite (inventory in UI Task 0 sizes it). The chat page is rebuilt first because it is the part the owner values most.
- `glisse` is young (small project); we **vendor/fork under MIT** as `@kira/glass` and own it, with attribution.
- Live-backdrop refraction (SVG filter on backdrop) is GPU-heavy for large areas; glisse itself caps bend area. We use quality tiers and an area cap. RX 6600 XT should be adequate, but this is unmeasured.
- QtWebEngine bundles its own Chromium (size, version tied to Qt); a transparent frameless window with a web view can misbehave on Windows → scene glass lives *inside* the page on an opaque window; DWM Mica/Acrylic is an optional extra that G0 must verify.
- Adds a Node/TypeScript toolchain to the repository.

**Alternatives considered**

| Option | Verdict |
|---|---|
| **Web UI (React/TS) in PySide6 QtWebEngine, optional Tauri later** | **Recommended**, gated by G0. |
| Keep Qt Widgets + CPU-baked glass (earlier plan) | **Plan B** if G0 fails: tokens + `BackdropService` + cached bake (frost, Snell-law edge refraction with RGB dispersion, rim/grain/neon maps), flat fallback; same task order, Qt primitives instead of React. |
| Qt Quick/QML with shaders | Viable but custom-shader work, weaker avatar/Live2D ecosystem; revisit only if both above fail. |
| Rust-native GUI (egui/iced/Slint) | Rejected for now: no mature glass, Persian/BiDi shaping risk, would not reuse glisse. |
| .NET WinUI/WPF | Windows-only rewrite in a third language; no advantage over web for glass/avatar. |
| Electron | Same UI as Tauri but heavier; no benefit here. |

## A3. Current UI facts (audit, new-main, 2026-12-02)

Inspected for UI Task 0: `kira/ui/appearance_runtime.py`, `kira/winfx.py`, `kira/ui/dash_theme.py`, `kira/theme.py`, `kira/ui_icons.py`, `kira/ui/chat_shell.py`, `kira/ui/dashboard_chat.py`, `kira/ui/main_window_composition.py`, `kira/ui/main_window_session.py`, `kira/ui/window_presentation_context.py`, `kira/ui/custom_window_frame.py`, `kira/ui/motion_manager.py`, `kira/ui/pages/appearance_page.py`, `kira/ui/main_window_provider_settings.py`, `kira/ui/main_window_attachments_vision.py`, `kira/ui/main_window_voice_settings.py`, `kira/ui/pages/voice_page.py`, plus the page/controller inventories and existing UI hand-off documents. The earlier `Not yet inspected` list is retired; source-derived unknowns and owner-only visual acceptance remain documented in `docs/UI_INVENTORY.md` and `docs/UI_VISUAL_SPEC.md`.

- Theming is a global QSS from `theme.build_style(effect, appearance)` (`appearance = {background_color, brightness, glow, transparency}`, `window_effect = off|mica|acrylic`), plus **inline violet hex literals recoloured per character by regex hue-shifting** (`dash_theme.tone/css`) and per-widget `QGraphicsDropShadowEffect` neon — to be replaced by tokens.
- `winfx` already provides Windows 11 DWM Mica/Acrylic; applying it needs a restart for the full effect.
- Tabs/pages are wired by hand (`tabs.addTab`, `tab_keys`); biggest controllers: `main_window_session.py` 87 KB, `main_window_provider_settings.py` 75 KB, `chat_shell.py` 66 KB, `main_window_voice_settings.py` 63 KB, `main_window_runtime.py` 53 KB.
- Existing application services (`voice_application_service`, `provider_application_service`, `character_service`, `game_mode_application_service`, `asr_manager`, …) are the seeds of the Core API; the Qt controllers are what gets retired.
- Owner decisions on content: dashboard elements without a feature yet (bond, vibe, playlist, quote, Memories/Gallery/Journal/Voice Call) are display-only; every icon must be neon; the dark-purple room image is the chat background.

## A4. Layers

```
L7  Accessibility · i18n/RTL · reduced transparency/motion · high contrast
L6  Feedback: toasts · status chips · progress · typed-error presenter
L5  Settings framework: SettingSpec (Core-owned) · store · migrations · search · pages
L4  App shell & navigation: routes · page registry · lifecycle · AvatarSlot
L3  Components: Glass* primitives · NeonIcon · chat components
L2  Materials: @kira/glass (frost · refraction · rim · grain · neon) · tiers · budgets
L1  Design tokens: colour roles · per-character palettes · radius · space · type · motion
L0  Platform: host (QtWebEngine/WebView2) · capabilities · DPI · GPU tier · flags
──  KiraBridge: schema → generated TS types + Python models · commands · events · streams
──  Kira Core (Python/Rust) and Shell (PySide6 window → optional Tauri)
```

- **Tokens (L1):** CSS custom properties generated from one token source; per-character palettes (Kira violet/cyan, Ren, Mika) as token sets — **no regex hue-shifting**; Persian + Latin font stacks; motion curves/durations.
- **`@kira/glass` (L2):** regular (frosted, readable) and clear (bent rim) variants, tint, interactive press (light-up, scale, spring), matte grain, rim light, edge refraction with optional RGB dispersion, neon rim + glow; quality tiers `refraction+dispersion → refraction → frost+rim → flat`; area cap; nested glass never re-blurs; hidden/offscreen glass does nothing; reduced-transparency yields flat surfaces; failure falls back to flat.
- **Components (L3):** `GlassPanel/Card/Button/Switch/Slider/Field/Select/Segmented/TabBar/Sheet/Dialog/Menu`, `NeonIcon` (custom neon SVG set), chat components (message bubble, composer pill, conversation list, character tabs, stat cards, mood/emotion widgets, news panel).
- **Shell (L4):** three-column dashboard (nav rail · content · side panel); `Route{id, label_key, icon, page_id | null, status: available | preview}` (preview = display-only); lazy pages with `onActivate/onDeactivate` (visibility drives idle: timers, polling, meters stop when hidden); `AvatarSlot` renders a static portrait now through an `AvatarSurface` interface, so a Live2D/3D implementation can plug in later without touching pages.
- **Settings (L5):** `SettingSpec{key, type, default, range, scope: global|character, label_key, help_key, group, requires, apply_mode: live|next_use|restart, sensitive}` defined once in Core; store with debounced autosave (400 ms today), transactions, **versioned migrations** keeping legacy keys readable, per-character scoping by `character_id` (rule 4), search (fa/en), per-section reset, "modified" markers, redacted export/import (API keys never exported by default).
- **Bridge:** one schema (JSON Schema or equivalent; candidate generators recorded in Task 1) produces TypeScript types and Python models; commands (request/response), events (typed, versioned) and streams (chat tokens, voice events/levels). Transports: QWebChannel now, loopback WebSocket with per-launch token for a Tauri shell. Secrets never reach the UI (masked values only).

## A5. Engineering rules (in addition to tracker rules 1–18)

- **UR-1 No big bang.** The legacy Qt UI keeps working behind `ui_engine = legacy_qt | web` until the owner accepts the web UI; rollback is a setting.
- **UR-2 Single source of tokens.** No hex colours or inline colour styles in components; every colour is a token.
- **UR-3 Glass only through `@kira/glass`** — no ad-hoc `backdrop-filter`/filters scattered in components.
- **UR-4 Performance budget.** Virtualized message list; streaming text batched per animation frame; no layout thrash; `backdrop-filter` area cap and tiers; hidden = idle; bounded caches. Numbers are design goals until owner-measured (rule 15).
- **UR-5 Readability first.** Body text never uses neon on glass; contrast tokens enforced.
- **UR-6 Bundled and offline.** The UI loads only bundled files; strict CSP; no remote content, no `eval`; bridge exposes an allowlist of commands.
- **UR-7 Dependency discipline (rule 9).** Every npm package is recorded in its task with version and licence before adding; exact versions pinned, lockfile committed; prefer releases that have had time in the wild; vendored glisse code keeps its MIT notice in `THIRD_PARTY_NOTICES`.
- **UR-8 Preserve behavior and settings keys** (rule 13); migrations are versioned and reversible.
- **UR-9 Characters via tokens; per-character isolation** (rule 4) applies to UI state and settings.
- **UR-10 Owner-run verification.** Visual acceptance by owner screenshots (Storybook candidate for isolated component review) and owner measurements; agents do not run builds, tests or the app (rule 6).

---

# Part B — UI Tasks

## UI Task 0 — Behavior, Visual & API Inventory

**Status:** [x] DONE — SOURCE INVENTORY & VISUAL SPEC COMPLETE; OWNER SCREENSHOTS / PIXEL-PARITY ACCEPTANCE PENDING.

**Scope**
- Read the "not yet inspected" files in A3. Produce `docs/UI_INVENTORY.md`: every user-visible feature, page, setting and flow of the Qt UI (the behavior to preserve), which `kira/app` services and controller logic each depends on, and which logic lives in `main_window_*` controllers and must move into Core.
- Produce `docs/UI_VISUAL_SPEC.md` of the **chat page** (and dashboard shell): extracted colours, gradients, radii, spacing, typography, glow, icons and layout, plus an owner-supplied screenshot set (light/dark if any, fa/en, narrow/wide). This is the parity target.
- Size the rewrite (modules, lines, controllers over 40 KB with split points).

**Implementation completed (2026-12-02)**
- Inspected the A3 UI files and the existing Chat/Dashboard/Motion/Module Ownership hand-offs; expanded the source review to all page files and the major feature controllers.
- Added `docs/UI_INVENTORY.md`: composition/controller ownership, page and navigation map, visible features, user flows, observed settings, service boundaries, migration responsibilities and module-size/split inventory.
- Added `docs/UI_VISUAL_SPEC.md`: current QSS/theme values, character palettes, dashboard colors/gradients/radii/spacing/typography/glow/icons, responsive constraints, skin activation order and known visual gaps.
- Confirmed the live skin path: `appearance_runtime.apply_appearance()` calls `apply_chat_shell()` followed by `apply_dashboard_chat()`. The Journal navigation swaps the chat centre for NewsFeedPanel; Call/Voice/Surprise behavior is conditional/functional as described in the inventory.
- Owner screenshot matrix is **UNKNOWN / NOT SUPPLIED**. Repository portrait/background assets are artwork, not rendered UI screenshots. Pixel parity, Windows/DPI rendering and target hardware remain owner acceptance.
- This task changed documentation only; no production code was changed. No tests, builds, app launch or Qt render were run.

**Acceptance criteria**
- Feature/behavior map and visual spec exist; unknowns marked unknown; no production change.

## UI Task G0 — Platform Spike & Decision Gate

**Status:** [x] OWNER WAIVED FOR TASK SEQUENCING — PROTOTYPE SCAFFOLD READY; HOST MEASUREMENTS STILL UNVERIFIED.

**Owner direction (2026-12-03):** Treat G0 as complete for sequencing UI Task 1. This waiver does not claim that reference-machine rendering, performance, RTL/BiDi or host measurements passed.

**Scope**
- Minimal prototype (owner-run): React + Vite page with the chat background and 6–10 glass surfaces (card, composer pill, nav rail, buttons), `@kira/glass` prototype derived from the glisse technique, neon rim/glow, matte grain, tiers, hosted in (a) PySide6 `QWebEngineView` and (b) a Tauri/WebView2 window.
- Verify on the reference machine: refraction path active in both hosts, scroll/typing smoothness, streaming chat at realistic token rates, Persian RTL/BiDi correctness, memory and GPU load, DWM Mica/Acrylic behaviour (optional), transparent/frameless caveats, QWebChannel round-trip latency.
- Decide host(s), tier thresholds, area cap, and confirm or reject the web approach; keep Plan B (Qt baked glass) documented. Output `docs/UI_PLATFORM_DECISION.md`. Record every dependency before adding.

**Implementation completed so far (2026-12-03)**
- Added isolated `ui-spike/` React/Vite prototype; production dependencies and legacy Qt startup remain untouched.
- Added Glisse-backed GlassSurface adapter, 8 glass surfaces, Kira violet/cyan scene, flat/frost/refraction tier control, glow toggle, fa-RTL/en-LTR switch and a local streaming-text fixture.
- Added PySide6 QWebEngineView host harness with DWM off/Mica/Acrylic selector.
- Added Tauri 2 / WebView2 host scaffold. Direct JS dependencies and Rust crates are version-pinned and license-recorded in the spike README.
- Added `docs/UI_PLATFORM_DECISION.md`; all hardware/render/performance measurements remain explicitly OWNER PENDING. Added a 500-sample QWebChannel echo benchmark button; its measured median/P95 results remain OWNER PENDING.
- No npm install, lockfile generation, build, tests, Qt launch or Tauri launch was performed. Owner-run lockfiles and host measurements are required before the platform decision.


**Acceptance criteria**
- Written go/no-go with owner-measured results (marked `OWNER PROBE PENDING` until supplied); no unverified claim presented as fact.

## UI Task 1 — KiraBridge (Core API) & Transports

**Status:** [x] CODE COMPLETE — OWNER VERIFICATION / HOST ACCEPTANCE PENDING; OWNER CONFIRMED COMPLETE FOR TASK SEQUENCING (2026-12-03).

**Scope**
- Single typed schema → generated TS types + Python models; commands, events, streams; error model (`code`, `recoverable`); versioning.
- Python implementation over existing `kira/app` services; domains: chat/session, characters/emotion, memory, providers/routes, voice, vision, news, game mode, skills/MCP, settings, diagnostics.
- Transports: QWebChannel (in-process) and loopback WebSocket with per-launch token; secret masking; command allowlist.

**Acceptance criteria**
- Every UI Task 0 inventory item has a bridge path or a recorded decision; no secrets cross the bridge; a fake Core can drive the UI without hardware.

**Implementation progress (2026-12-03)**
- Canonical schema, generated Python/TypeScript contracts, schema validation, command allowlist, error envelope, event and stream hub, fake Core, secret redaction, local-path suppression, QWebChannel transport and authenticated localhost WebSocket transport are implemented.
- Production bootstrap constructs `UIBridgeRuntime` from the initialized `WindowPresentationContext`, retains it on the window, and closes it during application shutdown. No network listener is started implicitly.
- Verified session adapter against `SessionApplicationService`: it provides `list_sessions`, `create_active_session`, `activate_session` and `close_session`; runtime binds that service (not the lower-level manager).
- Corrected provider route adapters to pass the real settings mapping required by `ProviderApplicationService` methods.
- The shared `ChatEventPublisher` is attached from the real presentation service graph and detached on shutdown.
- The runtime exposes `create_qwebchannel_object()` for the WebShell to register on its `QWebChannel`; actual registration against a `QWebEnginePage` remains part of WebShell integration because that page is not yet present in the current application composition.
- Settings/news/MCP/diagnostics remain explicitly unavailable unless their dedicated safe service adapters are provided; no fake backing services are exposed.
- Added regression coverage for production runtime wiring, provider adapter settings injection, and lifecycle event subscription.
- **Owner verification pending:** run `python -m kira.ui_bridge.codegen --check`, the UI bridge tests, and owner-machine Qt transport validation. Agents must not run builds, tests or the app under UR-10.
- No tests, builds, app launch, npm install or GitHub Actions were run.

## UI Task 2 — Frontend Foundation & Design System

**Status:** [x] CODE COMPLETE — OWNER INSTALL / HOST VALIDATION / VISUAL ACCEPTANCE PENDING; OWNER CONFIRMED COMPLETE FOR TASK SEQUENCING (2026-12-03)

**Scope**
- Repo layout for the UI workspace and toolchain (record all packages with licences); token system with per-character palettes; `@kira/glass`; components L3; custom neon icon set; i18n (fa/en) with RTL via logical properties; component catalogue for owner visual review.

**Acceptance criteria**
- Components render in fa-RTL and en-LTR, in every glass tier and flat; no hex outside tokens; owner screenshot review.

**Implementation progress (2026-12-03, Hana)**

- Expanded `@kira/glass`: added accessible modal lifecycle for Dialog/Sheet (initial focus, focus containment, Escape, backdrop close, focus restoration), keyboard-operable tabs (arrow/Home/End), visible focus states, reduced-motion handling, and a bounded semantic progress indicator.
- Fixed malformed literal `\\n` sequences in the glass stylesheet that were joining independent CSS rules; verified the stylesheet text no longer contains those sequences.
- Corrected the `@kira/glass` package export from the non-existent `src/index.ts` to the actual TSX entrypoint.
- Expanded the catalogue to cover panels/cards, all four declared tiers, character palettes, RTL/LTR switching, buttons/field/switch/slider/select/segmented/progress, menu, dialog/sheet, and neon icons. The catalogue labels the Glisse optical tiers and notes that their rendering/performance still require final-host validation.
- Added the direct production dependency `glisse@1.0.1` (MIT) only to `@kira/glass`; its Glass surface now powers the refraction and dispersion tiers with distinct bend/dispersion settings. Glisse styles are supplied by the package; no extra runtime/provider is introduced.
- Static source review completed for changed files and package entrypoint wiring. Per owner-managed verification rule, npm install, lockfile generation, typecheck, build, browser launch and screenshot review were **not run**. Task 2 code work is complete; owner-run verification and target-host visual/performance acceptance remain open.

## UI Task 3 — Shell Host, Navigation & Page Registry

**Status:** [x] CODE IMPLEMENTATION COMPLETE — OWNER BUNDLE / Qt HOST VALIDATION PENDING.

**Scope**
- PySide6 `WebShell` hosting the bundled UI (window frame, tray, hotkeys, optional `winfx` backdrop), `ui_engine` flag, navigation model and lazy page registry, activate/deactivate lifecycle, `AvatarSlot` with static portrait.

**Implementation progress (2026-12-03)**
- Added opt-in `ui_engine` setting (`legacy` default; `web` enables WebShell) and `KIRA_UI_ENGINE` process override. Unknown values fail closed to legacy.
- Added PySide6 WebEngine host with the existing native title bar, production `UIBridgeRuntime` / QWebChannel object, bundle-only navigation, and remote file-origin access disabled.
- Existing MainWindow, tray, lifecycle controller and native window effects remain the native owner. WebShell replaces only the central surface; the legacy central widget is retained intact for rollback.
- Added safe fallback to legacy when WebEngine is unavailable, offline bundle is missing, shell initialization fails, or the WebEngine page fails to load. Exposed `window.switch_ui_engine("legacy"|"web")` for runtime switching without rebuilding Core.
- Legacy keyboard shortcuts are suspended in web mode and restored on rollback; WebShell supports Ctrl+1..4 navigation, Ctrl+L focus and Escape stop.
- Added page registry with activation/deactivation lifecycle. Chat is a read-only visual Preview until its production command wiring lands; Memories, Voice and Settings also show explicit Preview states and do not fabricate behavior. Hidden page content is unmounted and chat-side timers are stopped on deactivation.
- Added static Kira portrait `AvatarSlot` and responsive portrait component.
- Added source-level tests for registry activation, deactivation, unknown routes and duplicate identifiers.
- **Owner verification pending:** build the offline frontend bundle, validate PySide6 QtWebEngine/QWebChannel, exercise rollback/tray/hotkeys/window effects, and review fa-RTL/en-LTR screenshots. Agents must not run builds, tests or the app under UR-10.
- No tests, frontend build, app launch, npm install or GitHub Actions were run.

## UI Task 4 — Chat Page (parity, then upgrade)

**Status:** [~] CORE CHAT WORKSPACE + TEXT TURN ACTIONS IMPLEMENTED — ATTACHMENT BRIDGE / OWNER VALIDATION PENDING.

**Scope**
- Rebuild the chat page to match `UI_VISUAL_SPEC.md` (columns, stat cards, chat card, composer, portrait/side cards, conversation list, character tabs, mood/emotion widgets, news panel, attachments), with streaming rendering and a virtualized list; then apply the glass/neon upgrade.

**Implementation progress (2026-12-03)**
- Replaced the static Chat Preview with a production QWebChannel-backed workspace. The UI now calls the existing allowlisted Bridge commands for character profiles/activation, session list/create/activate, conversation list/create/archive, message history, message submission and cancellation.
- Connected to the Bridge `eventReceived` signal. Request lifecycle events update the busy/error state; stream chunks are sequence-checked and rendered against the active request; completion refreshes persisted history. No fake assistant response or synthetic telemetry is generated.
- Restored message actions through the real Core path: copy, edit a user turn (delete the persisted user/assistant pair and put the text back in the composer), regenerate an assistant turn (delete only the assistant row, then resubmit with the stable `turn_id`), and read aloud through `voice.speak`. Added the allowlisted `chat.delete_turn_messages` Bridge command with strict session/character/conversation/turn/role scoping; updated the canonical schema, dispatcher, generated Python/TypeScript contracts and owner-run dispatcher coverage.
- Added a variable-height, measured windowed message list with overscan, real timestamps only when supplied by Core, optimistic user-message presentation and a stop action for cancellable requests.
- Added the responsive three-column chat surface: conversation rail/search, Kira chat card/composer, character tabs, portrait, live conversation/message/session-state cards, emotion status and Core-backed news panel. Web-search and image-search toggles read/write the existing settings through the Bridge. Glass styling uses the existing palette tokens and respects reduced-transparency/motion preferences.
- Changed both JS and Python page registries so Chat is an available Core-backed page; updated the registry regression expectation. Extended the in-memory FakeCore with session, conversation, message, settings and turn-action operations so the workspace can be contract-driven without hardware.
- No new dependency was added. No tests, typecheck, frontend build, npm install, app launch, Qt host validation or GitHub Actions were run, in accordance with UR-10.
- **Known remaining parity gaps:** the current v1 Bridge schema does not declare an attachment payload (although the dispatcher has an optional internal `attachments` read), so the attachment control is explicitly disabled rather than sending unsupported data. Message actions now support copy/edit/regenerate/read-aloud for text-only turns. Editing or regenerating turns with attachments is blocked explicitly until attachment payload transport is implemented. Web-search and image-search settings toggles are wired; `/web` and `/img` command prefixes remain available through the existing Core command parser. Missing functionality is not represented as working.
- **Owner validation pending:** install/build and launch the offline bundle; verify actual QWebChannel requests/events, submit/stop/history/archive/character switching, fa-RTL/en-LTR and narrow/wide layouts; supply the required side-by-side screenshots and scroll/typing measurements. The source visual spec still has no owner screenshot set.

**Acceptance criteria**
- Owner side-by-side screenshot match before the upgrade; all current chat behavior preserved; smooth scroll/typing in owner measurements.

## UI Task 5 — Settings Framework & Pages

**Status:** [~] IN PROGRESS — @Hana; CORE SETTINGS SERVICE + WEB SHELL SETTINGS ROUTE IMPLEMENTED; DOMAIN-SPECIFIC EDITORS / OWNER VALIDATION PENDING.

**Scope**
- `SettingSpec`/store/migrations/search/apply-mode/reset/export in Core and UI; migrate pages one per change: Appearance (glass mode and tier, glow, reduce transparency/motion), Assistant/AI, Characters, Connections (providers), Eye/Vision, News, Preferences, Skills, Help. **Voice** follows Part C.

**Implementation progress (2026-12-03, Hana)**

- Added `kira/settings_catalog.py`: derives typed `SettingSpec` metadata from the canonical `settings_schema.DEFAULTS`, choices and ranges. Includes group, scope, sensitivity and `live | next_use | restart` apply-mode metadata; provider settings are registered by their concrete provider IDs.
- Added `kira/settings_store.py` and `SettingsApplicationService`: catalog/search/read/write, type/range/choice validation, per-character settings isolation by `character_id`, separate secret writes, section/key reset, safe export and metadata-only change subscriptions. Mutable Core settings are not exposed through the service facade.
- Composed the service into `WindowPresentationContext` using the existing settings mapping and `save_settings` persistence path; no second settings file or parallel defaults store was introduced.
- Extended the versioned UI Bridge schema with `settings.catalog`, `settings.search`, `settings.reset` and `settings.export`; regenerated and source-compared the Python and TypeScript contracts against the canonical schema. Existing `settings.get`, `settings.set` and `settings.set_secret` now use the new service bindings.
- Added metadata-only `settings_changed` event forwarding with teardown on bridge shutdown. Changed values and credentials are not included in the event payload.
- Added schema v9→v10 migration for accessibility preferences; added persisted `appearance.glass_tier` choices (`flat`, `frost`, `refraction`, `dispersion`). Existing unknown user settings remain in the shared settings mapping when known settings are updated.
- Added `@kira/settings`: searchable bilingual group workspace, glass controls for booleans/enums/numbers/strings, safe password-only credential editing, group reset and credential-redacted JSON export. Added Qt WebChannel callback adapter using the actual `dispatch(raw_request, callback)` contract.
- Exported registerable page components for Appearance, Assistant/AI, Characters, Connections, Eye/Vision, News, Preferences, Skills and Help/About. Voice is intentionally kept in Part C. Added package integration notes and scalar-read batching to stay below the bridge request limit.
- Registered Settings in the actual `ui-spike` WebShell bundle: Vite aliases the production `@kira/*` packages, the Settings navigation route lazy-loads `SettingsPage`, and it uses the real Qt `dispatch(raw_request, callback)` bridge adapter. Without Core it shows an explicit unavailable state, not mock settings. The Python page registry now marks Settings as available; Memories and Voice remain Preview.
- Loads token/Glass styles into the WebShell bundle and initializes the app locale from the persisted `ui_lang` setting. Settings supports both fa-RTL and en-LTR, persists language changes, and displays `active_character_id` as read-only metadata.
- Added owner-run regression coverage in `tests/test_settings_application.py`, `tests/test_ui_bridge_dispatcher.py` and `tests/test_config.py` for validation, character isolation, secret-safe export, migration, reset, Bridge commands and event teardown.

**Still remaining before Task 5 can be marked DONE**
- Build and launch the owner bundle, verify the real QWebChannel Settings route, and review owner Persian RTL / English LTR screenshots; the code is wired but not runtime-validated.
- Replace the remaining read-only array/object editors with domain-aware controls: provider/route management, character profile management, vision/eye controls, news configuration, skills registry and diagnostics/help metadata. The current reusable page fully edits scalar values and secrets only.
- Verify persistence round-trips for the full legacy settings inventory, confirm each existing page's settings mapping and apply behavior, and perform owner Persian RTL / English LTR review.
- Run owner-managed tests, bridge codegen check, typecheck/build and Windows QWebChannel/WebEngine validation. Per UR-10, agents have **not** run tests, builds, npm install, app launch or GitHub Actions.

## UI Task 6 — Remaining Surfaces

**Status:** [ ] BLOCKED — AFTER UI TASKS 3 AND 5

**Scope**
- Dialogs/sheets, console log, code-chat host, game audio/mode UI, attachments/vision UI, tray/notifications, and anything else found in UI Task 0.

**Acceptance criteria**
- No feature of the legacy UI is left without a web equivalent or a recorded owner decision.

## UI Task 7 — Accessibility, RTL/i18n & Reduced Effects

**Status:** [~] IN PROGRESS — @Hana; COMPONENT-LEVEL ACCESSIBILITY FOUNDATION IMPLEMENTED, AUDIT / OWNER REVIEW PENDING

**Scope**
- Reduced transparency/motion, high-contrast tokens, contrast enforcement, keyboard navigation and focus ring, font scaling, RTL audit.

**Acceptance criteria**
- Every control keyboard-reachable with a visible focus ring; reduced transparency equals flat surfaces with equal readability; owner RTL/LTR review.

**Implementation progress (2026-12-03, Hana)**

- Added explicit high-contrast tokens and component overrides: opaque surfaces, stronger borders, readable text and 3px keyboard focus indicators.
- Added an explicit reduced-transparency preference that removes backdrop filters, Glisse lens layers and glass shadows; the system `prefers-reduced-transparency` path remains supported.
- Extended `I18nProvider` with opt-in `highContrast`, `reduceTransparency` and bounded `fontScale` (100/110/125/150). It synchronizes document-level `lang`, `dir` and root font size so portals and browser controls inherit the correct locale and scale, then restores previous document settings on cleanup.
- Made tab keyboard navigation direction-aware in RTL and LTR, and made tab IDs unique across multiple tab groups.
- Extended `I18nProvider` with live context state and setters for high contrast, reduced transparency, reduced motion and bounded text scaling. It applies locale/direction and accessibility attributes to the document root (including portal descendants), applies the root font scale, and restores prior document attributes/styles on cleanup.
- Added catalogue controls to toggle all accessibility preferences and preview 100/110/125/150% text scaling in both Persian RTL and English LTR. These are preview controls; persistence belongs to the Settings Framework task.
- Added an explicit reduced-motion preference independent of OS settings, while retaining `prefers-reduced-motion`; reduced-transparency now switches to an opaque surface and removes blur, lens layers, decorative overlays and shadows for both explicit and OS preferences.
- Added semantic high-contrast accent/surface tokens and stronger states for tabs, segmented controls, switches, sliders, progress and focus indicators. Corrected the system `prefers-contrast: more` selector so OS high-contrast preferences apply when the user has not explicitly enabled the app's high-contrast mode.
- Strengthened tab semantics with unique/stable IDs, orientation and tab-panel relationships. Dialog/Sheet focus handling now skips hidden/aria-hidden targets, includes summary/contenteditable controls, restores focus only to connected elements, and uses localized close labels. Progress exposes an `aria-valuetext` percentage.
- Static review only: full page keyboard/screen-reader audit, measured contrast verification, font-scale overflow review, owner fa/en screenshots and Windows host review remain pending. No tests/build/app launch were run (owner-managed verification rule).
 
## UI Task 8 — Performance & Windows Acceptance

**Status:** [ ] BLOCKED — AFTER UI TASKS 4, 5, 6 AND 7

**Scope**
- Owner-run measurements on the reference machine: startup, idle CPU/GPU (visible and hidden), frame time (scroll/typing/page switch), streaming chat, memory, DPI 100/125/150 %, each glass tier and flat, long-session soak.

**Acceptance criteria**
- Results with environment and workload recorded; targets not reported as achieved without measurements (rule 15).

## UI Task 9 — Cutover & Legacy Retirement

**Status:** [ ] BLOCKED — AFTER UI TASK 8 AND OWNER APPROVAL

**Scope**
- Make `web` the default `ui_engine`, remove the legacy Qt widget UI and its theme code only after call-site verification, decide on the optional Tauri shell from measurements.

**Acceptance criteria**
- Owner acceptance recorded; rollback path removed only afterwards; no orphaned settings keys.

---

# Part C — Voice Settings Page

> The behavior to preserve comes from the current tab: `kira/ui/main_window_voice_settings.py` + `kira/ui/pages/voice_page.py`. It is the proving page for the Bridge, the settings framework and the voice runtime facade.

## Audit of the current tab (new-main, 2026-12-02)

Inspected both files. **Not yet inspected** (U1/U2 must read them first): `main_window_runtime_voice.py`, `lazy_speaker.py`, `voice_caps.py`, `app/voice_application.py`, `pages/audio_card_simplify.py`, `pages/_all_pages_fluid_finalizers.py`.

1. **The UI talks to hardware and engines directly.** Microphones from `sounddevice` (`audio_devices.input_device_entries`), speakers from Qt `QMediaDevices` (description strings): two identities, neither is the runtime's `EndpointId`.
2. **Status is string-built from Python internals** (`local_voice.status()`, `asr_manager.discover()`, ezafe state) into one label; it cannot show typed readiness, hot-plug, route/fallback reason or runtime health.
3. **Tests bypass the runtime.** TTS test synthesizes in a UI worker, writes `voice_cache/local_persian_test.wav` and calls `play_file`; file ASR test and model install (pip + Hugging Face) run from UI workers.
4. **Legacy/dead code.** `test_local_stt`, `load_local_asr`, `choose_local_asr_folder`, `select_local_asr_model` reference widgets `VoicePage` no longer creates; `test_local_stt` also starts its own `Listener` (a second microphone owner). Call-sites must be verified before removal.
5. **Duplicate settings semantics.** Hidden `tts_engine` plus visible `default_tts_backend`; every control needs a verified persistence path (`barge_in`, `wake_timeout` are on the page but not in `collect_voice_settings`).
6. **Engine changes stop listening** (`set_live_listening(False)`); no "applies now / next listen" distinction.
7. **Missing surfaces:** active route and fallback reason, device status, level meters, truthful capabilities (Shenava is final-only), diagnostics/telemetry, which native components are active. Native paths are opt-in by scattered environment variables (`KIRA_VOICE_TEXT_RUST`, `KIRA_TTS_EZAFE_RUST`, `KIRA_VAD_RUST`, `KIRA_ASR_RUST`, `KIRA_GEMINI_LIVE_RUST`, `KIRA_GEMINI_LIVE_TRANSPORT_RUST`, …).

## Voice principles

- **U-1 No direct ownership.** After Voice Task 7 the UI never opens devices or engines; it issues commands through the Bridge voice domain.
- **U-2 One facade, two backends.** `VoiceBackend` with `LegacyVoiceBackend` (today's path) and `RustVoiceBackend` (PyO3 runtime); the page is backend-agnostic and ships before cutover.
- **U-3 Event-driven, hidden = idle.** Typed events (≤ 30 Hz); level meters polled (~25 Hz) only while the page is visible or a test runs (`onActivate/onDeactivate`).
- **U-4 Truthful state.** Status comes from typed status; unsupported capability is shown as unsupported.
- **U-5 One settings map.** UI ⇄ legacy keys ⇄ Voice Task 7's versioned snapshot in one module (becomes `SettingSpec`s).
- **U-6 Safe actions.** Download/install/test are cancellable background tasks with one progress surface; nothing writes test files into `voice_cache`.
- **U-7 Honest apply semantics** (`apply_mode`): "applies on next listen" instead of silently stopping capture.
- **U-8 Visible rollout.** Native components are visible and switchable (persisted setting, env var as override) with availability/reason.
- **U-9 Preserve UX:** Persian RTL, translation keys, per-character voice profiles (stay in the Characters page).

## Voice UI Task U1 — Voice Facade & Settings Contract (Python only)

**Status:** [x] DONE — IMPLEMENTATION COMPLETE; OWNER TESTS / HARDWARE ACCEPTANCE / UI BRIDGE ADOPTION PENDING.

**Depends on:** Voice Task 1. Independent of the UI rewrite; it becomes the **voice domain of the Bridge**.

**Scope**
- Inspect `app/voice_application.py`, `main_window_runtime_voice.py`, `lazy_speaker.py`, `voice_caps.py`, `audio_devices.py`; choose the facade location (proposal: `kira/voice_backend/`).
- `VoiceBackend` protocol: `list_devices`, `select_devices`, `engine_catalog`, `engine_status`, `set_route`, `update_settings`, `speak_test`, `transcribe_file`, `start_mic_test`/`stop_mic_test`, `interrupt`, `drain_events`, `poll_levels`, `diagnostics`.
- Typed Qt-free dataclasses mirroring the Rust vocabulary: `EndpointId`, `DeviceStatus`, `EngineStatus{ready, error_code, capabilities}`, `RouteState{route, reason}`, `VoiceError{code, recoverable}`, `Levels`.
- `LegacyVoiceBackend` wrapping existing paths (ASR manager, device enumeration incl. the Qt output list, Speaker/`play_file`, Listener mic test, Gemini Live state). **Default behavior unchanged.**
- `native_flags`: one resolver for native opt-ins (env override > persisted `voice_native_components`) with availability probing; replace scattered `os.environ` reads after inspecting call-sites.
- `voice_settings_map`: UI ⇄ legacy keys ⇄ future snapshot, covering every key in `collect_voice_settings` plus `barge_in`, `wake_timeout`, `speak_replies`, `local_voice_asr`, `local_voice_tts`, `local_voice_asr_backend/model`, `local_voice_tts_model`, `kitten_model`, `gemini_live_*`, `voice_local_fallback`, `realtime_asr_enabled`; `character_tts_profiles` untouched.
- Record any new dependency before adding (none expected).

**Implementation completed (2026-12-02)**
- Added Qt-import-free contracts in `kira/voice_backend/contracts.py`, a `LegacyVoiceBackend` adapter, lazy input/Qt-output enumeration, Listener mic-test lifecycle, Speaker playback/interrupt events, diagnostics and injectable route/device ports.
- Added deterministic `NativeFlagResolver`: environment override → persisted `voice_native_components` → legacy settings → disabled default. Native availability probes now report a reason; ASR, TTS, text processing and Gemini Live call-sites use the resolver.
- Added `voice_settings_map.py` for every field in the prior `collect_voice_settings` implementation and all requested additional Voice settings. Legacy fallbacks and TTS routing are preserved; `character_tts_profiles` is excluded from generic updates.
- Exposed the facade from `VoiceApplicationService`, passed optional shell-owned backend ports through the composition factory, and made service disposal wait for listeners before releasing facade signal connections.
- Added `FakeVoiceBackend` and owner-run tests: `test_native_voice_flags.py`, `test_voice_settings_map.py`, `test_voice_backend_legacy.py`, and `test_voice_backend_fake.py`.
- Static source/delimiter review completed. No tests, builds, Qt app or hardware checks were run; those remain owner-run acceptance.

**Acceptance criteria**
- No behavior change with default settings; legacy keys round-trip unchanged.
- A fake backend can meet the page's data needs (no hardware needed in owner tests).
- Every voice control has a mapping entry and a persistence test (owner-run); event/status shapes match the Rust event names.
- Native flag resolution is deterministic and reports unavailable components with a reason.

## Voice UI Task U2 — Voice Page (on the new UI)

**Status:** [ ] BLOCKED — AFTER U1 AND UI TASKS 2 AND 5

**Scope**
- **Conversation:** route (Local / Gemini Live), start/stop, state badge with active route and fallback reason.
- **Devices:** microphone and speaker pickers from the facade (single endpoint identity; migration of name-only values), refresh, status badge, mic gain, sensitivity, `barge_in` (wording states capture stays on; it mutes only when the user chooses), level meters when the backend reports levels.
- **Recognition (STT):** engine/model with typed readiness, capability line (e.g. "final transcripts only"), model manager (download/verify), WAV-file test via the facade, real-time ASR switch with accurate tooltip.
- **Speech (TTS):** one backend selector (Piper / Kitten / Gemini Cloud) driving `default_tts_backend` (with `tts_engine` kept in sync until Voice Task 7 acceptance); voice, rate, volume, streaming toggle; Persian-ezafe status from typed state; **Test voice** via the facade.
- **Gemini Live:** provider, model, voice, local-fallback switch.
- **Diagnostics & native components:** runtime state, per-component table (Python / Rust / unavailable + reason) with toggles bound to `native_flags`, last typed errors, "Copy diagnostics" (JSON from `diagnostics()`).
- Capability-gated sections (no placeholder widgets); dead legacy code is left behind with the legacy UI (UI Task 9), after call-site verification.

**Acceptance criteria**
- All current voice controls work and persist; status text comes from typed status; engine/model changes do not stop listening unless the backend requires a reload and the UI says when a change applies; owner visual check in fa-RTL and en-LTR.

## Voice UI Task U3 — Rust Backend Integration for the Page

**Status:** [ ] BLOCKED — AFTER U2 AND VOICE TASK 7

**Scope**
- `RustVoiceBackend` over the Voice Task 7 PyO3 facade (`drain_events`, `poll_levels`, versioned `update_settings`, diagnostics export); live meters (visible only), device status and hot-plug events, route/fallback reasons, engine hosting status, typed errors; telemetry panel (P50/P95/P99, queue depth/age, underruns, first-audio and barge-in latency — only what the runtime reports); Python ⇄ Rust path switch with confirmation and rollback until owner acceptance.

**Acceptance criteria**
- Switching backends never opens competing device streams (rule 12); the page stays responsive during injected engine timeout/panic; meters stop when hidden; diagnostics export contains no API keys or personal text.

---

## Open questions for the owner

1. **Approve the direction?** Web UI (React/TypeScript) on a Core/Shell split, hosted in PySide6 first, gated by the G0 spike — with the Qt baked-glass design as Plan B.
2. Is a **Node/TypeScript toolchain** in the repository acceptable?
3. **Distribution:** only running from source on your PC, or an installer for other people later? (Affects packaging of the Python core and the Tauri option.)
4. Which **Windows version** is installed? (Mica/Acrylic needs Windows 11 22H2+.)
5. Voice page: keep the collapsed "advanced" area, or replace it with the new sections? Is removing `test_local_stt` (own `Listener`) acceptable in favour of the facade's mic test?
