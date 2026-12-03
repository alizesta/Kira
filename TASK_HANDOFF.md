## GitHub self-edit (2026-12-04)
- `kira/tools/selfgithub.py`, registered in `builtin.py`; tests `tests/test_selfgithub.py`. KSE gap review is at the top of `rust/PROJECT_TRACKER.md`. Not verified against the live GitHub API.

## Voice responsiveness and Eye Vision interaction — handoff (2026-12-02)
- Branch: `new-main`; no new branch and no GitHub Actions workflow.
- Local voice: `kira/listener.py` now skips the redundant full-utterance partial ASR decode by default (`local_asr_partial_preview=False`); it can be re-enabled in settings at the cost of capture-loop latency. `kira/vad.py` shortens the extra end-silence allowance for short utterances from 180 ms to 100 ms. `kira/speech_text.py` reduces post-transcription grace (terminal punctuation 450→300 ms, ordinary end 850→600 ms, soft punctuation 1300→850 ms, connector allowance 1500→950 ms, short-fragment allowance 1000→750 ms).
- Gemini Live: model replies are prompted to be conversational rather than clipped; supported models enable proactive audio by default (explicit `gemini_live_proactive_audio=False` still disables it). Incoming PCM is split into sample-aligned 40 ms frames before playback; the output queue is bounded to 60 frames / 2.4 seconds instead of an unbounded-by-duration provider-message count. Microphone capture and barge-in behavior are unchanged; no echo suppression or mic muting was added.
- Eye Vision: Live visual guidance now invites brief, relevant observations at natural pauses instead of suppressing all unrequested narration. The local Vision prompt no longer assumes every frame is a game; it asks for a `[HIGHLIGHT:...` line for meaningful desktop/app events (progress, success, error, dialog, app) as well as game moments. The commentary rate gate is now 20 seconds / 30 comments per hour.
- Regression coverage updated in `tests/test_voice_input.py`, `tests/test_gemini_live.py`, `tests/test_vision_provider.py` and `tests/test_autostart_and_commentary.py`.
- Validation: changed files and tests were read back from `new-main`; local test execution was not possible because this environment cannot resolve `github.com` for a temporary checkout. No tests are claimed as passed and no Actions were started. Run `python -m unittest tests.test_voice_input tests.test_gemini_live tests.test_vision_provider tests.test_autostart_and_commentary tests.test_vision_pipeline` on the Windows checkout, then verify both real audio paths and Eye Mode commentary with a microphone and the configured providers.

## Gemini chat first-byte timeout and model cooldown — handoff (2026-12-02)
- Branch: `new-main`.
- Gemini HTTP responses are read incrementally, including non-stream JSON replies: the first response-body byte gets `chat_first_byte_timeout` (default 12s, range 5–30); after it arrives, the socket read timeout is restored to the configured Route timeout. This avoids waiting a full 60 seconds before failover.
- After HTTP 429, HTTP 503 or a read timeout, only that endpoint/model is temporarily skipped (default 240s, configurable 180–300s). Daily-quota 429 blocks expire with this same short window; only `no_free` remains permanent. Google Gemini model cooldown spans matching Google Routes/keys; fallback order otherwise remains unchanged and Hydrogen retains its existing heavy/deep priority position.
- `gemini_trace.jsonl` now records first-byte timing and model cooldown start/skip with `cooldown_until`. Grounding key-cooldown skip events use `key-cooldown` and log the next valid model, not a stale `gemini-2.5-flash` input alias.
- Regression coverage added in `tests/test_providers.py` and `tests/test_websearch.py`.
- Validation: tests not run locally because this environment has no repository checkout/PySide6; GitHub Actions were not started.

## Gemini-first chat routing and cancellation — handoff (2026-12-02)
- Branch: `new-main`.
- Default chat no longer auto-routes by generic keywords: one-shot web search requires explicit `/web`; natural-language Kode interception is disabled at the pre-Gemini boundary. Explicit Kode slash commands and Gemini ToolAgent function calls remain.
- ToolAgent starts from a compact category-neutral capability index; Gemini explicitly requests escalation before schemas are exposed.
- Empty cancelled tool/chat turns now return «باشه، لغو شد»; Kode Stop acknowledges cancellation and late job callbacks no longer emit stale output.
- Regression tests updated for greeting phrases, explicit web search, Kode opt-in and empty cancellation output.
- Validation: not run locally in this environment; GitHub Actions were not started. Run the focused tests on the Windows checkout before release.

## Kira overlay refresh — handoff (2026-12-02 03:51 Iran)
- Branch: `new-main`.
- New profile picture at full resolution (1040x1040 lossless PNG, `assets/characters/kira_overlay_portrait.png`); ring glow now uses the same neon-tube bloom/halo/core as the Mood wave; profile smaller (96-170 px, default 128); pencil button centred under it; companion bubble skinned like the main UI (glass panel, violet border, main bubble colours, character-themed via `dash_theme`).
- Tests/build: not run beyond `test_companion_tray_shutdown_contracts` + `test_release_package` (pass).

## Rust bridge cleanup — handoff (2026-12-01 00:24 Iran)
- Branch `claude/rust-bridge-cleanup` (from `new-main`): legacy import keeps other characters, explicit strict/lenient signal parsing in `python_bridge.rs`, single source of config defaults (`ConfigOverrides`), rustfmt on the three touched files.
- Open: fix `rust/emotional_engine/tests/aggregate_snapshot.rs` (`f64` passed where `i64` is expected at lines ~417 and ~453); clippy `-D warnings` failures in `behavior.rs` / `classifier.rs`; `cargo fmt --check` still differs in files not touched here.

## Ren/Mika conversational voice follow-up — handoff (2026-11-30)
- Branch: `new-main`.
- Verified persona prompt transport end-to-end: `character_context` is carried by `ContextRequest` and appended by `ContextBuilder`; it was not being dropped.
- Added explicit per-character everyday voice guidance in `kira/personas.py`: Ren stays calm/analytical but conversational and quietly witty; Mika stays warm/lively/expressive and avoids clinical tone in casual chat while retaining careful health guidance when relevant.
- Added prompt-isolation regression assertions in `tests/test_characters.py`.
- Previous Rust changes remain: reduce focused dominance and soften task-mode suppression; Rust rebuild still required on Windows.
- Tests/build: not run, per user's instruction.

---

## Mika/Ren character voice regression — handoff (2026-11-30)
- Branch: `new-main`.
- Root cause: Rust delivery scoring selected `focused` by default for cautious/high-patience profiles (especially Ren); task mode then heavily suppressed playful/teasing delivery. The Python `focused` prompt explicitly asked the model to keep personality subtle, flattening the character voice.
- Changed: `rust/emotional_engine/src/behavior.rs` lowers the default focused bias, softens task-mode style penalties, and adds a Ren baseline regression test; `kira/character/decision.py` now says focused delivery must preserve the character's normal warmth, wit and conversational voice.
- Tracker updated: `rust/PROJECT_TRACKER.md`.
- Tests/build: not run, per user's instruction. Rust source change requires rebuilding the native extension on Windows before local verification.

---

## Self-fix staging (`kira_fix`) — handoff (2026-11-29 00:10 Iran)
- Branch: `claude/self-fix-staging`, based on `new-main` 324a6fc (includes `kira_files`). Not merged, no PR, no Actions.
- Verified here (Linux): `tests/test_selffix_staging.py` + `test_selfdiag_readonly.py` pass; related existing suites unchanged. Not verified: Windows, a real model producing good patches, how the release package treats a `kira_fixes/` folder (it is not in `scripts/release-allowlist.json`, so it should not ship).
- Limit: Kira cannot apply her own fix; the user copies files by hand. She cannot run tests on the copy.

## Read-only self-diagnosis (`kira_files`) — handoff (2026-11-28 23:55 Iran)
- Branch: `claude/self-diagnosis-readonly`, based on `new-main` 402e203. Not merged, no PR, no Actions.
- Verified here (Linux): `tests/test_selfdiag_readonly.py` passes; `test_tool_registry_validation`, `test_task_triage`, `test_fast_commands` have exactly the same failures as on the base. Not verified: Windows, a real model choosing the tool (the trigger words are in `GATES["selfdiag"]` and may need tuning), real program/log paths.
- Limit: the program folder is whatever `program_root` is on the user's machine; logs are only `DATA_DIR/logs`. Chat history, memory and settings stay unreachable on purpose.

## Web search order — handoff (2026-11-28 23:35 Iran)
- Branch: `claude/web-search-google-first`, based on `new-main`. Not merged, no PR, no Actions run.
- Verified here (Linux): `test_websearch`, `test_webintel_netguard`, `test_web_search_wiring`, `test_news_feed` pass. Not verified: Windows, a real Gemini grounding call, the `ddgs` package against live DuckDuckGo (it falls back to the HTML request on any failure).
- Limit: Google grounding returns redirect links and short supported sentences, no page text; the user's Gemini free quota is spent first on every web question.

## AIWU colours and Ren sentiment marks — handoff (2026-11-28 18:42 Iran)
- Branch: `claude/aiwu-colors`, based on `new-main` 3c3a8ad. Rendered the real MainWindow offscreen for Ren (red cards, red/green marks), Mika (pink) and Kira (violet).
- Verified: news test files pass (51). Not verified: Windows; a real model returning `sentiment` (the prompt asks for it; until it does, and for old posts, the keyword guess is used, which can be wrong for mixed news).
- Limit: the marks apply to Ren's feed only by design; `guess_sentiment` is a word count, not understanding.

## AIWU layout and captions — handoff (2026-11-28 18:33 Iran)
- Branch: `claude/aiwu-layout`, based on `new-main` b3a6023. Rendered the real MainWindow offscreen with nine seeded stories: 3 cards on top, 3 below, vertical scrollbar on the right, scrolling down shows stories 7-9 in the same grid.
- Verified: `tests/test_news_feed_panel.py`, `test_news_post_generator.py`, `test_news_feed.py`, `test_news_sources.py` pass (47). Not verified: Windows, a real model producing the shorter body (the prompt asks for about 140 characters; the screen limit of 150 shortens anything longer).
- Known limit: a refresh still creates at most 4 posts per run (`news_post_generator`), the store keeps up to 12; the grid shows 6 without scrolling.

## Missing character art in the update package — handoff (2026-11-28 18:24 Iran)
- Branch: `claude/mika-art` (same branch as the Mika art commit). Not merged; no PR; no GitHub Actions run.
- Verified here: `tests/test_release.py` + `tests/test_release_package.py` give the same 4 failures as before the change (`test_bat_files_keep_crlf_and_call_installer`, `test_install_deps_reports_failed_package_and_dns_hint`, `test_requirements_contain_no_unneeded_packages`, `test_version`); the rest pass. Not verified: a real package build, Windows.
- Note: `kira-release.yml` only triggers on `assets/characters/**`, not on `assets/dashboard/**` or `assets/icons/**`; a change limited to those folders will not start the build.

## Mika art and snake emblem — handoff (2026-11-28 18:19 Iran)
- Branch: `claude/mika-art`, based on `new-main` bf3e96d. Not merged and not pushed to `new-main` (a push there starts kira-release); no Pull Request, no GitHub Actions run.
- Done: new Mika portrait (both `assets/characters/` and `assets/dashboard/`), new chat background, `assets/icons/snake.svg` as her badge, face crop and tagline in `chat_shell.py`; `tests/test_avatar_art.py` now expects 1024x1536 for Mika's portrait.
- Verified here (Linux, PySide6 offscreen): the face crop and the snake icon were rendered to PNG and inspected; `test_avatar_art.py` and `test_characters.py` pass. Not verified: the full MainWindow, Windows, the real theme.
- Pre-existing, unrelated: `tests/test_character_chat_background.py::test_theme_applies_background_only_when_a_path_is_supplied` fails on untouched `new-main` (TypeError in `kira/theme.py:529`).
- Not changed: `mika_full.png` (the standing cut-out) and `scripts/release-allowlist.json` (it lists neither the dashboard portraits nor the chat backgrounds).

## Model-read user state: [user:state] reply tag (2026-11-26 08:16 Iran)
- `director.format_hint()` asks the model, ONLY when the user's last message clearly shows a state even through slang/sarcasm, to add ONE extra line `[user:state]` right after the emotion tag (state = the 12 keys of `mood.USER_STATES`). No extra request; ~60 prompt tokens.
- `emotion/parser.extract_user_states` removes it inside `parse_reply` (the single choke point for display, history, TTS, stream flush), including a half-typed `[us` / `[user:do` at the end of a stream; unknown names are dropped; `ReplyMeta.user_states` carries the result.
- `main_window_runtime` (assistant branch) -> `mood_service.on_model_user_states` -> `mood.on_model_user_states` + `EmotionalRuntime.on_model_signals`: skips states the keyword detector already found for that message, applies at 0.6x strength, no energy cost, no memory (no verbatim text). It affects the NEXT turn's prompt/mood (this reply is already written).
- Limits: depends on the model following the hint (weak models will omit it: harmless); not shown in the plain/retry prompt. Tests: `tests/test_model_user_state.py` (9). No new failures vs base (35 pre-existing in the emotion/mood/voice/character test set).

## Game events -> emotion, and negation-aware user-state detection (2026-11-26 08:11 Iran)
- Game events: the vision prompt now asks for `[HIGHLIGHT:kind] sentence` (kind = death|win|danger|funny|rare). `vision_pipeline.extract_highlight_event` maps it to new events in `emotion_library/events.json` (`game_player_died`, `game_victory`, `game_danger`, `game_funny`, `game_rare_find`: avatar face + `runtime_emotions`/`runtime_behaviors`). `_react_to_game_event` fires `director.event` (face) and `mood_service.on_event` (feeling), max once per 20 s per kind, only when Eye/Game Mode + `game_commentary` are on; the feeling changes even if she stays silent (busy/speaking/rate-limit). Plain `[HIGHLIGHT]` without kind still works (speech only).
- FOUND: `mood_service.on_event` / `runtime.trigger` had NO production caller, so the `runtime_emotions` of the existing app/response events in events.json (e.g. response_failed -> sad) never affected the runtime. Not changed here (only the new game events are wired); wiring the old ones would change her mood on every reply, decide first.
- Negation: `mood.detect_user_states` now ignores a keyword negated in the same clause ("استرس ندارم", "بدون استرس", "نمی‌ترسم", "گریه نکن", "i don't feel bad"); clauses split on punctuation / ولی / اما / but. Also fixed: "خسته‌ام." / "خسته‌ام،" / "تنهام؟" were not detected because the pattern required whitespace or end after the word.
- Tests: `tests/test_game_emotion_and_negation.py` (7). Pre-existing failures unchanged (4 in the touched test files). Not verified: a real model emitting the kind tag, Windows.

## Local repetition guard (2026-11-26 08:05 Iran)
- New Qt-free `kira/character/repetition.py`: keeps the last 6 replies per character in memory; `mood.on_reply` records the reply text and `mood.build_block` (chat mode only) appends a short note naming worn openers / phrases repeated across recent replies / near-identical last two replies. No model call, no extra latency (test asserts < 5 ms per request). `HighlightGate` now also drops near-duplicate game comments (Jaccard >= 0.7).
- Limits: the guard only advises (prompt text), a model can still ignore it; word-based, tuned for fa/en; in-memory (resets on restart). 18 tests in the mood/character/vision test files already failed before this change (unchanged).
- Tests: `tests/test_repetition_guard.py` (5).

## Start with Windows + spontaneous game commentary (2026-11-26 01:41 Iran)
- Autostart: new Qt-free `kira/autostart.py` writes `HKCU\...\Run\ProjectKira` = `wscript.exe "<root>\start_kira.vbs" autostart` (no admin). `start_kira.vbs` turns that argument into `KIRA_AUTOSTART=1`; `bootstrap.py` then hides the window to the tray (companion stays) and falls back to showing it if the tray is unavailable. Setting `start_with_windows` (default True, switch on the Characters page); `apply_runtime` keeps the Run entry in sync on every start/save.
- Commentary: the existing Vision analysis prompt now asks for an optional last line `[HIGHLIGHT] <one friendly Persian sentence>` only for remarkable moments, so there is NO extra model request. `_on_game_vision_result` -> `_maybe_comment_on_highlight` shows + speaks it when `game_commentary` is on (default True), Eye/Game Mode is on, Kira is not busy or speaking. `HighlightGate`: min 60 s apart, max 10 per hour, never the same remark twice in a row. Not persisted to chat history. Does not touch the Gemini Live proactive audio path.
- Tests: `tests/test_autostart_and_commentary.py` (4, fake registry). Not verified: real registry write, real login start, hidden-tray start, a real model emitting the HIGHLIGHT line (prompt wording may need tuning), Windows.

## Automatic free-chain setup (2026-11-26 01:37 Iran)
- New menu item "راه‌اندازی خودکار زنجیره‌ی رایگان Gemini" under Benchmark ▾ in the Routes page. `api_manager.prepare_free_chain` creates DISABLED routes for the chain models the Google API really lists (hydrogen last, never probed); the existing serial `router.benchmark` sends ONE tiny request per route; `api_manager.apply_chain_probe` enables only the ones that answered, in chain order, first in priority, and sets the default route. Failed ones (e.g. 429) stay off with the error shown; run it again later.
- Limit: Google exposes no quota numbers, so "measuring the rate limit" is one probe per model, not an RPM test. Cooldown/429 failover already existed.
- Tests: `tests/test_free_chain_setup.py` (2). Not verified: the real UI action, Windows, a real Gemini key.

## Eye Mode auto screenshot + single detail retry (2026-11-26 01:25 Iran)
- Branch `claude/eye-vision-free-models`. With Eye Mode on, `ChatController.submit` now attaches ONE fresh screenshot when the question refers to the screen (`refers_to_screen`, phrase list `SCREEN_HINTS` in `vision_pipeline.py`). Not attached when busy (a queued frame would be stale), when the user attached something, when Eye Mode is off, or when settings key `eye_auto_screenshot` is false (default true, not in the schema/UI yet).
- Small-text questions capture 1280x720 q80. If the reply says it could not read (`UNREADABLE_HINTS`), `on_stream_done` -> `maybe_retry_eye_detail` resends ONCE at 1280x720 (the retry is marked detail, so it never loops). Known limit: the retry re-submits the same question, so the user message appears twice in the chat.
- Not verified: the full MainWindow flow, Windows, a real Gemini call; the hint lists are keyword guesses and need tuning from real use. Whether older turns' screenshots stay in provider history was not checked.
- New `tests/test_eye_auto_screenshot.py` (4 tests, mocked controller). Pre-existing failures unchanged (`test_chat_application_service` event publisher test, OCR test, router tests).

## Eye Vision detail capture plumbing — follow-up (2026-11-26 00:48 Iran)
- Branch `claude/eye-vision-free-models`. `capture_desktop_attachment(detail=True)` now captures 1280x720; `_live_vision_attachment(question, detail=)` picks detail via `wants_detail_capture(question)` and encodes at q80. Detail constants moved to Qt-free `vision_pipeline.py` (re-exported by `desktop_capture.py`).
- Still NOT triggered anywhere: since Task 2, ordinary chat does not attach raw frames, so `_game_vision_attachment` has no caller. The automatic single retry (`reply_was_unreadable`) needs a chat-side trigger that is not built yet.
- Tests: affected files show no new failures vs the base; `tests/test_router_routes.py` already fails 20 tests on untouched `new-main` here.

## Eye Vision capture + free Gemini model chain — handoff (2026-11-25 17:26 Iran)
- Branch: `claude/eye-vision-free-models`, based on `new-main` b41de3f. No Pull Request opened, no GitHub Actions run.
- Capture (`desktop_capture.py`): default 768x432 (was 854x480), JPEG quality 78 (was 68), Qt resampling `FastTransformation` -> `SmoothTransformation` (text edges). New `CAPTURE_DETAIL_*` constants: 1280x720 / q80 for small text and OCR.
- Policies (`vision_pipeline.py`): economic 768x432 q75, smart 768x432 q78, fast 960x540 q80. New `wants_detail_capture()` and `reply_was_unreadable()` helpers (keyword lists `DETAIL_HINTS` / `UNREADABLE_HINTS`). NOT yet wired into the chat attachment path: nothing calls them, so the 1280x720 escalation and the single automatic retry are still to be connected.
- Gemini native transport (`hybrid_providers.py`): images now send `generationConfig.mediaResolution` = LOW by default (`payload["media_resolution"]` = low/medium/high overrides). `NATIVE_GEMINI_MODELS` also covers gemini-3.6-flash, gemini-3.5-flash-lite, gemini-3.1-flash-lite, gemini-3-flash-preview. Gemma stays on the OpenAI-compatible layer.
- Models (`settings_schema.py`): start-model preference is now 3.8-flash > 3.6-flash > 3.5-flash-lite > 3.1-flash-lite > flash-latest > 2.5-flash (the first one the account lists). Added `GOOGLE_FREE_VISION_CHAIN` (3.8-flash, 3.6-flash, 3.5-flash-lite, 3.1-flash-lite, gemma-4-31b-it, gemma-4-26b-a4b-it) and `GOOGLE_DEEP_REASONING_MODEL` (gemini-4-hydrogen) as reference constants; the live fallback order is still the Route priority the user sets in the Models panel. `discovery.py` now classifies `gemma-4*` as free.
- Tests: updated size expectations (768x432) in test_desktop_capture/test_game_mode, the native body expectation in test_gemini_native; 2 new tests in test_vision_pipeline. Ran the affected files locally (Linux, PySide6 offscreen): no new failures; `test_optional_ocr_uses_a_timeout_and_rejects_oversized_images` already failed before. Not verified: Windows, a real Gemini call.

## Inline chat progress (replaces the composer checklist) — handoff (2026-11-25 00:35 Iran)
- Branch: `claude/inline-progress`, based on `new-main` 493e39b (which already grants the session controller `views.kode_activity`).
- Verified here (Linux, offscreen): the rendering helpers on a bare QTextBrowser (4 new tests incl. removal with messages before/after, all end states, HTML escaping) and a rendered screenshot. Not verified: the full MainWindow flow, Windows, the real theme. `tests/test_chat_code_gui.py` already fails on untouched `new-main` in this sandbox, so its updated tests were not executed.
- Known limit: once the first answer text is written, later tool phases of the same request do not draw progress lines again (the tracker stays suspended until the next request).

## Progress checklist (replaces thinking line + activity card) — handoff (2026-11-24 22:46 Iran)
- Branch: `claude/progress-checklist`, based on `new-main` 4183cdc. Not merged; no Pull Request opened (a PR would trigger `android-apk.yml`); no GitHub Actions run.
- Verified here (Linux, PySide6 6.12 offscreen): the new panel renders correctly in RTL for running, done and failed states (rendered to PNG and inspected); all edited files compile. Not verified: Windows, the real Kira theme, the full MainWindow flow.
- `tests/test_chat_code_gui.py` already fails on untouched `new-main` in this sandbox (`MainWindow` has no `code_chat`), so the updated/new tests in it were NOT executed here.
- Design note: the progress bar is honest about unknown length: it never reaches 100% until the request completes (value = (done + 0.5) / (rows + 1)).

## Companion bubble and Tray shutdown follow-up — release 1.2.6 (2026-11-24)
- Branch: fix/companion-tray-shutdown-escape, based on the current new-main after PR #267.
- Fixed shutdown ordering in kira/ui/main_window_runtime.py and kira/ui/main_window_lifecycle.py: the first close attempt no longer hides the Tray icon or enables quit-on-last-window before workers and persistence have completed. Only the accepted-close callback _exit_application hides Tray and ends the event loop.
- Added a QShortcut with WidgetWithChildrenShortcut scope to CompanionBubble; Escape closes the composer and returns to the timed preview.
- Added kira/ui/companion_session.py as a Qt-free session marker helper. It prefers session_id, then falls back to (cid, conversation_id). Both lifecycle comparison and history restoration use the same marker.
- Added tests/test_companion_tray_shutdown_contracts.py using only the standard library for structural regression checks plus direct tests of legacy marker fallback.
- Verification performed here: source/diff inspection and marker checks only. The new test file, Python suite, PySide6 offscreen interaction and Windows Tray behaviour have not been executed in this environment. Do not claim runtime acceptance until the target Windows test is done.

## ToolAgent test regressions — handoff (2026-11-24)
- Corrected `tests/test_tool_agent_denial_buffer.py`: its `_run_once` mock now uses a callable `side_effect` with a call counter, so the first-round and retry handlers are actually invoked with the production callback arguments.
- Updated `tests/test_tool_registry_validation.py` to assert the compact inventory by default, then use `name="report_probe"` to assert full parameter contracts. Pagination now expects the current `تعداد ابزارهای منطبق` label.
- No production code changed in this follow-up. The fixes are committed on a branch and are awaiting repository test execution; this environment has not run Python imports or unittest.

## Eye Vision settings tab — handoff (2026-11-24 07:13 Iran)
- Branch: `feat/eye-vision-settings-tab`, based on `new-main` e339ac8. Overlaps with ChatGPT's planned Eye Mode status panel (`feat/eye-mode-proactive-status`): that panel (enabled/monitor/last successful frame time) can live in this same page; rebase that branch on `new-main` first.
- Verified offscreen with a real composed MainWindow: the tab builds lazily, a profile change is saved without enabling Eye Mode, a budget change reaches the live selector policy, the page switch drives the composer button and follows it back. 10 new page tests pass.
- Pre-existing, not changed: turning Eye Mode on before the Voice settings tab was ever opened logs `AttributeError: views.voice_page has not been initialized` from `toggle_mic -> set_live_listening -> collect_voice_settings`. It reproduces on `new-main` without this change.
- Not verified: Windows, a real multi-monitor setup, RTL visual layout/styling in the real theme.

## Gemini Live frame budget — handoff (2026-11-24 07:05 Iran)
- Branch: `feat/live-video-frame-budget`, based on `new-main` 119a9ba.
- Defaults: 5 s minimum interval, 10 frames/minute. Not a daily cap: a daily or per-session cap would need persistence across restarts and is not implemented.
- Further savings not yet implemented: send frames only around the user's speech turns plus a slow baseline, and suspend streaming while the user is idle.
- Verified locally (Linux, offscreen): 16 selector tests incl. budget behaviour and the 60-ticks-of-constant-change case (10 frames sent), 27 tests across the selector and Live wiring files. Not verified on Windows or against a real Gemini Live quota. No GitHub Actions run by hand.

## Adaptive Live frame selection — handoff (2026-11-24 01:41 Iran)
- Branch: `feat/adaptive-live-video-selector`, based on `new-main` 9e85000. Not merged; no Pull Request opened (a PR would trigger `android-apk.yml`); no GitHub Actions run.
- Root-cause fix: undefined `MAX_VIDEO_FRAME_BYTES` in the vision controller silently disabled all Gemini Live video (visible as `live_video_encode_failed` / `error=NameError` in the vision trace on `new-main`).
- New Qt-free `LiveFrameSelector` replaces the inline 32x18 nearest-neighbour check. Synthetic measurement on 480x270 frames: the old check missed an 80x40 popup (mean 1.23%), a 60x30 popup (0.82%) and a 200x12 text line (1.33%) against its 1.5% threshold; the new selector sends all three and ignores a 2x16 caret and a 12x12 icon.
- Tuning constants live in `SelectorPolicy` (`mean_threshold`, `cell_threshold`, `hotspot_cells`). They were chosen on synthetic images, not real screens; tune from the new trace fields (`reason`, `mean_change`, `changed_cells`) after real use.
- Local verification (Linux, PySide6 offscreen): 11 new selector tests + 2 new wiring tests pass; real `QImage` sampling checked offscreen. Not verified: Windows/DXGI capture, a real Gemini Live session, CPU/latency.
- Known pre-existing failures on untouched `new-main` (identical set before and after this change): 19 in the wiring/registry test files (stale source-string assertions, e.g. Eye Mode rolling-context wording), 5 in `tests/test_vision_routing.py` (`MainWindow.submit` no longer exists) and 1 in `tests/test_gemini_live.py` (provider-key leak test).

## Release 1.2 — Eye Mode integration handoff (2026-11-24)
- Base: new-main; release preparation consolidates the Live Desktop Vision tasks and the subsequent Eye Mode/freshness-context work.
- User-facing behavior: Eye Mode is the unified, manually enabled desktop observation path for the selected monitor; it is not limited to games.
- Capture: monitor-bound capture with foreground identity and privacy-policy rechecks; change-aware samples; no raw-image disk persistence; stop/source-disable/privacy-denial clears queued visual state.
- Perception: PerceptionEngine + RAM-only DesktopContext, optional local replaceable OCR, bounded event/text state and a 2,000-character summary. Game Mode OCR remains off by default.
- Conversation context: latest observation carries freshness (fresh ≤15 s, recent 15–60 s, stale >60 s, unknown); earlier observations are explicitly historical. Ordinary chat receives text context rather than automatic raw-frame attachments.
- Gemini Live: changed full-monitor JPEG samples share the active Live audio session, with a one-frame queue and a maximum send rate of 1 FPS. This is sampled imagery, not continuous 30/60 FPS video.
- Verification boundary: regression test sources were added during implementation, but this release preparation did not execute Python tests, GitHub Actions, Windows/Qt/DXGI capture, OCR quality/performance, or Gemini Live API runtime checks. Those remain required before claiming runtime acceptance.
## Live Desktop Vision — Task 2 handoff (2026-11-23)
- Branch: `feature/live-desktop-perception-task-2`, based on the Task 1 commits already present in `new-main`.
- Added `kira/perception/` primitives: `ActiveWindowProbe`, `ChangeDetector`, `PerceptionEvent` and `PerceptionEngine`.
- Added lifecycle-managed, Qt-free `DesktopContext` with in-memory foreground application/window, foreground duration, bounded OCR text, deduplicated recent events and a 2,000-character provider summary. Sensitive state is purged whenever the foreground identity is unknown or blocked.
- `vision_ocr.py` now defines a replaceable `OcrEngine` contract and structured `OcrResult` (language/confidence). The optional Tesseract implementation uses only already-installed Pillow/pytesseract and existing language data; it never installs anything.
- OCR is triggered only after a changed foreground crop. Game Mode OCR is disabled by default (`vision_ocr_in_game_mode=False`); desktop OCR can be disabled independently. OCR errors are non-fatal.
- Chat now receives the bounded context summary; live raw frames are no longer added to every ordinary chat request. Explicit user image attachments and manual screenshot capture remain available.
- Added `tests/test_desktop_context.py`, `tests/test_perception_engine.py` and `tests/test_vision_ocr.py`; existing Game Mode/FrameGate paths remain in place. Local Python tests have not yet been executed; no GitHub Actions were run. Windows multi-monitor, OCR language-quality, CPU and added-latency measurements remain pending.
- Privacy Trace contains only safe metadata, counts and timings; it never stores OCR text, full window titles or raw image data.

## Fast Path Stage 4 — Real registry boundary integration tests (2026-11-22)

- Branch: `test/fastpath-real-boundary-integration`; based on `claude/task-understanding-review` after stage 3 PR #225 was merged.
- `FastPathRealRegistryBoundaryTests` exercises the production `ToolRegistry` and `AccessManager`; only the model router is stubbed to fail if called.
- Covers successful Fast Path dispatch and one success Journal entry; post-plan `tools_mode=off` denial and Journal record; Competitive Safe transition cancellation before dispatch; runtime execution-guard denial and Journal record; duplicate-call cache behavior without a second handler or Journal entry.
- Added assertions that Journal contains exactly one record for successful execution and no duplicate record for cached replay.
- Added turn-boundary coverage: the same call is deduplicated within one turn, allowed again after `begin_turn()`, and pre-dispatch cancellation creates no Journal record.
- Validation: updated test and documentation sources fetched back from GitHub and statically inspected. Python unittest and Windows runtime have not been executed; GitHub Actions were not run.
- Local command when a checkout is available: `python -m unittest discover -s tests -p "test_fast_commands.py" -v`.

## Stage 3 — Planned execution safety guards (2026-11-22)

- Branch: `fix/planned-execution-safety-guards`; PR #225 targets `claude/task-understanding-review`.
- `ToolRegistry.clean_args` rejects undeclared arguments rather than silently dropping typos/extra fields.
- `AutonomyMixin._run_calls_planned` requires each planned call to supply an explicit positive integer step ID and object arguments; malformed calls are rejected before binding or dispatch.
- Planned calls reject unknown/ambiguous step IDs, tool/step mismatches, and replay attempts for DONE, SKIPPED, RUNNING, AWAITING, or REVIEW steps.
- `planner.parse_plan` rejects duplicate, boolean, non-positive, and malformed step IDs rather than silently renumbering duplicate IDs; falsey non-list dependency containers are rejected instead of treated as no dependencies.
- Persisted task loading rejects malformed step records and duplicate IDs. Malformed dependency values are converted to an invalid sentinel, never dropped.
- `TaskPlan.deps_unmet` fails closed for missing, malformed, non-positive, ambiguous, self, and forward dependencies, even when a later referenced step is marked complete.
- Added 22 unittest methods covering argument validation, planned dispatch guards, planner structure, persisted state, and dependency ordering.
- Validation: updated source/tests/docs fetched back from GitHub and statically inspected. Python unittest and Windows runtime have not been executed; GitHub Actions were not run.
- Local validation when a checkout is available: `python -m unittest tests.test_execution_safety tests.test_fast_commands tests.test_task_triage tests.test_task_cost`.

## Fast Path stage 2 — Planner / ToolRegistry boundary review (2026-11-22)

- Branch: `fix/fastpath-web-lock-scope`; PR #224: https://github.com/alizesta/Kira/pull/224 (open, draft; not merged).
- Found and fixed unnecessary WebIntel lock acquisition for deterministic local Fast Path calls. The fast route returns after its single allow-listed registry execution and does not enter a web/model round, so it no longer serializes unrelated web research.
- Hardened `planner.parse_plan`: malformed, unknown, and forward dependencies are rejected rather than silently dropped. Valid backward dependencies remain intact.
- Added regression coverage for the web-lock boundary and four planner dependency cases.
- Reviewed execution boundary: Fast Path still reaches `ToolRegistry.execute`; app execution guard, `tools_mode=off`, argument validation, AccessManager permissions/intent, and sensitive-action confirmation remain enforced.
- Validation: files fetched back from GitHub and branch diff verified. Python unittest and Windows runtime were not run; GitHub Actions were not triggered.
- Next: when a local checkout is available, run `python -m unittest tests.test_fast_commands`, then the related task-triage/planner tests. Do not treat PR #224 as runtime-validated until then.

## Latest task: 20 adversarial multi-step cases (2026-11-22)

- Added 20 hard cases to `tests/test_task_understanding_benchmark.py`: conditional operations, sequence constraints, read-only boundaries, explicit approval/no-delete constraints, web evidence, status polling, and combinations of local tools with web/MCP/agents.
- Added a unittest asserting all required categories are detected and each hard case routes beyond index-only triage. Independent detector-pattern harness: 20/20 required-category coverage, zero regex compile errors. Extra category matches were observed in some prompts; this benchmark currently asserts required-family recall, not exact category precision.
- Python unittest suite, live model, and Windows execution have not been run. GitHub Actions were not triggered.

## Latest task: 200-case task-understanding benchmark (2026-11-22)

- Added `tests/test_task_understanding_benchmark.py`: 200 actionable prompts split evenly across 10 tool families, plus 20 chat-only negative controls. The test checks required category recall and that actionable prompts bypass index-only triage while ordinary chat remains on it.
- Dataset integrity checked through the GitHub source: 20 cases per each of the 10 protocol categories; 200/200 actionable entries unique and 20/20 chat controls unique. An independent JavaScript harness reconstructed from the Python regex patterns measured 200/200 required-category hits and 0/20 chat false positives; it exposed and prompted fixes for Persian local-time, paired-device/Pair, menu-genitive, counted-source, and delegated-job wording. The unittest fixture now mirrors the existing triage-test fixture and reuses one ToolAgent across the dataset. This is not an execution of Python's unittest module. The Python tests, live model, and Windows runtime remain unverified. No GitHub Actions run.
- Next: execute `python -m unittest tests.test_task_understanding_benchmark tests.test_task_triage` in a local checkout, fix every failing case against the actual detector, then run the broader relevant suite. After that, add a separate live-model benchmark for triage escalation, plan decomposition, approval compliance, recovery and verified postconditions.

# Task Handoff

## Latest task: review of model-driven task understanding (2026-11-22, 08:03 Iran)

- Branch `claude/task-understanding-review` (from `new-main` @ `42d34b6`). Reviewed `20aa301` (model-driven planning/verification) and `42d34b6` (model classifies intent in auto mode); fixed one regression (Competitive Safe gave every message a web plan, see CHANGELOG 08:03).
- 08:32 Iran: planner review calls (step review + final goal review) use `planner.REVIEW_SYSTEM` instead of the character prompt (CHANGELOG 08:32). A one-tool task is still 5 model calls; real latency per call on the user's routes is unmeasured. Next candidates (need real numbers first): skip the goal review for one-step plans, merge review with the next action, or route review calls to a faster `surface` model.
- 2026-11-22: English task-intent coverage expanded in `protocol.py`; a 20-case regression matrix was added to `tests/test_task_triage.py`. Independent regex check: 20/20 expected category sets covered; 19 actionable prompts bypass triage and the email-draft-only prompt remains in triage. Generic source-code discussion has a negative regression. Not verified: repository unit tests, live models, Windows execution. No Actions run.
- 08:23 Iran: the open cost question was resolved with a model-owned triage (`ToolPlan.index_only`, `use_tools`, see CHANGELOG 08:23): chat = one small call, unknown-wording tasks escalate to the full catalog/planner. Validate on Windows with a real route: «سلام» answers fast; «یه والپیپر زنده‌ی پورشه بذار» escalates and plans; check that weak local models (Qwen 4B) emit the `use_tools` block reliably (if not, they answer in text and the task is missed: then lower triage to keyword hits only for such routes); two characters chatting at once no longer wait on each other.
- Not verified: Windows runtime, real-model behaviour on the Wallpaper Engine / Porsche 911 example, full test suite. Only `tests.test_fast_commands` and `tests.test_task_store` were run (53 OK).

## Latest task: portrait, icon, tray menu (2026-11-21, 17:05 Iran)

- Check on Windows: Kira's card shows the new portrait; taskbar/window/tray show her face icon; right-click tray shows show/hide Kira, show/hide character, model, web, mic, خروج. If items are still missing, the cause is in `refresh_tray_menu` (`kira/ui/main_window_lifecycle.py`). The `.exe`/shortcut icon (`assets/kira_icon.ico`) is not wired into any installer or `.bat`.

## Latest task: Character tab merged into one page with per-character tabs (2026-11-21, 16:45 Iran)

- `CharactersPage` has no sub-tabs now: top `character_tabbar` (one tab per character) + `character_add_btn` (＋), then one scroll page. Edit/Delete stay in the card; `character_combo` is hidden but still drives selection. Check on Windows: tab switching changes chat colours/avatar, ＋ opens the creation dialog, layout in RTL.

## Latest task: Assistant tab merged into Character + Connections (2026-11-21, 16:26 Iran)

- No more Assistant tab. `AssistantPage` (kira/ui/pages/assistant_page.py) stays as the hidden owner of the widgets; `identity_box` goes to the Character tab personality sub-tab (`CharactersPage.attach_identity_box`), `model_box` (Ollama) goes to the Connections & Models tab (`ProviderSettingsController.build_ai_tab`, under the models list). Aliases (`views.persona`, `views.model`, ...) and lifecycle handlers are unchanged.
- Tab order is now chat, voice, character, appearance, general, connections (+ logs); nav icons derive from `tab_keys`.
- Not run: full GUI tests (no Qt Multimedia in the sandbox). On Windows run `python -m unittest tests.test_gui_offscreen` and check both groups by eye; press Save and restart to confirm name/persona/Ollama values persist. Known unrelated failures: two `test_ui_facade_regressions` tests (`widget_parent` argument).

## Latest task: desktop-pet behaviour (2026-11-21)

- New: `kira/pet.py` (PetController owned by `CompanionWindow.pet`), `kira/perch.py`, `kira/music_dance.py`, JS `kiraHang` / `kiraMusic` in `assets/vrm/viewer.html`; the music watcher starts in `main_window_composition.py` (Windows only).
- Ideas not done yet from Mate Engine: touch regions per body part with sounds, chibi mode, FPS limit, sleep/alarm, multi-avatar sync dance, screensaver, MMD/VMD import. Dance library (VRMA/Mixamo FBX in `assets/vrm/animations/`) is done but unverified with real files.
- Needs a visual check on Windows: sit height, dance poses, hang swing.

## Latest task: AI tab redesign (2026-11-20)

- `ProviderSettingsController` now builds `ApiPanel` (`self.api_panel`) and `ModelsPanel` (`self.models_panel`); data comes from `api_manager.api_rows` and `model_catalog.model_rows`. Handlers: `on_model_toggle`, `on_model_archive`, `on_model_restore`, `test_catalog_model`.
- Not run here: full GUI tests (Qt Multimedia crashes in the sandbox). Run `python -m unittest discover -s tests -t .` on Windows and look at the AI tab by eye.
- Known unrelated failures remain (window-factory based tests, `test_api_manager` x3, voice_settings root-context bypass).

## Previous task: Route hygiene (2026-11-20)

- Logic lives in `kira/routes.py` (`disable_route`, `disable_non_free_routes`, `reconcile_provider_models(free=, prefer=)`, `catalog_*` helpers) and `HybridRouter._mark_failure` (auto-disable after repeated "model" errors). UI wiring: `ProviderSettingsController._on_model_catalog_refresh` / `auto_refresh_model_catalogs`; startup hook in `main_window_composition.py`.
- Not verified on Windows: the full GUI suite could not finish in the Linux sandbox (Qt Multimedia has no audio server). Run `python -m unittest discover -s tests -t .` on Windows.
- Known failing before this task (also on the remote head): `test_api_manager` (unprefixed key, cooldown reset), `test_feature_controller_registry` (`voice_settings:112 root-context-bypass`), tests that still look for `kira/app/bootstrap.py` (real file: `kira/ui/bootstrap.py`).
- Not done on purpose: new free models are not auto-added as routes (would clutter the list); free detection is exact only for OpenRouter, heuristic for Google.

## Current architecture/documentation handoff — 2026-11-19

- PR #98 was merged into `new-main` as `0a84bbdc3d47afb1728ff314a056b49e6e56848b`. It corrected the stale Chat event test path and event-publication assertion, and added `tests/test_chat_events.py` to the Chat Session Lifecycle workflow path filter.
- The root `ARCHITECTURE.md` is now only an index. Canonical architecture status lives in `docs/ARCHITECTURE_MASTER.md`, `docs/MODULE_OWNERSHIP.md` and `docs/ARCHITECTURE_ROADMAP.md`.
- Production Qt Composition Root: `kira/ui/bootstrap.py`. References to `kira/app/bootstrap.py` in older snapshots are historical and superseded.
- CI is still **not verified**: the PR workflow jobs failed before executing steps (`steps=[]`), and logs were unavailable (`BlobNotFound`). Do not report the tests as passing or failing at test assertion level until a runner actually executes them.
- PR #99 merged the documentation synchronization into `new-main` as `65da5eae1b19ed57d3d4f7cba95a5c250f323d68`. The canonical documents and their snapshot metadata are now the source of truth.


## Architecture implementation update (2026-11-18) — TASK 017–020 source work

- The principal outstanding application-policy boundaries have now been implemented on `new-main`: Session orchestration (`SessionApplicationService`), Provider/routes (`ProviderApplicationService`), Vision (`VisionApplicationService`), Coding Agent handoff (`CodingAgentApplicationService`), shared Runtime Settings (`RuntimeSettingsApplicationService`), and Character profile/preferences/personality ownership (`CharacterProfileService`).
- Existing Web Search, Voice and Game Mode application-service boundaries remain integrated. Per-character voice overrides are applied through `VoiceApplicationService`.
- Nine feature-specific MainWindow support modules remain scoped; Qt widgets, timers/workers, device adapters, dialogs and rendering remain UI responsibilities.
- ToolAgent request caches, memos, cancellation, taint, confirmation grants, pending confirmations and task control are scoped to the character Session. WebIntel research files/cancellation and TaskStore history are also per-character; Session teardown releases ephemeral state while preserving resumable data.
- Task history retention now keeps the five most recent completed plans plus all active plans per character, rather than applying one global history cap. The chat brain's active-task signal is likewise scoped to the current character.
- Brain reply hints, turn counters and Reflection rate limits are now stored per character; clearing one character's chat resets only that character's Brain context. Kira's original state-file path is preserved and the optional Memory Writer cursor stays shared with the common history stream.
- Focused unit/wiring test modules and CI command/compile lists were added or extended. A static source audit found no missing names in the nine feature-support import sets or composition-to-root-support imports. Runtime route inspection/manual selection was also moved behind ProviderApplicationService; RuntimeMixin no longer imports the route policy module.
- **Not runtime-verified:** GitHub Actions jobs inspected on this branch completed with `runner_id=0`, `steps=[]` and no retrievable logs (`BlobNotFound`). No test, Python import, compile or Windows GUI run is claimed.
- Reviewer handoff and checklist: [docs/ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md](docs/ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md).
- Architecture records: [docs/ARCHITECTURE_MASTER.md](docs/ARCHITECTURE_MASTER.md), [docs/ARCHITECTURE_ROADMAP.md](docs/ARCHITECTURE_ROADMAP.md), [docs/MODULE_OWNERSHIP.md](docs/MODULE_OWNERSHIP.md).

Historical Windows/GUI and release validation items below remain historical and are not marked as completed by this architecture work.

## Latest task: no button, Kira understands + better coding (2026-11-13)
- `</>` removed; routing is automatic (see CHANGELOG 2026-11-13). Validate on Windows 11 with a real route: ordinary chat stays ordinary (greetings, 'what is a decorator?'); 'مدل دوبعدی رو حذف کن' starts a mission after the folder question and start confirmation; 'چرا آواتار دوبعدی قبل از VRM لود میشه؟' answers read-only with file names; an ambiguous 'این تابع رو درست کن' shows 'کیرا در حال فهمیدن…' then picks; speak a coding request by voice; check that code blocks look right in normal chat replies.
- Watch for false positives (normal talk routed to the agent) and false negatives (a real request answered as chat): the word lists are in `kira/chat_code.py`.

## Previous task: Ai1 Code autonomous agent (2026-11-12)
- Agent mode is built (see CHANGELOG 'Ai1 Code became an autonomous agent', ARCHITECTURE 'Ai1 Code mode'). Validate on Windows 11 with a real route: turn `</>` on, write a mission in plain words (no @), watch plan / steps / test logs, approve a `shell` command once and deny one, press Stop mid-run, open the delivered zip (name + report + no secrets), ask a plain question (read-only). Quality of weak local models (Qwen 4B) on multi-file missions is untested; an API route is recommended.
- Earlier same-day work follows.

## Earlier task: Ai1 Code inside Kira's chat (2026-11-12)
- Ai1 Code is now code mode of Kira's chat (`</>` button in her composer), not a menu item. See CHANGELOG 2026-11-12 (Ai1 Code moved into Kira's chat), ARCHITECTURE 'Ai1 Code mode', `kira/chat_code.py`, `kira/chat_code_ui.py`.
- Validation still needed on Windows 11: turn `</>` on in Kira's tab and pick a small project; ask with `@file`; request a change and check the Diff bubble + approve / reject links; approve and look for the `.ai1code.bak`; edit the file by hand before approving to see the stale refusal; try `/run Get-ChildItem` (confirmation dialog, output bubble, exit code) and the Stop button during a run; switch to Ren / Mika (button hidden, normal chat) and back while an answer is being written.
- Watch for: link clicks in the chat view (`setOpenLinks(False)` + `on_chat_link`), RTL look of the Diff bubble, the old `code_workspace_path` setting is reused as the project folder (`code_chat_on` is new).
- Not done: multi-file patches, test runner, Debugger, Git controls.

## Latest task: chat -> 3D body control (2026-11-12)
- Implemented `kira/body.py` + `window.kiraBody` in `assets/vrm/viewer.html` + wiring (`FaceAnimator.body` signal, `VrmView._body`, `ReplyMeta.body`, `MainWindow.body_active/run_body`, per-session `_body_done`). See CHANGELOG 2026-11-12 (chat controls Kira's 3D body).
- Validation still needed on Windows 11 with the real model: say "دستتو بیار بالا", "دست چپتو ببر بالا", "پشتتو کن", "برگرد", "خم شو", "تعظیم کن", "بشین", "پاشو", "دست به کمر", "دستاتو باز کن", "حالت عادی" and look at each pose. Angles are first estimates (arms/legs signs derived from the VRM normalized rig); adjust numbers in the `POSE` table of `viewer.html`. `window.kiraBodyState()` in the page shows active poses.
- Check the model really writes `[body:...]` tags (and the emotion tag first) with the routes you use; the rule-based reader of the user's message works without any model help.
- Watch for: sit/crouch height with this model's leg lengths, turn_back pivot (scene origin), arms through the body on `hands_on_hips`, hair/bust springs while turning.

## Current release preparation
- Ren and Mika portraits and full-body pictures were added (user-supplied). The chat page and floating companion now switch art with the active character (see 'Character art' below).
- Kira's original `assets/characters/kira.svg` remains unchanged.

## Latest task: character chat tabs (2026-11-11)
- Implemented per-character chat tabs/sessions, per-character SQLite history, character-themed chat styling, transparent Ren/Mika pictures. See PROJECT_CONTEXT 'Character chat tabs', ARCHITECTURE 'Character chat sessions'.
- Validation still needed on Windows 11 (the sandbox had no PySide6, so `tests/test_character_chats.py` GUI cases and the whole tab UI were NOT executed): run `python -m unittest tests.test_character_chats tests.test_gui_offscreen tests.test_chat_persistence`; then open all three tabs, send a message in each quickly, switch tabs while they answer, check ⏳/● marks, theme colours, Stop on one tab only, restart (history per tab), and Clear chat memory (only the visible character).
- Watch for: a Qt signal/slot issue in `SessionRelay`, layout of the tab strip in RTL, performance of the glow effects, `Muted` objects hiding a call that should reach a real widget.
- Older tests that assume one shared chat may need `character_id` arguments.

## Current task
Fix regression failures from `ProjectKira_261111_0603.zip`: batch-file CRLF packaging, stale requirements expectation, LeakGuard-aware streaming/persistence tests, and current GUI menu assertions. Linux CI is expected to validate portable tests; GUI offscreen and actual Windows runtime still require platform-specific verification.

## Current task history
Character specialization and generated portraits. The implementation is complete in source; verify the new portraits and role prompts in the Windows 11 UI. The earlier Ai1 Code phase 2 Windows validation remains outstanding.

## Branch
`new-main` (canonical architecture integration branch)

## Implemented in phase 2
- Code Agent can propose a complete replacement for the selected file only.
- Proposal parsing requires exact start/end markers, rejects empty output and enforces a 512 KiB model-output ceiling.
- Patch generation is blocked whenever the selected context contains redacted credentials.
- Workspace presents a read-only unified Diff and requires an explicit apply action.
- Apply is rejected if the file on disk or editor content changed after the proposal was created.
- Approved changes preserve a one-time `.ai1code.bak` backup and use a temporary sibling file followed by atomic replacement.
- Added tests for valid marker parsing and malformed/empty proposal rejection.

## What remains for user-side validation
1. Run the latest ZIP on Windows 11 and open Ai1 Code.
2. Select a small text/code file and ask for a simple one-file change.
3. Confirm the Diff is readable and rejecting the dialog leaves the file unchanged.
4. Generate another proposal, approve it, and confirm the file changes and the backup exists.
5. Modify the file externally after opening it; confirm stale Patch application is blocked.
6. Test PowerShell with a harmless read-only command and inspect output/exit code.
7. Capture any traceback or UI freeze. GUI/PySide6/PowerShell are not exercised by portable CI.

## Not implemented yet
- Multi-file coordinated patches and cross-file Diff.
- Automated test runner and test-result UI.
- Debugger and breakpoints.
- Git status/diff/commit controls.
- Windows runtime debugging based on the user's actual machine logs.


## Character specialization update
- Kira has a coding/software-development specialty prompt and directs project-file workflows to Ai1 Code without claiming tests or edits that did not happen.
- Mika specializes in medical information and health education with explicit no-diagnosis/no-prescribing boundaries, emergency escalation and privacy-aware handling. Chat history remains shared; profile-level medical-memory isolation is not implemented.
- Ren specializes in current news and intelligence analysis with date checks, independent-source comparison and fact/claim/opinion separation.
- Character specialties do not alter shared model routes, tools, permissions or safety policy.
- Restored Kira's original profile portrait by selecting the existing `assets/characters/kira.svg` asset, unchanged from the earlier releases. Ren and Mika portrait files were removed for this build; their profiles render without portraits until replacement artwork is added.
- Portable regression tests cover the specialty prompts. Windows GUI image rendering still needs a user-side check.


## Game detector self-identification fix
- Root cause: the generic large-foreground-window heuristic did not exclude Ai1's own process. Its full-size window could therefore trigger the game suggestion.
- Fix: `GameModeMonitor.poll()` now ignores `os.getpid()` before title/process hints and window-size heuristics.
- Regression test covers the `Project Kira 1 stable` window title, current process ID and full-screen geometry; it must emit no `game_detected` signal.


## 2026-11-11 native function calling and Game Mode follow-up
- Native Function Calling is implemented for OpenAI-compatible providers through OpenAICompatibleProvider.chat_with_tools() and HybridRouter.chat_with_tools().
- ToolAgent prefers native structured calls when a selected route supports them; unsupported routes retain the text-protocol fallback. Tool execution still passes through the existing registry and permission boundaries.
- Current native coverage: Groq, Mistral, OpenRouter and configured OpenAI-compatible endpoints. Current Ollama and Cloudflare adapters remain text-protocol only.
- Native tool-call requests are non-streaming; final responses remain streamed. Verify provider-specific schema compatibility and real tool calls on Windows/API accounts.
- Game detector now ignores the Ai1 process ID and known Ai1/Kira product window titles. Tests cover same-process title, mismatched-PID product title, and a positive large game window. Actual Windows 11 foreground-window/PID behavior still needs user-side validation.
- CI must run tests.test_native_function_calling and Python compile checks before release packaging.

- The Ai1/Kira window-identity predicate is isolated in kira/game_detection.py so its PID/title rules are exercised in portable CI independently of the Windows/PySide6 monitor integration.


## Stage 1: Game Mode self-detection validation
- Current source rejects Ai1's own PID and known Ai1/Kira window titles before game-name and large-window heuristics.
- Portable tests cover the current PID, the `Project Kira 1 stable` title with a mismatched PID, the `Ai1` title, and a positive unrelated game-window case.
- Added a required Windows CI job running `tests.test_game_detection` and `tests.test_game_mode` with PySide6/Qt offscreen. Release packaging is gated on that job.
- CI does not emulate the user's actual desktop session. A final interactive smoke test on the user's Windows 11 machine remains necessary to confirm its live title/PID behavior.

- First Windows CI attempt exposed a test-fixture issue: the positive large-window test called QApplication.primaryScreen() without an application instance. The fixture now initializes QApplication; the Windows job must be rerun before this stage is considered complete.


## Stage 2: Native Function Calling provider coverage
- OpenAI-compatible native tools already cover Google AI Studio/Gemini, Groq, Mistral, OpenRouter and custom compatible providers. Gemini uses Google's official OpenAI-compatible base URL.
- Added native Ollama `/api/chat` tool calling, including structured arguments and multi-round assistant/tool result messages.
- Ollama models that explicitly reject tool support return an unsupported signal; HybridRouter does not count that route as native-capable and can fall back to another native route or the existing text protocol.
- New offline tests cover Google/Gemini request shape, Ollama request/response parsing, tool-message round trips and unsupported-model fallback.
- The existing ToolAgent registry/permission/confirmation/Game Mode guard remains the only execution path.

- First Stage 2 CI run stopped at import time because the new Ollama round-trip test had invalid string escaping. The fixture now uses `json.dumps`; rerun the complete Windows-gated workflow before publishing this stage.


## Stage 3: Model Discovery and Route Manager
- Provider discovery and model registry were already implemented in the current branch for Gemini, Groq, Mistral, OpenRouter, Cloudflare and custom OpenAI-compatible endpoints; Ollama model discovery uses its own local scan.
- Verified Gemini's direct official model-list path and its pagination. Added tests that ensure non-chat models are filtered and the key is sent only in the header.
- Registration keeps every discovered model in API Details while activating only the provider default; additional models require explicit selection. Refresh marks vanished models unavailable but preserves their existing Routes.
- UI refresh is asynchronous and routes are created/disabled through the API Manager. Added source regression assertions for refresh and model toggle wiring.
- Gemini capability fields not exposed by the model-list API stay Unknown rather than being guessed.


## Stage 4: Persistent user-memory durability
- The app already stores settings and chat history outside the install folder. This stage closes a migration/backup gap: persona-memory JSON was not included in legacy migration or rolling backups, and evidence DB was backed up but not included in legacy migration detection/copy.
- `kira/storage.py` now detects, migrates and backs up persona memory and evidence-backed SQLite memory, preserving existing destination files and never deleting old source data.
- Added `tests/test_storage.py` for Windows data-directory resolution, explicit override, non-destructive legacy migration and rolling backup content.

- The first Stage 4 workflow run passed Windows and portable tests but the GitHub Release action returned 403 because the workflow did not explicitly declare `contents: write`. The workflow now grants that minimum release permission; rerun and verify the published asset before treating Stage 4 as delivered.

- Added the workflow YAML itself to the path filter so workflow permission/gate edits trigger CI. Added coverage for legacy folders containing only persona or evidence memory.

- The permission fix initially duplicated the existing `permissions` YAML key, causing GitHub to reject the workflow before jobs were created. The workflow now retains exactly one `permissions: contents: write` block; the next push must prove Windows tests, storage tests and release publishing all run.


## Stage 5: Character-specific long-term memory
- Implemented context-local memory scoping in `persona_memory.py`. Kira keeps the legacy JSON filename; Ren and Mika receive separate files.
- MainWindow now scopes prompt memory, observation, summary maintenance, Memory dialog operations and clear-chat memory handling to the active character.
- Kira's evidence-backed SQLite index is not queried or mutated while Ren/Mika are active. They use only their own JSON persona memory.
- Short-term chat history in `kira_memory.sqlite3` remains shared across profiles; the character prompts and Memory dialog must not claim otherwise.
- Added regression tests for memory isolation and voice/joke state isolation. Run the full Windows-gated release workflow before publishing.

- Stage 5 also extends Stage 4 storage handling to every character memory file. Kira's legacy path remains unchanged; Ren/Mika/custom profile files are included in migration and backups, with existing destination files preserved.
- Character memory scope is context-local and restored after nested calls. Memory dialog text and prompt labels use the selected profile. Short-term chat history is still shared.

- Follow-up hardening: Ren/Mika no longer receive a digest of Kira's shared historical chat and do not summarize the global chat database. Clearing shared chat resets voice/digest samples for all characters but leaves their facts/moments/habits intact. Kira alone resets the shared mood state.
- The existing Kira evidence DB may contain unattributed facts backfilled from pre-isolation shared chat; this cannot be safely split because legacy chat rows lack character IDs. New Ren/Mika messages are not written to that index.


## Character art on the chat page (2026-11-11)
- `characters.py`: every profile has `image` (portrait for the Character tab) and `avatar` (full-body picture for the chat page / floating companion). Kira's `avatar` is empty = her own animated PNG. `avatar_file()` resolves it safely (missing or escaping paths -> None -> Kira's art).
- `face.py`: `FaceAnimator.set_character_art(path|None)` fits the picture into the 832x1248 reference canvas (`avatar_art.layout`), rebuilds the warp tiles, bumps `art_serial` (views rebuild their tile cache), turns the Kira-only face overlays off and lowers the rig gain to 0.55 for other characters. `AvatarView(view="card"|"full")` follows `card_rect`/`full_rect`; non-Kira art is clipped to a rounded frame inset by a 24 px bleed so sway never shows an edge.
- `main.py`: `apply_character_art()` runs at start-up and on select / add / delete character. The portrait is cover-cropped instead of stretched (Kira's SVG already fits and is untouched).
- `companion.py`: the floating window adopts the new picture's proportions and keeps its height.
- Not done: blinking / lip-sync for Ren and Mika (needs per-character eye and mouth landmarks or separate layers). Qt parts were NOT run in the build sandbox (PySide6 missing); `tests.test_gui_offscreen.test_19b_...` must be run on Windows/CI and the result checked by eye on the real desktop.


## Kira coding-agent upgrades (2026-11-13)
- Added static AST module/import/symbol map, automatic Ruff/Pyflakes after Python edits, snapshot-based Diff and Git-style status/diff, independent review gate, and `.ai1/PROJECT_MEMORY.md` carried in project ZIPs.
- Planner / executor / reviewer use configured `deep` / `surface` / `reflection` Route roles with normal fallback.
- The prompt asks Kira to add focused tests for changed behavior where practical; arbitrary PowerShell still needs per-command approval, and project files are still edited on a copy.
- Automated tests and the interactive Windows UI were not run for this update.
- Voice silent on Windows: added winsound path for wav (`voice._NativeWavPlayer`, setting `voice_native_wav`). Needs a real-device check; if still silent, ask for the error text Kira shows and check the Windows volume mixer for the app.

- 2026-11-21 23:49 Iran: UI icons live in `assets/icons/*.svg` (Lucide, ISC) rendered with glow by `kira/ui_icons.py`; `stop` and mood faces remain code-drawn.

- 2026-11-22 03:03 Iran: UNSLOP leftovers done (self-sizing tables via fit_height, collapsed advanced switches in Character tab, scoped notes labels).

- 2026-11-22 03:20 Iran: audio playback = `_PcmPlayer` (QAudioSink, PCM wav only) in kira/voice.py; QMediaPlayer / QSoundEffect / winsound removed. Needs a listening test on Windows.

- 2026-11-22 03:26 Iran: speech engine is switchable (settings `tts_engine`: piper | kitten; Kitten English-only, Persian sentences always Piper). See kira/voice.py `_use_kitten` / `_synth_kitten`.

- 2026-11-22 03:37 Iran: Voice tab = mode card (realtime/local) + mic/output cards + collapsed advanced; setting `gemini_voice`.

## Latest task: Gemini Live visual companion (Task 3, 2026-11-23)

- Extend the existing Gemini Live audio WebSocket with video frames from the selected full monitor. The active output is selected explicitly, or follows the monitor containing the foreground window in automatic mode.
- `AttachmentsVisionController` checks manual Live Desktop Vision/Game Mode enablement and revalidates foreground identity/privacy before every send. It samples meaningful visual changes only; the Gemini worker accepts no more than one JPEG/second into a one-frame RAM queue.
- `RuntimeVoiceMixin` provides the readiness/send/clear bridge. Audio and video sends are serialized on the same asyncio lock/session. Screen video is not written to disk or attached to ordinary chat.
- Stop, source disable and privacy rejection clear queued frames. The voice prompt instructs the companion to make useful, restrained observations and never claim unseen visibility.
- Added tests: `tests/test_gemini_live.py` (JPEG/rate gate), `tests/test_desktop_capture.py` (full-monitor capture tied to current HWND/PID), and `tests/test_gemini_live_video_wiring.py` (cross-controller contract).
- Validation: source changes are inspected through GitHub. No Python test, import, Qt/Windows capture, live Google API call, audio/video sync test or GitHub Actions run is claimed. Full monitor is visible only while the user explicitly enables a visual source; blocked/unidentified foreground windows fail closed. The uploaded task PDF contains detailed Tasks 1–2, not a separate Task 3 specification; implementation follows the previously agreed Gemini Live + visual companion scope.

## ToolAgent desktop safety and discovery — handoff (2026-11-24)
- Keyboard shortcuts now use explicit allowlists: Ctrl+Shift permits navigation/selection only; Alt permits navigation/switching only. Alt+letter and Ctrl+Shift+letter combinations (including Q/W) are denied. Existing Win shortcuts and plain keys are unchanged.
- ToolAgent holds the opening sentence while checking for an unsupported access-denial claim, then streams normally. When an opening denial is detected, the remaining text stays buffered until the retry decision; a full-local-catalog retry discards it. If the call fails or no retry is eligible, buffered partial text is preserved.
- windows_control_info now returns a compact paginated index by default. Use its exact `name` argument for full purpose, parameters, permission, backend and confirmation gate. Invalid offset/limit/recent values fall back safely instead of raising.
- Added regression tests for the narrowed shortcut policy, denial-output buffering and inventory parsing/details.
- Validation in this source-only environment: changes and diffs inspected; Python imports and unittest execution have not been run.

## DeepSeek Reverse API hardening — handoff (2026-11-24)
- Fixes the two session-store test failures by replacing the fake `encrypted:` prefix with a reversible base64 test cipher; the assertions now verify that cookie/session values are not visible in the persisted test file.
- Transport streaming keeps a 512-character mutable tail uncommitted and emits only text confirmed by the common prefix of successive DOM snapshots. This prevents replaying the full cumulative answer after trailing Markdown/code-block re-renders; edits to already committed text cannot be represented by the current append-only transport contract.
- If a response has started before the Route deadline, the transport flushes the available partial answer and returns normally rather than raising a timeout after already yielding content (which could trigger router failover and duplicate output).
- Completion checks accessible English/Persian Stop controls and composer disabled state; when the site exposes no detectable Stop control, it waits for a 5-second idle interval rather than treating a 750 ms pause as completion.
- After a response, refreshed Playwright cookies and local storage plus current-origin sessionStorage are re-encrypted and persisted. Other origins' sessionStorage entries are retained.
- `_cancel` is not cleared at stream entry. A cancellation set immediately before stream startup remains observable; the flag is cleared only during final cleanup.
- Files changed: `kira/reverse_api/deepseek_transport.py`, `tests/test_deepseek_session.py`, `tests/test_deepseek_transport.py`, and repository-level changelog/architecture/context handoffs.
- Validation: source and test changes were inspected through GitHub. Python tests, browser automation against the live DeepSeek site, token-rotation behavior, and Windows runtime remain unverified; no GitHub Actions were run.

- Release metadata: `VERSION=1.2.1`; `kira/build_info.py` stamped for 2026-11-24 12:03 Asia/Tehran with the detected developer `ChatGPT`; the matching `1.2.1` Changelog entry is present.


## ToolAgent import crash — handoff (2026-11-24)
- Fixed the missing closing parenthesis in `_ACCESS_DENIAL_RX` in `kira/tools/agent.py`. The outer non-capturing regex group now closes correctly, preventing `re.PatternError` during module import.
- Added `tests/test_tool_agent_import.py`, which imports `kira.tools.agent` inside the test body and asserts the `ToolAgent` class is exported. Because the import happens during test execution (not module collection), a regression becomes a normal focused test failure.
- The critical import-crash fix was followed by the 1.2.3 ToolAgent safety/discovery update below, which completes the shortcut policy, streamed denial buffering and info_text validation/compact catalog items.
- Version metadata: `1.2.2`, build stamp `2026-11-24 12:07` Asia/Tehran, developer `ChatGPT`.
- Validation: corrected regex compilation was checked with Python's `re` module. Full package import, repository test and Windows/PySide6 runtime have not been executed in this environment.

## Emotion expansion (2026-11-27 04:50 Iran time)
- New user states: bored, achievement, hurt, gaming (mood.py regexes, runtime USER_EFFECTS, parser tags, director hint).
- 14 formerly trigger-less emotions now reachable locally: side effects of praise/flirt/thanks, FEEDBACK_EMOTIONS, absence ladder (45m bored, 6h lonely/affectionate, 24h nostalgic). `disgusted` stays model-tag only.
- Up to 3 blended emotions in on_reply (runtime + legacy); avatar still shows 2.
- New event vision_unclear fired when the detail retry fails.
- Fix: model-read signals no longer double-count familiarity.
- Tests: tests/test_emotion_expansion.py. Known pre-existing failures: test_emotion_director streamed tag, test_emotional_runtime topic query, test_vision_pipeline OCR.

## TASK-019 — time-based emotional decay (2026-11-30)

Added a regression for the fresh Python-loaded epoch shape (zero timestamp, empty emotion/behavior maps, otherwise default state): the first anchor must not grant a full interval of energy recovery, and baseline behaviors are materialized.
- Working branch: `new-main` (per mandatory tracker rule; no task branch created).
- Audited existing implementation: `EmotionalState.updated_at` provides elapsed-time tracking and exponential half-life decay already applies to emotion values and behavior baselines. TASK-019 retains shared decay settings; per-character profiles remain TASK-020.
- Fixed energy recovery overflow in `rust/emotional_engine/src/emotional_engine/transitions.rs`: saturate at 100 before multiplying elapsed time by recovery rate.
- Added regression tests in `rust/emotional_engine/src/emotional_engine/tests.rs` for monotonic decay, behavior baseline recovery, zero elapsed stability, and extreme finite elapsed time. Follow-up static review increased the long-horizon decay loop from 24 to 40 intervals because 24 intervals did not decay `gentle` below the 0.8 visibility threshold; the extreme-time case now also asserts relationship tension remains finite and saturates at zero.
- Fixed an epoch edge case: `updated_at == 0` previously suppressed decay for an initialized engine created at Unix epoch. The sentinel now applies only to the complete pristine default state at timestamp zero; initialized/restored epoch states continue to accrue elapsed time even when one or both maps are empty. The sentinel now recognizes only the complete pristine default state; empty maps alone no longer suppress elapsed processing for restored energy/relationship state. Regression tests cover both active emotions with an empty behavior map and energy/relationship recovery with both maps empty. Static review also corrected duplicate/missing `#[test]` attributes.
- Verification pending: `cargo test`, `cargo fmt --check`, Clippy, PyO3 build/import and Windows runtime have not been run in this remote GitHub-only environment.
- Status: in progress; do not mark done until native acceptance checks pass.


## Native Rust behavior decision migration (2026-11-30)
- Added `rust/emotional_engine/src/behavior.rs` for native delivery scoring, sensitive-context detection, safety overrides, mode/energy/relationship adjustments, stable tie-breaking, secondary tendencies and initiative normalization.
- Exposed character-scoped decisions through PyO3, `RustSelfAwarenessShadow` and `RustMoodShadowIntegration`; behavior calls require an active Rust-authoritative character and reject cross-character input.
- Reduced `kira/character/decision.py` to prompt wording and DTO formatting. Removed the Python neutral-decision fallback from `kira/mood.py`; Rust decision failures now propagate.
- Updated `rust/ARCHITECTURE.md` and `rust/PYTHON_BRIDGE.md` to document the behavior boundary and current owner-approved source cutover.
- Four Rust regression tests are authored. No tests, cargo check, formatting, Clippy, PyO3 build/import, Windows runtime or GitHub Actions were executed under the active verification waiver.
- Remaining: source audit of other Python emotion/behavior policy modules and eventual runtime acceptance after the owner reopens verification.


## TASK-020 — per-character emotional decay profiles (2026-11-30)

- Working branch: `new-main`; no new branch or PR created.
- Added `emotion_library/reactions.json` top-level profiles: Kira 0.8, Ren 1.0, Mika 1.4. The native Rust `decay_rate` multiplies decay speed (equivalent to dividing both shared emotion/behavior half-lives by the rate).
- `Library._add_reactions` loads the profiles; `rust_policy.build_runtime_kwargs` projects the exact character's rate into the PyO3 `EmotionalEngine.with_config` call. Unknown IDs retain native default 1.0.
- Normal sidecar restore and interrupted-authority recovery reapply the current profile over a previously persisted runtime config, preventing stale snapshots from silently discarding current character policy.
- Added loader, registration-bridge, aggregate-restore and durable-sidecar-restore Python tests; added native Rust regression for distinct recovery rates and snapshot config preservation.
- Prompt path audit completed: `kira/mood.py::_build_block` -> `_rust_authoritative_snapshot` -> `RustMoodShadowIntegration.authoritative_snapshot` -> `RustSelfAwarenessShadow.production_snapshot` -> native `view_json(character_id, now)` advances and returns the owner-scoped decayed state used in prompt guidance.
- Verification remains pending: local repository clone failed because github.com DNS is unavailable; no cargo/pytest tests or GitHub Actions have been run.


## TASK-020 — reactions.json integration follow-up (2026-11-30)

- Corrected profile ownership to match tracker scope: per-character `decay_rate` now lives in top-level `character_decay_profiles` in `emotion_library/reactions.json`, not in shared `rules.json`.
- `kira/emotion/library.py` loads profile metadata from the reactions document into `Library.character_decay_profiles`; `kira/emotion/rust_policy.py` consumes it by exact character ID and validates rates before producing Rust half-life settings.
- Shared decay policy remains in `rules.json`. Rust aggregate snapshots serialize and restore `runtime_config_json`, preserving the character's configured decay profile across restart.
- Loader-backed tests now exercise actual library loading and character-specific half-life projection. Not executed yet.
- Prompt builder audit: the prompt mood block requests the current Rust-authoritative snapshot, which advances the selected character aggregate before formatting prompt guidance.


## TASK-019/020 — native decay-rate wiring and regression (2026-11-30)

- Current native config uses `RuntimeConfig.decay_rate` (validated 0.1–4.0, default 1.0); transitions divide emotion/behavior half-lives by this rate. Older serialized configs default the missing field to 1.0.
- `reactions.json` top-level `character_decay_profiles` is loaded into `Library.character_decay_profiles`; `build_runtime_kwargs` passes the selected character's `decay_rate` into PyO3 `EmotionalEngine.with_config`. Unknown IDs omit the override and retain native default.
- Python regression covers real emotion-library loading and the registration bridge for Kira/Mika. Rust regression covers different decay curves and config preservation through state/config snapshot restore.
- Updated 15 direct Rust test constructor invocations to include the neutral default for the new argument. Added the new native regression.
- Prompt path remains Rust-authoritative: prompt build -> owner-scoped snapshot -> native view/advance -> prompt formatting.
- Verification attempt: Git clone failed because github.com DNS is unavailable in this execution environment. No cargo or pytest tests were executed; GitHub Actions were not used. TASK-019 and TASK-020 remain in progress pending real test execution.


## TASK-020 — durable profile reapplication on restore (2026-11-30)

- Found and fixed a persistence bug: restoring an existing aggregate previously restored its stored old `runtime_config_json`, silently discarding the newly configured `reactions.json` profile.
- `RustSelfAwarenessShadow.restore` / `restore_snapshot_json` now optionally accept the current emotion library and inject the current character's validated runtime config into the aggregate snapshot before Rust performs the authoritative restore.
- Normal sidecar restore receives `runtime.library`; interrupted-authority recovery loads the canonical `Library` and applies the selected profile before read-back. Snapshot emotional state, learning, memories and identity continue through the native validator.
- Added a Python regression test for reapplying Mika's 1.4 profile over a persisted 1.0 config.
- No tests executed: GitHub DNS is unavailable in the local execution environment, and GitHub Actions remain unused.


## TASK-020 restore path tests

- Added Python tests for the current profile overriding stale persisted runtime config through both direct aggregate restore and durable sidecar restore, not only initial registration.
- Updated emotion-library documentation to describe profile reapplication on restore.
- Static test inventory: 9 Python decay-profile tests; 45 Rust emotional-engine tests plus two helpers. Neither suite has been executed in this environment.


## TASK-019 numerical edge follow-up

- Replaced effective-half-life division with direct exponent scaling `(elapsed / half_life) * decay_rate` for emotion, behavior and momentum decay. This avoids an effective half-life underflowing to zero for valid subnormal positive half-lives at rate 4.0.
- Added a Rust regression for zero-elapsed stability at the smallest positive f64 half-life and maximum decay rate.
- Static count: 45 Rust tests plus two helpers in the emotional-engine test module. No test execution has occurred.


## TASK-022 — silent retry implementation (2026-11-30)
- Working branch: `new-main` (no branch created).
- Added `kira/retry_utils.py` with maximum two retries (250ms, 500ms), transient classification and cancellation-aware waits.
- Wired sentence-level TTS synthesis worker to retry transient failures before surfacing failure.
- Added `tests/test_retry_utils.py` coverage for retry count, delays, classification and permanent failures. LLM retry is wired for non-streaming chat and native tool-call execution; streaming responses are not replayed.
- Tests authored but not run; remote environment cannot execute Python application/tests.

## TASK-021 — Hana — 2026-11-30
- Changed: `kira/route_policy.py`, `kira/hybrid_ai.py`, `kira/vision_pipeline.py`, `kira/vision_provider.py`, `kira/ui/workers.py`, `kira/tools/agent.py`, `tests/test_task_based_model_routing.py`, `tests/test_vision_provider.py`, `tests/test_vision_routing.py`, `tests/test_router_routes.py`, `docs/ROUTE_MANAGER_GUIDE.md`, `rust/PROJECT_TRACKER.md`.
- Routing: fast surface tier prefers Qwen 2.5 3B then Gemini Flash Lite; deep/tool tier prefers Gemini 4 Hydrogen then Gemini 3.8 Flash; OCR/detail vision requests use the heavy tier.
- Safety: text roles retain provider/model allowlists; surface/deep Vision accepts Google routes or custom providers explicitly marked `vision_enabled`. The central route policy filters every candidate through the Vision-capability check before initial selection or failover; `local_only`, cooldown/eligibility and explicit global manual route behavior remain enforced. Reflection/memory role allowlists are unchanged.
- Tests authored/updated: `python -m pytest tests/test_task_based_model_routing.py tests/test_vision_provider.py tests/test_vision_routing.py tests/test_router_routes.py` (not run; owner verification waiver remains active).
- Bridge/schema: no provider schema or dependency changes.
- Follow-up audit fixed a real integration gap: surface/deep text allowlists had been filtering Gemini before the Vision-only Google gate; modality routing now bypasses only those text allowlists, never `local_only`, and retains reflection/memory restrictions. Heavy Vision ignores role-specific text-route preferences so fast surface routes cannot suppress escalation; the global manual route remains authoritative. Added router-level regressions for heavy Hydrogen/3.8 ordering, manual override, surface/deep text-preference escalation, local-only blocking and preservation of the selected Vision route across nested deep tool scopes, Hydrogen → 3.8 → other-Gemini failover order, and retained reflection provider restrictions; updated stale Vision test doubles to accept the `heavy` keyword.
- Additional audit found `supports_vision` was accepted by `RoutePolicyEngine.select` but never applied. Fixed this so every Vision failover candidate must independently support images; explicitly opted-in custom Vision providers (`vision_enabled=true`) are supported without opening text-only custom routes. Added three policy regressions plus one router integration regression. Updated the Route Manager guide and tracker. A final capability guard also keeps text-embedding endpoints excluded even when the provider-level Vision opt-in is enabled; regression added. Added a benchmark unit regression confirming TTFT is measured from the first non-empty chunk and returned alongside total latency.
- Pending: execute the focused tests and measure real TTFT on configured fast/heavy routes; verify Windows runtime behavior. Existing Benchmark UI already records `first_token_ms` for serial, same-prompt/same-token-limit comparisons; no live measurements were produced here.

- Follow-up hardening: TTS retry backoff now checks session-generation cancellation through a predicate; regression coverage added for cancellation during wait. This was reviewed statically, not executed.

- Retry/failover audit hardening: HTTP 429 is no longer immediately retried (provider cooldown/Retry-After owns recovery). Provider errors can independently mark same-target retry safety; Google endpoint errors remain eligible for alternate-route failover but are never replayed against the same target because failed requests may consume daily quota. Added regression coverage for 429 and same-target safety. Tests remain unexecuted.

- Additional integration audit: provider-level regression coverage now verifies Google failures remain failover-eligible while same-target retries are disabled. Local TTS retry classification now includes `subprocess.TimeoutExpired`, covering Piper process timeouts without retrying permanent model/configuration errors. Corresponding tests added; execution remains pending.

- Retry cancellation hardening: `_cancelled` now accepts `threading.Event`-style objects, predicates, and boolean flags; added regressions for `True` (abort before operation) and `False` (allow operation). Static review only; runtime test execution remains pending.


## TASK-023 — Per-character TTS bridge (2026-11-30)
- Working branch: `new-main`; no branch created.
- Added `kira/tts_bridge.py` with the unified `get_speakers()` / `speak(text, character_id, emotion)` contract, per-character backend and voice routing, local Speaker adapter, and callable adapter for cloud/plugin SDKs.
- Integrated the bridge into `VoiceApplicationService`; exposed cloud backend registration, default-backend switching, profile updates and speaker discovery.
- Registered Piper and Kitten as separate local backends. Extended `Speaker` sessions and streamed local speech with explicit character identity, selected voice and emotion. Persian/Arabic input on Kitten profiles routes to Piper.
- Updated runtime/session speech call sites and voice port/service protocols to carry explicit character IDs.
- Added tests: `tests/test_tts_bridge.py`; extended `tests/test_voice_application.py` and `tests/test_voice_tts.py` for routing, cloud adapter callbacks, speaker discovery, backend switching, validation rollback, character isolation, engine selection and emotion normalization.
- Tests were not run: this environment has GitHub repository access but no checked-out project/runtime, and GitHub Actions execution is prohibited by project rules. No pass claim is made.
- Remaining: connect a concrete cloud TTS provider/plugin to the callable adapter, complete integration review, then run focused Python tests and Windows audio acceptance locally. TASK-023 remains in progress.


- TASK-023 follow-up: Piper and Kitten are separate backend IDs; Kitten discovery lists pico/nano/mini without loading models. The composition factory accepts cloud/plugin backend injection, and service registration uses the shared interface.
- Preserved the global settings reference while applying per-character voice-rate/volume snapshots; voice-profile updates are mirrored into the active Speaker settings snapshot. Direct and streamed UI speech calls carry explicit character IDs.
- Static review fixed Kitten-to-Piper Persian fallback, scalar emotion normalization, malformed profile handling/rollback and stream cancellation reset. No tests executed.

- Cloud streaming follow-up: backends without streaming support buffer the accumulated response and call their unified `speak` method once at completion; cancellation/direct speech clears pending buffered text, and backend exceptions are contained and reported. Added a regression test for single final cloud synthesis; not executed.

- Character lifecycle: character creation initializes `character_tts_profiles[cid]`; deletion removes the mapping; existing character preference saves preserve engine/voice settings. Regression tests were added for initialization, cleanup and preservation.

- Final TASK-023 test additions cover local stream-session character identity and cloud single-shot buffering; tests remain unexecuted in the remote-only environment.


## TASK-024 — Disk-space guard and one-click rollback (2026-11-30)
- Working branch: new-main; no branch created.
- update_kira.bat now checks target-drive free space before Git fetch/stash/checkout and aborts below 1 GiB. After fetching, it extracts the backup helper from origin/new-main and creates a timestamped pre-update snapshot before applying any files.
- scripts/backup_update.ps1 snapshots tracked executable/configuration files, validates estimated snapshot capacity with a 512 MiB free-space margin, records the previous Git commit/branch and publishes the latest pointer only after the snapshot is complete.
- Added rollback.bat and scripts/rollback_update.ps1. Rollback verifies snapshot integrity, refuses to reset when the branch differs or post-update working-tree/index changes exist, restores the previous commit and copies the saved executable/configuration files back.
- Added backup_prev/ to .gitignore. Ignored user data, secrets, virtual environments and model caches are excluded from snapshots.
- Not executed: no Windows CMD/PowerShell runtime is available in this GitHub-only environment; no low-disk simulation or end-to-end rollback was run. TASK-024 remains in progress until Windows acceptance checks are completed.

- Final TASK-023 review fixes: live settings replacement now refreshes the bridge's complete character profile map (including removed profiles), parameterless `get_speakers()` resolves the active character, and late cloud-backend registration activates a matching configured `tts_engine`. Added regression tests for these cases.

- Fixed local engine selection precedence: `Speaker` now honors `default_tts_backend` before legacy `tts_engine`, preventing the bridge from selecting Kitten while local synthesis silently runs Piper. Added a regression test for conflicting settings; not executed.

- Live UI settings integration: `VoiceApplicationService` now refreshes routing from the mutable settings object before speaker discovery, direct speech and stream reset. Routing/model keys are synchronized into Speaker's isolated character snapshot without overwriting per-character rate/volume. The voice settings UI only overrides a plugin/cloud default when the user actually changes the local engine selection. Added a regression test; not executed.

- TASK-023 stream lifecycle hardening tests added: canceling buffered cloud speech discards it without synthesis; switching a stream from a cloud-mapped character to local Kira discards the cloud buffer and finalizes the local stream. Corrected the test expectation against the Speaker fake's stream contract. Tests are not run.
- Cloud provider boundary: this repository contains no concrete third-party cloud TTS SDK implementation. The bridge exposes `CallableTTSBackend` plus registration/injection so plugins can provide an SDK adapter without core coupling; do not claim a real cloud vendor integration exists.


## TASK-024 — completion handoff (2026-11-30)
- Updated `scripts/backup_update.ps1` to snapshot tracked `.bat`/`.ps1` files and initialize `UPDATED_COMMIT.txt` / `PRE_UPDATE_STASH.txt` metadata.
- Updated `update_kira.bat` to record the stash object created for local tracked edits and the exact post-update HEAD after fast-forward/checkout.
- Updated `scripts/rollback_update.ps1` to validate snapshot payload count excluding metadata, require the expected post-update HEAD before reset, refuse to discard any later commit, and report the preserved stash SHA without applying it automatically.
- Updated `rust/PROJECT_TRACKER.md`: TASK-024 implementation marked complete. No dependency or bridge/schema changes.
- Not run: Windows CMD/PowerShell acceptance tests, low-disk simulation, end-to-end update/rollback. Owner will perform these checks.


## TASK-022 — first-token retry safety follow-up (2026-11-30)
- Changed: kira/hybrid_ai.py, kira/retry_utils.py, kira/tools/agent.py, tests/test_streaming.py, tests/test_retry_utils.py, tests/test_tool_agent_denial_buffer.py.
- Streaming now retries a transient startup failure on the same route only until the first non-empty provider chunk is received. The existing retry cap/backoff (2 retries; 250 ms then 500 ms) and cancellation-aware wait are reused; retry telemetry increments the request metric.
- Provider same-target safety is honored: Google LLM endpoints that may charge quota for failed requests are not retried against the same endpoint. The router can still fail over to another eligible route before content is emitted.
- The partial-output guard now keys off receipt of the first raw provider chunk, not the visible parts buffer. This prevents replay when LeakGuard is still buffering an initial chunk. After the first chunk, the route is neither retried nor failed over.
- Native function-call retries return one final structured result before ToolAgent dispatches tools; interrupted streamed tool syntax remains rejected. Regression coverage added for startup recovery and no retry after partial output.
- Not run: Python tests, due to no local checkout/runtime in this environment. GitHub Actions were not used.

## TASK-023 — concrete Gemini Cloud TTS integration (2026-11-30)
- Added: kira/gemini_tts.py, tests/test_gemini_tts.py.
- Changed: kira/app/voice_application.py, kira/voice.py, kira/settings_schema.py, kira/ui/pages/voice_page.py, kira/ui/main_window_voice_settings.py, tests/test_voice_application.py, tests/test_voice_tts.py.
- Added a real Google Gemini TTS adapter (gemini_cloud) using the existing google-genai dependency. It reuses the selected Google AI connection (gemini_live_provider) and reads its API key at synthesis time; credentials are not copied to character profiles.
- Default model: gemini-2.5-flash-preview-tts (gemini_tts_model). Voice inventory is exposed through the TTS bridge. Default character voices: Kira/Kore, Ren/Charon, Mika/Aoede; an explicit per-character voice ID overrides the default.
- Added a selectable global default backend in Voice settings. Existing per-character TTS profiles still take precedence over the global default.
- Cloud synthesis runs on Speaker's background sentence worker, validates WAV output and sends it through the existing Qt playback/lip-sync queue. Generated temporary audio is owned and cleaned up by Speaker. Cloud stream replies are synthesized once after final text; cancellation clears pending text.
- Emotion labels map to cloud delivery-style instructions. Added adapter, voice routing, selector and Speaker worker regression coverage.
- Not run: focused pytest suite, live Google API call, and Windows playback acceptance. TASK-023 remains in progress until those runtime checks pass.

- Audio-format/error audit: Gemini Developer API's default TTS payload is raw mono 16-bit PCM (24 kHz), not a WAV container. The adapter now wraps PCM in a WAV header before Speaker validation/playback. TTS retries are restricted to transient 5xx/408/425 and transport timeout/connection failures; permanent API and malformed-payload errors are not retried.

- Tool execution replay guard: the ToolAgent's full-catalog retry now runs only when all returned tool statuses are `unknown_tool`. A successful `windows_control_info` call no longer triggers a second `_run_once`; regression added in tests/test_tool_agent_denial_buffer.py.


## High-risk audit remediation — 2026-11-30

- Restored the full RustMoodShadowIntegration facade after the latest new-main commit replaced it with the retired legacy adapter; preserved the existing authority-marker API.
- Fixed classification lock ordering by completing mood character-scope bootstrap before acquiring the integration character lock.
- Changed idle per-character lock retention to weak references and added regression coverage for collection.
- Made SQLite corruption recovery restore the original database and journal/WAL/SHM sidecars if the replacement rebuild fails; added a failure-path regression.
- Added a manual-only core safety workflow. It is not automatically triggered, to preserve the repository owner's Actions quota.
- Added tests/test_sqlite_architecture.py coverage for database recovery rollback and tests/test_rust_integration_lock_safety.py coverage for lock ordering and idle lock cleanup.
- Verification status: source and test changes are committed; local tests, native build and GitHub Actions have not been run.

## Update report remediation — 2026-11-30

- Working branch: `new-main`; no branch created.
- Item 1: removed the stale `RelationshipEngine` import/export from `kira/character/__init__.py`. The Python relationship module had already been retired; Rust remains authoritative. Updated the release allowlist to remove the deleted module.
- Replaced the obsolete Python relationship-engine unit tests (which imported the deleted module) with package-import regression coverage; native relationship behavior remains in the Rust implementation.
- Item 2: removed `activate.bat` dependence from `install.bat`. After venv creation, every install/setup command now invokes `.venv\Scripts\python.exe` explicitly and checks for Python 3.11/3.12 before proceeding. Added installer regression coverage.
- Item 3: changed the Transformers constraint from yanked `4.57.0` to `4.57.6`, matching the exact requirement of `qwen-asr 0.0.6`. Added a narrowly scoped pip-check exception for only the known intentionally omitted PyTorch/vocoder dependencies declared by `kittenml 0.9.8`; all other dependency errors still fail installation. Integrated the check in both the transactional installer and local voice resolver. Added `kira/dependency_health.py` to the release allowlist.
- Item 4: rollback now restores the active `Scripts` directory without deleting the currently running `sys.executable`; newly created scripts are removed and saved scripts restored. Added regression coverage.
- Item 5: `scripts/build_rust_extension.bat` now locates Visual Studio Build Tools via `vswhere`, initializes `VsDevCmd.bat`, validates Rust 1.85+ and Python 3.11/3.12, and installs maturin into the selected Kira environment when missing. `update_kira.bat` now reports the actual MSVC/Windows SDK prerequisite.
- Release packaging follow-up: the allowlist and required-file contract now include `kira/setup_manager.py`, `kira/ollama_setup_state.py`, `kira/vision_ocr.py`, `kira/vision_ocr_runtime.py`, and `kira/vision_ocr_tesseract.py`; the installer invokes these setup paths, so omitting them from the source ZIP would break OCR/Ollama setup even after the import fix.
- Items 6–8: OCR engine/language installation remains consent-gated and was not forced. The Ollama setup import failure shares the fixed stale character-package import; interactive Ollama setup still needs to be rerun on the user's Windows machine. The Persian TTS smoke test was already successful in the supplied report.
- Changed files: `kira/character/__init__.py`, `install.bat`, `tests/test_installer_scripts.py`, `constraints.txt`, `kira/dependency_health.py`, `install_deps.py`, `kira/local_voice.py`, `tests/test_dependency_installation.py`, `tests/test_relationship_engine.py`, `scripts/build_rust_extension.bat`, `tests/test_release_package.py`, `scripts/release-allowlist.json`, `scripts/release_manifest.py`, `update_kira.bat`.
- Added regression tests for interpreter selection, dependency constraints, intentional KittenML omissions, rollback of the active interpreter, Rust build prerequisites, and release allowlist inventory.
- Verification: six focused assertions passed in an isolated Python simulation of the dependency matcher and rollback behavior. The repository's Python test modules and Windows batch script were not executed in this remote-only environment. Rust/MSVC build and native OCR/Ollama setup remain pending on Windows.
- GitHub Actions runs automatically triggered by pushes failed in unrelated existing areas: missing PySide6 in session tests, missing `kira.emotion.runtime` / `libEGL.so.1` and a Persian pronunciation expectation mismatch in voice tests, plus a news-feed test expecting one item but receiving twenty. These failures do not exercise the installer/dependency/rollback changes; they remain separate follow-up work.



- Test-suite scope note: the pre-existing tests/test_rust_runtime_integration.py targets a retired integration API and is excluded from the new manual workflow. Current lock-order and weak-lock behavior is covered by tests/test_rust_integration_lock_safety.py; migration of the legacy module remains separate.


## CI follow-up fixes — 2026-11-30

- Fixed the emergency SQLite spool overflow regression: the 500-row limit applies to the in-memory cache only, not the durable disk spool. The spool previously rejected writes once the combined spool/cache count hit the cache limit, dropping queued writes after the first cached row under the regression scenario.
- Updated the legacy-schema migration contract test to assert the current schema version (2), including the receipt table introduced for idempotent spool replay.
- CI still reports a broader set of unrelated failures across UI architecture, persistence migration rollback, provider/application wiring, and release/portable tests; those have not yet been resolved or verified. Do not treat this branch as green.


## Persistence spool callback fix (2026-11-30)
- `sqlite_repository.py` now passes a dynamic transaction-boundary callback to `SqlitePendingMessageQueue`, rather than the bound `_db` method captured during initialization. This ensures replacing/instrumenting `_db` affects both message writes and queue flushes consistently.
- Commit: `1710d92` (`fix(chat): keep pending queue transaction boundary dynamic`).
- The prior CI failure (507 expected pending rows, only 1 observed) is explained by the queue flushing via a captured original `_db` during each subsequent message add; this fix addresses that injection seam. Await CI confirmation; not yet verified.


## Legacy learning import compatibility fix — 2026-11-30
- Working branch: `new-main`; no branch created.
- Changed: `rust/emotional_engine/src/legacy_import.rs`.
- Legacy learned trait values that exceed the current native learning band are now clamped to the nearest permitted value using `LearningPolicy::default().max_offset`; the importer no longer rejects the entire migration for this compatibility difference.
- Added regression coverage for upper/lower band overflow and successful `LearningState::restore_json` validation of the migrated payload.
- Updated: `rust/PROJECT_TRACKER.md`.
- Not run: `cargo fmt`, focused Rust tests, `cargo test`, Clippy, PyO3 build/import, and Windows runtime acceptance. No GitHub Actions workflow was triggered.
- Kode shell Stop and command timeout now produce explicit user-facing terminal messages; command errors remain visible.
## Gemini grounding, query rewrite and Snipping Tool fix — handoff (2026-12-02)
- Branch: new-main; no new branch or GitHub Actions workflow.
- `kira/websearch.py`: removed the fixed `gemini-flash-latest` default; the manually selected Google Route (`manual_route_id`) is attempted first, then the default Route (`default_route_id`), then remaining configured Google Routes in priority order. Disabled routes/providers are skipped and duplicate API keys are collapsed. The grounding chain excludes Gemini 2.5 Flash/Flash-Lite; supported Gemini Flash candidates and model-specific 403/404 handling remain.
- On successful Google grounding, Gemini forms the concise query and invokes native Google Search in one request (no separate rewrite round-trip). A separate Gemini rewrite is deferred for non-quota failures and exact-phrase fallback; after HTTP 429, the active request uses its already prepared safe query and does not make another Gemini rewrite call.
- Gemini Search uses the native `generateContent` endpoint with the REST `googleSearch` tool field. `gemini_trace.jsonl` records query-rewrite, text-grounding and image-grounding request/response events (operation, model, attempt, status_code, full Google error object up to 3,500 characters with API-key redaction). Quota events also carry Route ID, a non-reversible key fingerprint and cooldown duration; prompts and search terms are not logged.
- kira/game_detection.py identifies Snipping Tool / Screen Sketch executable and title variants; GameModeMonitor.poll() excludes them before its large-window heuristic. The settings diagnostic order still reflects Gemini → Tavily → DuckDuckGo.
- Regression tests updated/added: tests/test_gemini_trace.py, tests/test_web_search_application.py, tests/test_web_search_worker.py, tests/test_websearch.py, tests/test_game_detection.py, tests/test_game_mode.py.
- Validation: the historical test record above is unchanged; quota-backoff test status is recorded in the next handoff entry below. No GitHub Actions workflow was run.

## Chat composer Eye Vision shortcut — 2026-12-02
- On `new-main`, the Eye Mode toggle (`game_mode_btn`) now occupies the former attachment-button slot beside the message editor. It remains wired to `set_game_mode` and the Eye Vision settings page; active state is visually highlighted with a scoped cyan/violet glass style and the tooltip reports the state.
- The visible attachment button was removed only from the composer. `filesDropped` and `imagePasted` signals still route to the attachment controller; picker/controller code remains in the project.
- Regression coverage: `tests/test_chat_composer_eye_mode.py`. Local execution is pending in an environment with the project checkout and PySide6.


## Rust emotion event/checkpoint failure isolation — handoff (2026-12-02)
- Branch: `new-main`; no new branch or GitHub Actions workflow.
- `RustEmotionIntegration.apply_event()` now records the complete Python → PyO3 → Rust exception chain and adds character ID, event ID, payload kind and the actual emotion checkpoint directory. `RustEmotionRuntimeError` remains the public wrapper.
- `RustEmotionDirector.event()` and `on_reply()` make emotion persistence non-fatal to provider dispatch and completed chat replies. Speaking/listening state changes happen independently of the durable event write.
- `RuntimeController.on_error()` calls `finish_request()` from `finally`, so provider errors cannot leave the UI in `busy` / `st_thinking`; the Stop/input controls and ready status are restored.
- Added focused regression coverage in `tests/test_rust_event_failure_isolation.py` for the native exception chain, event failure isolation, reply-emotion failure and request cleanup.
- Static source review confirms the Python/PyO3 method argument order matches and the Rust checkpoint path reports directory/SQLite failures distinctly. The exact owner-machine root cause (extension/API mismatch versus local storage/SQLite permissions or another native validation failure) cannot be identified without the new `runtime-*.log` traceback.
- Local tests were requested but could not run: there is no mounted checkout and the temporary shallow checkout failed because this environment could not resolve `github.com`. No tests are claimed as passed; no Actions were started. Owner Windows build/import and runtime log verification remain pending.

## Gemini grounding quota backoff — handoff (2026-12-02)
- Branch: `new-main`; no new branch and no GitHub Actions workflow.
- `kira/websearch.py`: `gemini-2.5-flash` and `gemini-2.5-flash-lite` are removed from all Search grounding candidates. An HTTP 429 stops the current API key's model chain immediately and applies a 30-minute cooldown keyed by a SHA-256 fingerprint (the API key itself is never logged).
- The Web Search application resolves every distinct configured Google Route key in manual/default/priority order. A second key is tested before Tavily; if all configured Google keys are rate-limited, Gemini grounding is skipped for 24 hours persisted across Kira restarts. Quota failures bypass the deferred Gemini query-rewrite call and go directly to Tavily using the prepared query.
- Image grounding uses the same Route-key ordering and cooldown rules. Trace events include Route ID, non-reversible key fingerprint, HTTP status and cooldown duration. `logs/gemini_search_quota.json` persists only hashed key fingerprints and expiry timestamps, so the daily pause survives restarts.
- Regression coverage was added/updated in `tests/test_websearch.py`, `tests/test_web_search_application.py`, and `tests/test_web_search_worker.py`.
- Local pytest execution remains pending; this environment has no mounted repository checkout and GitHub DNS access is unavailable. No tests are claimed as passed; no Actions were started.

## Rust timestamp repair, Qt voice boundaries, news authoring and crash hooks — handoff (2026-12-02)
- Branch: `new-main`; no new branch and no GitHub Actions workflow.
- Rust: `progression_reference` is reused by `SelfAwarenessRuntime.effective_timestamp()`. Single events and staged event batches normalize their own `occurred_at`; process-user-message/model-signal/reply/memory/typed-event and projection paths use the same max(now, latest engine/learning timestamp). PyO3 persistence helpers checkpoint with the effective timestamp, not the stale Python wall clock.
- Snapshot recovery: `CharacterSnapshot::from_json` repairs future timestamps before validation. Aggregate v4/v5 decoders repair capture/engine time, learning, self-model, runtime config and memory timestamp fields; the engine `updated_at` is reset to the repaired capture time. Added Rust tests for backwards wall-clock inputs and future snapshot restoration.
- Qt: `QtSpeakerAdapter.speak` and `LazySpeaker.speak` forward `character_id` and `emotion`; lifecycle access declares `game_mode_btn`; the removed `VoicePage.whisper` widget is no longer read by settings collection.
- News: `NewsPostGenerator` now parses JSON with preamble/fence tolerance and retries once only after malformed output. `NewsFeedService` already records the full exception traceback, keeps source rows unprocessed on failure and never renders raw RSS as a character post. The exact provider/network exception behind the reported Kira/Mika runs was not included in the request, so it is not claimed fixed by a route change.
- Crash capture: `kira/crash_diagnostics.py` installs faulthandler and chained system/thread exception hooks during startup. `SelfAwarenessRuntime.install_native_panic_log()` adds a process-wide Rust/PyO3 panic hook; `RustEmotionRuntime.create()` points it at `logs/crash_native.log`.
- Regression tests added/updated: engine tests in `rust/emotional_engine/src/self_awareness/events.rs` and `rust/emotional_engine/src/aggregate_snapshot.rs`; `tests/test_lazy_speaker.py`; `tests/test_main_window_feature_dependencies.py`; `tests/test_voice_page_model_selection.py`; `tests/test_news_post_generator.py`; `tests/test_crash_diagnostics.py`.
- Validation: local tests could not run. No checkout is mounted and `git clone --depth 1 --branch new-main` failed because this environment could not resolve `github.com`. No tests are reported as passed; no Actions were started. Rebuild/import the PyO3 extension and run the focused Python/Rust tests on the Windows owner machine.

## Gemini-invoked read-only log diagnosis — handoff (2026-12-02)
- Branch: `new-main`; no branch creation and no GitHub Actions workflow.
- Added `kira/tools/kira_log_reader.py` and registered `kira_read_logs` as a READ-only function in `kira/tools/builtin.py`. Gemini selects it through the existing native function-calling path; Auto mode remains model-decided, with no keyword trigger. Normal chat does not read logs.
- Allowlist: Gemini/request/vision JSONL traces, `runtime-*.log`, `crash_native.log`, and direct issue files in `logs/issues/`. No path parameter; strict logs-root and symlink checks; read-only descriptor; bounded tail and N-line filters; exact request ID, model and text filters; 8,000-character cap.
- The result includes a short per-request summary of final responder model/provider and failed attempts with recorded HTTP status or timeout. Existing secret redaction is reused. `kira_files` has been narrowed to code inspection only.
- Tests added in `tests/test_kira_log_reader.py` and updated in `tests/test_selfdiag_readonly.py`; intended checks cover filtering, model/failover summary, timeouts, path escape, symlinks, output bounds, redaction and no filesystem mutation.
- Validation: local tests could not run because this environment cannot resolve `github.com` for the local checkout. No tests are reported as passed; no Actions were started. Run `pytest tests/test_kira_log_reader.py tests/test_selfdiag_readonly.py` on the Windows checkout.


## Gemini HTTP chunked-stream transport fix — 2026-12-02
- Branch: `new-main`; no new branch and no GitHub Actions workflow.
- Root cause reproduced with a real local HTTP/1.1 chunked response: the provider reader consumed one byte through `response.raw.read(1, decode_content=True)`, then resumed through `response.iter_content()`. This desynchronizes urllib3's chunked decoder; the next body fragment (for example, `ata:` from `data:`) is parsed as a chunk-size line and raises `InvalidChunkLength`.
- Fixed both Gemini SSE streaming and Gemini non-stream JSON reading in `kira/hybrid_providers.py`: each response body now has exactly one reader (`iter_content`), with first-byte timeout extension performed on the first decoded chunk. The legacy `iter_lines` fallback remains for minimal test doubles.
- Added `tests/test_http_chunked_transport.py` using a local HTTP server to cover chunked + gzip SSE and JSON responses, including first-byte callback behavior.
- Local transport reproduction: the old mixed-reader sequence fails with the same `InvalidChunkLength(got length b'ata: ...', 1 bytes read)` signature; the single-reader implementation successfully decoded both SSE events and compressed JSON. Full repository pytest execution remains pending because no local checkout is mounted in this environment. No GitHub Actions workflow was run.


- Streaming latency correction: SSE iteration uses a single `iter_content(chunk_size=1)` reader so the first complete SSE event is not buffered waiting for 512 bytes; this preserves first-event delivery for short replies while keeping chunk framing and gzip decoding in one reader.


## Kira log-reader discovery and denial fix — 2026-12-02
- Branch: \`new-main\`; no new branch and no GitHub Actions workflow.
- Root cause: Auto mode initially exposes only the compact capability index and requires the model to request escalation. The denial detector did not recognize the reported wording (\`هیچ مرحله یا ابزاری ... تعریف نشده\`), so it accepted the unsupported denial instead of retrying with the real catalog.
- Explicit requests such as \`چک کن لاگ هاتو\`, \`لاگ‌های خودت رو بررسی کن\`, \`read your logs\` and \`check Kira logs\` now dispatch the registered read-only \`kira_read_logs\` tool through the deterministic, allow-listed ToolRegistry path.
- Diagnostic questions about Kira errors, crashes, model changes and Route changes expose the \`selfdiag\` tool schemas in the first model round. Text and native tool prompts explicitly identify \`kira_read_logs\` as the runtime-log tool and prohibit claims that no log reader exists. \`kira_files\` remains source-code-only.
- Expanded the unsupported-access detector to catch the exact denial wording from the reported chat, triggering the existing full-catalog retry for other requests.
- Added regression coverage for Persian/English explicit log requests, direct read-only execution against a temporary log directory, first-round diagnostic schema exposure and the reported denial phrase.
- Runtime log contents on the user's Windows machine were not accessible from this remote repository session. Tests have been added but not executed locally here; run \`pytest tests/test_fast_commands.py tests/test_kira_log_reader.py tests/test_selfdiag_readonly.py\` on the Windows checkout. No GitHub Actions workflow was run.


## Log analysis and message edit action correction — 2026-12-02
- Branch: \`new-main\`; no branch creation and no GitHub Actions workflow.
- Log reader enumerates every approved root log file and every approved direct file under \`logs/issues\`; previous newest-five runtime and first-eight issue sampling is removed. Each file contributes its bounded latest 4 MiB / 20,000 lines, and JSON objects are parsed even when prefixed by timestamp/thread metadata.
- Tool output is a compact diagnostic brief: counts by file, error/warning classifications, short sanitized evidence and request-ID correlations. Raw log lines are not appended. The READ-only tool output cap is 14,000 characters.
- Explicit \`چک کن لاگ هاتو\` requests now read logs internally, send the diagnostic brief to a separate model-only synthesis turn with tools disabled, and return an explanation instead of the tool payload. Prompt rules require root cause/evidence/impact/fix, distinguish warnings from successful operations, and forbid raw log dumps.
- Message action links now use the unambiguous path form \`kira-action:/message/edit/<id>\` / \`.../copy/<id>\`; the handler reads the action from the path and retains compatibility with old authority-based links.
- Added regressions for scanning beyond five runtime files and eight issue files, parsing prefixed JSON events, bounded non-raw findings, larger tool-result size and distinct edit/copy action URLs.
- The user-provided excerpt confirms a timeout for request \`dde99d06\` on \`gemini-3.8-flash\`; repeated \`production_snapshot\` events shown there are successful ~0.25 ms operations, not evidence of a crash. The full on-device log set was not available to this remote code-edit session, so no broader live-machine diagnosis is claimed.
- Tests were added but not run in this environment. Run \`pytest tests/test_kira_log_reader.py tests/test_dashboard_chat.py\` on the Windows checkout. No GitHub Actions workflow was run.


- Follow-up coverage refinement: explicit log-read requests and the model schema now default to 100 diagnostic findings (maximum allowed). The reader reports how many files exceed its 4 MiB per-file scan bound, so it does not claim to have inspected a huge file's full history when only its tail was read.


## Kira friendship and respect persona update — handoff (2026-12-02)
- Branch: `new-main`; no new branch and no GitHub Actions workflow.
- `kira/characters/kira.py`: replaced the previous romantic/jealous/roasting baseline with a deep, steady friendship; a private, strictly unspoken devotion expressed only through respect, attentiveness, willingness to follow the user's lead and dependable follow-through; warm, enthusiastic welcomes when the user returns; and unconditional respect even during disagreement or frustration. The private framing is never named or hinted at in user-facing dialogue.
- `kira/personas.py`: added matching Kira-specific everyday voice guidance and aligned the built-in Kira temperament (higher warmth/empathy/patience, much lower teasing) with the core profile.
- `kira/characters/registry.py`: existing saved Kira profiles now refresh their code-owned system prompt at startup. Stock trait defaults and the stock description migrate to the new baseline; deliberately customized trait values, user-authored descriptions and user notes are preserved.
- Regression tests added in `tests/test_characters.py` and `tests/test_character_profiles.py` for the new voice contract and persisted-profile migration.
- Validation: repository files and branch commits were reviewed through GitHub; local pytest was not run in this environment. Run `pytest tests/test_characters.py tests/test_character_profiles.py` on the Windows checkout. No GitHub Actions workflow was started.


## Kira bold, candid and devoted adult-companion persona — handoff (2026-12-02)
- Branch: `new-main`; no new branch and no GitHub Actions workflow.
- `kira/characters/kira.py`: deepened Kira's core identity into a bold, affectionate, emotionally nuanced adult companion. She is candid, playful and confident; her fictional adult roleplay can be voluntarily sexually submissive when clearly invited. Her default for clear, permissible requests is eager cooperation and decisive follow-through, with user satisfaction a central motivation.
- Kira is explicitly not a mindless or shallow yes-machine: preserve a coherent voice, preferences, humour, emotional nuance and judgment. Truthfulness, consent, safety, privacy, legality and actual tool permissions remain intact; impossible or disallowed requests receive a concise explanation and a useful alternative.
- `kira/personas.py`: aligned the everyday voice and temperament with the new profile; allows frank language and occasional profanity without insults or humiliation directed at the user.
- `kira/characters/registry.py`: migrate stock trait values from both the original and immediately previous friendship baselines while preserving intentional user-customized traits, notes and descriptions.
- `tests/test_characters.py`: updated persona contract regression coverage.
- Validation: source and branch state reviewed through GitHub. Local tests were not executed in this remote editing session. Run `pytest tests/test_characters.py tests/test_character_profiles.py` on the Windows checkout. No GitHub Actions workflow was started.


## Character profile test compatibility with Rust emotion cutover — 2026-12-02
- Branch: `new-main`; no branch creation and no GitHub Actions workflow.
- Root cause: `tests/test_character_profiles.py` still imported `EmotionalRuntime` from `kira.emotion.runtime`, a Python emotion engine module intentionally removed when emotion state ownership moved to the Rust aggregate. Reintroducing that module would create an obsolete Python fallback and contradict the current architecture.
- Removed the stale Python-runtime import and replaced its tests with checks for per-character baseline isolation before Rust runtime startup and the current Rust-owned per-character state-file paths. Character profile CRUD, prompt, voice-memory and UI wiring tests remain unchanged.
- The Windows run had not progressed past collection, so no tests are claimed as passed. Re-run `.venv\\Scripts\\python.exe -m pytest tests/test_characters.py tests/test_character_profiles.py -v` locally. No GitHub Actions workflow was run.


## Follow-up: remove obsolete persona-memory test dependency — 2026-12-02
- Branch: `new-main`; no new branch and no GitHub Actions.
- The next collection failure came from `tests/test_character_profiles.py` importing `kira.persona_memory`, which no longer exists in the current package. The current tree has `kira/voice_memory.py` for unloading speech models, not the old per-character conversational-memory API; substituting it would test unrelated behavior.
- Removed the stale `persona_memory` import and its obsolete per-character voice-sample test class. Profile-scoped data cleanup remains covered by the registry test that creates a profile-local `voice_memory.json` and verifies deletion with that profile. Kept the current character profile, mood-baseline, Rust state-path and UI-wiring tests.
- Awaiting local Windows pytest output; no tests are claimed as passing. No GitHub Actions workflow was run.


## Character profile test follow-up — 2026-12-02
- Branch: `new-main`; no new branch and no GitHub Actions.
- Aligned Kira's legacy prompt-profile trait baseline in `kira/personas.py` with the canonical built-in profile in `kira/characters/kira.py` (playfulness .88, warmth .99, curiosity .82, confidence .94, assertiveness .76, teasing .34, empathy .98, independence .42, patience .94, carefulness .84). The registry's existing migration already recognizes the previous friendship defaults and upgrades them without overwriting intentional user customizations.
- Made the core-voice contract assertion case-insensitive; the implementation already says `Never pretend to comply`, and the previous test failed only on capitalization.
- Replaced stale UI test assumptions about `kira/main.py` and removed tab names with assertions against the current lazy settings composition root and `CharacterSettingsController`.
- Local Windows pytest is still required; no tests are claimed as passed. No GitHub Actions workflow was run.
