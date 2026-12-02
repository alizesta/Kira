# Kira Voice Settings Tab — UI Alignment Tasks

> **Companion to** [`PROJECT_TRACKER.md`](PROJECT_TRACKER.md). All tracker rules 1–18 apply. **Rule 10 is lifted only for the three tasks below, and only for the Voice settings tab and the voice-related controllers** (`kira/ui/main_window_voice_settings.py`, `kira/ui/pages/voice_page.py`, the facade modules they introduce). Avatar, animation and every other tab stay out of scope.
> **Architecture:** [`VOICE_RUST_ARCHITECTURE_FA.md`](VOICE_RUST_ARCHITECTURE_FA.md) (A9: events, not frames; A11: fault containment).
> **Last Updated:** 2026-12-02 · **Status of this file:** source audit only; no UI code has been changed.

---

## Audit of the current tab (new-main, 2026-12-02)

Inspected: `kira/ui/main_window_voice_settings.py` (controller) and `kira/ui/pages/voice_page.py` (page). **Not yet inspected** (U1/U2 must read them first): `main_window_runtime_voice.py`, `lazy_speaker.py`, `voice_caps.py`, `app/voice_application.py`, `pages/audio_card_simplify.py`, `pages/_all_pages_fluid_finalizers.py`.

**Where the tab diverges from the architecture**

1. **The UI talks to hardware and engines directly.** Microphones come from `sounddevice` (`audio_devices.input_device_entries`), speakers from Qt `QMediaDevices` (description strings): two different device identities, neither is the runtime's `EndpointId`.
2. **Status is string-built from Python internals** (`local_voice.status()`, `asr_manager.discover()`, ezafe state) into one `QLabel`. It cannot show typed readiness, hot-plug, route/fallback reason or runtime health.
3. **Tests bypass the runtime.** TTS test synthesizes in a UI worker, writes `voice_cache/local_persian_test.wav` and calls `play_file`; file ASR test and model install (pip + Hugging Face) also run from UI workers.
4. **Legacy/dead code in the controller.** `test_local_stt`, `load_local_asr`, `choose_local_asr_folder`, `select_local_asr_model` reference widgets that `VoicePage` no longer creates (`local_stt_test_btn`, `local_asr_load_btn`, `local_asr_path_edit`, `local_asr_model_list`, `local_voice_progress`). `test_local_stt` also starts its own `Listener` — a second microphone owner. Call-sites must be verified before removal.
5. **Duplicate settings semantics.** Hidden `tts_engine` combo plus visible `default_tts_backend` are kept in sync by `collect_voice_settings`; there is no single versioned settings object. Every control needs a verified persistence path (the page has controls such as `barge_in`, `wake_timeout` that are not in `collect_voice_settings`; their save path must be confirmed).
6. **Engine changes stop listening** (`select_asr_engine`/`select_asr_model` call `set_live_listening(False)`); there is no "applies now / applies next listen" distinction.
7. **Missing surfaces:** active route and fallback reason, device status, level meters, truthful capabilities (e.g. Shenava is final-only), diagnostics/telemetry, and any view of which native components are active. Native paths are now opt-in by scattered environment variables (`KIRA_VOICE_TEXT_RUST`, `KIRA_TTS_EZAFE_RUST`, `KIRA_VAD_RUST`, `KIRA_ASR_RUST`, `KIRA_GEMINI_LIVE_RUST`, `KIRA_GEMINI_LIVE_TRANSPORT_RUST`, …) that the user cannot see or change from the app.

## UI principles for these tasks

- **U-1 No direct ownership.** After Task 7 the tab never opens devices or engines (`sounddevice`, `QMediaDevices`, `Listener`, `Speaker`, pip/HF calls) — it issues commands to a facade.
- **U-2 One facade, two backends.** A `VoiceBackend` protocol with `LegacyVoiceBackend` (today's Python path) and `RustVoiceBackend` (PyO3 runtime). The tab is backend-agnostic, so it ships **before** cutover and Task 7 only swaps the backend.
- **U-3 Event-driven, hidden = idle.** Typed events via a ≤30 Hz drain timer; levels polled (~25 Hz) only while the tab is visible or a test runs.
- **U-4 Truthful state.** Every status line comes from typed status (readiness code, capabilities); an unsupported capability is shown as unsupported, never implied.
- **U-5 One settings map.** A single translation module between UI ⇄ legacy keys ⇄ Task 7's versioned snapshot. Legacy keys stay readable; no new key without a mapping.
- **U-6 Safe actions.** Download/install/test are cancellable background tasks with one progress surface; errors show code + actionable text; nothing writes test files into `voice_cache`.
- **U-7 Honest apply semantics.** Changes go through `update_settings`; if an engine truly needs a reload the UI says "applies on next listen" instead of silently stopping capture.
- **U-8 Visible rollout.** Native components are visible and switchable (persisted setting, env var as override) with availability/reason per component.
- **U-9 Existing UX preserved:** Persian RTL, translation keys (`fa`/`en`), responsive reflow, theme/QSS, per-character voice profiles (stay in the Characters tab).

---

## Voice UI Task U1 — Voice Facade & Settings Contract (Python only)

**Status:** [ ] READY

**Depends on:** Voice Task 1 (event/command vocabulary).

**Scope**
- Inspect `app/voice_application.py`, `main_window_runtime_voice.py`, `lazy_speaker.py`, `voice_caps.py`, `audio_devices.py`; choose the facade location (proposal: `kira/voice_backend/`).
- `VoiceBackend` protocol: `list_devices`, `select_devices`, `engine_catalog`, `engine_status`, `set_route`, `update_settings`, `speak_test`, `transcribe_file`, `start_mic_test`/`stop_mic_test`, `interrupt`, `drain_events`, `poll_levels`, `diagnostics`.
- Typed, Qt-free dataclasses mirroring the Rust vocabulary: `EndpointId`, `DeviceStatus`, `EngineStatus{ready, error_code, capabilities}`, `RouteState{route, reason}`, `VoiceError{code, recoverable}`, `Levels`.
- `LegacyVoiceBackend` wrapping the existing paths (ASR manager, device enumeration incl. Qt output list, Speaker/`play_file`, Listener mic test, Gemini Live state). **Default behavior unchanged.**
- `native_flags`: one resolver for native opt-ins (env override > persisted `voice_native_components`) with availability probing (extension import result + reason). Replace scattered `os.environ` reads at each call-site after inspecting them.
- `voice_settings_map`: UI ⇄ legacy keys ⇄ future versioned snapshot, covering every key in `collect_voice_settings` plus `barge_in`, `wake_timeout`, `speak_replies`, `local_voice_asr`, `local_voice_tts`, `local_voice_asr_backend/model`, `local_voice_tts_model`, `kitten_model`, `gemini_live_*`, `voice_local_fallback`, `realtime_asr_enabled`; `character_tts_profiles` stays untouched.
- Record any new dependency before adding (none expected).

**Acceptance criteria**
- No behavior change with default settings; legacy keys round-trip unchanged.
- The tab's data needs can be met by a fake backend (so owner tests don't need hardware).
- Every voice control has a mapping entry and a persistence test (owner-run); event/status shapes match the Rust event names.
- Native flag resolution is deterministic and reports unavailable components with a reason.

## Voice UI Task U2 — Voice Settings Tab Restructure on the Facade

**Status:** [ ] BLOCKED — AFTER U1

**Depends on:** U1. Works on the legacy backend; Rust-only features are capability-gated (hidden if the backend does not report them — no placeholder widgets).

**Scope**
- **Conversation:** route (Local / Gemini Live), start/stop, state badge with active route and fallback reason.
- **Devices:** one microphone and one speaker picker from the facade (single endpoint identity, migration of old name-only values), refresh, status badge, mic gain, sensitivity, `barge_in` (wording states that capture stays on; the option mutes only when the user chooses it), level meters if the backend reports levels.
- **Recognition (STT):** engine/model with typed readiness, capability line (e.g. "final transcripts only"), model manager (download/verify) and WAV-file test through the facade, real-time ASR switch with an accurate tooltip.
- **Speech (TTS):** one backend selector (Piper / Kitten / Gemini Cloud) driving `default_tts_backend` while keeping `tts_engine` synchronized until Task 7 acceptance; voice, rate, volume, streaming toggle; Persian-ezafe status from typed state; **Test voice** through the facade (no WAV written by the UI).
- **Gemini Live:** provider, model, voice, local-fallback switch.
- **Diagnostics & native components:** runtime state, per-component native table (Python / Rust / unavailable + reason) with toggles bound to U1's `native_flags`, last typed errors (code + message), "Copy diagnostics" (JSON from `diagnostics()`).
- Remove the dead legacy code listed in the audit (only after call-site verification) and every direct `sounddevice`/`QMediaDevices`/`Listener`/`Speaker`/pip/HF call from `main_window_voice_settings.py` and `voice_page.py` (moved behind the facade or the model-manager service).
- Preserve RTL, translation keys, responsive reflow, theme and autosave behavior; add new strings through the existing translation mechanism.

**Acceptance criteria**
- All existing controls still work on the legacy backend and persist correctly.
- No direct hardware/engine access in the tab or its controller.
- Status text is generated from typed status only; unsupported capabilities are shown as unsupported.
- Engine/model changes no longer stop listening unless the backend reports that a reload is required; the UI states when a change applies on next listen.
- Dead code removed with call-site evidence recorded in the task.
- Owner visual check in Persian RTL and English LTR at narrow and wide widths.

## Voice UI Task U3 — Rust Backend Integration for the Tab

**Status:** [ ] BLOCKED — AFTER U2 AND VOICE TASK 7

**Depends on:** U2 and Voice Task 7 (which in turn needs Tasks 4, 5 and 6A).

**Scope**
- `RustVoiceBackend` over the Task 7 PyO3 facade (`drain_events`, `poll_levels`, versioned `update_settings`, diagnostics export).
- Live input/output meters (only while visible), real device status and hot-plug events, route/fallback reasons from runtime events, engine hosting status (in-process / host process), typed error surfacing.
- Telemetry panel: P50/P95/P99, queue depth/age, underruns, first-audio and barge-in latency from the diagnostic ring (Task 8 metrics; show only what the runtime reports).
- Python ⇄ Rust path switch with confirmation, keeping rollback until owner acceptance; remove `LegacyVoiceBackend` use from the tab only after approval.

**Acceptance criteria**
- Switching backends never opens competing device streams (rule 12).
- The tab stays responsive during injected engine timeout/panic and shows the typed error.
- Meters and polling stop when the tab is hidden.
- Diagnostics export works and contains no API keys or personal text.
- No measurement or latency claims in the UI unless supplied by the runtime.

---

## Open questions for the owner

1. Should native-component toggles live in the Voice tab's diagnostics section only, or also in a general advanced-settings page?
2. Should the "advanced" collapse stay (mic/output visible, STT/TTS/Live collapsed), or should the new section layout replace it?
3. Is it acceptable that `test_local_stt` (own `Listener`) is removed rather than ported, replaced by the facade's `start_mic_test`?
