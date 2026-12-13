# Tracker addendum — audit fixes (Claude 1, 2026-12-13)

Source: static audit of `new-main` (Core/UI contract mismatches). Another session fixed several items in parallel; this records the full state against HEAD `b40c92c`+.

## Fixed on `new-main`
- #1 / #8 (UI side): `providers.get_routes` now also returns `id`, `provider`, `timeout`, `cooldown` next to `route_id`/`provider_id`/`*_seconds`, so the Settings route list is no longer empty (commit 206fb85, `rust/kira_host/src/providers.rs`).
- #14: page shortcuts (Ctrl/Cmd+`,` and Ctrl/Cmd+1..5) ignore typing targets; `TEXTAREA` counts as a blocking edit; native drag-drop limits aligned with Chat (3 MB total / 3 MB image / 2 MB file) (commit cdd60ae, `ui/src/platform/native-platform.js`).
- Already fixed by other sessions before this pass: #2/#5 (text attachments + limits under the 8 MiB IPC cap), #6 (provider secret retired on removal), #7 (corrupt registry preserved, fails closed), #9, #12, #16.

## Still open
- #3 / #4 (UI): `ui/src/chat/ChatWorkspace.jsx` still uses `chat.delete_turn_messages` + `metadata {replace_user, turn_id}` for edit/regenerate and expects `chat.get_turn_attachments` to be a bare array. Core contract is `metadata {action: "edit"|"regenerate", replaces_turn_id}` (rewind) and `{attachments: [...]}`. A ready 119-line patch exists (edit keeps the turn until send and submits `action: "edit"`; regenerate submits `action: "regenerate"`; attachments are unwrapped) but could not be pushed through the 100 KB single-file write; apply it with `git apply` or redo it as a dedicated task.
- #8 (runtime): per-route `timeout_seconds` / `cooldown_seconds` are stored but not applied by the Gateway (needs `kira_chat::route::Route` + gateway wiring).
- #10: history read failure in `ChatService::run` still falls back to empty history (`unwrap_or_default`).
- #11: no pagination beyond the newest 2000 messages.
- #13: only relevant while the old delete flow exists (resolved by #3).
- #15: `ui/tsconfig.json` still excludes `.jsx`/`.js` from typecheck.

## Evidence
`cargo check -p kira-host --tests` clean for the providers change. `kira-host` integration tests currently fail at HEAD for an unrelated reason already recorded under KRP-070 (`chat.cancel_request` registered twice); not re-verified end to end. UI changes were syntax-checked only (esbuild), not run on Windows.
