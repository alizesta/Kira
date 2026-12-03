## Kira edits her own code on GitHub (2026-12-04)
- New `kira_github_read` / `kira_github_commit` replace the local `kira_fix` tool. One confirmed commit to `new-main` with `[skip ci]`; CI files and write guards are protected. Needs env var `KIRA_GITHUB_TOKEN`.

## 2026-12-02 — Gemini chat failover responsiveness
- Gemini chat now has a configurable 12-second first-response-byte deadline (5–30 seconds); after the first byte, the normal per-Route read timeout applies to the rest of the response, for both SSE and JSON.
- HTTP 429/503 and read timeouts place the affected endpoint/model in a 3–5 minute model-scoped cooldown (default 4 minutes). Daily-quota 429 blocks expire with that same window; only `no_free` (no free-tier quota for the model) remains permanent. The model is skipped across matching Routes during that window and automatically becomes eligible again; existing Hydrogen/manual/Route priority order is preserved.
- Added expiry-aware `model_cooldown_started` / `model_cooldown_skipped` diagnostics and `first_response_byte` timing. A web-grounding key-cooldown event now reports `key-cooldown` plus its valid fallback model rather than echoing a retired primary model.
- Added regression tests for first-byte timeout switching, 503 model cooldown and retired Gemini 2.5 cooldown trace labels.

## 2026-12-02 — Gemini grounding fallback, trace visibility and Snipping Tool exclusion
- Grounding first uses the manually selected Google Route, then the default Route, then the remaining configured priority order (skipping disabled routes/providers). It tries the configured Gemini Flash chain, then Gemini 2.5 Flash/Flash-Lite when a 3.x model is denied Google Search grounding by its Free-tier policy, before Tavily fallback.
- Added gemini_trace.jsonl events for Gemini query-rewrite, text-grounding and image-grounding attempts, including model, attempt, status code and the full Google error object (bounded to 3,500 characters, with API-key redaction) without logging prompts or search text.
- On the configured Google Route, Gemini creates and executes the concise query inside the same native Google Search grounding request; there is no extra rewrite round-trip on success. A separate rewrite runs only when Tavily/DuckDuckGo fallback is needed, and invalid output fails closed.
- Excluded Windows Snipping Tool / Screen Sketch windows from foreground-game detection, even when the capture window fills the screen.
- Added regression tests for model fallback/logging, clean query generation, worker handoff, and capture-utility classification.
- Rust event/checkpoint failures now log the underlying exception chain with character, event, payload kind and checkpoint directory. Emotion event/reply persistence is non-fatal to chat, and provider-error cleanup always returns the session to ready state; focused regressions were added.

- Kode shell execution now reports cancellation and timeout explicitly instead of returning only a process exit code.

## 2026-12-02 — Tool activation is Gemini-led
- Auto-mode ToolAgent now presents the compact capability index without keyword-selected schemas or deterministic fast calls; Gemini must explicitly request escalation before tool schemas become available.

## 2026-12-02 — Chat routing defaults to conversation; cancellation always replies
- Disabled keyword-triggered one-shot web search; explicit `/web` and Gemini ToolAgent calls remain available.
- Removed natural-language Kode interception from the pre-Gemini chat path; explicit Kode commands remain supported.
- Added a user-facing fallback for empty cancelled tool/chat turns and made Kode Stop return immediately with a cancellation acknowledgement while suppressing late output.
- Added regression coverage for «سلام چه خبر», explicit web commands, Kode opt-in routing and empty cancellation replies.

## 2026-12-02 03:51 Iran — Kira overlay: new full-quality picture, neon-wave glow, smaller, pencil below, themed bubble
- `kira/companion.py`: ring glow = the Mood wave's bloom/halo/core; profile 96-170 px (default 128); pencil centred under it; `CompanionBubble` uses the main UI glass/violet look via `dash_theme`. `chat_render.message_html` got an optional `colours` override. Picture is now lossless `kira_overlay_portrait.png` (1040x1040); allowlist, manifest and tests updated.

## 2026-12-01 06:30 Iran — Mood wave: faded ends, tangled lines when confused, a wave form per behaviour
- `kira/ui/chat_shell.py` `_Sparkline`: both ends of the line fade out (gradient alpha); `confused` draws 3 interleaved lines and `thinking` 2; each behaviour family has its own wave form (`wave_kind`/`_wave_value`): calm sine, sad drooping, angry pointed, excited bouncing arcs, fearful trembling, affectionate/flirty/protective ECG beat, arrogant smooth square, bored near-flat.

## 2026-12-01 06:10 Iran — Mood wave runs at 60 fps
- `_Sparkline` timer 40 ms -> 16 ms (precise timer); per-frame steps scaled so the speed and mood glide are unchanged.

## 2026-12-01 06:00 Iran — Mood wave: soft single-colour neon bloom
- `kira/ui/chat_shell.py` `_Sparkline`: one violet (character colour) tube with a thin bright core and a wide, smooth bloom (22 additive passes), like the reference picture; the hard drop-shadow effect is gone and the widget is 56 px high so the bloom is not clipped.

## 2026-12-01 05:40 Iran — Mood wave: cyberpunk neon tube
- `kira/ui/chat_shell.py` `_Sparkline`: the wave is a thin neon tube that blends hot pink -> the character colour -> electric cyan, drawn with additive light passes and a magenta bloom (checked in an offscreen render).

## 2026-12-01 05:25 Iran — Thinner emblem lines with more detail; thinner neon mood wave
- `assets/icons/cat.svg`, `bull.svg`, `snake.svg`: new `<!--finer-->` marker (hairline strokes, `k=0.4` in `kira/ui_icons.py`) plus extra detail (fur ticks, horn ridges, nostril rings, snake scales/brows/eye rims).
- `kira/ui/chat_shell.py` `_Sparkline`: Kira's mood wave has a 1 px bright core with a soft coloured bloom (narrower, lower-alpha passes and a lighter drop-shadow) instead of the thick opaque line.

## 2026-12-01 00:40 Iran — Mika's snake is a front-facing head; character emblem moved next to "Online"
- `assets/icons/snake.svg`: Mika's emblem is now the head of a snake seen from the front (like Kira's cat and Ren's bull), not the whole serpent.
- `kira/ui/chat_shell.py` `_picture_tabs`: the neon emblem no longer sits on the character picture; it takes the place of the green dot before "Online / آنلاین" in each character tab (`_place_status_badge`, kept in place by `_BadgePlacer` on resize/show).

## 2026-12-01 00:24 Iran — Rust bridge cleanup (legacy import, signal parsing, config defaults)
- `import_legacy_runtime_files` no longer replaces the whole `SelfAwarenessRuntime`; it installs only the imported character through the atomic aggregate restore, so other registered characters (Kira/Ren/Mika) stay untouched.
- `python_bridge.rs`: signal parsing is explicit: `parse_signals_strict` (unknown name = error) for user/model turns and memory candidates, `parse_supported_model_signals` (unsupported model tags skipped, Python parity) only for `unseen_model_signals_json`. Imports moved to the top, file is rustfmt-clean.
- `emotional_engine.rs`/`config.rs`: policy defaults live only in `RuntimeConfig::default()`; the Python-facing `with_config` / `from_json_with_config` take optional values (`ConfigOverrides::resolve`) and Python call signatures are unchanged. The native Rust `with_config` / `from_json_with_config` keep their old signatures.
- Not changed: `tests/aggregate_snapshot.rs` already fails to compile on HEAD (`serialize_emotional_memories` expects `i64`, test passes `f64`), and `cargo clippy -- -D warnings` already reports issues in `behavior.rs` and `classifier.rs`. No tests run, no Actions.

## 2026-11-29 00:10 Iran — Kira can prepare fixes for her own code (separate folder, never the live files)
- New tool `kira_fix` (`kira/tools/selffix.py`, level ACTION, topic `selfdiag`): `copy` a program file, `edit` (one exact text, must occur once), `write` (whole content, also new files), `diff`, `list`. Everything lands in `<program folder>/kira_fixes/<name>/` (name default `latest`) with the SAME relative layout as the program, so the install step is: close Kira, copy the folder's files over the program folder.
- Each save rewrites `kira_fixes/<name>/CHANGES.txt` (file by file: changed / new / unchanged, with the copy instructions), checks Python syntax of the copy and returns a short diff.
- Safety: the original is only read; the target is always inside `kira_fixes/` (checked after resolving, name is slugged); same blocked paths as `kira_files` (settings/keys/chat/memory, `.git`, caches, secret-looking names, `logs/`, `kira_fixes/` itself); text files only, 2 MB cap; the key-hiding marker can never be written into code. `kira_fixes/` is in `.gitignore`.
- Tests: `tests/test_selffix_staging.py` (7): originals and settings byte-identical after every action, traversal/name tricks, syntax error reported, exactly-one-match edit, new file, manifest. Existing registry/triage/fast-command tests: same failures as before. No Actions, no Windows run.

## 2026-11-28 23:55 Iran — Kira can read her own files (read-only self-diagnosis)
- New tool `kira_files` (`kira/tools/selfdiag.py`, level READ, topic `selfdiag`): `tree` (list a folder), `read` (numbered lines), `search` (text/regex in code), `logs` (tail of `DATA_DIR/logs/*`, optional filter word). One tool with an `action` argument, so the catalog grows by one short line; the topic is only offered when the message mentions logs / errors / her own code (`GATES["selfdiag"]` in `protocol.py`).
- Allowed: the program folder and `DATA_DIR/logs`. Blocked: settings, keys, chat history and memory (data folder outside `logs`), `.git`, caches/venv, secret-looking names (`SENSITIVE_NAME_RX`), paths and symlinks that resolve outside the root. Output is scrubbed of key-like strings (AIza, tvly-, sk-, gsk_, Bearer, `api_key=...`) and capped (12k chars).
- Read-only by construction: files are opened only with `rb`; no write/delete path exists. A test asserts the module has none and that files are unchanged after every action.
- Tests: `tests/test_selfdiag_readonly.py` (8). Existing registry/triage/fast-command tests: same failures as before the change. No Actions, no Windows run.

## 2026-11-28 23:35 Iran — Web search order: Google first, DuckDuckGo through `ddgs`
- `kira/websearch.py` `research()`: Google (Gemini grounding) -> Tavily -> DuckDuckGo; the next engine runs only when the previous one failed. Exact-phrase searches (lyrics/quotes, mode `phrase`) still start with Tavily because Google grounding gives no page text. With `fallback=False` only Tavily runs (unchanged meaning of the setting). `kira/webintel/engine.py` `_backends` uses the same order.
- `ddg_search` uses the `ddgs` package (`_ddgs_results`); if it is missing or fails, the old HTML request runs. `requirements.txt` gets `ddgs>=9.0,<10`.
- Tests: `tests/test_websearch.py` (new order, phrase-first, Google success skips Tavily, no-fallback, ddgs then HTML backup). No GitHub Actions run, no Windows run.

## 2026-11-28 18:42 Iran — AIWU: card colours per character, Ren's red/green news marks
- `kira/ui/pages/news_feed_panel.py`: card, cover, button, caption chip, scrollbar and empty-state colours come from `_THEMES` (Kira violet, Ren red, Mika pink) through `_card_style(cid)`; the panel restyles itself in `set_character`.
- Ren only: each card gets a pill under the picture, red `▼ خبر منفی` for bad news and green `▲ خبر مثبت` for good news (positive cards also get a green border); neutral news has no mark. Kira and Mika cards have no marks.
- Where the direction comes from: `kira/news_post_generator.py` asks the model for `sentiment` (positive|negative|neutral); `news_feed._prepare_character_posts` stores it as a last line `حس خبر: مثبت|منفی|خنثی` inside the summary (no schema change; the panel removes that line before showing the text). Posts written before this change have no line, so the panel guesses from keywords (`guess_sentiment`, Persian + English word lists).
- Tests: `tests/test_news_feed_panel.py` (marks, per-character colours, helpers), `tests/test_news_feed.py` (sentiment kept in summary).

## 2026-11-28 18:33 Iran — AIWU: shorter captions, 3 + 3 cards, vertical swipe
- `kira/ui/pages/news_feed_panel.py`: the story cards sit in a grid, three per row; two rows (six stories) fill the visible feed and further stories (up to the 12 the store lists) are reached by scrolling/dragging from top to bottom. The swipe area is vertical now (`verticalScrollBar`, 7 px drag threshold on Y, vertical scrollbar style); horizontal scrolling is off. Card size = a third of the width and half of the height of the visible area (min 190 x 250); the cover image shrinks with the card.
- Captions: the card shows at most ~150 characters (`_short_caption`: whole sentences while they fit, else a word cut with an ellipsis); `kira/news_post_generator.py` now asks the model for one or two short sentences (about 140 characters) instead of 250-500 characters. Stored older posts are only shortened on screen.
- Tests: `tests/test_news_feed_panel.py` (3x2 grid, vertical drag, short caption).

## 2026-11-28 18:24 Iran — Release package now ships the character pictures, backgrounds, icons and font
- Cause: `scripts/release-allowlist.json` (the exact inventory of the update package) did not list `assets/dashboard/*_portrait.jpg`, `assets/characters/*_chat_background.jpg`, most of `assets/icons/` (incl. `snake.svg`, `bull.svg`, `cat.svg`, `star.svg`) or `assets/fonts/`, so an installed/updated Kira had no Kira portrait and no chat backgrounds.
- Fix: 40 runtime asset files added to the allowlist (portraits, backgrounds, icons, Vazirmatn). `assets/reference/` and `assets/sounds/` stay out.

## 2026-11-28 18:19 Iran — Mika: new portrait, neon-clinic chat background and snake emblem
- `assets/characters/mika_portrait.jpg` and the new `assets/dashboard/mika_portrait.jpg` (1024x1536, the pink-haired doctor) replace the 256x384 placeholder; `assets/characters/mika_chat_background.jpg` (1536x1024, neon clinic with cherry blossoms) replaces the 384x256 one.
- Mika's emblem is now a snake: new `assets/icons/snake.svg` (own drawing, same line style as `bull`), used as her Quick People badge instead of `flower-2`.
- `kira/ui/chat_shell.py`: face crop for Mika's round avatar (`_FACE_CROP["mika"]`), tagline in the portrait card, `_BADGES["mika"] = "snake"`.

## 2026-11-25 00:35 Iran — Progress is written inside the chat, not above the input
- The composer panel from the previous change is gone. `KodeActivityPanel` is now a headless tracker (QObject, `changed` signal); the chat page draws the latest three stages as small lines at the end of the conversation (`✓` finished, `◌` running), e.g. "در حال فکر کردن…" -> "جست‌وجوی وب انجام شد" -> "در حال بررسی نتایج…".
- Rendering lives in `apply_progress_to_view` / `clear_progress` (kira/ui/components/kode_activity.py); `MainWindowSession.sync_progress` calls it for the front session. Lines are tagged with a block user state, so removal works even if other messages were appended after them, and a tab switch mid-request clears the old view.
- Lines are removed when the request ends (complete / cancel / fail / reset) and just before the streamed answer is first written (`_stream_flush`), so the reply never lands below stale progress text.
- First stage text is now "در حال فکر کردن…". New standalone tests: tests/test_kode_activity_inline.py (4 pass here, Linux offscreen).
## 2026-11-24 22:46 Iran — Progress checklist replaces "thinking" line and activity card
- Removed the inline "◌ در حال فکر کردن…" line from the chat view and the old "فعالیت کیرا / جزئیات" card. `MainWindowSession.set_status("st_thinking")` now just makes sure the progress checklist is running; `_show_thinking_indicator` / `_remove_thinking_indicator` are deleted.
- `KodeActivityPanel` (kira/ui/components/kode_activity.py) is now a live checklist: painted state icons (pending ring, spinning arc, check, cross, pause), a slim neon progress bar, an "N از M" counter and a collapsible step list. Only real stages are listed (request preparation, tool start/finish, plan steps, answer writing); no fake pre-seeded steps.
- New panel API: `begin(text, key)`, `finish(key, text, state)`, `add_done(text)`, `ensure_running(text)`, `cancel(text)`, `items()`; `start/step/update/complete/fail/reset` keep working. Tool events now resolve their own row (ok -> check, needs_confirm -> paused, other status -> failed); a stopped request shows the paused state instead of a success check.
- Tests: kode-activity tests in tests/test_chat_code_gui.py updated to the new API plus two new ones (failure/stop states, thinking status uses the checklist).
## 1.2.6 — 2026-11-24 — Companion bubble and Tray shutdown hardening
- Explicit Exit no longer hides the system-tray icon or changes Qt's last-window policy before shutdown is accepted. The tray is hidden only in the post-acceptance _exit_application step; an ignored close keeps the app recoverable from the tray.
- Added Escape handling to the companion composer. Escape closes the input controls and returns to the timed latest-message preview; sending a message still closes the composer.
- Companion history synchronization now uses a shared Qt-free session marker: native session_id when available, otherwise the character and conversation IDs. Legacy Session objects no longer break update_bubble.
- Added standard-library regression guards for the shutdown ordering, Escape binding, 10-second preview contract and legacy session identity. These tests were added but have not been executed in this source-only workflow; the Windows/Qt interaction still needs target-machine verification.

## 2026-11-24 — ToolAgent regression-test corrections
- Fixed the denial-buffer test double: `_run_once` now receives a callable `side_effect` that dispatches to the first response and retry handlers instead of returning those handler functions as mock results.
- Updated capability-report tests for the compact default inventory and exact-name detailed lookup (`name="report_probe"`). Pagination assertions now match the current count label.
- These are test-fixture/expectation corrections only; no ToolAgent runtime behavior changed. Test execution remains pending in this source-only workflow.

## 2026-11-24 07:13 Iran — Eye Vision settings tab
- Added a lazy "Eye Vision" settings tab (`tab_eye`, last tab) with: Eye Mode switch (two-way synced with the composer eye button), monitor selection (Automatic + each monitor, refreshed whenever the tab is shown), the manual game profile (Competitive Safe / Story) and the Gemini Live frame budget (minimum seconds between frames, maximum frames per minute, with an estimated frames-per-hour ceiling).
- The game profile is now persisted (`eye_mode_profile`, default `competitive_safe`) and loaded at startup. Changing it never turns Eye Mode on; if Eye Mode is already on, the existing profile-change path resets in-flight analysis. The nav-menu monitor submenu is unchanged and stays in sync.
- Frame budget is stored as `eye_live_min_interval_seconds` / `eye_live_max_frames_per_minute` (defaults 5 s / 10 per minute) and applied to the running `LiveFrameSelector` immediately.
- New page widget `kira/ui/pages/eye_vision_page.py` (signals only); behaviour lives in `AttachmentsVisionController`. fa/en strings added.
## 2026-11-24 07:05 Iran — Gemini Live frame budget
- `LiveFrameSelector` now enforces a frame budget on top of change detection: at least 5 s between frames and at most 10 frames per minute (`SelectorPolicy.min_interval_seconds` / `max_frames_per_minute`; 0 disables a limit). Previously a constantly changing screen (video, game) could send up to 1 frame per second, i.e. 60 per minute.
- A changed frame that is over budget is not dropped: the reference stays on the last sent frame, so the newest screen is sent as soon as the budget allows. The first frame of a new session or after a window switch also respects the budget.
- `live_video_frame_queued` trace and `snapshot()` now include `skipped_rate_limited`.
- Reason: free-tier Gemini daily limits were being exhausted by the 1 FPS ceiling. The actual quota is not known to this change; tune the two policy values against real usage.
## 2026-11-24 01:41 Iran — Adaptive Gemini Live frame selection and Live video NameError fix
- Fixed: `kira/ui/main_window_attachments_vision.py` used `MAX_VIDEO_FRAME_BYTES` without importing it. The NameError was swallowed by the Live `try/except` and logged as `live_video_encode_failed`, so no Live video frame could be queued. The constant is now imported from `kira/gemini_live.py` inside the Live path.
- Added `kira/live_video_selector.py` (Qt-free): a 64x36 smoothed grayscale grid compared against the last frame actually sent. A frame is sent on a global change (mean >= 1.5%) or a local change (>= 12 cells moved by >= 12%), which small popups and text lines trigger without moving the global mean. Caret/icon-sized changes are ignored.
- The reference frame changes only after a frame is really queued, so a rejected or failed frame is retried on the next tick; a new Live session or privacy stop resets it so the next frame is always sent.
- `live_video_frame_queued` trace now records `reason`, `mean_change`, `changed_cells` and the cumulative `skipped_unchanged` count.
- The 1 FPS ceiling, 480x270 frame size, quality stepping and privacy rechecks are unchanged.
## 1.2.3 — 2026-11-24 — ToolAgent safety and capability discovery
- Narrowed Ctrl+Shift and Alt keyboard combinations to explicit navigation/selection allowlists; broad letter shortcuts including Ctrl+Shift+Q/W are refused.
- ToolAgent holds the opening sentence until checking for an unsupported access-denial claim, then streams the rest normally. If a full-local-catalog retry is needed, the denial and following text are discarded instead of being shown.
- Hardened windows_control_info pagination parsing against malformed model arguments. Its default inventory is compact (tool name + one-line purpose + access gate); passing an exact name returns the full parameter and permission details.
- Added regression coverage for shortcut allowlists, denial-stream suppression, invalid pagination values and named tool details. Runtime test execution remains pending.

## 1.2 — 2026-11-24 — Eye Mode and desktop-awareness release
- Unified Game Mode screen understanding and Live Desktop Vision under one user-facing Eye Mode capture path. The selected monitor is sampled for desktop context; the same privacy-checked capture source can provide frames to Gemini Live when a compatible Live session is active.
- Added a bounded, RAM-only DesktopContext with current-screen state, observation freshness (fresh ≤15 s, recent 15–60 s, stale >60 s), and separately labelled historical observations. Stale observations are not presented as the current screen.
- Added monitor-bound capture, foreground identity and privacy rechecks, allow/block rules, change-aware sampling, a bounded one-frame Gemini Live queue and a maximum video-send rate of 1 FPS.
- Eye Mode stop, source disable or privacy denial stops capture and clears pending frame/context state. Raw screen images are not persisted and are not automatically attached to ordinary chat; ordinary chat receives the bounded text context. Manual screenshots and user-selected image attachments remain separate supported actions.
- Documented the sampled-screen model and its limits: this is not continuous 30/60 FPS video. Gemini Live availability depends on the selected model/provider and a running Live session.
- Updated architecture, project context, handoff and user documentation. Regression test sources exist for capture, privacy, perception, context freshness and wiring; those tests and Windows/Gemini Live runtime acceptance have not been executed in this source-only release preparation.
## 2026-11-23 — Gemini Live visual companion (Task 3)
- Extend the existing Gemini Live audio session with full-monitor JPEG snapshots from the selected display (or the foreground window's display in automatic mode).
- Add foreground HWND/PID and privacy rechecks, meaningful-change sampling, a one-frame in-memory queue and a maximum video-send rate of one frame per second.
- Keep screen capture manually opt-in through Live Desktop Vision/Game Mode; stopping Live or disabling/rejecting the visual source clears queued frames. No screen images are persisted or attached to ordinary chat.
- Add regression tests for JPEG/rate validation, monitor-bound capture and controller wiring. Python/Windows/Gemini API runtime validation remains pending; no GitHub Actions are run.

## 2026-11-23 — Live Desktop Vision: Perception Engine
- Added a bounded, in-memory DesktopContext for allowed foreground-window metadata, visible text and recent perception events.
- Added replaceable local OCR with language/confidence results; OCR runs only when the foreground crop changes and only from already-installed dependencies/language data.
- Added privacy purging for blocked/unidentified windows, a 2,000-character context cap and separate OCR opt-in for Game Mode (off by default).
- Ordinary chat receives the compact DesktopContext summary instead of an automatically attached raw live frame. Manual screenshot and user-selected image attachments remain available.
- Automated test sources were added; local execution and Windows/target-hardware acceptance are still pending.

## 2026-11-23 — Startup measurement report utility
- Added a stdlib-only CLI to summarize the latest five complete Windows startup records, including medians/ranges for window display and first event-loop timings plus Working Set, Private Bytes and Peak Working Set.
- Incomplete or malformed log records are reported and excluded; the utility refuses to claim a five-run result without five complete samples.
- Actual target-Windows measurements are still pending a real Kira launch on the target PC.

## 2026-11-23 — Lazy voice settings toggle guard (PR #253)
- Keep the main voice-reply control synchronized even before the lazy Voice settings page is built.
- Update the settings checkbox only when it exists and restore each control's prior signal-blocking state.
- Add regression coverage for an unopened page, an initialized page, and a page without the optional checkbox. Qt/Windows execution remains required for runtime acceptance.

## 2026-11-23 — Idle UI and worker-import optimization (PR #252)
- Set shared avatar animation to 60 FPS while any view is visible and 5 FPS when all views are hidden/minimized; share rig transforms across views and invalidate them after pose/art updates.
- Cache mood-indicator rendering when the character/emotion/energy signature is unchanged.
- Defer attachment, web-search, provider-probe and UI worker imports until the owning action executes.
- Added focused regression tests and an idle-performance guide. Actual Windows CPU improvement and Qt/runtime test execution remain unverified; callback-rate reduction is not reported as process-CPU reduction.

## 2026-11-23 — Architecture stabilization (PR #246)
- Made Chat package exports and optional feature imports lazy; feature controllers now materialize through factories on first use.
- Separated Chat history/conversation lifecycle delegation into `ChatHistoryFacade` while keeping request dispatch and streaming in `ChatApplicationService`.
- Extracted additive SQLite DDL/version migration/backfill into `SqliteSchemaManager`; repository transaction, snapshot, recovery and write ownership remains unchanged.
- Added startup phase timing and process-memory sampling to `DATA_DIR/logs/startup-performance.jsonl`. Runtime tests and target-Windows measurements remain required; no speedup or memory reduction is asserted.

## 2026-11-23 — Startup phase 2 (four-stage follow-up)
- Character tabs retain lightweight entries and defer ChatSession, router, Qt view, and history restoration until selection.
- Optional Web Search, Skills, conversation search/transfer/organization services use lazy service proxies; empty Skills enablement skips directory discovery.
- Ordinary Auto-mode chat no longer constructs ToolAgent; actionable and unknown-but-concrete PC requests retain compact triage and controlled local-schema escalation.

## 2026-11-23 (topic-scoped tool schemas — Task 2)
- Separated the full runtime/security category set from `ToolPlan.schema_categories`, the model-visible tool scope. In Auto mode, native function schemas and text catalogs now include only categories detected for the current request; cross-category tools remain available when they match at least one selected topic.
- Kept the explicit `tools_mode=always` behavior: it still exposes the full catalog. Unknown wording keeps the compact capability-index triage and only expands to the local catalog after the model requests PC tools. MCP/Agent schemas remain opt-in.
- Added an explicit selected-category projection to ToolRegistry. An empty selected scope returns no schemas/catalog rather than accidentally meaning “all tools”. Added runtime enforcement so a model cannot execute a registered tool that was not exposed in the current session's schema scope.
- Preserved per-session schema scope across native/text tool execution and planned-task resume. Competitive Safe continues to intersect both runtime categories and model-visible schemas with its web-only allowance.
- Regression coverage added to `tests/test_task_triage.py` for Auto-mode pruning, mixed categories, Native Function Calling schemas, Always mode, unknown-chat triage, empty scopes, and pre-execution denial of hidden tools. Tests and Windows runtime have not been executed in this GitHub-only session; no measured token or latency reduction is claimed.

## 2026-11-22 (Fast Path stage 4 — real registry boundary tests)

## 2026-11-23 (startup deferred loading — Task 1)
- Moved the streaming `ThinkFilter` into a provider-neutral module so importing the tool protocol no longer imports the Hybrid AI/provider stack.
- Added a thread-safe lazy ToolAgent facade. Bootstrap now defers importing and constructing ToolAgent and its registry until the first chat/tool-agent use; settings updates and Game Mode restrictions are retained without forcing construction, and passive shutdown/session cleanup does not create an unused agent.
- Settings tabs now start as lightweight placeholders and build their pages on first visit. The existing page builders, controller ownership, translations, responsive finalizers and explicit Save workflow are preserved.
- Deferred optional Piper warm-up and Windows MusicWatcher startup until after the initial desktop paint. Provider model-catalog refresh now starts only on first entry to the AI/Provider page.
- ToolAgent defers Windows app-catalog warm-up until an app capability is executed and installs optional MCP integration only for explicit MCP/agent requests.
- Added focused regression coverage in `tests/test_startup_deferred_loading.py`. Tests, Python imports, Windows GUI startup, and memory/timing measurements have **not** been executed in this GitHub-only session; no runtime pass or performance percentage is claimed.

- Strengthened integration coverage using the production `ToolRegistry` and `AccessManager`: successful dispatch is recorded once in Journal; post-plan tools-off and runtime Competitive Safe denials are also journaled.
- Verified Competitive Safe transition cancels a pending Fast Path before registry dispatch.
- Verified replaying an identical Fast Path plan returns the cached result without a second handler call or Journal record.
- Verified the cache is cleared at the next turn so a fresh request can execute again; cancellation before dispatch leaves Journal empty.
- The model router remains a deliberate fail-fast stub, proving these local deterministic calls do not invoke the model.
- Validation: source and tests fetched back from GitHub and statically inspected. Python unittest, Windows runtime, and GitHub Actions were not executed.

## 2026-11-22 (Planned execution safety)
- Tool argument validation rejects undeclared parameter names instead of silently ignoring typos or extra model-supplied fields.
- Every planned tool call must carry an explicit positive integer step ID and object arguments; missing, malformed, unknown, or ambiguous IDs are rejected before dispatch.
- Planned calls reject tool/step mismatches and replay attempts for done, skipped, running, confirmation-pending, or review-pending steps.
- Planner validation rejects duplicate, boolean, zero, negative, and malformed step IDs rather than silently renumbering ambiguous plans; falsey non-list dependency containers are rejected instead of becoming empty lists.
- Persisted task loading rejects malformed/duplicate step records; malformed dependencies are retained as invalid sentinels and block execution.
- Dependency checks fail closed for missing, malformed, non-positive, ambiguous, self, and forward references, even if a later step is marked complete.
- Added regression cases for execution guards, handler non-invocation on invalid arguments, malformed step IDs, duplicate/corrupt persisted plans, planner dependency containers, and dependency-order enforcement.
- Validation: source and tests fetched back from GitHub and statically inspected. Python unittest and Windows runtime remain unavailable; GitHub Actions were not run.

## 2026-11-22 (Fast Path / web-lock boundary)
- Fixed an unnecessary serialization conflict: deterministic local Fast Path calls return before any model or web-tool round, so they no longer acquire the process-wide WebIntel research lock merely because auto-mode plans expose the web category in their capability set.
- Added a regression test that probes the web lock while executing a deterministic volume command through ToolAgent.
- Hardened `planner.parse_plan`: malformed, unknown, and forward step dependencies are now rejected instead of silently removed, preventing an invalid plan from running a dependent action early.
- Added regressions for forward, unknown, non-numeric, and valid backward dependencies.
- Validation: source and test changes fetched back from GitHub and branch diff checked. Python unittest execution, Windows runtime, and GitHub Actions were not run.

## 2026-11-22 (20 adversarial multi-step cases)
- Added 20 harder task-understanding cases to `tests/test_task_understanding_benchmark.py`. They combine conditional branches, sequencing, explicit non-action constraints, read-before-write, status verification, and mixed local/web/MCP/agent capabilities.
- The hard-case test checks every required tool family and verifies that each case exits the cheap index-only triage route. An independent harness reconstructed from the committed detector patterns found all 20/20 required-category sets; this is not execution of the Python unittest module or live planning.

## 2026-11-22 (200-case task-understanding benchmark)
- Added `tests/test_task_understanding_benchmark.py`: 200 actionable prompts (20 each across time, system, apps, Bluetooth, audio, files, desktop, web, MCP and agents) plus 20 ordinary-chat controls. Each actionable prompt pins a required tool family; the chat controls must stay on the cheap `index_only` triage route with no category match.
- The benchmark tests category recall and routing boundaries on the actual `protocol.detect_categories` and `ToolAgent.plan` implementations. It does not measure live LLM semantic decisions, plan quality, Windows execution, or end-to-end task success.
- Dataset integrity check: 200/200 actionable prompts are unique; 20/20 chat controls are unique. A separate JavaScript regex harness reconstructed from the committed Python patterns found 200/200 required category matches and 0/20 chat false positives. It exposed and led to fixes for Persian local-time, paired-device/Pair, Persian menu-genitive, counted-source, and delegated-job wording. This harness is not the Python unittest suite; repository tests were not run. No GitHub Actions were triggered.

## 2026-11-22 (contextual Persian slang and pragmatic intent)
- Added model guidance to both the cheap capability-index prompt and the full PC-tool prompt: interpret slang, profanity, dialect and idioms from sentence/conversation context; treat user corrections as conversation-local meaning; do not mistake profanity alone for a PC action.
- Added four contrastive Persian colloquial examples as chat-only routing controls, including the user's examples. They must remain on the cheap triage path rather than dispatching PC tools.
- Added prompt-regression assertions for both model contexts. This protects routing boundaries; it does not claim to measure whether every configured LLM correctly understands the intended slang.
- Validation in this environment: source-level review only; the repository unittest module and live model behavior were not executed. GitHub Actions were not run.

## 2026-11-22 (explicit user-led slang learning)
- Kira now extracts only explicit Persian definitions in the form «expression یعنی meaning» from user messages and stores them as evidence-backed `language_rule` memories.
- The stored rule is retrieved by topic into later prompts; vague slang without an explicit definition is not guessed or persisted.
- Added regression coverage for persistence, evidence provenance, retrieval, and the no-guess boundary.
- Validation: the exact definition matcher was exercised independently against the supplied correction and a no-definition control. Full repository tests and live-model learning behavior were not run; GitHub Actions were not run.

# Changelog

## 2026-11-22 (English task-intent coverage)
- Expanded the request-intent gates with English patterns for common Windows, file, desktop, app and web workflows: drive/free-space checks, backups/archives/duplicates, Notepad and Settings interaction, official sources, supplied article links, retailer comparisons, latest-version/download lookups and wallpaper search/application.
- Added a 20-case English regression matrix to `tests/test_task_triage.py`. It checks expected category coverage and whether each request skips the cheap triage round when a task signal exists. The email-draft-only request deliberately remains in triage because drafting text alone does not require PC access.
- Added a negative regression so a generic source-code explanation is not mistaken for web research.
- Independent regex harness: 20/20 scenarios contained their expected categories; 19/20 produced a known task signal and the email-only case correctly remained triage. This is a focused pattern check, not a repository unittest run or a live Kira/Windows test.
- Not run: repository unittest suite, real model/provider, Windows actions, GitHub Actions.


## 2026-11-22 08:32 Iran (planner review rounds no longer carry the character prompt)
- Measured with a scripted model (`tests/test_task_cost.py`): a one-tool task costs 5 model calls (plan, run step, step review, goal review, final answer). The step review and the final goal review are internal JSON phases, yet each re-sent the whole character/memory system prompt. They now use a short fixed verifier prompt (`planner.REVIEW_SYSTEM`) plus the same review instructions and task state. In the test the two review prompts shrink from about 7.3k to 2.6k characters (the stand-in persona is 4.6k; the real one is larger). Plan, execution and final-answer calls keep the personality.
- No change to what is verified: both reviews still run, exact-evidence rules, the `verifies_result` handling and the "tool ok is not goal ok" design are untouched (an existing test already pins that). Call count is unchanged; only prefill per review call drops.
- Not done on purpose: merging review into the next action call, skipping the goal review for one-step plans, or trusting `verifies_result` tools without review. Each would cut calls but weakens the evidence design chosen in `20aa301`; decide that with real-model latency numbers.
- Tests: `tests/test_task_cost.py` (2). Local run: cost + triage + fast-path + task-store → 67 OK; the 11 surrounding tool-agent modules keep the same 1 failure + 7 errors as before. Not run: Windows, real models, GitHub Actions.

## 2026-11-22 08:23 Iran (cheap model-owned triage: chat stays fast, unknown tasks still reach the planner)
- Measured: since `42d34b6` every `auto` turn carried the full local tool catalog (~9.9k chars, ~3.5k tokens with rules) and, via `decide()`, went through the planner; plain "سلام" paid that too, and (because `web` was always in its categories) also took the process-wide web-research lock, serializing characters.
- New two-step flow in `auto` when the message has no known task signal (`ToolPlan.index_only`): the model gets a short capability index (`protocol.build_index_block`, tool names only, ~1k chars). Chat is answered in that one call. If the PC/internet is needed — any wording — the model writes the internal `use_tools` block (never shown, nothing executed); `ToolAgent.run` then re-runs the turn with the full local catalog and, when planning is on, the planner (`plan.complex`). External MCP/agent tools stay opt-in. Messages with a known signal skip triage; exact Fast Path commands are untouched.
- Triage rounds use the text protocol (no native function schemas) and do not take the web-research lock. Competitive Safe is unchanged (no tool plan without explicit web intent). Access control, confirmations and the ToolRegistry execution path are unchanged; no UI change.
- Tests: new `tests/test_task_triage.py` (11 cases: plan flags, small-prompt ratio, one-call chat turn, lock not taken, escalation without showing the block, planner hand-off, direct tool block in the triage round never executes); one old assertion in `tests/test_fast_commands.py` updated to the new contract. Local run: `tests.test_task_triage tests.test_fast_commands tests.test_task_store` → 65 OK. The other 11 modules touching the tool agent give the same 1 failure + 7 errors as the branch tip before this change (pre-existing, UI facade / role routes). Not run: Windows, real models, full suite, GitHub Actions.

## 2026-11-22 08:03 Iran (Competitive Safe regression after model-owned intent classification)
- Regression from `42d34b6`: in `tools_mode=auto` every turn now carries all local categories, so under Competitive Safe the `{"web"}` intersection was never empty and every message (even a blocked local query like "مشخصات سیستم چیه") got a web-tool plan. `ToolAgent.plan` now keeps `web` in Competitive Safe only when the message explicitly asks for it (or a paused web research is resumed) in `auto` mode; `always` mode is unchanged.
- Tests: fixed `test_competitive_safe_still_blocks_local_fast_path` (it failed on `42d34b6`, passed on `20aa301`); added `test_competitive_safe_ordinary_chat_gets_no_tool_plan` and `test_competitive_safe_keeps_explicit_web_request`.
- Local run: `python -m unittest tests.test_fast_commands tests.test_task_store` → 53 tests OK (Linux sandbox). Windows runtime and the full suite were not run; no GitHub Action was triggered.

## 2026-11-22 (Fast Path stages 4–5)
- Added integration regressions using the real ToolRegistry boundary, not only a mocked registry: successful dispatch/journaling, execution-time enforcement when tools_mode changes to off, execution-time Competitive Safe enforcement, and same-turn duplicate suppression.
- Documented the five-stage Fast Path contract, focused unittest command, Windows acceptance checklist and the distinction between source coverage and runtime acceptance.
- These tests have been added but not executed here. Windows runtime acceptance remains open; GitHub Actions is not part of this verification.

## 2026-11-22 (Fast Path stage 3)
- Hardened Fast Path dispatch integration with ToolAgent: a complex planner decision always wins; direct dispatch requires a registered, internal, low-risk tool whose category matches both the parsed command and the registry metadata.
- Added regressions for complex-plan precedence, sensitive/external tool rejection, category mismatch, disabled tools mode and missing registry entries. Existing ToolRegistry execution remains the only execution path; no UI or new command surface was added.
- Repository tests and Windows runtime checks remain unexecuted in this environment; these changes are source-level until run on a supported checkout.

## 2026-11-22 (Fast Path stage 2)
- The deterministic Fast Path now recognizes high-confidence read-only PC queries: system specifications, RAM/CPU/GPU/battery usage, disk space, network status/local IP, running apps and the active window. The existing time, Bluetooth, audio and app-launch commands remain supported.
- All calls still execute through ToolRegistry and keep the existing tool-level, AccessManager, tools-mode and Competitive Safe checks. Compound or ambiguous utterances continue through the normal model route.
- Added parser coverage and ToolAgent no-model integration regressions. An isolated parser harness passed 47 positive (25 new and 22 existing) and 6 negative examples; the repository unittest module and Windows runtime have not been executed in this environment.

## 2026-11-22 03:37 Iran (Voice settings simplified)
- Voice tab: a new top card "مکالمه" with one switch, "نوع مکالمه": ریل‌تایم (Gemini Live) or محلی (آفلاین). Realtime shows the Google AI key and the Kira voice; local shows the input (STT = Shenava, automatic, one option) and output (TTS = Piper فارسی / KittenTTS). Mic and output-device cards stay visible; STT, TTS and Gemini detail boxes moved into a collapsed "تنظیمات پیشرفته" area. All old widgets still exist (controllers unchanged); the redundant "Shenava · Sherpa-ONNX" label row was removed.
- New setting `gemini_voice` (Zephyr default; Kore, Leda, Aoede = female, Puck, Charon, Fenrir, Orus = male), read by `gemini_live.py` instead of the hard-coded "Zephyr". Local voices (Piper Mana, Kitten) have no voice choice.
- In realtime mode what the user says and Kira's reply are written to the chat after each turn (already the behaviour via the Gemini input transcription).
- Offscreen only; not seen on Windows.

## 2026-11-22 03:26 Iran (TTS engine switch: Piper / KittenTTS)
- New settings `tts_engine` (piper | kitten, default piper) and `kitten_model` (pico | nano | mini), chosen in Voice settings ("موتور صدا", "مدل KittenTTS"); saved automatically with the other voice sliders.
- `voice.py`: with the Kitten engine each English sentence is made by `kitten_tts.synthesize` (new, shares the test code) and goes through the same wav/envelope/cache path and the same `_PcmPlayer`. Sentences containing Persian/Arabic letters ALWAYS use Piper (Kitten is English-only), so mixed replies still work. If the Kitten runtime is not installed, the error tells the user to press "نصب و تست KittenTTS" first. Kitten ignores the speech-rate slider and the emotion post-effects for now.
- Fixed a regression from my earlier registry fix: giving the composer owner the narrow `voice_settings` context made start-up fail on "undeclared window view 'kode_activity'". The composer's mirrored view names (send_strip, kode_activity, input, mic_btn, web_btn ... 19 names) are now declared in the `voice_settings` view allowlist instead; registry test stays green and the window builds again.
- Offscreen only; no real Kitten synthesis or audio was run here (needs the optional install and a sound device).

## 2026-11-22 03:20 Iran (one audio player: QAudioSink)
- `kira/voice.py`: removed every old player path (QMediaPlayer + QAudioOutput, QSoundEffect, the winsound `_NativeWavPlayer`, the `voice_native_wav` setting). All speech now goes through one small `_PcmPlayer`: it reads the 16-bit PCM wav into memory and plays it with `QAudioSink` on the selected / default output device (volume from `voice_volume`). Start-up is much cheaper than creating a media player per sentence; device-change handling and the 8 s "never started" guard are unchanged.
- Behaviour change: `play_file` (user sound files, click sounds) accepts only PCM .wav now; mp3 / ogg report an error instead of playing.
- Tests: old QMediaPlayer-slot tests were rewritten for the new player; the remaining failures in test_voice_tts / test_voice_stop (MainWindow callbacks etc.) are the same as before this change.
- NOT tested with real audio (the server has no sound device). Please listen on Windows: first sentence delay, gaps between sentences, volume, output device switch, Stop button.

## 2026-11-22 03:11 Iran (registry test fixed)
- `main_window_voice_settings.py`: the chat composer owner now gets the feature context (`self.context`) as `view_context` instead of the window's root `presentation_context`; it only reads `.views`. `test_feature_controller_registry` is green again (18 passed).

## 2026-11-22 03:03 Iran (UNSLOP leftovers finished)
- Connections tab: the API table, the model tables and the MCP result list now size themselves to their rows (`ui/components/fit_height.py`) instead of leaving big empty boxes.
- Character tab: five rarely used switches (perch, hang, auto-dance, minimise/close to tray) moved into a collapsed "گزینه‌های پیشرفته" group; the four everyday ones stay visible.
- Notes: the two note boxes are now labelled by scope ("یادداشت‌های عمومی برای همه کاراکترها" vs "یادداشت‌های همین کاراکتر"); stored settings unchanged.
- Offscreen only; not yet seen on Windows.

## 2026-11-21 23:49 Iran (UI icons are now SVG files)
- The 23 code-drawn UI icons (chat, paperclip, globe, search, gamepad, brain, palette, settings, help, route, terminal, menu, check, user, bolt, send, mic, moon, speaker, muted speaker, monitor, chevron) are now Lucide SVG files in `assets/icons/<name>.svg` (ISC licence kept in `assets/icons/LICENSE-lucide.txt`). `kira/ui_icons.py` renders them with `QSvgRenderer` and the same neon bloom (3 glow passes + core + white edge); `make_icon` / `set_glow_intensity` API unchanged.
- Still drawn in code: `stop` (filled square) and the mood faces. A missing SVG falls back to the code path. To change an icon, replace the file.
- Checked offscreen (icon strip render); not yet seen on Windows.

## 2026-11-21 00:20 Iran (UNSLOP audit of the Character / Connections screens)
- Audited the rendered screens (offscreen screenshots) against the six UNSLOP points in `kira/ui_design_guidance.py`. Fixed: the character tabs and the "＋" button now sit together (Connectedness; before, "＋" was at the opposite edge); the optional notes box is capped at ~120 px instead of filling half the page (Parkinson).
- Not changed, needs a decision: two overlapping notes boxes (global assistant notes under "هویت و شخصیت" vs per-character "پرسونالیتی و یادداشت‌ها"); nine flat toggles in "شخصیت روی دسکتاپ" that could move into a collapsed "advanced" group; large empty tables in the Connections tab.

## 2026-11-21 23:55 Iran (VRM removed)
- Removed the 3D VRM avatar: `kira/vrm_avatar.py`, `kira/vrm_vendor.py`, `kira/dance_library.py`, `assets/vrm/` (viewer, vendor libs, model, animations), their tests, the "open dance folder / Mixamo" buttons in the Character tab and the VRM download step in `install_deps.py`. The floating companion now uses the 2D `AvatarView` directly (no QtWebEngine). A live 2D avatar will replace the wrapper later.
- Kept on purpose: `kira/body.py` and the `[body:...]` command plumbing (inert without a 3D body, may be reused for the live 2D avatar), `pet.py` / `music_dance.py` (they already skip calls the avatar does not have), and the "hang on drag" / "auto dance" switches.
- Not run on Windows. Offscreen start-up and idle load unchanged (~2.7 s, ~21 %).

## 2026-11-21 17:50 Iran (dead code removal)
- Deleted 21 modules that nothing imported or referenced (the old `fluid_*`/`direct_*`/`*_hook`/`*_sync` wiring files in `kira/ui` and `kira/ui/pages`), plus a few unused imports/variables in two files. The full test suite gives exactly the same results as before (1804 run, same failures; Qt Multimedia tests cannot run in the sandbox).
- Not done on purpose: bulk removal of unused imports across the code base. Many modules re-export names and tests patch module attributes; a first attempt broke imports (`STOCK_PERSONAS`), so it was reverted. Unused imports cost almost nothing at runtime.

## 2026-11-21 17:35 Iran (cleanup)
- Removed the now-unused `MENU_ROUTES`, the unreferenced `assets/characters/kira.svg`, and unused imports/variables in the character and assistant pages. No behaviour change.

## 2026-11-21 17:20 Iran (tray menu root cause)
- Real cause of the truncated tray menu (from the user's log): `RuntimeController.MENU_ROUTES` did not exist, so `refresh_tray_menu` raised `AttributeError` after the first items. Added `MENU_ROUTES = 8`; the earlier per-section guards stay as a safety net.

## 2026-11-21 17:05 Iran (Kira portrait, app icon, tray menu)
- Kira's profile picture is now her 2D portrait (`assets/characters/kira_portrait.png`, cropped from `kira_character.png`, replaces `kira.svg` at the user's request; `personas.py` and `test_characters.py` updated).
- App icon from her face: `assets/kira_icon.png` / `.ico`; set as the application/window icon in `ui/bootstrap.py` and as the tray icon.
- Tray menu: every section is now guarded, and the web/mic buttons are looked up safely (a failing section used to cut the menu short and drop "خروج"). Exit is always the last item. Not run on Windows.

## 2026-11-21 16:45 Iran (Character tab: one page, one tab per character)
- The two sub-tabs of the Character tab (list + personality) are merged into one scrolling page: character card, identity/persona, voice, resources, desktop options, baseline traits.
- A tab bar on top has one tab per character (Kira, Ren, Mika, custom) and a "＋" button (new character) beside it. `character_combo` is kept hidden as the source of truth; `CharactersPage.sync_character_tabs()` mirrors it (called from `refresh_character_choices`).
- Removed the "active character" label/combo row and three hint texts (voice note, `char_note`, `personality_hint`); removed `tab_characters` / `tab_personality` strings.
- Not run on Windows (full window needs Qt Multimedia). Tab <-> combo sync was checked offscreen with the real page class. Pre-existing failures in `test_character_profiles` (2) are unchanged.

## 2026-11-21 16:26 Iran (Assistant tab merged away)
- The extra "دستیار" (Assistant) tab is gone. Its two groups moved: **هویت و شخصیت** (assistant name, persona, active modes, temperature) is now the first group of the Character tab -> "شخصیت و رفتار" sub-tab; **مدل محلی (Ollama)** (model, URL, num_ctx, num_predict, keep-alive, check/load/unload, speed test) is now in "اتصال‌ها و مدل‌ها", right under the models list.
- Code: `AssistantPage` still builds the widgets and signals (same `views.name/persona/model/...` aliases, same controller wiring) but exposes `identity_box` / `model_box` and is never shown; `CharactersPage.attach_identity_box()` and `build_ai_tab()` host them. `tab_keys` lost `tab_assistant` (tabs: chat, voice, character, appearance, general, connections; shortcuts Ctrl+1..6) and the nav icon map is now built from `tab_keys`, so icons cannot shift. Unused `tab_assistant` strings removed.
- `tests/test_gui_offscreen.py` updated (ancestors of persona/model, menu texts). Not run here: the full window needs Qt Multimedia (missing in the sandbox); the move itself was checked with the real page classes offscreen. Needs a look on Windows: both groups' layout in their new tabs, and Save still storing name/persona/Ollama values.

## 2026-11-21 (silent voice on Windows)
- `kira/voice.py`: on Windows, PCM `.wav` replies are now played with `winsound` (`_NativeWavPlayer`, volume applied to a temp copy, lip-sync/finish via duration timer) because Qt's QMediaPlayer reported success but stayed silent on the user's PC while Media Player played the same wav. Falls back to Qt for mp3/ogg, when a specific output device is chosen in settings, on any error, or if `voice_native_wav` is false. A chosen output device is ignored by the native path (it uses the Windows default).
- Not verified on Windows hardware (sandbox is Linux; unit test uses a fake winsound). 15 `test_voice_tts` failures are pre-existing.

## 2026-11-21 (dance library)
- New: `kira/dance_library.py` + folder `assets/vrm/animations/` (README inside). `.vrma` and Mixamo `.fbx` files are auto-detected; on music start the viewer plays a random clip (75%) or a built-in style, cross-faded, speed follows BPM. Rotations only, so she stays in place.
- `viewer.html`: `kiraDances`, VRMA/Mixamo retargeting, AnimationMixer evaluated after the procedural body. `vrm_vendor.OPTIONAL` fetches FBXLoader files best-effort (not required by `ready()`).
- Character tab: buttons "باز کردن پوشه‌ی رقص‌ها" and "دریافت رقص از Mixamo". Untested visually (needs Windows + real files).

## 2026-11-21 (desktop-pet behaviour, ideas from Mate Engine)

Mate Engine (shinyflvre) is a Unity/C# project under AGPL-3.0 + its own licence, so no code or assets were copied; only the behaviours were re-implemented for Kira's PySide6 + three.js VRM stack.

- **Hang from the cursor** (`kira/pet.py`, `viewer.html` `kiraHang`): while dragged she is held by the head, arms loose, knees bent, body swinging like a damped pendulum with the drag speed.
- **Fall and sit on windows / taskbar** (`kira/perch.py`, `kira/pet.py`): on release she falls with gravity and throw momentum, lands on the highest visible window title bar (or the taskbar / screen floor) under her feet, sits with her legs hanging, follows that window when it moves, and falls again when it is minimised, closed or covered.
- **Auto dance to music** (`kira/music_dance.py`, `viewer.html` `kiraMusic`): a Windows loopback listener (PyAudioWPatch, nothing recorded) detects loud + rhythmic audio, estimates BPM and beats; she stands up on her perch and dances in time (one beat = one phase turn), amplitude follows loudness, a harder bounce on each beat, five styles rotating every 14-22 s, and sits again after the song.
- Three switches in the Character tab: `companion_perch`, `companion_hang`, `auto_dance` (all default on). Settings are read live.
- Tests: `test_perch.py`, `test_music_dance.py`, `test_pet_controller.py`.
- Not verified on a real Windows desktop (sandbox): sit/hip height fractions in `perch.py` (`FEET_FRACTION`, `SIT_HIP_FRACTION`), multi-monitor with different DPI, and the look of the new dance poses need a visual pass.

## 2026-11-20 (Gemini Live primary voice + local fallback)

- Added a dedicated Gemini Live audio worker using the official Google Gen AI SDK. Microphone PCM is streamed directly to the Live session and returned PCM audio is played directly to the selected output device; the primary path does not use local STT or Piper.
- Connected the existing Google provider credentials from Connections without storing a second API key. Added Gemini Live model selection and made Gemini Live the default voice engine.
- Added automatic fallback after a Gemini Live connection/session failure: the existing local Qwen3-ASR/Whisper → chat model → Piper listener starts after the Live audio streams are released.
- The home microphone button now starts/stops the configured primary engine (Gemini Live by default); the Voice-page control remains synchronized. Added a selectable local-only primary mode and clear status reporting for connection, active Gemini Live and local fallback.
- Added unit coverage for Google credential selection, device fallback and migration from the legacy local-only setting. Added `docs/GEMINI_LIVE_FA.md` for setup and operation.
- Requires the `google-genai` SDK. Automated tests were not run in this environment; hardware-level duplex audio, interruption behaviour and failover still need Windows smoke testing.


## 2026-11-20 (voice UX and playback diagnostics; Gemini transport superseded below)

- The local-only listening mode was explicitly labelled as STT so it could not be mistaken for a Gemini Live conversation. The later Gemini Live implementation below supersedes that intermediate UI state.
- Added a persistent status badge to the main chat header; it is now updated with the actual Gemini Live or local fallback state.
- Improved Windows Qt playback diagnostics: QMediaPlayer backend errors now include the backend error code, media status and actual error string; invalid media is reported immediately instead of waiting for the playback timeout.
- Windows local Piper playback still requires a real-device smoke test; the diagnostic changes do not claim that silent playback is fixed without that evidence.


## 2026-11-20 (voice playback, local live conversation, Initiative)

- Fixed the Session presentation capability matrix: the Session controller can now access the already-declared `_save_warned` state used by proactive Initiative persistence, preventing the optional check-in from failing with `AttributeError`.
- Added an explicit **Start/Stop live conversation** control to the Voice page. It starts the existing local microphone -> Qwen3-ASR/Whisper -> chat -> Piper speech loop, enables spoken replies, disables wake-word sleep while live mode is active, and synchronizes its state with the chat microphone control and listener failures.
- Removed the misleading selectable Gemini Realtime runtime option. Its provider/model fields are visibly disabled until the actual Google Live transport is implemented; the working local live mode remains available now.
- Unified WAV and compressed-file playback through Qt `QMediaPlayer` / `QAudioOutput`. Piper WAV output no longer uses the separate `QSoundEffect` backend, and output volume is clamped to the supported 0..1 range. Playback start failures continue to surface through the existing timeout/error reporting.
- Re-apply Qwen3-ASR generation-config cleanup immediately before every transcription to handle Transformers wrappers that mutate generation settings between utterances.
- Verification: source changes committed on a dedicated branch. Windows audio-device playback, microphone capture and full application smoke tests still require execution on the target Windows machine; no claim of hardware playback verification is made.

## 2026-11-20 (shortcuts, Appearance, proactive messages)

- Shortcuts (`ui/shortcuts.py`): Ctrl+L focus the message box, Esc stop the answer, Ctrl+1..7 switch tab, Ctrl+, open Connections & Models. Delete on the focused list: models table = move to «منسوخ» (reversible), API table = delete API (asks), Route list = delete Route (asks), chat view = clear this character's history (asks).
- Fixed Appearance: brightness and background colour only changed the (mostly transparent) window background, never the chat/avatar cards or group boxes. `theme.appearance_tint` now feeds both `character_style` and `build_style`.
- Proactive messages: they could practically never fire (window had to be the active one, on the chat tab, input unfocused, and a due memory had to exist). Gates relaxed (window need not be active; taskbar flashes), and when nothing is worth recalling a short friendly nudge (`build_casual_message`) is sent under the same idle/cooldown/2-per-day/quiet-hour limits. Opt-in per character is unchanged; `initiative_casual` (default on) turns the nudge off.

## 2026-11-20 (Jakob's law pass + chat action fixes)

- Fixed: copy / edit / speak chips were missing on every freshly streamed reply (only history-restored messages had them) - the final streamed render now carries the footer, for every character.
- Fixed: chips were only clickable on the tiny glyph; the whole chip is now the link. Chips are smaller.
- Buttons are smaller app-wide (1 px border, 3x11 px padding, weight 600).
- Settings check boxes are now on/off switches (`components/switch_checkbox.py`, a QCheckBox subclass: same API). Lists of choices (model picker, skills) stay check boxes.
- Persian labels for Ollama Edit/Cancel and the Skills tab; the Characters sub-tab no longer shares its name with the top tab ("فهرست شخصیت‌ها").

## 2026-11-20 (AI tab redesign: "API" box + tabbed "مدل‌ها" box)

- New "API" box (`components/api_panel.py`): key entry, then the registered APIs with per-row refresh and delete (double-click edits the key). Replaces the old add panel, "Registered APIs" and "API Details" boxes.
- New "مدل‌ها" box (`components/models_panel.py`) with tabs فعال / رایگان / غیررایگان-نامشخص / منسوخ-غیرفعال (counts in titles), search, full model names (never elided), toggle switch, price pill (price unknown is never shown as free), status dot with last-test tooltip, a per-model "تست" button (one tiny real request via `HybridRouter.test_route`, on a throw-away settings copy) and "منسوخ"/"بازگردانی" buttons.
- `kira/model_catalog.py` (Qt-free): tab rules, archive/restore (`settings["model_archive"]`), saved test results (`settings["model_tests"]`). Archiving switches the Route off, never deletes it; restored models come back OFF.
- Removed: "test all models", select-all/select-free check boxes, the free-only filter combo (the free tab replaces it), `cloud_model_*` view fields. The old Route editor stays in the collapsed advanced section.
- Tests: `test_model_catalog.py`, `test_api_models_panels.py`; GUI tests updated (`api_panel`, `models_panel`).

## 2026-11-20 (Route hygiene: auto model sync, dead/non-free routes, slimmer Route editor)

- Fixed: the model-catalog refresh passed discovery's list of dicts to `reconcile_provider_models`, so valid routes looked stale and were retargeted to another model. New `routes.catalog_entries/catalog_ids/catalog_free` accept every discovery shape.
- Model catalogs refresh automatically 15 s after start when `model_catalog_refreshed_at` is older than 12 h.
- Refresh switches off (never deletes) routes whose model is explicitly no longer free (`route_free_only`, default on), removes routes whose model is gone, and retargets to the provider's recommended model when every route of a provider is dead.
- The router switches a route off after 2 consecutive "model not available" answers (`routes.AUTO_DISABLE_AFTER`) and records the reason in `route_notes`; the last enabled route is never switched off.
- Fixed: the Route "connection test" cut Gemini off at the route's 18 s default while real chat used 60 s. `routes.effective_timeout` is now the single rule for both (Google routes left at the default get the cloud maximum; explicit values are kept).
- 429 errors now explain themselves from the provider's body (`hybrid_ai.quota_kind`): `limit: 0` = no free quota (the route is switched off at once), per-day quota used up, or an ordinary rate limit. The generic "try again in a few minutes" hint is no longer appended when the cause is known.
- 404 errors now show the replacement model the provider names (e.g. `gemini-2.5-flash` -> `gemini-3.8-flash`).
- Route editor: removed up/down/default buttons (drag and drop remains), merged the two Benchmark buttons into one menu, removed the redundant "deselect all" button.
- Tests: `test_route_hygiene.py`, `test_route_editor_widget.py`, `test_model_replacement_hint.py`, `tests/window_factory.py` (GUI tests build a fully composed window like bootstrap).

## 2026-11-15 (desktop attachment, project path and neon icon fixes)

- Added a non-destructive Ollama model-storage setup script that copies existing model blobs to the shared A: data folder and sets the user-level `OLLAMA_MODELS` location.
- Chat attachments now accept files up to 50 MB and ZIP archives. ZIP files are read in place without extraction, with limits on archive size, entry count, per-file size and total uncompressed size; only bounded text content is sent to the model.
- The file picker now lists ZIP archives. Attachment loading can be cancelled from its tile, including while a file is still being read.
- Kira directly reports the currently selected Ai1 Code project folder when asked where it is.
- Toolbar vector icons use the active character's neon accent palette instead of the old grey defaults.
- Added regression coverage for ZIP parsing, large files, cancellation and project-folder questions.

## Version

- Current version: `1.1` (single source: `VERSION` in `kira/config.py`).
- Build metadata: `kira/build_info.py`, stamped automatically by `scripts/build_metadata.py`; the developer is detected from the build environment (Codex / OpenCode / Claude Code / ChatGPT), never typed by hand. Rule: `docs/VERSION_METADATA_FA.md`.

## 2026-11-13 (mandatory version metadata and developer attribution)

- The Settings → General page now has an About section showing Version, Build date (Gregorian `YYYY-MM-DD`), Build time (`HH:MM`, 24-hour) and Developer. The build stamp is generated, not hand-edited.
- New `kira/build_rules.py`, `kira/about.py`, `kira/build_info.py` and `scripts/build_metadata.py`: the developer tool is auto-detected (explicit `KIRA_DEVELOPER` override → build-host markers → recorded stamp → git author) and must be one of the four approved tools.
- Release gate: the workflow runs `python scripts/build_metadata.py --check`, and `scripts/build_release.py` re-stamps then validates version, date, time, developer and the CHANGELOG entry, so an incomplete metadata set stops the release.
- Tests: `tests/test_build_metadata.py` (portable) plus an About assertion in the Windows GUI suite.

## 2026-11-13 (no `</>` button: Kira understands coding requests by herself)

- The `</>` button and the on/off mode are gone. Kira's tab decides from the wording (text or voice) whether the person wants a coding mission, a question about the project, or ordinary talk (`chat_code.classify_intent`, project vocabulary, and a one-word model check for ambiguous messages; any doubt = normal chat). The project folder is asked once, the first time it is needed; "change the project folder" works in words. `/off` was removed; the other slash commands stay as optional shortcuts.
- Better programming: Kira's specialty prompt rewritten (root causes, edge cases, runnable code, honesty); the agent now gets the conversation so far and a project brief, follows explicit engineering rules, sees syntax / JSON errors right after each edit, and cannot finish after edits without a passing check (one nudge).
- Chat rendering: ``` fenced code and `inline code` are now drawn as code in every reply (also while streaming) via `chat_render.rich_body_html`.
- Tests: intent / classifier / vocabulary tests, 6 agent-quality tests, GUI tests for no-button, folder asked once, classifier routes (30 GUI tests total).

## 2026-11-12 (Ai1 Code became an autonomous agent)

- New `kira/auto_agent.py`: Agent loop (INSPECT -> PLAN -> EDIT -> TEST -> FIX -> RETEST -> PACKAGE) + tools (`plan list read search write replace delete run shell finish`) + runner (Popen, timeouts, Stop kills processes, env stripped of secrets, test logs in the chat) + zip builder (`<Project>_YYYY-MM-DD_HH-MM_IRST.zip`, `testzip` check, `AI1CODE_REPORT.md`). The agent edits a copy; the original is the restore point, and external edits to it while the agent runs are reported.
- In code mode no `@file` or command is needed: task wording starts a mission (one start confirmation), other messages start a read-only investigation that finds the relevant files itself. `shell` commands and folder deletes ask for approval every time. `/auto`, `/patch`, `/run` remain as explicit overrides; `/patch @file` is the previous one-file Diff flow.
- Chat: the agent's plan, steps and test output stream into the chat; the final bubble lists changed files, runs, warnings and a "open the zip folder" link (`kira-code://open/<id>`).
- Tests: `tests/test_auto_agent.py` (14, portable, in CI) and 5 new agent cases in `tests/test_chat_code_gui.py` (26 total). Not verified here: real Windows 11 PowerShell, real model quality (tests use a scripted model), long missions with the Route Manager routes.

## 2026-11-12 (Ai1 Code moved into Kira's chat)

- Ai1 Code is no longer a menu item / separate window. A `</>` button in Kira's composer (only on her tab) switches her chat into code mode for a chosen project folder. `kira/code_workspace.py` was removed; new `kira/chat_code.py` (Qt-free logic) and `kira/chat_code_ui.py` (`CodeChat`).
- Ask about code with `@file` mentions (up to 3 files); edit requests come back as a coloured Diff inside the chat with ✅ apply / ❌ reject links (also `/apply`, `/reject`). Apply asks once more, refuses stale files, keeps one `.ai1code.bak` and writes atomically. Commands: `/files`, `/project`, `/run` (PowerShell, per-command confirmation, 120 s timeout), `/off`, `/help`.
- Safety: files too large for the context budget, non-UTF-8 files and files containing secrets are analysis-only (a truncated context would otherwise delete the tail of the file); secret files / runtime folders stay invisible; CRLF and the final line break of the original file are preserved in proposals.
- Chat view: links are now handled by `MainWindow.on_chat_link` (http / https / mailto open in the browser, `kira-code://` runs approve / reject, anything else is ignored). Code answers render ``` blocks and `inline code` and are never spoken.
- Tests: `tests/test_chat_code.py` (portable, added to CI) and `tests/test_chat_code_gui.py` (Qt offscreen, 21 cases). `tests/test_gui_offscreen.py` now asserts the menu has no Ai1 Code entry.
- Not verified here: the real Windows 11 desktop (PowerShell `/run`, dialogs), and `tests.test_gui_offscreen.test_15_...` fails in this sandbox before and after this change (it also fails on the unmodified ZIP).

## 2026-11-12 (3D body: human-like turning, dancing)

- Turning (`turn_back` / `turn_left` / `turn_right` / `face_front`, also back to front on `reset`) is no longer a rigid, linear spin: the yaw is eased and speed-limited (~1.5 s for 180 degrees), the head leads, the chest lags, the feet take alternating steps, the hips dip a little and the arms swing against the legs.
- NEW poses `dance` (lively: arms up and pumping, hips and chest swaying, knees bouncing) and `dance_sway` (slow, gentle). Phrases: «برقص», «آروم برقص», "dance"; stop with «بس کن», «دیگه نرقص», «وایسا», `stand_up` or `reset`; a dance also ends by itself after 40 s. Any arm / torso / leg / head pose replaces a running dance.
- Not seen on the real model (no WebGL in the sandbox): tuned numbers live in the `POSE` table and the turn block of `applyBody` in `assets/vrm/viewer.html`.

## 2026-11-12 (chat controls Kira's 3D body: raise hand, turn back, bend, sit ...)

- NEW `kira/body.py` (pure Python): two ways to move the VRM body from the chat. (1) The user's own message is read at once (`parse_user_command`, Persian + a little English: "دستتو بیار بالا", "پشتتو کن", "خم شو", "بشین", "تعظیم کن", "دست تکون بده", ...). Ordinary chat, first-person statements ("دستمو بردم بالا") and negations ("بالا نبر") do nothing. (2) The model can write `[body:raise_right_hand]` / `[body:turn_back+bow]` after its emotion tag; the tags are removed from text, speech and history (`ReplyMeta.body`).
- The system prompt tells the model it has a body and the pose names while Kira's VRM is on screen, and which movements the app already performed for this message (no repeats, no "I can't").
- `assets/vrm/viewer.html`: `window.kiraBody([...])` + 26 held poses (raise right/left hand, arms up/out/forward, wave, hands on hips, bow, bend forward/back, lean, turn back/left/right, head up/down/left/right/tilt, sit, crouch, leg lifts) blended smoothly on top of idle + gestures; releases: `reset`, `lower_hands`, `stand_up`, `face_front`, `head_front`; existing gestures (nod, shake, hop, spin, tilt, wave) also reachable. A held pose lets go by itself after 150 s (`HOLD_S`); bow and waves after a few seconds.
- Left/right = the character's own sides. Only Kira's VRM body moves (Ren / Mika use the PNG art and get no body prompt). Setting `body_control` (default true) turns it off.
- Tests: `tests/test_body.py` (phrases, tags, parser, page table in step with Python). The pose angles could NOT be viewed here (no WebGL in the sandbox); only the pose engine was run against mock bones. Fine-tune angles in the `POSE` table of `viewer.html`.

## 2026-11-12 (fix: relay `event` error, Game Mode self-detection)

- BUG fixed: `SessionRelay` had a slot called `event`, which overrode `QObject.event(QEvent)`. Every Qt event delivered to the relay (timers, child/deferred-delete events) ran `on_stream_event` with a QEvent -> endless `AttributeError: 'QEvent' object has no attribute 'get'` in the console. Slot renamed to `stream_event` (connection updated). This was an old latent bug, not caused by the VRM avatar.
- Game Mode no longer suggests itself for Kira: foreground windows whose process is Kira's own tree (parent/children via psutil when installed), runs from the project folder, is a console / terminal / python launcher / `QtWebEngineProcess.exe`, or has `Kira` / `Ai1` as a word in its title are never treated as games.

## 2026-11-12 (VRM: animation bug fixes, breathing, bust physics)

- BUG fixed: legs, feet, hands and toes were never reset between frames, so a gesture (leg/foot/hand reactions) added its rotation again on every frame: legs spun upright, the pose fell apart and never returned to idle. Every humanoid bone now starts each frame from the rest pose; gestures only add on top, so the idle pose always comes back.
- Breathing is now visible: chest/upper-chest rotation, shoulder lift, small hip bob and weight shift, plus chest expansion on the in-breath (raw chest bone scaled, head and arms counter-scaled).
- Bust physics: the model's `Bust` spring bones were too stiff for idle motion; they are loosened at load (stiffness 0.75 -> 0.25, drag 0.18) and are excited by breathing, weight shift and a chest bounce while Kira talks.
- Not verified here (no Windows / WebGL in the sandbox).

## 2026-11-12 (VRM: moods, framing, click reactions)

- VRM expressions follow Kira's mood more strongly: emotion weights x1.5 on the VRM presets, bigger head tilt per emotion; works for replies, the mood system (`apply_mood_to_avatar`), the mood preview and click reactions.
- Framing: the camera now fits the whole body (hair top to soles of the feet incl. toes) in both the chat card and the floating companion.
- Click reactions: every area in `reactions.json` has 3 variants (expression, voice lines fa/en, body gesture); one is picked at random and never repeated twice in a row. New `FaceAnimator.gesture` signal drives VRM body motions (flinch, shake, nod, tilt, hop, spin, wave, hand_wave, step, stomp, lean, arm flaps).
- VRM click picking is 3D: the page finds the nearest body part (face, hair, torso, clothes, arms, hands, legs, feet) instead of guessing from the click height.
- Not verified here (no Windows / WebGL in the sandbox).

## 2026-11-12 (VRM avatar)

### Kira is now a 3D VRM avatar (assets/vrm/kira.vrm)
- New `kira/vrm_avatar.py` (`KiraAvatar`, drop-in for `AvatarView`) shows the VRM in the chat card and the floating companion while Kira is the active character; Ren / Mika keep their pictures. Rendering: three.js + @pixiv/three-vrm in Qt WebEngine (`assets/vrm/viewer.html`), served from 127.0.0.1 only.
- Idle pose (not T-pose): arms lowered, relaxed fingers, breathing, sway, blinking, eyes follow the cursor, spring bones (hair/clothes) via three-vrm.
- Lip-sync: the existing voice loudness (`Speaker.level` -> `animator.mouth`) drives the VRM mouth shapes aa/oh/ou/ih/ee.
- Emotions: the existing EmotionDirector members (24 emotions) are mapped to VRM happy/angry/sad/relaxed/surprised + a small head tilt; sleeping closes the eyes and lowers the head.
- The three JS libraries (`kira/vrm_vendor.py`) are downloaded to `assets/vrm/vendor/` by install_deps.py or on first start. Without them, without WebEngine/WebGL, or with `KIRA_VRM=0`, the old PNG avatar stays.
- `face.py` gained `kira_art_active`; `backend_png.py` keeps `last_frame`. Model credit and license limits: `assets/vrm/CREDITS.txt` (credit required, no redistribution).
- Not verified here: no PySide6, WebGL or network in the build sandbox - needs a manual run on Windows.

## 2026-11-11 (pink neon glass theme)

### Global UI theme: transparent glass, pink + cyan neon, prominent buttons
- `kira/theme.py` STYLE rewritten: translucent flat surfaces (no gradients), neon pink/cyan edges, violet replaced by pink.
- Buttons are now prominent: stronger fill and a 2px neon border; send button is solid pink.
- Character chat tabs and per-character themes (`CHARACTER_THEMES`, `character_style`) are untouched.
- Not verified here: visual result on Windows (PySide6 unavailable in the sandbox).

## 2026-11-11 (character chat tabs)

### Per-character chat tabs, transparent standing pictures, character-themed glass/neon chat
- Ren's and Mika's pictures now have their backgrounds removed (`ren_full.png`, `mika_full.png`; originals kept). Mika's source picture is three-quarter, not a full standing figure.
- Chat page: a tab strip with one tab per character; each tab is an independent conversation (own history, router, stream) and several characters can answer at once. Tabs show ⏳ while answering and ● for an unread reply.
- Chat history is stored per character (`messages.character_id`, automatic migration; old rows = Kira). "Clear chat memory" clears only the visible character's chat.
- Switching a tab restyles the chat (glass + neon in the character's colours, tinted assistant bubbles) and changes the avatar.
- Mika's specialty prompt updated: history is no longer shared. New `kira/chat_sessions.py`, `tests/test_character_chats.py`; updated `tests/test_characters.py`, `tests/test_avatar_art.py`.
- Not verified here: the tab UI itself (PySide6 unavailable in the build sandbox) - needs the Windows CI / a manual run.

## 2026-11-11

### Ren and Mika artwork; chat page follows the active character
- Added Ren and Mika portraits (Character tab) and full-body pictures (chat page and floating companion).
- Switching the active character now switches the animated character on the chat page and in the floating companion; Kira keeps her own animated PNG with face overlays, Ren and Mika move with the same soft-body rig at reduced strength. Characters without a picture keep Kira's art.
- The Character-tab portrait is cropped to fit instead of stretched; Kira's SVG portrait is unchanged.
- New `kira/avatar_art.py` (pure geometry) with `tests/test_avatar_art.py`; updated `tests/test_characters.py`; added an offscreen GUI test for switching characters.
- Known limit: no blinking or lip-sync for Ren and Mika yet.

## 2026-11-11

### Game Mode Windows CI gate
- Added a Windows runner for Game Mode identity and monitor regression tests using PySide6 with Qt offscreen.
- Made the release packaging job depend on the Windows Game Mode test job, so a failed Windows regression blocks publishing the ZIP.
- Kept the Linux portable test suite and syntax check unchanged.
- Clarified that CI uses mocked foreground-window data and does not replace a real interactive Windows 11 smoke test.

## 2026-11-11

### Temporary portrait removal for release build
- Removed Ren and Mika portrait assets and cleared their built-in image references until replacement portraits are ready.
- Updated the character card to support an intentionally empty portrait without substituting another character's artwork.
- Kept Kira's original SVG portrait unchanged.

## 2026-11-11

### Game detector self-identification fix
- Exclude Ai1's own process ID before game title hints and large-window heuristics.
- Add a regression test using the `Project Kira 1 stable` window title and a full-screen window rectangle.

## 2026-11-11

### Linux regression and Windows ZIP fixes
- Updated the requirements regression test to recognize the intentionally optional `psutil` dependency.
- Added `.gitattributes` enforcement and release-time normalization so every packaged `.bat` file uses CRLF, including archives built on Linux.
- Updated stream/persistence test fixtures to account for LeakGuard's deliberate short-preamble buffering without weakening its filtering behavior.
- Updated GUI navigation tests for the current menu, including the separator and Ai1 Code entry.
- Expanded CI coverage to include streaming, chat persistence and release regression modules.

### Character specialties and profile portraits
- Defined Kira as the coding/software-development specialist, Mika as the medical-information guide, and Ren as the news and intelligence analyst.
- Added scope-aware specialty prompts while keeping model routes, tools and permissions shared across characters.
- Added medical safety boundaries: no definitive diagnosis or independent prescribing, emergency red flags, reputable evidence and privacy-aware handling of sensitive health details.
- Restored Kira's original SVG portrait as her active profile image. Removed the unfinished Ren and Mika portrait assets; their profile image fields are empty until replacement portraits are supplied.
- Added regression coverage for each built-in character's specialty prompt.

### Ai1 Code workspace (initial foundation)
- Added a separate Ai1 Code workspace with project folder selection, file tree, bounded UTF-8 editor and explicit save with a one-time backup.
- Added a PowerShell terminal that requires confirmation for every command; it runs as the current Windows user and is not a sandbox.
- Added a read-only Code Agent that uses shared configured routes without inheriting Kira/Ren/Mika persona prompts or ToolAgent/MCP permissions.
- Project context is bounded and excludes secret/configuration files, runtime/build/dependency directories and symlinks/path escapes.
- Automatic edits, approved Diff application, debugger, breakpoints, Git controls and test orchestration are deferred to the debugging phase.

### Dual Game Mode profiles and permission boundaries
- Added manual Story Mode for offline/story games and Competitive Safe for online/PvP or unknown games.
- Competitive Safe disables game-window Vision/capture, game/system WASAPI loopback and local desktop/app/file/MCP/agent control tools. It retains ordinary chat, web tools and independent microphone/wake-word interaction.
- Added a central ToolRegistry execution guard so restrictions also apply to direct tool calls, confirmations and Agent tasks.
- Unknown profiles fail closed to Competitive Safe; detection only recommends and never auto-enables a profile.
- Story Mode retains existing user-requested desktop controls for offline play; Competitive Safe blocks desktop controls and gameplay input. Both profiles keep code injection, game memory access, graphics hooks, game-file modification and driver installation disabled.
- Added pure-Python regression tests for profile capabilities and tool-category restrictions.

### Game Mode audio and wake update
- Added Windows WASAPI loopback capture via PyAudioWPatch for default system/game output.
- Game speech is segmented and transcribed locally with faster-whisper; audio is neither saved nor sent to cloud STT.
- Ordinary game dialogue stays silent. A conservative keyword filter with cooldowns allows selected critical, mission and combat alerts.
- Game Mode temporarily enables microphone wake-word listening. Kira stays quiet until called; previous mic/wake states are restored when Game Mode is disabled.
- Loopback capture stops on Game Mode shutdown and application exit.

### Game Mode Vision update
- Capture the active game window once per second only while Game Mode is manually enabled.
- Downscale frames to a maximum 854×480 while preserving aspect ratio.
- Keep only the newest frame in memory; attach it as JPEG (quality 68) when the user sends a message. No continuous upload.
- Stop the capture timer and clear the cached frame immediately when Game Mode is disabled.
- Suppress game-mode suggestions if Game Mode is already enabled.

### Added
- MiniMax Global as a TTS-only Cloud Voice provider.
- Manual Game Mode toggle in the chat toolbar.
- Foreground game detection with one advisory suggestion per process launch.
- Guarded game-window screenshot capture, attached to the next user message only while Game Mode is manually enabled.
- Regression tests for Game Mode's default-off and capture-safety behavior.
- Product naming clarification: Ai1 is the application; Kira, Ren and Mika are characters.

### Preserved
- Existing Google AI Studio, Groq and ElevenLabs providers.
- Existing local Edge TTS and Windows speech fallbacks.
- Existing independent STT configuration and chat Route Manager.
- Game Mode remains off at startup and never auto-enables after a game is detected.


### Ai1 Code phase 2: Diff and explicit patch approval
- Added selected-file replacement proposals through the independent Code Agent.
- Added strict response-marker validation and rejection of malformed or empty proposals.
- Added read-only unified Diff preview and explicit user approval before writing.
- Added stale-file/editor checks, one-time backup and atomic replacement for approved changes.
- Blocked patch proposals for contexts containing redacted credentials to avoid overwriting real secrets with placeholders.
- Added regression tests for patch-response validation. Windows GUI and PowerShell behavior still require manual testing on Windows 11.


## 2026-11-11

### Native Function Calling
- Added native JSON-schema tool calls for OpenAI-compatible Route providers.
- Reused the central ToolRegistry schemas and execution pipeline; native calls do not bypass permissions, confirmations, duplicate-call protection or Game Mode restrictions.
- Preserved standard assistant tool-call and tool-result messages across native rounds, with a safe text-result bridge if a later route lacks native support.
- Kept text-protocol fallback for providers without a native adapter.
- Added provider parsing and native message-normalization regression tests.

### Game Mode detector hardening
- Added an explicit product-window-title exclusion for Project Kira 1 stable / Kira / Ai1 windows in addition to the current-process-ID guard.
- Added regression tests for a mismatched reported PID and a positive large-game-window detection to avoid suppressing real games.

### Portable Game Mode identity regression coverage
- Extracted the current-process and known Ai1/Kira window-title exclusion into a pure-Python helper and added CI coverage for the false-positive case and a real-game negative control.

### Windows Game Mode test fixture correction
- Initialize a Qt application in the Game Mode test fixture so the primary-screen geometry query is available on Windows CI's offscreen platform.
- Include both Game Mode test modules in workflow path filters so future edits trigger the release gate.


### Native Function Calling: Gemini and Ollama
- Confirmed Google AI Studio/Gemini native tools through the existing OpenAI-compatible adapter and added a regression test for the official Google endpoint.
- Added Ollama `/api/chat` native tool requests, response parsing and assistant/tool-result message preservation.
- Added safe capability fallback: Ollama models that explicitly reject tool calling are marked unsupported so the router can continue to another native route or use the text protocol.
- Kept ToolRegistry validation, permission checks, confirmation flow, duplicate-call protection and Game Mode execution guard unchanged.

### Native Function Calling test fixture correction
- Build the assistant tool-call argument string with `json.dumps` in the Ollama multi-round regression fixture to avoid invalid Python escaping.


### Model Discovery and Route Manager validation
- Added Gemini pagination regression coverage for the official model-list API, including filtering non-chat models and verifying the API key remains in the header.
- Strengthened Google provider registration coverage to verify all discovered models remain visible while only the selected default model is activated as a Route.
- Extended Route Manager source-level tests to cover asynchronous refresh, registry merge and model enable/disable wiring.


### User-memory migration and backup hardening
- Include `kira_persona_memory.json` and `kira_evidence.sqlite3` in legacy-data detection and per-file migration.
- Include persona memory in rolling backups; keep evidence memory backed up through SQLite's online-backup API.
- Add tests proving the external Windows data directory/override, non-destructive migration, and backup restoration data coverage.

- Explicitly grant the release workflow `contents: write` so the GitHub Release action has the permission required to publish ZIP assets.

- Include the release workflow YAML in its own path filter and test that persona/evidence-only legacy folders are recognized as user data.

- Remove the duplicate top-level workflow permissions key; retain one explicit `contents: write` permission for release publishing.


### Character-specific long-term memory
- Isolate voice samples, facts, moments, habits and conversation summaries by active character.
- Preserve Kira's existing memory filename; create separate Ren/Mika files under the external data directory.
- Keep the evidence-backed fact index Kira-only and prevent Ren/Mika prompts from retrieving Kira's indexed facts.
- Bind the Memory dialog and memory maintenance to the active character. Short-term chat history remains shared.
- Add tests for profile isolation, Kira compatibility, evidence-index isolation and per-character voice/joke state.

- Extend migration and rolling backups to all per-character memory files; add Ren/Mika preservation and destination-wins regression tests.
- Make memory prompt headings and Memory dialog wording follow the active character rather than hardcoding Kira.
- Add context-scope restoration coverage for nested character memory calls.

- Prevent Ren/Mika long-term memory from digesting or summarizing shared legacy chat rows that lack a character ID.
- Clear shared-chat voice/digest samples for all profiles when the shared chat is cleared, while preserving each profile's facts, moments and habits; only Kira resets the currently shared mood state.
- Document the legacy evidence-index limitation: historical facts cannot be attributed to a character because older chat rows lack character IDs.
# 2026-11-13 — Kira coding-agent upgrades
- Added static AST project maps for Python modules, imports, classes and functions.
- Added automatic Ruff lint after Python edits, with Pyflakes fallback, while retaining immediate syntax / JSON checks.
- Added snapshot-based diff and Git-style status/diff tools without enabling repository writes.
- Added an independent diff-review pass; changed tasks cannot finish until checks and a clean review complete.
- Added `.ai1/PROJECT_MEMORY.md` for durable verified conventions, test commands and pitfalls carried with delivered project ZIPs.
- Planner, executor and reviewer requests now use the existing `deep`, `surface` and `reflection` role routes and fallback behavior.
- Prompt now directs Kira to create focused tests for changed behavior where the project supports them.



### Planner hardening — natural multi-step requests
- Count action occurrences instead of collapsing repeated verbs into a set.
- Recognize common Persian task verbs such as «بگرد»، «بذار/بزار»، «انتخاب کن» and «اعمال کن», plus English browse/select/apply actions.
- Route two coordinated actions (for example, «باز کن و ... باز کن») to the existing model-based planner while keeping one-action requests simple.
- Add regression coverage for repeated verbs, Persian multi-step desktop tasks, English sequences, single-action negatives and empty categories.

- Follow-up corpus testing removed a category-count false positive for explanatory questions and added English `create` / `make` plus Persian create/build verbs.


### Model-driven task reasoning and evidence review
- Replaced production verb/phrase-based task complexity routing with model-based decisions for tool-relevant requests; exact one-shot Fast Path commands remain deterministic.
- Expose the full local tool catalog during planning so the model can select cross-category capabilities (including desktop observation and input) without per-task keyword wiring. MCP/agent tools remain opt-in.
- Added a structured semantic review phase after successful tool calls. The model judges each result against the user's goal; satisfied verdicts require an exact quote from that step's real output.
- Keep successful tool execution distinct from goal completion, prevent blind repeat of an already-executed call, and recover interrupted reviews conservatively after restart.
- Added regression tests for semantic routing, evidence provenance, review gating and restart recovery.


### Explicit task success criteria
- Store user-level success criteria and per-step observable postconditions in task plans.
- Feed those criteria back into semantic result review so the model judges the actual requested end state, not merely tool execution.
- Persist and restore criteria with task state; retain safe review recovery after restart.


### Final goal-level verification
- Separate per-step postcondition review from final task completion review.
- Require exact output evidence for every final success criterion before a task can enter the completed state.
- Reopen final verification after an interrupted run because raw tool evidence is intentionally not persisted.


### Evidence mapping and explicit external-tool scope
- Map final evidence quotes to explicit success-criterion numbers, rejecting missing, duplicate or unknown criterion references.
- Include MCP/agent capabilities in the model's planning catalog only when the user's request explicitly selects that external capability.


### Model-owned tool-intent classification
- In `tools_mode=auto`, let the model decide in the same primary response call whether a turn is ordinary conversation or requires local tools; do not let unknown task vocabulary bypass the planner.
- Keep exact deterministic Fast Path commands, and keep MCP/agent tools hidden unless the user explicitly asks for those external capabilities.

- Include read-only web research tools in the auto-mode planner catalog; existing web rules still require explicit user intent before searching.

## 1.2.1 — 2026-11-24 — DeepSeek Reverse API hardening
- Corrected the DeepSeek session-store tests to use a reversible base64 test cipher, so they verify that persisted content is opaque instead of using a fake prefix that exposed the original cookie/token values.
- Hardened headless response streaming with a rolling uncommitted tail and common-prefix reconciliation, avoiding duplicate cumulative text when the page re-renders or revises the trailing Markdown/code block.
- A response that has started is returned as a partial result when the Route deadline expires; the transport no longer raises after streaming content and accidentally triggers a second failover answer.
- Completion detection now checks accessible English/Persian Stop controls and composer state; after a detected Stop control disappears it waits 2.5 seconds, and when no Stop control is discoverable it waits for a 5-second idle interval. Short 750 ms pauses no longer terminate generation.
- Refreshes and re-encrypts Playwright cookies/local storage plus the current origin's sessionStorage after a response, preserving other stored origins.
- Cancellation state is no longer cleared at stream entry, so a stop issued immediately before the worker starts is not discarded. Browser/session cleanup and lock release remain in the finalizer.
- Static source review and regression-test updates completed. Python tests and live DeepSeek browser/account behavior have not been executed in this source-only change.


## 1.2.2 — 2026-11-24 — ToolAgent import crash fix
- Fixed the unterminated outer non-capturing group in `_ACCESS_DENIAL_RX` in `kira/tools/agent.py`; importing ToolAgent no longer fails while compiling the access-denial pattern.
- Added `tests/test_tool_agent_import.py`, a focused import regression test that imports `kira.tools.agent` during test execution so a future regex/import failure is reported as a test failure rather than breaking test collection.
- Validation in this environment: the corrected regular expression was compiled with Python's `re` module. The repository import test and broader suite have not been executed here.

## 2026-12-02 — Eye Vision shortcut in the chat composer
- Replaced the attachment icon beside the message editor with the existing Eye Mode toggle, retaining its controller and settings-page synchronization. Added an explicit accessible name, state-aware Eye Vision tooltip and cyan/violet checked-state styling.
- Kept file attachments available through existing drag-and-drop and clipboard-image paste handling; attachment loading/controller code was not removed.
- Added source-level regression coverage for toolbar placement, active-state styling and retained attachment paths (`tests/test_chat_composer_eye_mode.py`).

## 2026-12-02 — Gemini grounding quota backoff
- Removed Gemini 2.5 Flash and Flash-Lite from the Google grounding model chain. HTTP 429 now immediately stops the current API key's model chain and places that key on a 30-minute cooldown; distinct Google Route keys are tried in Route Manager priority order before Tavily.
- When every configured Google key is rate-limited, Gemini grounding is paused for 24 hours (persisted across Kira restarts) and subsequent searches go directly to external fallback. A quota failure also skips the deferred Gemini query-rewrite request, avoiding another round trip before Tavily.
- Added regression coverage for excluded models, per-key cooldown, secondary-Route failover and daily grounding pause.

## 2026-12-02 — Rust emotion clock, voice adapters and crash diagnostics
- Added a per-character non-decreasing logical timestamp at the Rust self-awareness boundary. Events, message processing, memory/reply updates and production projections clamp incoming wall-clock time to the latest engine/learning timestamp; checkpoint metadata uses that same effective time.
- Aggregate and legacy snapshots repair future timestamp fields before validation/restore, keeping emotional engine, learning, memory and self-model timestamps coherent.
- Forwarded character/emotion metadata through QtSpeakerAdapter and LazySpeaker; declared lifecycle access to `game_mode_btn`; removed the stale `VoicePage.whisper` settings read.
- News-post JSON parsing now handles fenced/prefixed JSON and makes one format-only retry on malformed output. Source-ID binding and the no-raw-source publication rule remain unchanged.
- Installed faulthandler plus sys/thread exception hooks at startup and a process-wide Rust/PyO3 panic hook writing to `logs/crash_native.log`.
- Added focused Rust/Python regression tests. Local execution and Windows extension rebuild remain pending; no GitHub Actions workflow was run.

## 2026-12-02 — Gemini-invoked read-only log diagnosis
- Added the read-only `kira_read_logs` function for the approved files under `DATA_DIR/logs`: Gemini/request/vision traces, runtime logs, native crash log and direct issue files. It returns a bounded tail or filtered lines (request ID, model or text), with a hard 8,000-character result cap.
- The reader accepts source selectors, not paths; it rejects traversal and symlinks outside the logs root, has no filesystem mutation path, and retains the existing secret scrubbers.
- The returned diagnostic summary correlates request traces to show the final responding model and failed provider/model attempts with recorded HTTP status or timeout. Auto mode exposes the capability through its model-decided tool flow; ordinary chats do not read logs or add a log-inspection pass.
- The legacy `kira_files` tool is now code-only; logs use the dedicated allowlisted reader.
- Regression tests added/updated for allowlisting, read-only behavior, filtering, bounds, redaction and request correlation. Local execution status is recorded in TASK_HANDOFF.md.
