# Kira UI workspace

This is the single canonical React/Vite application workspace used by the Tauri desktop host. Application source lives in `src/`, static assets in `public/`, and shared first-party packages in `packages/`. The Tauri host remains under `ui-spike/src-tauri` during the staged host migration; it does not own a second frontend or package graph.

## Workspaces

- `src/` — production desktop React application, typed IPC contracts, chat, pages, native platform adapters and performance instrumentation.
- `public/` — static character/avatar assets.
- `packages/tokens` — semantic design tokens and Kira/Ren/Mika palettes.
- `packages/glass` — centralized glass material and accessible UI primitives.
- `packages/icons` — custom neon SVG icon set.
- `packages/i18n` — Persian/English provider with RTL/LTR direction.
- `packages/settings` — schema-driven Settings page, bridge client adapter and secure export.
- `catalogue` — local visual review surface for shared components; it is not a second production app.

## Commands

Run from this directory:

- `npm ci` — install the one committed dependency graph.
- `npm run dev` — start the canonical Vite app on 127.0.0.1:5173.
- `npm run build` — build the production frontend into `dist/`; reuses the previous output when all frontend inputs and environment fingerprints are unchanged.
- `npm run build:force` — bypass the frontend output cache and run a full Vite production build.
- `npm run typecheck` — type-check shared packages and application TypeScript contracts.
- `npm test` — run the Node built-in frontend regression suite.
- `npm run tauri:dev` — start the Tauri desktop host against this Vite app.
- `npm run tauri:build` — package the Tauri desktop host.
- `npm run catalogue:dev` / `npm run catalogue:build` — run the separate developer-only component review surface.

## Dependency policy

The root `package.json` and `package-lock.json` own the production app, Tauri CLI and shared workspaces. Do not add another frontend manifest or lockfile under `ui-spike/`. Workspace package versions remain pinned; update the lockfile through npm and review the resolved graph whenever dependencies change.

## Implementation boundaries

- The React UI sends versioned requests through the Tauri Host IPC bridge; it does not own domain policy, secrets, persistence or device lifecycle.
- The component catalogue is for local visual review, not a substitute for owner screenshots and Windows/WebView2 acceptance.
- `flat` and `frost` glass tiers are implemented; optical refraction/dispersion still require host acceptance before they can be described as production effects.
- Qt and Python runtime retirement remains staged and must be completed by the owning migration tasks; no legacy host is reintroduced as a fallback for the canonical app.
- Tests, npm installation, typecheck, Vite build and Tauri runtime checks remain owner-run and have not been executed as part of this migration.
