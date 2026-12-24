# UI Architecture and Performance Reference

This reference describes the current React/TypeScript UI hosted by Tauri 2.

## 1. Workspace and ownership

The single UI workspace is `ui/`.

- `ui/src/App.jsx` owns shell composition, page selection, shared providers and top-level lifecycle.
- `ui/src/navigation/pageRegistry.js` is the canonical page registry; `NAVIGATION_ITEMS` defines the visible sidebar.
- `ui/src/bridge/` owns the Tauri IPC client and generated contract types.
- `ui/src/chat/` contains Chat presentation and pure helpers for streaming, conversation contracts, timestamps, message threading, tool progress and stale-load protection.
- `ui/src/pages/` contains product pages.
- `ui/src/components/` contains shared shell, titlebar, identity, companion and utility surfaces.
- `ui/packages/` contains shared tokens, glass, i18n, icons and settings packages.

There is one production desktop host in `ui/src-tauri/`. Do not add a parallel Qt, WebShell or second React workspace.

## 2. UI/Core boundary

All Core communication goes through the typed bridge:
- Schema: `kira/ui_bridge/ui-bridge-v1.schema.json`.
- Generated TypeScript: `ui/src/bridge/contracts.ts`.
- Runtime adapter: `ui/src/bridge/tauri-ipc.js` and `ui/src/bridge/call.js`.

UI owns rendering, local interaction state, navigation and view models. Rust Host/Application own domain rules, persistence, provider access, secrets, process/device operations and authorization. UI must not access Rust internals, SQLite, credential storage or privileged OS APIs directly.

## 3. Navigation and product surfaces

The visible sidebar currently contains Chat, Library and Settings. Voice is not a sidebar destination; its controls/page are opened from Settings. The page registry still contains the Voice route for internal navigation.

| Area | UI location | Responsibility |
|---|---|---|
| Shell/navigation | `App.jsx`, `navigation/` | Page registry, visible navigation and layout |
| Chat | `chat/ChatWorkspace.jsx`, `chat/` | Transcript, composer, queue, Stop, stream, model/effort controls and tool progress |
| Home/AIWU | `pages/`, `home/`, `news/` | Dashboard and news presentation |
| Memory | `pages/MemoriesPage.jsx`, `memory/` | Memory views |
| Voice | `pages/VoiceControlPage.jsx` and Settings entry | Voice status and user controls |
| Settings | `packages/settings/`, `pages/SettingsPage.jsx` | Typed settings/provider/MCP clients |
| Shared visual system | `packages/tokens`, glass, icons | Tokens, surfaces and icon rendering |
| Localization | `packages/i18n` | English/Persian strings, direction and accessibility |

There is no Kira Code IDE, writable project workspace, code editor or project registry surface in the product.

## 4. Chat model and effort controls

- The model picker is mounted beneath the Chat composer.
- It lists present, eligible Free Gemini models with Chat workload and `generateContent` support.
- Auto removes the manual model preference; a chosen model is stored as a priority preference.
- The Effort selector is derived from supported levels for the selected model family. Unsupported/unknown, Live, image and TTS models have no Effort control.
- The UI's startup helper periodically enables newly discovered eligible Free models. It must not change Paid model preferences.
- A Free label does not guarantee quota or successful inference; route health and provider response remain authoritative.

## 5. Appearance and typography

Appearance Settings include a selectable font row. Current font identifiers are Estedad, Vazirmatn, Dast, Sahel, Arad and Mikhak. An option is enabled only when a matching font asset exists in `ui/src/fonts/`; file naming determines weight. The selected ID is persisted locally and shared by Main and Companion windows. If the chosen font file is absent, the UI falls back to Vazirmatn.

Persian uses RTL direction and English uses LTR. UI language is separate from response, ASR and TTS language. High contrast, reduced transparency, reduced motion and font scale remain explicit preferences.

## 6. Identity and visual scope

- Kira is the only active identity. Do not add character selectors, alternate persona palettes or profile activation.
- A single static Kira portrait may appear in the Chat identity card. It must not animate.
- No Live2D/VRM, 2D/3D character model, dance, motion, emote, mood card or visual Emotion controller belongs to the UI.
- Remove floating aura/orb/light presentation; do not reintroduce it as a loading or idle decoration.
- Emotion is internal state and must not create a visual character-performance surface.
- The smoky-lilac/neon visual system remains the current direction; keep the UI readable and avoid oversized shell chrome.

## 7. Chat and Reply Island interaction

- Message queue is bounded; Stop must reliably cancel the active request.
- Tool execution and approval progress must be distinguishable from ordinary typing.
- Only the authoritative terminal request event clears busy/activity state.
- Screenshot viewer and image attachments remain scoped to the active Conversation.
- When another application has focus, a completed Kira reply may appear in a small click-through Reply Island.
- A full-screen visual answer may include one internal normalized point marker `[[at:X,Y]]`. The collector removes it before display and positions the Island beside the referenced point. Invalid/out-of-range markers are ignored; without a point, the default top-center placement is used.
- The marker is not displayed to the owner and is not used for a single-window capture or a general answer.

## 8. Motion, accessibility and performance

- Glass tiers are progressive enhancement. Flat mode must remain readable and functional when blur/refraction is disabled or unsupported.
- Motion communicates state only; respect reduced-motion settings and avoid layout shifts during streaming. No character or decorative aura animation is allowed.
- The in-app PerformanceProbe measures browser frame samples, p50/p95, frames over 16.7 ms, long tasks and stream activity. It is not a complete Windows CPU/GPU or native freeze detector.
- Correlate browser reports with the Windows sampler by commit/time. Record Windows build, WebView2/runtime, GPU driver, power mode, display scale and workload.

## 9. Required UI acceptance

- Visible navigation contains only intended product destinations; Voice opens through Settings.
- Bridge rejects malformed envelopes and mismatched request IDs.
- Chat queue, Stop, terminal cleanup and streaming work without lost/reordered chunks.
- Model picker preserves the chosen eligible model; unsupported effort levels cannot be submitted.
- Free models can be enabled automatically without changing Paid preferences.
- Font selection persists and falls back when an asset is missing.
- Kira remains the only exposed identity; legacy profile data is not selectable.
- Persian RTL, English LTR, font scaling and accessibility preferences work at supported DPI.
- Flat glass mode remains usable; blur/refraction does not block input or cause unacceptable frame loss.
- Packaged WebView2 behavior is checked on supported Windows hardware.

## 10. Development checks

From `ui/`:
- `npm test`
- `npm run contracts:check`
- `npm run typecheck`
- `npm run build`

A passing browser test does not prove packaged WebView2 behavior or Windows desktop performance. Record exact environment and output in the root tracker.

## 11. خلاصهٔ فارسی

Sidebar فعلی فقط Chat، Library و Settings را نشان می‌دهد؛ Voice از Settings باز می‌شود. انتخاب مدل و Effort زیر Composer است؛ فقط مدل‌های Free Gemini با قابلیت Chat نمایش داده می‌شوند و Effort به قابلیت هر مدل وابسته است. مدل‌های Free کشف‌شده خودکار فعال می‌شوند، اما مدل‌های Paid تغییر نمی‌کنند. فونت از Appearance انتخاب می‌شود و فقط گزینه‌های دارای فایل واقعی فعال‌اند. Reply Island می‌تواند کنار نقطهٔ مورد اشاره در Screenshot تمام‌صفحه قرار بگیرد؛ marker داخلی هرگز در متن کاربر نمایش داده نمی‌شود. شخصیت متحرک و نور/Orb شناور خارج از دامنه‌اند.
