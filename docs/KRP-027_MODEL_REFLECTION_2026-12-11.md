# KRP-027 — Model-backed Brain reflection adapter (Claude 1, 2026-12-11)

Status: IMPLEMENTED, NOT RUN. KRP-027 stays `[~]`; this note is the handoff for the tracker row
(the 170 KB tracker could not be edited in place through the GitHub API).

## What changed
- `rust/kira_host/src/brain_reflection.rs` (new): `ModelReflector`, `ReflectionTurn`, `looks_secret_bearing`.
- `rust/kira_host/src/lib.rs`: `pub mod brain_reflection;`.
- `rust/kira_host/src/chat.rs`: `ChatService` owns one `ModelReflector`; after a saved reply, when the
  deterministic review returned no finding, it asks the reflector to start a background review.
- Commits: `dbf0638c83fffb5ed643d45464cd523c0903161c`, `d1c63654423301df0f79b8b7249014513ba132fb`,
  `8042b3440232924cfee5156819145f679f87369c`.

## Behaviour
- Uses the SAME `ModelGateway` and the planner-admitted routes of the chat turn (network policy and failover
  are not bypassed; no provider is added; no second scheduler).
- Only runs for Deep + `reflection = model` + reply >= 80 chars + no rule finding (enforced by
  `BrainHandle::reserve_model_reflection`, which also reserves the durable per-character budget BEFORE any call).
- One review at a time in the whole host; extra turns skip silently.
- User text or reply that looks credential-bearing is never sent (fail closed).
- Result goes through `parse_model_reflection_response` and `store_model_reflection_result` only.
- Never delays, cancels or alters the user-visible reply; every failure is a silent skip.

## API / data impact
None. No schema, IPC command, Cargo dependency or stored-data change.

## Tests
Authored: 2 unit tests in `brain_reflection.rs` (`ordinary_text_may_be_reviewed`,
`credential_like_text_never_leaves_the_host`). NOT RUN: no cargo, clippy or fmt was available.
Owner check: `cargo test -p kira-host` (host unit tests + `tests/chat.rs`).

## Rollback
Revert the three commits.

## Follow-up hardening (ChatGPT, 2026-12-11)

- The worker is now created behind a one-shot gate before reserving the durable budget. If OS thread creation fails, no reflection-budget slot is consumed; the provider call cannot start until reservation succeeds.
- `ModelReflector` now owns a shared cancellation token and signals cancellation when its ChatService/Host owner is dropped, so an in-flight `ModelGateway` call can stop during host teardown.
- Commits: `c46657464d349654c4946ea9fd1676a5f8ed3b78`, `ed64bff1c90ab260a771b92911f832eba00b03f1`, `1844a9f77309656775344754a28576b51cedd774`.
- Source-reviewed only; Cargo tests, Clippy and formatting were not run.

## Still open in KRP-027
Host/Tauri status + reset commands and the React Settings UI for Brain (needs a schema change and codegen
run); tool outcomes into review (KRP-018); one-writer cutover from the shadow store.
