# OPT-021 triage verification (2026-12-13)

Checked against HEAD `362c17e` on `new-main`.

## Findings

- **Triage #3 and #4 (stale edit/regenerate contract in UI): resolved.**
  - `ui/src/chat/ChatWorkspace.jsx` uses `metadata {action, replaces_turn_id}` and reads `{attachments}` from `chat.get_turn_attachments`.
  - `chat.delete_turn_messages` is absent from `ui/src/bridge/contracts.ts` and the parity test asserts it stays removed.
- **Triage #10 (`ChatService::run` silently falls back to empty history): resolved.**
  - `rust/kira_host/src/chat.rs` returns a typed terminal `request_failed` with `code: history_unavailable` (retryable) when `store.recent` fails. It does not continue with empty context.

## Verification

- `node --test ui/src/chat/turn-edit-contract.test.js ui/scripts/bridge-contract-parity.test.js`: 8/8 pass.
- `cargo test -p kira-host --test chat history_read_failure`: pass (Linux; requires `libasound2-dev`).
- Windows acceptance: not run.

## Remaining for OPT-021

Concurrency, tool-outcome and restart-continuity verification. OPT-021 stays `[~]`.

## Tracker follow-up (owner)

`PROJECT_TRACKER.md` still lists triage #3, #4 and #10 as open. Mark them resolved with a pointer to this file.
