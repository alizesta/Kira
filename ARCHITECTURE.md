# Kira Architecture

**Current architecture baseline:** [Architecture Master](docs/ARCHITECTURE_MASTER.md) describes the implemented system; [Kira Harness Architecture](docs/KIRA_HARNESS_ARCHITECTURE.md) is the canonical target for consolidating all agent execution into one Harness.  
**Snapshot branch:** `new-main`  
**Last synchronized:** 2026-12-04 — unified Harness architecture and 100-task implementation tracker

This file is the short repository-level entry point. It intentionally contains no independent architecture claims; the linked documents below are the canonical records.

## Canonical architecture documents

1. [Kira Harness Architecture](docs/KIRA_HARNESS_ARCHITECTURE.md) · [Persian](docs/KIRA_HARNESS_ARCHITECTURE_FA.md) — the single target architecture for run lifecycle, context, model access, tools/ACI, policy, approvals, execution, persistence and recovery.
2. [Architecture Master](docs/ARCHITECTURE_MASTER.md) — observed/implemented subsystem structure and current ownership; it is not a second Harness target.
3. [Module Ownership](docs/MODULE_OWNERSHIP.md) — current module owners, public contracts, allowed dependencies and forbidden coupling.
4. [Kira Optimization Tracker](PROJECT_TRACKER.md) — the active 40-task architecture, reliability, security and performance plan; previous platform rebuild work is archived in docs.
5. [Architecture Roadmap](docs/ARCHITECTURE_ROADMAP.md) — historical subsystem debt and previous migration evidence.
6. [Architecture Implementation Handoff](docs/ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md) — historical implementation evidence and reviewer checklist.

## Current architecture facts

**Target-state warning:** the unified Harness is an approved architecture and task plan, not an implemented runtime yet. Until the migration is accepted, the existing Chat, ToolAgent, Kode and KSE code still contains separate execution/lifecycle responsibilities. See the active tracker; do not infer completion from this design document.

- Product entry point: `start_kira.bat` / `start_kira.vbs` launches the Tauri 2 + WebView2 app (`ui-spike/src-tauri`), which embeds the Rust Host (`rust/kira_host`) and serves the Web UI (`ui/`).
- Build/update/rollback: `build_kira.bat`, `install.bat`, `update_kira.bat`, `rollback.bat`. Qt and the Python application core were removed (KRP-066/067/068); history keeps them.
- No Python remains. Local TTS is a Rust adapter (`rust/kira_voice_runtime/src/piper_host.rs`) that spawns the `piper` executable directly; `scripts/install_local_voice.ps1` installs Piper and the default Mana voice. The UI contract schema lives in `kira/ui_bridge/ui-bridge-v1.schema.json` (`node ui/scripts/generate-bridge-contracts.mjs` regenerates `ui/src/bridge/contracts.ts`).
- Chat domain/application services are under `kira/chat`, `kira/domain`, `kira/core/interfaces` and `kira/app`.
- The shared EventBus carries notifications; direct request/response work uses explicit service contracts.
- Durable Chat persistence is owned by the Chat persistence/repository boundary. Runtime Session state is separate from durable Conversation state.
- MainWindow is no longer the legacy monolith, but Qt presentation, worker/resource lifecycle and some UI orchestration remain in the UI layer.
- Startup deferral is now merged: inactive character sessions, optional services, ToolAgent construction, settings pages, feature controllers and selected worker/provider imports are deferred until needed.
- Auto-mode tool schemas are request-topic-scoped, with execution-time enforcement against hidden tools; explicit Always mode retains the full catalog.
- Chat history delegation and SQLite schema creation/backfill have dedicated owners (`ChatHistoryFacade` and `SqliteSchemaManager`); `ChatApplicationService` retains request dispatch and streaming ownership.

## Desktop pet and dance library

`CompanionWindow.pet` (`kira/pet.py`) handles dragging (hang), falling and perching (`kira/perch.py`), and receives beat state from `kira/music_dance.MusicWatcher`. While music plays it calls `view.refresh_dances()` (`kira/dance_library.scan()` of `assets/vrm/animations/`) and `view.music(state)`; `assets/vrm/viewer.html` then plays a VRMA/Mixamo clip through an AnimationMixer evaluated after the procedural body, or a built-in dance style.

## Verification policy

A source file, test, merged pull request or green workflow status alone does not prove runtime behavior. Report static inspection, test execution, CI runner execution and Windows desktop acceptance separately. A workflow job with no runner/steps is **not executed** and must never be reported as a passing test.

For current status and limitations, use the verification sections in the three canonical documents and the latest entry in [TASK_HANDOFF.md](TASK_HANDOFF.md). Historical migration notes belong in dated records under `docs/`, not in this entry point.

- Live Desktop Perception (Task 2): `kira/perception/` owns foreground-window normalization, change detection and perception events; `kira/app/desktop_context.py` owns the bounded, RAM-only desktop summary. Optional OCR is isolated behind `OcrEngine` in `kira/vision_ocr.py`.
- 2026-11-21 23:49 Iran: UI icons live in `assets/icons/*.svg` (Lucide, ISC) rendered with glow by `kira/ui_icons.py`; `stop` and mood faces remain code-drawn.

- 2026-11-22 03:20 Iran: audio playback = `_PcmPlayer` (QAudioSink, PCM wav only) in kira/voice.py; QMediaPlayer / QSoundEffect / winsound removed. Needs a listening test on Windows.

- 2026-11-22 03:26 Iran: speech engine is switchable (settings `tts_engine`: piper | kitten; Kitten English-only, Persian sentences always Piper). See kira/voice.py `_use_kitten` / `_synth_kitten`.

## Eye Mode — unified desktop observation
Eye Mode is the single user-facing desktop observation path. DesktopCaptureService provides privacy-checked, selected-monitor capture; PerceptionEngine and DesktopContext maintain a bounded RAM-only text context for ordinary chat; AttachmentsVisionController can forward changed JPEG samples to the existing Gemini Live session. The context marks the latest observation as fresh (≤15 s), recent (15–60 s), stale (>60 s) or unknown and labels older observations as historical. Raw frames are not persisted or automatically attached to ordinary chat. Gemini Live sampling is capped at 1 FPS and is not continuous 30/60 FPS video. Disabling Eye Mode or denying privacy clears pending visual state. Windows capture, OCR quality, latency and Gemini Live API compatibility remain runtime-unverified.

## Gemini Live visual companion

The existing Gemini Live audio worker accepts privacy-checked full-monitor JPEG snapshots through the same Live session. `AttachmentsVisionController` owns explicit source opt-in, full-monitor capture, foreground/privacy rechecks and change sampling; `RuntimeVoiceMixin` exposes only the send/clear/readiness bridge; `GeminiLiveWorker` owns the bounded one-frame queue and serialized audio/video transport. Video is sampled at no more than 1 FPS and remains RAM-only. Runtime acceptance is pending Windows/API testing.

## Reverse API — DeepSeek

`kira/reverse_api/` contains external web-chat transports, while provider routing and the Chat application retain ownership of character identity, prompts, conversation history, memory, Skills and tool execution. The built-in DeepSeek transport uses an encrypted local browser session and a serialized headless Playwright request. It refreshes the stored browser state after replies, streams a bounded/reconciled response tail, preserves partial output at Route timeout, and observes cancellation requested before worker startup. See [DeepSeek Reverse API](docs/REVERSE_API_FA.md) for setup and runtime limitations.


## Chat intent and tool activation — 2026-12-02
- Default route: ordinary user text → Gemini chat. Keyword-based web auto-search and natural-language Kode interception are not routing authorities.
- Web lookup starts through explicit `/web` or a Gemini-issued ToolAgent function call. Existing registry permissions and confirmation gates remain authoritative.
- Cancellation is terminal and user-visible: empty stopped results receive a cancellation message; Kode late callbacks are suppressed after Stop.
- ToolAgent auto mode starts with a compact, category-neutral capability index. No keyword-selected tool schemas or deterministic fast calls; Gemini must explicitly escalate to the required schema set.
- Kode shell-process cancellation and timeout are explicit terminal states with user-facing messages; late completion output cannot silently replace the cancellation result.


## Google grounding and foreground-window classification — 2026-12-02
- `WebSearchApplicationService.gemini_route_credentials()` resolves distinct Google API keys in Route Manager order: manual Route, default Route, then remaining priority. Duplicate Routes sharing one key are collapsed; disabled Routes/providers and missing keys are skipped. The grounding chain excludes `gemini-2.5-flash` and `gemini-2.5-flash-lite`, including when either is selected manually.
- HTTP 429 is terminal for the current key's model chain: the key fingerprint is cooled for 30 minutes and no other model is attempted with that key. A second distinct Google Route key is tried before Tavily. If all configured Google keys have hit 429, a persisted 24-hour pause prevents further Gemini grounding calls, including after Kira restarts; the active search falls through to Tavily.
- Successful Google grounding still uses one native Gemini `generateContent` request. On quota exhaustion, Kira skips the deferred Gemini query-rewrite request and uses the already prepared safe query for Tavily, avoiding another Gemini round trip. Exact-phrase fallback behavior remains unchanged for non-quota errors.
- Gemini request/response and cooldown events use `request_trace.gemini_trace`; they include status, model, Route ID and a non-reversible key fingerprint, never the API key or search prompt.
- `game_detection.is_capture_utility_window()` excludes Snipping Tool / Screen Sketch identities before the full-screen game heuristic in `GameModeMonitor.poll()`.

## Rust emotion event failure isolation — 2026-12-02
- `RustEmotionIntegration.apply_event()` records the original exception chain plus character ID, event ID, payload kind and emotion checkpoint directory. The native `apply_event_and_save` transaction remains authoritative and retains its atomic state/checkpoint semantics.
- `RustEmotionDirector.event()` and `on_reply()` treat failed emotion persistence as a non-fatal side effect; transient speaking/listening presentation state is updated independently. Chat dispatch and completed replies continue without waiting for emotion persistence.
- `RuntimeController.on_error()` always calls `finish_request()` in a `finally` path, restoring `busy`, Stop/input controls and `st_ready` even when an emotion event fails.

## Chat composer Eye Vision control
The composer exposes the existing `game_mode_btn` as the Eye Vision toggle in the former attachment-button slot, wired to `AttachmentsVisionController.set_game_mode` and kept synchronized with the Eye Vision settings page. Checked-state styling is scoped to `QToolButton#gameModeBtn` and uses the existing glass/neon theme. File loading is not coupled to this control: `ChatInput.filesDropped` and `ChatInput.imagePasted` continue to feed `ChatAttachmentController`; only the visible attachment button was removed from the composer.

## Rust logical clock, snapshot repair and process crash diagnostics — 2026-12-02
- `SelfAwarenessRuntime.effective_timestamp()` reads the latest engine/learning progression for one character and returns `max(requested_now, progression_reference)`. Event batches re-evaluate the staged aggregate between events, preserving order when wall-clock calls arrive out of order. The PyO3 checkpoint helpers persist using the same effective timestamp as the projection/snapshot.
- Snapshot restore repairs future timestamp-shaped fields before validation. The emotional engine's `updated_at` is aligned to the repaired capture time; runtime config, learning evidence, memories and self-model timestamps are clamped to that capture time. The v3/v4/v5 readers use the same repair path.
- `QtSpeakerAdapter` and `LazySpeaker` preserve `character_id` and `emotion` metadata. Lifecycle view access now declares `game_mode_btn`; `apply_settings` no longer dereferences the removed `VoicePage.whisper` widget, leaving the saved compatibility setting intact.
- `NewsPostGenerator` accepts fenced/prefixed JSON and retries once only if the generated post document is malformed. Successful generations remain one model call; source ID validation and fail-closed publication remain in `NewsFeedService`.
- Startup installs `faulthandler`, `sys.excepthook` and `threading.excepthook` before Qt initialization. The Rust extension adds a one-time chained panic hook with a forced backtrace. Both append to `logs/crash_native.log`; the ordinary request/audio path gains no background workers or per-frame I/O.

## Gemini-selected log diagnostics — 2026-12-02
- `kira_read_logs` is a READ-level native tool in the existing ToolRegistry; Gemini invokes it through the existing function-calling bridge after the model decides the request requires diagnosis. No keyword matcher or per-message log polling was added.
- In Auto mode the compact category-neutral capability index remains the first pass. The full tool schema is exposed only after the model escalates; routine responses do not open log files or incur an additional log-read round trip.
- The reader accepts only fixed source selectors: `gemini_trace.jsonl`, `request_trace.jsonl`, `vision_trace.jsonl`, `runtime-*.log`, `crash_native.log`, and direct files in `logs/issues/`. It reads bounded tails, filters by exact request ID / model / text, caps output at 8,000 characters and rejects paths, traversal and symlinks.
- Request summaries correlate trace records and distinguish the final responding provider/model from failed attempts, reporting only recorded HTTP codes and timeouts. Existing request-trace and registry secret-redaction remain in force. The prior `kira_files` source inspector no longer exposes a logs action.
