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
