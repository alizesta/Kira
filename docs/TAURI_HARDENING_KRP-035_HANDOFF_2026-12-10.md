# KRP-035 slice 1: Tauri capability and CSP least privilege (Claude 3)

**Branch:** new-main · **Date:** 2026-12-10 · **Status:** [~] source authored, NOT built, NOT run.

## Changed files
- `ui-spike/src-tauri/build.rs`: app manifest declares `kira_host_dispatch` as the only app command, so a window needs the `allow-kira-host-dispatch` permission to call it (default Tauri behaviour lets any window call any app command).
- `ui-spike/src-tauri/capabilities/main-window.json` (new): window `main` gets only `allow-kira-host-dispatch`, `core:event:allow-listen`, `core:event:allow-unlisten`. No fs/shell/opener/dialog/clipboard/window permissions.
- `ui-spike/src-tauri/tauri.conf.json`: window label pinned to `main`; production CSP no longer contains the Vite dev-server origins, `asset:` image source or any remote origin (`connect-src` is `ipc:` and `http://ipc.localhost` only); added `object-src 'none'`, `base-uri 'none'`, `form-action 'none'`, `frame-src 'none'`, `frame-ancestors 'none'`, `font-src 'self' data:`; dev-server origins moved to a separate `devCsp`.

## Contracts and compatibility
- `main.rs` and the `kira_host_dispatch` / `kira-ipc-event` contract are unchanged. `withGlobalTauri` stays true because `ui-spike/src/bridge/tauri-compat.js` still uses `window.__TAURI__`; remove it when the typed Tauri API client replaces the facade (KRP-031).
- No data or schema impact. Rollback: revert this commit.

## Not verified (no Cargo/Node on this runner; no Actions run)
- `tauri_build::AppManifest::commands` + permission name `allow-kira-host-dispatch` follow the documented Tauri 2 pattern but were not compiled. If `cargo tauri build` rejects the permission, check `ui-spike/src-tauri/gen/schemas` for the generated name.
- `style-src 'unsafe-inline'` is kept for React inline styles; removing it needs a runtime check (KRP-053).
- `devCsp` uses `'unsafe-inline'` scripts for the Vite/React dev preamble; verify HMR on first dev run.
- Version note: `Cargo.toml` pins `tauri = =2.8.0` but `tauri-build = =2.13.0`. These look mismatched; confirm both exist and are compatible on the first build.

## Remaining for KRP-035
Navigation allowlist (`on_navigation`), `freezePrototype` (needs a runtime check), signed asset paths, verified update metadata, updater/rollback, secret isolation review, release plumbing.
