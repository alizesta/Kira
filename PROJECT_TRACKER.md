# Kira Optimization Tracker

> **اول [AGENTS.md](AGENTS.md) را بخوانید / Read [AGENTS.md](AGENTS.md) before anything else.**

> Compacted 2026-12-16 on the owner's instruction. Full task texts, evidence, scorecard and rules as of before: [previous tracker](https://github.com/alizesta/Kira/blob/7337a7e1b4069cfb2d77b7d40f699ee40ca6503d/PROJECT_TRACKER.md) and [docs/PROJECT_TRACKER_COMPLETED_2026-12-16.md](docs/PROJECT_TRACKER_COMPLETED_2026-12-16.md). Next phase: debugging.

## Status and rules
`[ ]` open · `[~]` claimed · `[a]` closed by owner waiver, **not verified** · `[x]` done with tests run.

- Claim before work: mark `[~]` with name and date, commit only that. Never take another agent's task.
- Work on `new-main`; end commits with `[skip ci]`. GitHub Actions only after all tasks are finished.
- No destructive migration without backup and rollback. No production `unwrap()`/`expect()` or silent fallbacks.

## Closed 2026-12-16
Linux evidence (Claude 3; ONNX and Sherpa crates excluded): Rust tests pass except one Linux-only case in AGENTS.md; UI 143/143, typecheck (no new errors), contracts check and build pass. **Nothing below was run on Windows.**

- [x] SEC-002 — provider connection test
- [x] SEC-013 — redaction
- [x] SEC-019 — concurrent settings per character
- [x] SEC-023 — provider probe HTTP policy
- [x] SEC-014 — DPAPI read path retired (owner-confirmed)
- [a] OPT-033 — unverified: Windows junction/reparse tests
- [a] SEC-003 — unverified: Credential Manager contract, migration and rollback on the owner profile
- [a] SEC-018 — unverified: Windows
- [a] SEC-021 — unverified: benchmark, Windows
- [a] SEC-022 — unverified: Windows
- [x] SEC-006 — done 2026-12-17 (Claude 3): sink canaries pass (Linux only)
- [a] SEC-007 — unverified: rendered lifecycle test, Windows
- [x] SEC-011 — done 2026-12-17 (Claude 3): contract parity passes (Linux)
- [x] SEC-024 — done 2026-12-17 (Claude 3): Linux tests pass; Windows revalidation not run
- [a] OPT-050 — unverified: WebView visual check
- [~] OPT-051 — GPT-6, 2026-12-17: wired production CaptureHandle → VisionService/FrameGate → Gemini Live through the Host-owned VisionLiveController and explicit IPC consent. Fixed the Host settings snapshot map mismatch; live capture now reads `eye_mode_profile` separately from the cadence policy. Added `kira-vision` tests proving ContinuousDesktop, CloudUpload and LiveStream consent are independent and revocation drops queued frames. Also added an explicit shared borrow lifetime to `voice_tts::resolve_voice` to address the second recorded Host compile blocker. **Not verified:** no Rust build/tests executed: the container has no repository checkout and cannot resolve `github.com` to clone it; GitHub Actions are prohibited until the tracker is finished. Windows foreground capture, cancellation and Gemini Live runtime acceptance remain open.
- [a] OPT-052 — **unfinished:** Windows integration tests and owner verification only. Done 2026-12-16 (Claude 6): `desktop.key` (allowlisted single keys) and `desktop.drag` Control capabilities, fake + cfg(windows) backends, kill switch via Ctrl+Alt+Pause (`spawn_kill_hotkey`) and composer button (`desktop.kill`). Linux evidence: `/tmp/claude-0/ct.sh test -q -p kira-desktop -p kira-host` desktop 11 + host lib 160 pass; UI 143, typecheck 0 new, contracts:check OK.
- [a] OPT-001, OPT-005, OPT-010, OPT-020, OPT-028, OPT-037, OPT-038 — waived earlier

## Debugging checklist (Windows)
1. `cargo build -p kira-desktop -p kira-host`; the UIA/SendInput code in `rust/kira_desktop/src/windows.rs` has never been compiled.
2. With Notepad in front, ask for `desktop_snapshot`, then click/type: approval prompt appears, text lands.
3. A password field is never listed or typed into.
4. `desktop.kill` mid-typing stops input; `engaged:false` re-enables.
5. High-DPI / multi-monitor click lands correctly; a changed foreground window is refused as stale.
6. Add and remove a custom provider (credential retirement).
7. `desktop_key` presses only allowlisted keys; `desktop_drag` between two named controls works and releases the button.
8. Ctrl+Alt+Pause (RegisterHotKey in `windows.rs`, never compiled) and the composer kill button toggle the kill switch.
9. OPT-053: on Windows record p50/p95/p99 for fast-path commands vs Gemini round trip (before/after) and paste the numbers here.

## Open
- [ ] **OPT-040 — Independent architecture review and 10/10 gate.** Reviewer must be independent of the implementation and score all ten dimensions from recorded evidence; no unresolved critical/high findings; owner accepts remaining risks. Cannot be self-certified. Independent review done 2026-12-17: NOT CERTIFIED (2 high, 0 critical open); see [docs/OPT-040_ARCHITECTURE_REVIEW_2026-12-17.md](docs/OPT-040_ARCHITECTURE_REVIEW_2026-12-17.md). Awaiting owner acceptance. Evidence 2026-12-17: H1 and H2 fixed (kira-ipc 10/10, secret_env_audit 2/2, ui contracts:check + 148 tests pass); kira-host lib build broken by unrelated errors (`resolve_voice` lifetime, `vision_live.rs:411` map type), host gcloud-env test not run.
- [x] **OPT-053 — Local command fast paths, incremental action dispatch, latency evidence.** Claude 2, 2026-12-17. `rust/kira_chat/src/fastpath.rs`: exact-phrase read-only parser (unknown falls through to Gemini), whole-batch validation then in-order dispatch (max 8, stop on first failure or failed post-condition, no retries), `LatencyRecorder` p50/p95/p99. Evidence: `cargo test -p kira-chat` passes on Linux (6 fastpath tests); local only: fast parse p50 ~0.7us p99 ~1.5us, 3-action dispatch p50 ~1.9us p99 ~4.3us (mock port, not Windows, not end-to-end). Not wired into the live chat loop; Windows numbers pending (checklist item 9).

### Desktop control hardening (from the 2026-12-17 review of the MIT project saadkamal/opensky; ideas only, no code copied)
Order: 054 → 055 → 056 → 057; 058 is independent. All need Windows verification; fake-backend tests first. Keep the existing rules: unknown input falls through to Gemini, no retries of clicks/typing, no chord shortcuts without owner approval, bridge to Gemini stays small and fast.
- [ ] **OPT-054 — Bounded, occlusion-aware UIA snapshot.** `windows.rs::walk` uses `FindAll(TreeScope_Descendants, TrueCondition)` and truncates afterwards, so a big tree (browser) is fully realised first and every property read is a separate cross-process call; `element()` re-walks up to 400 nodes on every revalidation. Do: ControlView walk with node cap and time budget (~600 ms), `CacheRequest` for the properties read, skip `IsOffscreen`, hit-test the element centre (drop controls covered by another window or control), and revalidate by point/runtime id instead of a full re-walk. Acceptance: snapshot p50/p95 before/after on Notepad, File Explorer and Chrome (Windows); a covered button is not listed; password/secure handling unchanged (fail closed).
- [ ] **OPT-055 — Click without moving the user's cursor.** `Controller::click` always does `SetCursorPos` + `SendInput`. Do: `InvokePattern` (and `TogglePattern`) for buttons/toggles, SendInput only when no pattern exists and report which path ran. Re-check foreground window, element identity and enabled state immediately before Invoke; after an uncertain press do not retry (it may already have fired). Also re-check the foreground window before every character in `type_text`, not only the kill switch. Acceptance: Notepad/Calculator buttons pressed with the cursor unmoved; a target that changed between snapshot and press is refused.
- [ ] **OPT-056 — User-takeover guard.** Today only the hotkey/composer kill stops input. Do: before every input and between drag steps compare `GetCursorPos` with the expected position and check held keys/buttons (`GetAsyncKeyState`), ignoring Kira's own SendInput; on mismatch stop, `release_all`, and return "user took control". Tolerance is a setting with a safe default. Acceptance (fake backend + Windows): moving the mouse mid-typing or mid-drag stops the action and releases the button.
- [ ] **OPT-057 — Desktop fast path (Persian + English) wired into chat.** OPT-053 only covers three read-only diagnostic phrases, English only, and is not called from the live chat loop. Do: add `scroll` and `open_app`/`open_folder` (fixed allowlist) capabilities to `kira_desktop`; extend the exact-phrase table with Persian and English phrases for them; wire `parse_fast_command` into the chat/Live path before the model; when a spoken transcript matches, accept only that action from the model's tool call; after a known one-step action finish without another model round. Tab/zoom chords stay out until the owner approves an allowlist (current `ALLOWED_KEYS` has no chords). Acceptance: unknown phrases still reach Gemini unchanged; Windows p50/p95/p99 fast path vs Gemini round trip recorded in checklist item 9.
- [ ] **OPT-058 — Gemini Live tool-loop guards. Audit first.** Not yet confirmed which of these exist in `rust/kira_voice_live_bridge/src/transport.rs` and `rust/kira_host/src/vision_live.rs`; close the ones already present with a pointer. Candidates: return the fresh frame together with the tool response so the model sees the result of that exact action; ignore a repeated identical action batch or call id; cap tool rounds per turn and add a turn deadline; bound the upload backlog and fail fast when it stalls; keep the session-resume handle across reconnects; user barge-in cancels pending actions. Depends on OPT-051 for the live capture path. Acceptance: fake-transport tests per guard; Windows Live run recorded.

## Independent scan findings (2026-12-17, owner request)
Newly reported defects/inconsistencies to verify and close (separate from Bugsbunny 060..074 work):
- [x] **SCAN-01 — `kira-app` worker-exit test failures (4).** Done 2026-12-17 (assistant, Windows): on Windows only 2 of the 4 reported tests failed (`memory_embedding::provider_worker_panic_outcome_is_safe_and_records_typed_exit`, `memory_emotion::disconnected_memory_worker_join_records_typed_exit_before_runtime_shutdown`); stale `exit_code == None` expectations updated to `Some(1)` per BUG-066 abnormal-exit policy. `cargo test -q -p kira-app --lib` → 341 passed, 0 failed.
- [x] **SCAN-02 — Production `unwrap()`/`expect()` audit.** Done 2026-12-17 (assistant): audited all listed files; production paths are already unwrap/expect-free (`capture.rs` PNG encode returns `CaptureError`; `device.rs` JSON parsing is test-only; `game_audio.rs` uses `let _ = ready.send`; desktop notices use fixed `&str`/`io::Result`; tests-only unwraps in `providers.rs`/`settings_runtime.rs`). Replaced `response_value(...).unwrap()["ok"]` and added explicit test expectations in `mcp_http.rs`; `cargo test -q -p kira-host --lib mcp_http` → 6 passed.
- [x] **SCAN-03 — `unsafe` documentation audit.** Done 2026-12-17 (assistant): added invariant `// SAFETY:` comments for every `unsafe` block/impl in `kira_voice_runtime/src/buffer.rs` (SPSC single-producer/consumer publication + drop contract), `kira_host/src/capture.rs` (Win32 foreground query, GDI DC/bitmap/GetDIBits lifetime + cleanup, monitor info sizing), `kira_kode/src/process.rs` (Job HANDLE ownership/close/assignment/termination + Unix killpg group leader), and `kira_desktop/src/windows.rs` (COM init/interface calls, SendInput slice, RegisterHotKey message loop, SetCursorPos/GetWindowTextW buffer bounds). Also fixed SEC-022 audit regression from BUG-061 cloud TTS: `GOOGLE_APPLICATION_CREDENTIALS` is a path-only allowlisted name (like `KIRA_ASR_TOKENS`) and is forwarded to the gcloud child so configured ADC actually works; `kira-dev-checks` secret audit and `kira-host` voice_tts tests pass.
- [ ] **SCAN-04 — Lock poisoning and concurrency audit.** Replace production `lock().unwrap()` with poison-safe handling where panic can cascade; review `memory_observer.rs:320` (BUG-018 flush gate) and `chat.rs:791` (BUG-051 queue/worker race) for remaining races.
- [ ] **SCAN-05 — Unified Host error handling.** Audit mixed `Result<T,E>` vs `unwrap`/`expect` vs `IpcError`/panic paths across Host; no unified Host-level error type where boundaries need one.
- [ ] **SCAN-06 — Schema/code parity and resource cleanup.** Verify `kira_app/settings_schema_v12.json` matches code expectations; replace `fs::remove_dir_all().expect()` in production paths; review `capture.rs` worker shutdown drop-on-timeout leak and `kira_kode/src/process.rs` Job handle cleanup on error paths.
- [ ] **SCAN-07 — Test infrastructure cleanup.** Remove debug `eprintln!` from tests; replace `thread::sleep` synchronization with channels; verify `kira_host/tests/kode.rs` approval coverage after Python removal; keep Windows-only vault failure documented.
- [ ] **SCAN-08 — Open BUG-XXX comments and CI.** Verify status of BUG-015/016/017/018/029/031/042/044/051/052/053/054/057/058/059/060/066/069/084/085/086/089 comments; add Windows CI coverage for desktop/host tests once Actions are allowed.

## Deep self-awareness wiring findings (2026-12-17, owner request)
Newly reported wiring gaps in Chat ↔ Emotion ↔ SelfAwarenessRuntime ↔ BrainReflection (some touch BUG-044-owned wiring; do not duplicate/overwrite BUG-044 work):
- [~] **SELF-01 — Introspection/Self-Model not wired in Host.** `SelfAwarenessRuntime::{record_user_confirmed_capability, observe_tool_evidence_json, replace_self_model}` have zero Host callers; diagnostics tools are read-only and the `capability_inventory` source never observes evidence.
- [~] **SELF-02 — Brain reflection missing Emotion/Self-Awareness integration.** `ModelReflector::spawn()` receives `config.memory` but never calls `EmotionHandle`; reflection only stores `BrainHandle` hints; `looks_secret_bearing()` checks only text, not Emotion state.
- [~] **SELF-03 — Chat turn completion never calls Emotion/Introspection.** `chat.rs:1255-1303` only calls `BrainHandle::review_completed_turn()` and spawns `ModelReflector`; missing `EmotionHandle::{observe_reply, observe_feedback}` and `SelfAwarenessRuntime::observe_user_turn`; cancel domains differ.
- [~] **SELF-04 — Emotion IPC handlers expose only a subset.** Present: `emotion.current`, `mood.current`, `emotion.user_message`, `emotion.model_user_states`, `emotion.activate_character`. Missing: `emotion.reply`, `emotion.feedback`, `emotion.user_turn`, `emotion.memory_event`, `emotion.introspection_*`.
- [~] **SELF-05 — Self-Awareness IPC handlers absent.** No `introspection.*` / `self_awareness.*` handlers registered in `kira_host/src/`.
- [~] **SELF-06 — ModelReflector cancel token crosses domains.** `job.token` (chat cancel) creates `worker_cancel` in `ModelReflector`, while `EmotionHandle` uses a separate `CancelToken`; chat cancel does not propagate to Emotion work.
- [~] **SELF-07 — Self-Model validation not enforced on restore/view.** `SelfModel::repair_for_restore()` runs on snapshot restore, but `EmotionHandle::view()` clones/advances time without re-validation; stale/inferred capabilities may look verified.
- [~] **SELF-08 — Memory observer bypasses Self-Model.** `memory_observer.rs` calls emotion observation paths but has no corresponding `SelfAwarenessRuntime::observe_tool_evidence_json()` for tool outcomes.
- [~] **SELF-09 — Duplicate time authority.** `ChatService::unix_now()` (`SystemTime::now()`), `EmotionHandle` injected `clock.unix_seconds()`, and `SelfAwarenessRuntime::effective_timestamp()` use three time sources for the same logical turn.
- [~] **SELF-10 — ObservationPlan cannot route self-model introspection.** `chat_tools.rs:546-599` exposes read-only `CapabilityInventory` (`kira.runtime.capabilities`) but no source for `observe_tool_evidence` or `record_user_confirmed_capability`.
- [~] **SELF-11 — Reflection event ID collision.** `brain_reflection.rs:164` derives `format!("{base}:{suffix}")` from turn inputs; repeated reviews for the same turn can emit duplicate events without dedup.
- [~] **SELF-12 — Shutdown order violates domain dependencies.** `ModelReflector::drop()` (500 ms join), `EmotionHandle::stop()` (10 s drain) and `ChatService::drop()` (deadline sweeper) have no coordinated order; reflection may hold Emotion locks during shutdown.
- [~] **SELF-13 — Tool evidence never reaches Self-Model.** Tool calls flow `ToolPort` → `CapabilityActions` → `ExecutionBroker` → `ResponseTracker`/`ChatQueues`; no path calls `SelfAwarenessRuntime::observe_tool_evidence_json()` with tool outcomes.
- [~] **SELF-14 — User confirmation of capabilities impossible via IPC.** `record_user_confirmed_capability()` exists, but no `introspection.user_confirmed_capability` IPC handler or UI path sends confirmed evidence.
- [~] **SELF-15 — Reflection hint publication disconnected.** `publish_reflection()` and `BrainHandle::store_model_reflection_result()` maintain separate hint paths and are never merged.
- [~] **SELF-T — Self-awareness integration test gaps.** Add tests for: chat turn → emotion reply → self-model capability update → Brain reflection → hint publication; tool execution → `observe_tool_evidence_json()` → capability inference; user confirmation → `record_user_confirmed_capability()` → verified capability; Emotion shutdown during active reflection.
