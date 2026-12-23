# UI Architecture and Performance Reference

This reference describes the current React/TypeScript UI hosted by Tauri 2. Qt/WebShell inventories and old UI handoffs are historical, not production guidance.

## 1. Workspace and ownership

The single UI workspace is `ui/`.

- `ui/src/App.jsx` owns shell composition, page selection, shared providers and top-level lifecycle.
- `ui/src/navigation/pageRegistry.js` is the canonical page/navigation registry.
- `ui/src/bridge/` owns the Tauri IPC client and generated contract types.
- `ui/src/chat/` contains Chat presentation and pure helpers for streaming, conversation contracts, timestamps, message threading, tool progress and stale-load protection.
- `ui/src/pages/` contains the current product pages.
- `ui/src/components/` contains shared shell, titlebar, identity and utility surfaces.
- `ui/packages/` contains shared tokens, glass, i18n, icons and settings packages.

There is one production desktop host in `ui/src-tauri/`. Do not add a parallel Qt, WebShell or second React workspace.

## 2. UI/Core boundary

All Core communication goes through the typed bridge:
- Schema: `kira/ui_bridge/ui-bridge-v1.schema.json`.
- Generated TypeScript: `ui/src/bridge/contracts.ts`.
- Runtime adapter: `ui/src/bridge/tauri-ipc.js` and `ui/src/bridge/call.js`.

UI owns rendering, local interaction state, navigation and view models. Rust Host/Application own domain rules, persistence, provider access, secrets, process/device operations and authorization. UI must not access Rust internals, SQLite, credential storage or privileged OS APIs directly.

Commands/events carry protocol version, request correlation and Kira/session/conversation scope. Validate response envelopes and surface typed recoverable errors; never silently treat malformed responses as success.

## 3. Product surfaces

| Area | UI location | Responsibility |
|---|---|---|
| Shell/navigation | `App.jsx`, `navigation/` | Page registry, layout and lazy loading |
| Chat | `chat/ChatWorkspace.jsx`, `chat/` | Transcript, composer, queue, Stop, stream and tool progress |
| Home/AIWU | `pages/`, `home/`, `news/` | Dashboard and news presentation |
| Memory | `pages/MemoriesPage.jsx`, `memory/` | Read-only Memory views |
| Voice | `pages/VoicePage.jsx`, Voice controls | Voice status and user controls |
| Settings | `packages/settings/`, `pages/SettingsPage.jsx` | Typed settings/provider/MCP clients |
| Shared visual system | `packages/tokens`, glass, icons | Tokens, surfaces and icon rendering |
| Localization | `packages/i18n` | English/Persian strings, direction and accessibility |

There is no Kira Code IDE, writable project workspace, code editor or project registry surface in the product.

## 4. Identity and visual scope

- Kira is the only active identity. Do not add character selectors, alternate persona palettes or profile activation.
- A single static Kira portrait may appear in the Chat identity card. It must not animate or become an avatar runtime.
- No Live2D/VRM, 2D/3D character model, dance, motion, emote, mood card or visual Emotion controller belongs to the UI.
- Remove floating aura/orb/light presentation; do not reintroduce it as a loading or idle decoration.
- Emotion is internal state and must not create a visual character-performance surface.
- The current visual direction uses the smoky-lilac/neon palette and compact navigation. Keep the UI readable and avoid oversized shell chrome.

## 5. Localization, accessibility and motion

- Persian uses RTL direction and Vazirmatn; English uses LTR.
- UI language is separate from response, ASR and TTS language.
- High contrast, reduced transparency, reduced motion and font scale are explicit preferences.
- Glass tiers are progressive enhancement. Flat mode must remain readable and fully functional when blur/refraction is disabled or unsupported.
- Motion communicates state only; respect reduced-motion settings and avoid layout shifts during streaming. No character or decorative aura animation is allowed.

## 6. Chat interaction

- Message queue is bounded and visible; Stop must reliably cancel the active request.
- Global shortcuts must be discoverable and configurable through Settings.
- Tool execution and approval progress must be distinguishable from ordinary typing.
- Only the authoritative terminal request event clears busy/activity state.
- Screenshot viewer and image attachments must remain scoped to the active Conversation.
- Errors should remain visible in Chat and be available through the Host-backed Errors view.

## 7. Performance and diagnostics

The in-app PerformanceProbe supports workload phases such as startup, idle, chat-scroll, chat-typing, page-switch, streaming-chat, DPI scaling and glass tiers.

The browser report records frame samples and p50/p95, frames over 16.7 ms, long tasks and stream activity. It is not a complete Windows CPU/GPU or native freeze detector. Capture system CPU/GPU separately with the Windows sampler and correlate reports by commit/time.

For each run, record commit, Windows build, WebView2/runtime, GPU driver, power mode, display scale and workload. Use the same data size, warm/cold state and duration. Do not call a session a freeze unless an independent native/process trace confirms it.

## 8. Required UI acceptance

- Page registry resolves each exposed page exactly once.
- Bridge rejects malformed envelopes and mismatched request IDs.
- Chat queue, Stop, terminal cleanup and streaming work without lost/reordered chunks.
- Kira remains the only exposed identity; legacy profile data is not selectable.
- Persian RTL, English LTR, font scaling and accessibility preferences work at supported DPI.
- Flat glass mode remains usable; blur/refraction does not block input or cause unacceptable frame loss.
- Settings/provider panels use typed clients and preserve secret redaction.
- Packaged WebView2 build is checked on supported Windows hardware.

## 9. Development checks

From `ui/`:
- `npm test`
- `npm run contracts:check`
- `npm run typecheck`
- `npm run build`

A passing browser test does not prove packaged WebView2 behavior or Windows desktop performance. Record exact environment and output in the root tracker.

## 10. خلاصهٔ فارسی

رابط فعلی فقط Workspace موجود در `ui/` و میزبان Tauri 2 است. Bridge تایپ‌شده تنها مسیر ارتباط با Rust است. Kira تنها هویت فعال است؛ IDE کدنویسی، Workspace قابل‌نوشتن، شخصیت متحرک، رقص، ایموت و نور/Orb شناور در UI جایی ندارند. Chat صف پیام، Stop، میانبرها، پیشرفت ابزار و نمایش Screenshot دارد. Emotion فقط State داخلی است. PerformanceProbe برای تحلیل فریم و Long Task است و به‌تنهایی Freeze ویندوز یا CPU/GPU را اثبات نمی‌کند.
