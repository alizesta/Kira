# Architecture Decisions: Data Root, Secrets, Mood Contract, Chat Split, Research/KSE

Date: 2026-12-14
Status: Proposed (owner to accept each ADR before implementation)
Scope: decisions only. No runtime or test result is claimed by this document.

---

## ADR-001 Data root resolution has one owner and never switches silently

Context: The data root is chosen in `ui/src-tauri/src/data_dir.rs` from several sources (KIRA_DATA_DIR, install_path.txt, drive A, LocalAppData). When drive A is absent, Kira silently starts on an empty LocalAppData data directory. Settings, keys, and chat history appear lost.

Decision:
- One resolver module owns the data root. Its result is exposed to the UI and to diagnostics.
- Priority: explicit user choice (install_path.txt or the settings value) > KIRA_DATA_DIR > default drive path. Drive A is a default, not a special case.
- If the chosen root is unavailable or unwritable, Kira stops at a blocking error screen that names the path and offers "retry" or "choose folder". It must not fall back to another root.
- Fallback to LocalAppData is allowed only after the user confirms it, and the UI must show the active root at all times.
- Tauri `appDirectoriesOverride` is the platform mechanism for overriding app directories. Use it only for the explicit portable build flavor, not for the shared config.

Acceptance:
- Unit tests for each priority level and for the unavailable-root case (no silent fallback).
- Settings page shows the active data root.

Rollback: restore the previous resolver; no data is moved or deleted.

---

## ADR-002 Provider API keys live in the OS credential store, not in settings.json

Context: Keys are stored in settings.json as dpapi:<base64>, protected with DPAPI for the Windows user that wrote them. Another account or machine cannot decrypt them. The UI reports this as "key missing" or "auth", which is misleading.

Decision:
- Store each provider key in Windows Credential Manager (generic credential, target `kira:provider:<id>`), through a single Rust adapter. settings.json keeps only a provider id and a "configured" flag.
- Migration: on startup, if a dpapi value decrypts under the current user, move it to Credential Manager and clear it from settings.json. If it does not decrypt, mark the provider "needs re-entry". Never migrate by copying the encrypted blob.
- Distinct error codes: `key_missing`, `key_unreadable_for_this_user`, `key_rejected_by_provider` (HTTP 401/403). Each has a UI message that names the provider.
- Export/backup of keys, if needed, uses a passphrase-derived key (Argon2id + AES-GCM), not DPAPI.
- Keys are never sent to the WebView, never logged, and never placed in localStorage.

Acceptance:
- Canary test: no key material in settings reads, exports, events, errors, or logs (extend the existing canary tests).
- Migration test for: decryptable value, non-decryptable value, already-migrated value.

Rollback: keep the dpapi read path behind a flag until migration is verified on the owner machine.

---

## ADR-003 Mood state is a typed IPC contract owned by the Core

Context: MoodCard and ChatWorkspace guess the shape of the mood object (`label`, `mood`, `state`, `focus`, `intensity`, `behavior`). No schema defines it.

Decision:
- Add a `mood.current` query to `kira/ui_bridge/ui-bridge-v1.schema.json` with a fixed shape:
  - `character_id` (string)
  - `intensity` (number, 0..1, required)
  - `label` (string, short, localized by the Core or sent as a key)
  - `behavior` (string, optional)
  - `updated_at` (RFC 3339 string)
- The Core computes `intensity` from the emotional engine. The UI never derives it.
- UI reads only this shape. Remove the ad hoc fallbacks in ChatWorkspace (`focusValue`, `moodLevel` heuristics) after the contract lands.
- Regenerate `ui/src/bridge/contracts.ts` with `npm run contracts:generate`.

Acceptance:
- `npm run contracts:check` passes.
- Rust Registry test for the new command's payload shape and bounds.
- The wave responds to `intensity` values 0.0 and 1.0 on the owner machine (manual check).

Rollback: keep the old keys as a fallback in MoodCard for one release.

---

## ADR-004 Split the Chat workspace by responsibility; buffer streaming output

Context: `ChatWorkspace.jsx` is about 1800 lines with about 67 hooks. Streaming tokens update state high in the tree, so the whole workspace re-renders on each token.

Decision:
- Extract, in this order, without changing behavior:
  1. `ConversationRail` (list, rename, archive, character tabs)
  2. `MessageList` (memoized; virtualized when long)
  3. `Composer` (input, attachments, send/stop)
  4. `SidePanels` (mood, quote, news, activity)
- Keep one owner for chat state (a store with selectors, for example `useSyncExternalStore`). Components subscribe to slices.
- Streaming chunks go to a buffer; the store flushes at most once per animation frame.
- Each finished message is memoized; only the active streaming message re-renders.
- Start only after a React Profiler capture on the owner machine identifies the hot components (tracker rule: profile first).

Acceptance:
- Behavior unchanged: existing UI tests (50) pass; `npm run typecheck` and `npm run build` pass.
- Profiler: streaming a 600-token reply re-renders only the active message (before/after numbers recorded).

Rollback: each extraction is a separate commit; revert in reverse order.

---

## ADR-005 Research and KSE: explicit lifecycle, or out of product scope

Context: `ResearchStore` is built, but no Host use case registers it. `supervisor.status` always returns `DISCONNECTED`. KSE is documented as outside the product launcher.

Decision (owner must choose one):
- Option A (recommended now): KSE is out of the product. Remove the `supervisor.status` command from the Host and the schema, and keep `kse-supervisor/` as an independent prototype outside the default build.
- Option B: KSE is in scope. Then it needs an explicit state machine (`DISCONNECTED`, `CONNECTING`, `HEALTHY`, `FAILED`), a supervised start/stop path in the launcher, and a documented IPC contract.
- Research: register the Research use case in the Host composition root only when a UI feature consumes it. Until then, the store stays unregistered and the ADR records this.

Acceptance:
- Option A: schema and generated contracts no longer contain `supervisor.status`; the parity test is updated.
- Option B: state transitions covered by tests; launcher behavior documented.

Rollback: restore the command from git history.

---

## Summary

| ADR | Area | Priority | Owner decision needed |
|---|---|---|---|
| 001 | Data root | High | Accept no-silent-fallback rule |
| 002 | API keys | High | Accept Credential Manager; migration rules |
| 003 | Mood contract | Medium | Accept schema shape |
| 004 | Chat split | Medium | Accept extraction order after profiling |
| 005 | Research/KSE | Low | Choose Option A or B |
