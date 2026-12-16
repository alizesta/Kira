# UI Architecture and Performance Reference

This reference describes the current React/TypeScript UI hosted by Tauri 2. Qt/WebShell inventories and old UI handoffs are historical and are not the production UI specification.

## 1. Workspace and ownership

The single UI workspace is ui/.

- ui/src/App.jsx owns shell composition, page selection, shared providers and top-level lifecycle.
- ui/src/navigation/pageRegistry.js is the canonical page/navigation registry.
- ui/src/bridge/ owns the Tauri IPC client and generated contract types.
- ui/src/chat/ contains Chat presentation and pure client-side helpers for streaming, conversation contracts, timestamps, message threading and stale-load protection.
- ui/src/pages/ contains Home, AIWU, Memories, Gallery, Projects, Settings and Voice pages.
- ui/src/components/ contains shared shell, overlay, titlebar, avatar and companion surfaces.
- ui/packages/tokens owns canonical design tokens; glass, i18n, icons and settings are shared packages.

There is one production desktop host in ui/src-tauri/. Do not add a parallel Qt, WebShell or second React workspace.

## 2. UI/Core boundary

All Core communication goes through the typed bridge:
- Schema: kira/ui_bridge/ui-bridge-v1.schema.json.
- Generated TypeScript: ui/src/bridge/contracts.ts.
- Runtime adapter: ui/src/bridge/tauri-ipc.js and ui/src/bridge/call.js.

UI owns rendering, local interaction state, navigation and view models. Rust Host/Application own domain rules, persistence, provider access, secrets, process/device operations and authorization. UI must not access Rust internals, SQLite, credential storage or privileged OS APIs directly.

Commands and events must carry protocol version, request correlation and explicit character/session/conversation scope. Validate response envelopes and surface typed recoverable errors; never silently treat malformed responses as success.

## 3. Page and package map

| Area | UI location | Responsibility |
|---|---|---|
| Shell/navigation | App.jsx, navigation/ | Page registry, layout and lazy loading |
| Chat | chat/ChatWorkspace.jsx, chat/ | Transcript, composer, stream rendering and conversation UX |
| Home/AIWU | pages/HomePage.jsx, pages/AIWUPage.jsx, home/, news/ | Dashboard and News presentation |
| Memory | pages/MemoriesPage.jsx, memory/ | Read-only Memory views |
| Projects | pages/ProjectsPage.jsx, projects/ | Kode/project workspace client |
| Voice | pages/VoicePage.jsx | Voice status and user controls |
| Settings | packages/settings/, pages/SettingsPage.jsx | Typed settings/provider/MCP clients |
| Shared visual system | packages/tokens, glass, icons | Tokens, surfaces and icon rendering |
| Localization | packages/i18n | English/Persian strings, direction and accessibility preferences |

Keep domain clients small and typed. Do not copy provider or persistence logic into a page.

## 4. Theme, localization and motion

- @kira/tokens is the canonical source for color, spacing, typography, radius, elevation and motion values.
- Character palettes are selected from the active character identity and applied through the shared theme bridge. Do not hard-code character colors in individual pages.
- Preserve distinct Kira, Ren and Mika palettes; changing the active character must update accent tokens without changing shared layout geometry.
- Persian uses RTL direction and Vazirmatn; English uses LTR. UI language is separate from response, ASR and TTS language.
- High contrast, reduced transparency, reduced motion and font scale are explicit preferences.
- Glass tiers are progressive enhancement. Flat mode must remain readable and fully functional when blur/refraction is disabled or unsupported.
- Motion is for state communication, not decoration. Respect reduced-motion settings and avoid layout shifts during streaming.

## 5. Performance and diagnostics

The in-app PerformanceProbe supports these workload phases:

startup, idle-visible, idle-hidden, chat-scroll, chat-typing, page-switch, streaming-chat, DPI 100/125/150, glass flat/frost/refraction and long-session soak.

The browser report records frame samples and p50/p95, frames over 16.7 ms, long tasks and stream chunk activity. It is not a complete Windows CPU/GPU or native freeze detector. Capture system CPU/GPU separately with the companion Windows sampler and correlate both reports by commit and time.

For each run:
1. Record commit, Windows build, WebView2/runtime, GPU driver, power mode, display scale and glass tier.
2. Use the same workload, data size, warm/cold state and duration.
3. Save a separate JSON report per phase; close the capture panel during measurement.
4. Compare frame p95, dropped-frame share, long tasks, first-token latency, scroll responsiveness and memory growth.
5. Do not call a session a freeze unless an independent native/process trace confirms it.

## 6. Required UI acceptance

- Page registry and navigation resolve every available page exactly once.
- Bridge rejects malformed envelopes and mismatched request IDs.
- Chat streaming is bounded and does not lose or reorder message chunks.
- Character switch updates palette and scoped data without cross-character leakage.
- Persian RTL, English LTR, font scaling and accessibility preferences work at 100/125/150% DPI.
- Flat glass mode remains usable; blur/refraction modes do not block input or cause unacceptable frame loss.
- Settings and provider panels use typed clients and preserve secret redaction.
- WebView2 packaged build is checked on supported Windows hardware.

## 7. Development checks

From ui/:
- npm test
- npm run contracts:check
- npm run typecheck
- npm run build

A passing browser test does not prove packaged WebView2 behavior or Windows desktop performance. Record exact environment and output in the root tracker.

## 8. خلاصهٔ فارسی

رابط فعلی فقط Workspace موجود در ui/ و میزبان Tauri 2 است. App و Page Registry مالک Shell و Navigation هستند؛ Bridge تایپ‌شده تنها مسیر ارتباط با Rust است. UI مسئول نمایش و State محلی است و منطق دامنه، ذخیره‌سازی، Credential و عملیات سیستم‌عامل در Host/Application باقی می‌ماند. توکن‌های طراحی در @kira/tokens نگه‌داری می‌شوند و Theme شخصیت‌ها باید از هویت فعال بیاید، نه از رنگ‌های Hard-code‌شده در هر صفحه. PerformanceProbe فریم، P95، فریم‌های کند، Long Task و فعالیت Stream را ثبت می‌کند؛ به‌تنهایی ابزار تشخیص Freeze ویندوز یا CPU/GPU نیست. پذیرش نهایی باید WebView2 بسته‌بندی‌شده، RTL، DPI، Streaming و حالت‌های Glass را روی Windows بررسی کند.