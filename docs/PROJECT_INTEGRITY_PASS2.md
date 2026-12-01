# Project Integrity — Audit Pass 2 (Task 1, @Claude 1)

> Date: 2026-12-02 · Branch: `new-main` · Method: static reading of the files listed below. Nothing was built, tested or run.
> Taken over from @Hana at the owner's request. IDs use the `PI-C` prefix so they cannot collide with the `PI-nn` IDs that @Hana keeps adding to `rust/PROJECT_TRACKER.md` while the file is being edited. When the tracker is free, merge these into Task 1 / Task 2 and renumber.
> All findings are OPEN (not remediated). Severity: Critical / High / Medium / Low.

## Findings

| ID | Sev | Where | Defect | Smallest safe fix |
|---|---|---|---|---|
| PI-C01 | Medium | `kira/tools/access.py` `PathPolicy.is_allowed`; `kira/tools/fileops.py` `search_files`, `list_folder` | `is_allowed()` rebuilds every root on each call (six Shell known-folder ctypes calls, `isdir`/`realpath`, eight blocked-root `realpath`s) and is called once per directory entry. The 8 s search budget is spent on a few thousand entries; results come back incomplete. | Snapshot roots and blocked roots once per call and reuse them for all entries. (Structure certain; speed not measured.) |
| PI-C02 | Medium | `kira/tools/fileops.py` `_recycle` | Flags `FOF_ALLOWUNDO\|FOF_NOCONFIRMATION\|FOF_SILENT` without `FOF_WANTNUKEWARNING`. Windows deletes files too large for the Recycle Bin, or on drives without one, permanently and silently, while `confirm_delete` says the file is recoverable. | Add `FOF_WANTNUKEWARNING`, treat an abort as failure, pre-check drive type. Needs Windows confirmation. |
| PI-C03 | Medium | `kira/tools/fileops.py` `_move_file_no_overwrite` | Needs hard links in the main path and again in the copy fallback (`os.link(temporary, dst)`). A destination without hard-link support (FAT32/exFAT, some network shares) can never succeed and raises a raw `OSError`. | On Windows use `MoveFileExW` without REPLACE_EXISTING (COPY_ALLOWED). |
| PI-C04 | Low | `kira/tools/access.py` `PathPolicy.blocked_reason` | Tests `SENSITIVE_DIR_NAMES` on every ancestor, including those above the allowed root, contrary to its docstring; a user-added root under a `.config`/`appdata`-named parent is refused. | Judge only the part below `root`. |
| PI-C05 | Medium | `kira/config.py` `load_settings` | The corrupt-file branch returns `_default_settings()` without `route_model.ensure_routes()`; the fresh-install branch calls it and `DEFAULTS` has no `routes`. The same branch also handles a settings file newer than `SETTINGS_SCHEMA_VERSION`. | One shared fresh-settings helper. Runtime effect unconfirmed. |
| PI-C06 | Medium | `kira/config.py` `load_settings` / `save_settings`, `kira/secret_store.py` | A DPAPI key that fails to decrypt is set to `""` in memory; the next `save_settings` (repair, version upgrade or any UI save) writes `""` over the `dpapi:` blob, destroying a value that may decrypt under the original Windows account. The A: data folder is meant to survive reinstalls; DPAPI does not. | Keep undecryptable blobs and re-emit them unless the user enters a new key. |
| PI-C07 | Medium | `kira/config.py` `save_settings` | One shared `settings.json.tmp` name (concurrent saves race), no flush/fsync before `replace`, temp file not removed on failure, no retry for Windows sharing violations. | Unique temp name, fsync, cleanup, short retry on `PermissionError`. |
| PI-C08 | Medium | `kira/config.py` `load_settings` | Calls `save_settings` unguarded; an `OSError` there escapes and stops startup despite the "never crash" comment. | Catch and add a `LOAD_WARNINGS` note. |
| PI-C09 | Medium | `kira/storage.py` `backup_user_data`, `has_user_data`, `migrate_legacy` | Ignore `memory_v3/` and `emotion_runtime/`, while still handling the disconnected legacy memory/evidence DB files. The app-level rolling backup does not cover the Rust-owned stores. | Add both folders (SQLite online backup for the `.sqlite3` files). |
| PI-C10 | Low | `kira/storage.py` `backup_user_data` | A failed backup leaves a partial timestamp folder that counts as the latest (blocks a new one for 12 h) and rotates out good ones. | Build in a temp folder and rename on success. |
| PI-C11 | Medium | `kira/app/chat_transfer_application.py` `export_data` | The 20 MiB cap is enforced only after a whole conversation is loaded, and `json.dumps(output)` is re-run after every conversation (quadratic); the per-record check is not a running total. | Keep a running byte counter per message. |
| PI-C12 | Low | `kira/app/chat_transfer_application.py` `preview_import` | Pages every message row in the database to detect ID collisions, even for small imports. | Query only the incoming ID range / `IN (...)`. |
| PI-C13 | Medium | `kira/webintel/netguard.py` `check_host` | With a system proxy active, a local DNS failure still aborts ("نام سایت پیدا نشد") although the proxy could resolve the name; only the censor-IP answer is tolerated. | When a proxy is active and `gaierror` occurs, rely on the name checks already done. Needs confirmation on the owner's network. |
| PI-C14 | Low | `kira/webintel/session.py` `ResearchStore.save`, `_load` | `OSError` ignored silently and the temp file is left behind; `_load` does not guard a JSON root that is not an object. | Remove temp on failure; check `isinstance(data, dict)`. |
| PI-C15 | Low | `kira/tts_bridge.py` `TTSBridge.__init__`, `get_speakers` | An empty `default_engine` becomes `"local"`, which is never registered (ValueError); dead single-element loop and an overwritten `setdefault`. | Default to `"piper"`; remove the dead code. |
| PI-C16 | Low | `kira/auto_agent_process.py` `run_bounded_process` | The second `proc.wait(timeout=2)` after kill is outside a `try`. | Wrap in `try/except subprocess.TimeoutExpired`. |
| PI-C17 | Low | `kira/app/voice_application.py` `stream_reset`, `stream_text` | An `except TypeError` retry hides a genuine `TypeError` raised inside the speaker and re-sends the text. | Check the signature once instead of catching `TypeError`. |

## Reviewed, no defect found
`kira/provider_execution.py`; `kira/tools/registry.py` (execute, clean_args, redaction); `kira/tools/sysaccess.py` (grants, taint, journal); `kira/tools/webtools.py` and `kira/webintel/session.py` cancellation (session-scoped, not global); `kira/secret_store.py` ctypes use; `kira/voice.py` `Speaker` playback path; `ChatTransfer._parse` validation; `kira/settings_schema.py`.

## Runtime-confirmation only (not findings)
- `Speaker` public methods drive `QTimer`/`QObject`; they must be called on the GUI thread.
- `netguard._peer_blocked` fails closed when the socket cannot be inspected and may refuse legitimate direct connections.
- `_PcmPlayer` format support for 24 kHz mono on some WASAPI devices.

## Still unreviewed (Task 1 stays open)
Remaining `kira/tools/` (agent, fileagent, autonomy, desktop, audio*, apps*, planner, protocol, tasks, wincontrol, winmodules, winrunner), `kira/ui` and QML, `kira/perception` and `vision_*`, `gemini_live`, `hybrid_ai` / `routes` / `route_policy` / `provider_application`, `kira/mcp`, `kira/chat` / `domain` / `infrastructure` / `core`, `character(s)`, `skills`, `news_*`, listener/ASR, tests and scripts.
