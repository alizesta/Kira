# Project KIRA — Core Upgrade & Rust Integration Tracker

> **Active Branch:** `new-main`
> **Last Updated:** 2026-11-30
> **Status:** Active Development (Post-Parity Core Enhancements)
> **Reference Specs:** `rust/ARCHITECTURE.md` | `rust/PYTHON_BRIDGE.md` | `rust/docs/TASKS_SPEC.md`

---

## Mandatory Tracker & Agent Rules

1. **Single Source of Truth:** Every agent (Claude, ChatGPT, Gemini, Codex) MUST read this tracker before picking up a task and update the task status (`[ ]` → `[~]` In Progress → `[x]` Done) upon completion.
2. **Branch Discipline & No Unrequested Cloning:** Do NOT clone/fork the repository into a new repo or create extra copies/branches; work directly on the existing `new-main` branch in place. Do NOT commit to legacy `کیرا-rust` or `main`.
3. **Token Budget & Targeted File Reading:** Read ONLY files directly relevant to the assigned task; do NOT scan unrelated directories or dump full files when targeted reads/searches suffice. Keep agent responses, logs, and diffs concise and high-signal to preserve token budget.
4. **Strict `character_id` Isolation:** Every memory, emotion, TTS voice profile, and backup operation MUST explicitly scope by `character_id` (`kira`, `ren`, `mika`). Cross-character leakage is a critical regression.
5. **Atomic & Testable Tasks:** Execute tasks sequentially by priority phase. Every completed task MUST include unit tests (Rust `cargo test` and/or Python `pytest`) and pass existing regression checks.
6. **No Unrequested UI/3D Scope:** Do NOT modify VRM models, 3D assets, or frontend visual layouts unless explicitly specified in a task. Focus strictly on core runtime, memory, routing, audio bridge, and update resilience.
7. **Brief Progress-First Reporting:** Report progress concisely rather than writing line-by-line or multi-page walkthroughs; clearly state what percentage/count of work is done vs. remaining, summarize key changes briefly, and list any blockers or test status.
8. **Handoff Hygiene:** When finishing a task, log changed files, test commands run, and any bridge/schema updates in `TASK_HANDOFF.md`.

---

## Execution Roadmap (Phases 1 to 4)

### Phase 1 — Memory & Persona Isolation (Priority 1)
*Goal: Eliminate cross-character memory/persona leakage on character switch or backup restore, and bring sub-character semantic retrieval to full parity.*

- [~] **TASK-016: Context & Short-Term Buffer Flush on Character Switch**
  - **Target Layer:** Rust Core (`rust/emotional_engine`) + Python Session Lifecycle (`kira/`)
  - **Scope:** When `character_id` changes, immediately flush in-memory short-term conversation buffers, pending message queues, and transient mood overrides from the previous character before loading the new profile.
  - **Acceptance Criteria:** Rapidly switching `kira` → `ren` → `mika` shows zero carryover of system prompt state, pending turns, or cached context.

- [ ] **TASK-017: Semantic Memory Retrieval Parity for Sub-Characters (`ren`, `mika`)**
  - **Target Layer:** Rust Memory/Vector Store + Python Memory Retriever
  - **Scope:** Enable identical vector/semantic similarity search for `ren` and `mika` as used by `kira`, strictly enforcing `character_id` filtering at the query/index level.
  - **Acceptance Criteria:** Sub-characters recall topic-relevant memories during conversation without retrieving records belonging to other `character_id`s.

- [ ] **TASK-018: Atomic Backup Restore with Auto-Save Lock**
  - **Target Layer:** Python Persistence / Backup Manager + Rust State Loader
  - **Scope:** Pause background auto-save workers during restore, replace per-`character_id` profile/memory stores atomically, and force-reload Rust/Python in-memory caches from disk after restore.
  - **Acceptance Criteria:** Restored state persists across subsequent conversation turns and does not revert to pre-restore cached state.

---

### Phase 2 — Dynamic Emotional Decay Engine (Priority 2)
*Goal: Prevent emotional parameters (stress, shyness, frustration, excitement) from locking at peak values by introducing time-based decay toward character baselines.*

- [~] **TASK-019: Time-Based Emotional Decay Formula in Rust**
  - **Target Layer:** Rust Core (`rust/emotional_engine`) + PyO3 Bindings
  - **Scope:** Add `delta_time` elapsed calculation to `EmotionState` so active emotional parameters decay smoothly toward each parameter's baseline value over time when no new stimuli occur.
  - **Acceptance Criteria:** `cargo test` verifies monotonic decay back to baseline over simulated elapsed intervals without underflow/overflow.

- [~] **TASK-020: Per-Character Decay Profiles & `reactions.json` Integration**
  - **Target Layer:** `reactions.json`, `emotion_library/`, Python Prompt Builder
  - **Scope:** Add configurable `decay_rate` weights per `character_id` (e.g., faster stress recovery for `mika`, slower for `kira`) and inject the decayed emotional state into the system prompt before response generation.
  - **Acceptance Criteria:** Different characters exhibit distinct emotional recovery speeds in multi-turn tests.

---

### Phase 3 — Smart Model Routing & Silent Auto-Retry (Priority 3)
*Goal: Cut Time-To-First-Token (TTFT) in half for casual chat while improving resilience against transient network/API failures.*

- [~] **TASK-021: Task-Based Fast vs. Heavy Model Router**
  - **Target Layer:** Python Route Manager (`kira/` router & LLM client)
  - **Scope:** Route short, casual text turns (no image frame or heavy tool call required) to fast models (`qwen2.5:3b` local or `gemini-flash-lite-latest`), while automatically escalating OCR-heavy vision frames or complex tool-use turns to `gemini-3.8-flash` / `gemini-4-hydrogen`.
  - **Acceptance Criteria:** Casual chat routes to the fast tier with measurable TTFT reduction; vision/OCR and tool tasks escalate automatically.

- [~] **TASK-022: Silent Exponential-Backoff Auto-Retry for LLM & TTS**
  - **Target Layer:** Python API Client & TTS Dispatcher
  - **Scope:** Wrap LLM inference and TTS synthesis calls with a silent retry handler (up to 2 retries with short exponential backoff) on transient timeouts/5xx errors before surfacing a fallback message.
  - **Acceptance Criteria:** Simulated single-packet/timeout failures recover transparently without user-facing error responses.

---

### Phase 4 — Unified TTS Bridge & Safe Modular Updater (Priority 4)
*Goal: Decouple TTS engines behind a clean per-character bridge and protect updates with disk checks and one-click rollback.*

- [~] **TASK-023: Unified Per-Character TTS Bridge (`getSpeakers` & `speak`)**
  - **Target Layer:** Python Audio/TTS Manager (`kira/` voice pipeline)
  - **Scope:** Standardize local and cloud TTS engines behind a unified interface exposing `get_speakers()` and `speak(text, character_id, emotion)` so plugins and core modules trigger character-specific voices without engine-specific coupling.
  - **Acceptance Criteria:** Switching TTS backends or calling `speak` for `kira`, `ren`, or `mika` resolves the mapped voice cleanly via a single adapter interface.

- [x] **TASK-024: Disk-Space Pre-Check & One-Click Rollback in `update_kira.bat`**
  - **Target Layer:** Windows Update & Recovery Scripts (`update_kira.bat`, `rollback.bat`)
  - **Scope:** Before applying updates on `new-main`, verify sufficient free disk space on the target drive, snapshot current executables/configs into `backup_prev/`, and provide `rollback.bat` to restore the previous working version if an update fails or gets blocked.
  - **Acceptance Criteria:** Update aborts cleanly with a clear message if disk space is low; running `rollback.bat` restores the prior working state.

---

## TASK-016 Investigation Notes

- Confirmed character chat queues/coordinators are session-scoped; blindly clearing all coordinators on tab switch would break background sessions.
- Switching stops front-session live speech, resets shared streaming voice, clears front attachment tiles, switches mood runtime via character-scoped Rust authority, and restores that session draft/history.
- Rust self-awareness/emotion runtime stores per-character state via CharacterId registry and ContextVar-backed mood scope.
- Fixed a stale active-character identity restoration edge case in `SessionController._as`: when the previous session was removed during a callback, the fallback front session is now restored and settings identity is taken from that surviving session rather than the stale previous CID.
- Added `tests/test_session_context_restore_contract.py` to guard the restoration contract.
- Audited `switch_session`: it saves the old session draft, stops front-session speech, resets shared streaming voice, clears only front attachment tiles, sets front/cur/settings identity together, and rebinds the mood runtime for the selected character. Session-scoped pending chat/vision work is preserved rather than discarded on ordinary tab switch.
- Audited session close/release paths: queued chat and vision work are canceled/released per session when closing, not globally on switch.
- Verified prompt/context composition carries explicit `character_id` and character-profile data into `ContextRequest`; `ContextBuilder` snapshots message objects and builds prompt from the request's character-scoped context.
- Reviewed repetition guard: its recent-reply cache is keyed per character ID, so entries are not shared across profiles; no reset-on-switch should be applied to this shared module because it already isolates by owner.
- Found and fixed cross-session transient leaks: background stream callbacks could reset/drive shared front voice, apply shared voice emotion, suspend front progress UI, update companion bubble, or drive shared avatar body/reaction. These effects are now front-session guarded; background text streams still render into their own session transcript.
- Added static regression contracts covering front-only shared voice/bubble/body/reaction effects.
- Additional completion audit found background callbacks mutating shared front UI/runtime (status line, route badge, stop/send/input controls, attachment tiles, companion bubble commit, avatar-neutral reaction, fallback voice/emotion, director lifecycle reactions, and cancellation audio). Guarded completion/error/status paths so background sessions only update their own transcript, session busy/unread state, and per-session queues; front-session controls/audio/avatar remain front-only.
- Guarded stream-phase route badges and director response lifecycle events; background cancellation no longer stops shared front speech.
- Expanded static regression contract checks for background stream completion/error/status and tool-progress isolation.
- Latest GitHub PR metadata reports mergeable=true against new-main; no CI status checks are currently reported. Local/runtime tests remain pending.
- Implementation/code-review portion is complete for TASK-016. Remaining acceptance verification is local/runtime testing, which is intentionally deferred; this remote-only environment cannot execute the app.

## TASK-019 Investigation & Implementation Notes

- Audited the current Rust implementation on `new-main`: `EmotionalState.updated_at` is the per-character time anchor; every engine transition computes elapsed seconds and applies exponential half-life decay to emotions (zero baseline) and behaviors (configured baseline values).
- Kept this shared/default decay policy within TASK-019. Per-character decay-rate profiles and `reactions.json` integration remain TASK-020.
- Fixed an overflow defect in energy recovery: finite elapsed time multiplied by a finite recovery rate could overflow to infinity, then the generic clamp interpreted the non-finite result as zero energy. Recovery now saturates at 100 before multiplication can overflow.
- Added Rust regression tests for monotonic decay across high-intensity emotion values, behavior baseline recovery, zero elapsed stability, and an extreme finite elapsed interval. Static review corrected the long-horizon behavior-decay test to run 40 half-life-scaled intervals (the prior 24 were insufficient for `gentle` to fall below the visibility threshold) and extended the extreme-time case to assert relationship tension remains finite and saturates at zero.
- Static review also found that the `updated_at == 0` sentinel suppressed decay for a normally constructed engine starting at the valid Unix epoch. The sentinel now applies only to the complete pristine default state at timestamp zero; initialized/restored epoch states continue to accrue elapsed time even when one or both maps are empty. Regression coverage includes active emotions and recovery targets.
- Follow-up static review now identifies an unanchored state only when the entire payload matches the pristine default shape, not merely when its maps are empty. Regression tests cover active emotions with an empty behavior map and energy/relationship recovery with both maps empty; duplicate/missing Rust test attributes found during review were corrected.
- Added a regression for the fresh Python-loaded epoch shape (zero timestamp, empty emotion/behavior maps, otherwise default state): the first anchor must not grant a full interval of energy recovery, and baseline behaviors are materialized.
- Tests are authored but not executed in this GitHub-only environment. Do not mark TASK-019 complete until native `cargo test`, formatting, Clippy and bridge/runtime checks are run.

## Progress Summary

| Phase | Total Tasks | Done | In Progress | Pending |
| :--- | :---: | :---: | :---: | :---: |
| Phase 1: Memory & Persona Isolation | 3 | 0 | 1 | 2 |
| Phase 2: Dynamic Emotional Decay | 2 | 0 | 2 | 0 |
| Phase 3: Smart Routing & Auto-Retry | 2 | 0 | 2 | 0 |
| Phase 4: TTS Bridge & Safe Updater | 2 | 1 | 1 | 0 |
| **Total** | **9** | **1** | **7** | **1** |


## Native behavior decision migration (2026-11-30)
- [~] Native behavior decision path is implemented: scoring, sensitive-context overrides, secondary tendencies, initiative normalization and tie-breaking live in `rust/emotional_engine/src/behavior.rs`; PyO3 and production integration are character-scoped.
- `kira/character/decision.py` is a prompt formatter/DTO adapter only. `kira/mood.py` propagates Rust failures and has no Python behavior fallback.
- Fixed malformed escaped line breaks in the Rust policy source. Added `hurt` to the native serious-context state override to match the existing Python `SERIOUS` prompt contract, with a regression test proving playful/teasing/flirty/sarcastic delivery is suppressed. Seven Rust behavior regression tests are authored; they remain unexecuted under the owner verification waiver.
- Native compilation, PyO3 import and Windows runtime acceptance remain unverified.
- Core emotion/behavior policy migration is implementation-complete: active Python paths now act only as adapters/config/presentation, with no Python emotion engine or behavior fallback. Remaining work for this migration is verification only (Rust tests/build, PyO3 import and Windows runtime acceptance).
- Moved the optional reply-keyword emotion fallback from `kira/emotion/parser.py` into the Rust `classifier` module, exposed through PyO3 and the character-scoped production integration. Python now only parses/strips model-emitted tag syntax and projects emotion-library keyword data.
- Removed duplicated Python trait-learning deltas, offsets, thresholds and cooldown constants from `kira/character/traits.py`; only stable profile baseline defaults remain.
- Audited `kira/emotion/lifecycle.py`: it only gates event submission by role and completed-stream status, so it remains a transport/session lifecycle adapter; Rust validates and owns the resulting state transitions.
- Removed Python runtime-default constants from `rust_policy.py`; Python now serializes only explicit library overrides and Rust supplies defaults and validates runtime configuration.
- Moved reply-emotion normalization, model-signal allowlisting/deduplication/capping, user-interaction memory candidate selection/impact, reply-memory eligibility/impact, create-versus-reinforce decisions and memory record construction, and runtime event-effect allowlist/filtering into Rust. `mood.py` now forwards inputs and persists Rust-selected memory DTOs; `parser.py` only extracts model-tag syntax; `rust_policy.py` serializes raw event/config data.
- Emotion library JSON loading, alias resolution, reaction/animation selection, stable profile defaults, prompt wording and completed-stream lifecycle gating remain Python presentation/config/transport adapters.
- Nineteen Rust regression tests across behavior, classifier, events, memory, model-signal deduplication, native memory event construction and per-character decay are authored but not executed under the owner verification waiver. Native compilation and PyO3/Windows acceptance remain unverified.


## TASK-020 Implementation Notes

- Added character-scoped `decay_rate` profiles to top-level `character_decay_profiles` in `emotion_library/reactions.json`: Kira 0.8 (slower recovery), Ren 1.0 (shared baseline), Mika 1.4 (faster recovery).
- `kira/emotion/rust_policy.py` now selects the character profile from `Library.character_decay_profiles` and passes only the explicit finite rate to Rust. Python no longer calculates adjusted half-lives or validates the rate range.
- `RustSelfAwarenessShadow.register` passes the explicit character ID. Rust `RuntimeConfig` owns the default rate, validates the [0.1, 4.0] range, persists it compatibly in snapshots, and computes effective emotion/behavior half-lives inside native transitions.
- Updated `tests/test_emotion_decay_profiles.py` to assert distinct rates are passed unchanged, unknown/missing profiles omit the override, and finite out-of-range values are left for Rust validation. Rust config/transition tests cover range validation and actual decay scaling.
- Audited prompt integration: `mood._build_block()` calls `_rust_authoritative_snapshot()`, which calls `RustMoodShadowIntegration.authoritative_snapshot()`; that obtains `production_snapshot()`, whose `view_json(character_id, now)` advances the Rust aggregate before projecting emotion/behavior into the prompt. Thus the next prompt reads the time-decayed state with explicit character scope.
- Tests have not been executed in this remote-only environment. TASK-020 remains in progress.


## TASK-020 Reactions Integration Correction (2026-11-30)

- Moved per-character `decay_rate` profiles from the transitional `rules.json` location into top-level `character_decay_profiles` in `reactions.json`, matching the task's explicit data contract.
- `Library._add_reactions` loads those profiles into `Library.character_decay_profiles`; `rust_policy.build_runtime_kwargs` resolves the exact character ID and passes its finite rate unchanged. Rust validates its range and computes effective emotion/behavior half-lives.
- Removed the profiles from shared `rules.json`; shared runtime decay values remain there. The Rust aggregate snapshot stores `runtime_config_json`, so its existing restore path reconstructs the per-character config rather than relying on registration defaults.
- Replaced the profile tests with loader-backed tests that load the actual emotion library and assert distinct Kira/Ren/Mika rates, neutral fallback for unknown IDs, and Python serialization behavior; Rust tests cover invalid/missing rate behavior.
- Prompt projection remains through the existing Rust-authoritative mood snapshot path; no Python decay was introduced.
- Tests have not yet been executed. TASK-020 remains in progress pending local test execution and final integration checks.


## TASK-019/020 Native Decay-Rate Regression Follow-up (2026-11-30)

- The native Rust `RuntimeConfig` now owns a validated `decay_rate` multiplier (finite range 0.1–4.0, default 1.0); `transitions::advance` applies it to both emotion and behavior half-lives. Existing configurations without this field deserialize with the neutral default.
- Updated all direct Rust `with_config` and `from_json_with_config` test call sites for the current PyO3/native signature.
- Added native regression `character_decay_rates_produce_distinct_recovery_and_survive_snapshot_restore`: rates 0.8 and 1.4 must yield distinct monotonic recovery, and serialized runtime config must preserve the rate across `from_snapshot_parts` restoration.
- Added Python bridge registration coverage asserting Kira/Mika rates from the loaded `reactions.json` reach native `with_config` separately.
- TASK-020 profile data is loaded from `reactions.json` by `Library._add_reactions`; shared half-lives remain in `rules.json`. Prompt mood block consumes the selected character's current Rust authoritative snapshot.
- Static inspection: 12 `with_config` and 3 `from_json_with_config` pre-existing Rust test invocations were migrated; native decay-rate test added. 45 Rust test functions are now present (one helper is not a test). No duplicate test annotation was observed in the inspected test file.
- Verification is still blocked: local clone failed because the execution environment cannot resolve github.com; GitHub Actions remain intentionally unused. No cargo/pytest result is claimed. Keep both tasks in progress until local native and Python tests can run.


## TASK-020 Durable Restore Policy Update (2026-11-30)

- Fixed an important restart/migration edge: an existing schema-v4 aggregate carries its prior `runtime_config_json`, which previously overwrote newly configured character decay profiles when restored.
- `RustSelfAwarenessShadow.restore` and `restore_snapshot_json` now accept the active emotion library and replace only the aggregate snapshot's runtime config with the freshly validated character-scoped config before delegating the full restore to Rust. Emotional state, identity, learning and memories remain native-validated/restored.
- `RustMoodShadowIntegration._ensure_memory_facade` supplies the active runtime library during sidecar restore; interrupted-authority recovery loads the canonical library and reapplies the same profile before native read-back.
- Added Python regression coverage for replacing a persisted neutral config with the current Mika profile during restore. Existing native regression covers rate-specific decay and retention of the config in snapshot serialization/restoration.
- TASK-020 remains in progress until tests run; TASK-019 also remains in progress pending native acceptance execution.


## TASK-020 Restore Regression Coverage Correction (2026-11-30)

- Current implementation reapplies the selected `reactions.json` profile both when restoring the normal durable sidecar and during interrupted-authority recovery; the restored Rust aggregate is then saved with the updated config.
- Added Python regression tests for direct aggregate restore and durable sidecar restore, in addition to registration bridge coverage.
- Current Rust emotional-engine test module contains 45 `#[test]` functions and two non-test helpers; no duplicate `#[test]` annotations were found in the latest static count. It includes the new distinct-rate + snapshot-restore regression.
- Correction to earlier note: the intermediate count of 44 tests preceded the subnormal-half-life regression; the current count is 45 tests and 47 total function declarations.


## TASK-019 Numerical Edge Audit (2026-11-30)

- Removed a potential underflow in the rate application: transitions previously formed `half_life / decay_rate`, which can become zero for a valid subnormal positive half-life at the maximum rate. The decay exponent now computes `(elapsed / half_life) * decay_rate` directly for emotions, behaviors and momentum.
- Added `minimum_positive_half_life_and_max_decay_rate_keep_zero_elapsed_stable` to verify a zero-time advance remains unchanged with the smallest positive f64 half-life and maximum supported rate.
- The Rust engine test module now contains 45 `#[test]` functions and two helpers. Execution remains pending.


## TASK-022 Initial Implementation Notes (2026-11-30)
- Started on existing `new-main`; no branch created.
- Added bounded retry helper (`kira/retry_utils.py`): transient errors are retried at most twice with 250ms then 500ms delay; non-transient/auth errors are not retried; cancellation interrupts delay.
- Wired sentence-level TTS synthesis worker to retry transient synthesis errors silently before surfacing failure.
- Added unit coverage for retry count, delays, transient classification and permanent failures.
- Wired retry utility into non-streaming LLM chat and native tool-call execution; streamed turns are not replayed after partial output.
- Tests authored but not executed in remote-only environment.

## TASK-021 Implementation Notes (2026-11-30)

- Added automatic surface-tier ordering: `qwen2.5:3b` first, then `gemini-flash-lite-latest`, followed by remaining eligible local/cloud routes. Deep-role ordering prefers `gemini-4-hydrogen` then `gemini-3.8-flash`; generic Gemini routes remain failover candidates.
- Kept network privacy, role provider/model allowlists for text roles, route enablement, provider health/cooldown and manual route choice intact. Text requests still honor role/per-request route preferences; heavy Vision deliberately yields to the heavy tier except for the global manual route. `local_only` still filters every cloud route before tier ordering.
- ToolAgent's model-based tool rounds now execute under the `deep` role; deterministic fast local commands do not make an LLM request and remain outside that scope.
- Vision detail/OCR requests from both the screen-frame executor and chat image-attachment worker use one shared classifier (detail/read-small-text hints or extracted OCR text of at least 120 characters) and request the heavy vision tier. Gemini 4 Hydrogen is preferred, then Gemini 3.8 Flash; the heavy-tier context is carried through the actual request so failover preserves that same order.
- Added `tests/test_task_based_model_routing.py` for fast/deep ordering, local-only privacy, manual override, planned-tool escalation, deterministic fast-command bypass, OCR/detail boundaries nested Vision-route preservation and heavy-tier failover order; extended `tests/test_vision_provider.py`, `tests/test_vision_routing.py` and `tests/test_router_routes.py` for the heavy-route API, image attachments, surface-role Vision selection, Hydrogen/3.8 priority and failover ordering, manual override, nested-role route pinning, local-only blocking and reflection allowlist isolation and Vision-capability filtering across failover candidates, embedding-endpoint exclusion under provider opt-in, and a benchmark regression proving `first_token_ms` is captured from the first non-empty chunk. The surface/deep Vision path uses its modality-specific Google gate or an explicitly opted-in custom Vision provider instead of the text-generation provider allowlist; every failover candidate must independently pass the Vision-capability check, and embedding endpoints remain excluded even when a provider opts into custom Vision. Local-only still blocks cloud, reflection/memory role allowlists remain enforced, and role-specific surface/deep text preferences cannot override heavy-tier ordering; only the global manual route can. Nested deep tool scopes preserve the Vision route selected by the outer image scope.
- Source changes and GitHub fetch-back are complete. Tests have **not** been executed under the current owner verification waiver. TTFT improvement is not measured in this environment; keep TASK-021 in progress until local latency benchmarks and the task's runtime acceptance checks are authorized and completed.

- Additional TASK-022 audit: cancellation predicate is now wired to the active TTS generation, so session stop invalidates retry waits and prevents delayed retries from continuing after cancellation. Regression test added for cancellation during backoff. Static inspection only; tests still not executed.

- Retry/failover audit hardening: HTTP 429 is no longer immediately retried (provider cooldown/Retry-After owns recovery). Provider errors can independently mark same-target retry safety; Google endpoint errors remain eligible for alternate-route failover but are never replayed against the same target because failed requests may consume daily quota. Added regression coverage for 429 and same-target safety. Tests remain unexecuted.

- Additional integration audit: provider-level regression coverage now verifies Google failures remain failover-eligible while same-target retries are disabled. Local TTS retry classification now includes `subprocess.TimeoutExpired`, covering Piper process timeouts without retrying permanent model/configuration errors. Corresponding tests added; execution remains pending.

- Retry cancellation hardening: `_cancelled` now accepts `threading.Event`-style objects, predicates, and boolean flags; added regressions for `True` (abort before operation) and `False` (allow operation). Static review only; runtime test execution remains pending.


## TASK-023 Initial Implementation Notes (2026-11-30)

- Started TASK-023 on the existing `new-main` branch; no branch was created.
- Added `kira/tts_bridge.py`: provider-neutral `TTSBridge`, `get_speakers()`, per-character backend/voice routing, validated profile selection, a local Speaker adapter, and a callback adapter for cloud/plugin SDK integrations.
- Exposed backend registration, default-backend selection, character voice profiles and speaker discovery through `VoiceApplicationService`. Local Piper and Kitten are registered as distinct backends; cloud integrations can be injected without importing provider SDKs into the core.
- Extended the local Speaker session with explicit `character_id`, `voice_id` and emotion metadata. Piper/Kitten synthesis now resolves character-specific voice settings; Persian text from Kitten profiles falls back to Piper. Streamed local speech now retains the active character identity.
- Updated runtime and session speech call sites to pass the explicit character ID; extended voice service/port contracts accordingly.
- Added `tests/test_tts_bridge.py` and regression coverage in `tests/test_voice_application.py` and `tests/test_voice_tts.py` for local/cloud routing, speaker discovery, profile validation/rollback, default backend switching, character isolation, Piper/Kitten selection and emotion propagation.
- Static review only. Python tests and Windows audio runtime have not been executed in this GitHub-only environment. A concrete cloud provider SDK adapter is not bundled; the bridge exposes the callable integration contract for provider/plugin registration. Keep TASK-023 in progress pending concrete cloud integration and runtime verification.


## TASK-023 Integration Follow-up (2026-11-30)

- Split local engine discovery into Piper and Kitten backend IDs. Kitten exposes its supported `pico`, `nano` and `mini` model inventory without loading model weights.
- Added optional cloud-backend injection to the voice composition factory; plugin/provider implementations can register through `register_tts_backend` and use the same `get_speakers` / `speak` contract.
- Preserved the shared application settings reference while applying isolated per-character rate/volume snapshots to the local Speaker. Character TTS profiles are mirrored into the active Speaker snapshot so synthesis workers see the current mapping without mutating global settings accidentally.
- Made missing character IDs an explicit routing error at the bridge boundary; UI/runtime call sites now pass character IDs for direct and streamed local speech.
- Static inspection found and corrected the Persian-on-Kitten fallback, scalar emotion normalization, profile rollback, and stream-generation reset edge cases.
- No tests were run. Cloud provider SDK wiring and Windows audio acceptance remain pending; TASK-023 remains in progress.


- Cloud stream integration: when a character maps to a cloud backend without a streaming API, the voice service buffers the growing transcript and invokes `speak` exactly once at stream completion; it never replays partial snapshots. Cancellation/direct speech clears the buffer, and cloud failures are contained at the stream boundary. Regression coverage was added; execution remains pending.

- Character lifecycle integration: new character profiles initialize an empty `character_tts_profiles` entry, and character deletion removes it. Existing preference saves preserve the backend/voice mapping; lifecycle regression tests were added.

- Added additional regressions for explicit character identity in local streaming sessions and for one-shot cloud stream buffering. These remain authored only; local pytest execution is still blocked.


## TASK-024 Implementation Notes (2026-11-30)

- Added an early target-drive free-space gate to update_kira.bat: updates abort before Git fetch/stash/checkout when less than 1 GiB is free.
- Before applying fetched changes, the updater extracts the backup helper from the fetched new-main commit and snapshots tracked executable/configuration files into timestamped backup_prev storage. Snapshot creation checks the estimated backup size plus a 512 MiB safety margin and publishes LATEST.txt only after the snapshot is complete.
- Added rollback.bat and scripts/rollback_update.ps1. Rollback validates the latest snapshot and file count, refuses to overwrite staged/unstaged post-update work or a different current branch, resets to the recorded pre-update commit, and restores the executable/configuration snapshot.
- Backup snapshots exclude ignored user data, virtual environments, model caches and credentials; only tracked executable/configuration files are included.
- Added backup_prev/ to .gitignore.
- Remote source inspection only. Windows batch/PowerShell behavior, low-disk abort, snapshot integrity and an end-to-end update/rollback cycle have not been executed. Keep TASK-024 in progress pending Windows acceptance testing.

- Final integration review found stale bridge state when the application settings object was replaced (for example, after loading another character/profile): the bridge retained deleted/old character mappings, and parameterless speaker discovery defaulted to Kira instead of the active character. Added full profile-map synchronization in the settings setter and active-character resolution in `get_speakers()`.
- Deferred cloud backend registration now honors an existing `tts_engine` setting as well as `default_tts_backend`. Added regression coverage for active-character discovery, profile replacement/removal, and late registration of the configured default engine.
- TASK-023 source changes and regression tests are authored. Execution and Windows audio acceptance are still pending; keep task in progress until those checks are run.

- Local backend precedence correction: when `default_tts_backend` selected Kitten but the legacy `tts_engine` setting still said Piper, the bridge and Speaker could disagree. Local synthesis and the Kitten eligibility helper now honor the bridge's selected default before the legacy setting; added a regression test for conflicting values.

- Live UI integration follow-up: the voice settings page can mutate the shared settings dictionary without replacing it. The voice service now refreshes bridge profiles/default engine before discovery, direct speech and stream reset, and mirrors only routing/model keys into the Speaker's isolated per-character settings snapshot (preserving per-character rate/volume). Explicit local engine changes in the existing UI update the bridge default while unchanged UI values preserve a plugin/cloud default.
- Added regression coverage for live UI engine changes after per-character settings snapshots have been applied. Tests remain unexecuted.

- Additional stream lifecycle regression coverage: stopping a buffered cloud stream must discard its text without calling the cloud backend; switching from a cloud-backed character stream to a local-backed character stream must discard the old cloud buffer and resume local streaming. These tests are authored but not yet executed.
- Scope clarification: the bridge deliberately exposes an SDK-neutral `CallableTTSBackend` and backend registration/injection. No concrete third-party cloud TTS SDK/provider is present in the repository to bind here; adding a vendor-specific provider would require selecting and configuring an actual provider. The acceptance path is exercised with injected cloud adapters.


## TASK-024 — implementation complete (2026-11-30)

- Closed the rollback safety gaps: each snapshot now records the exact post-update HEAD; rollback refuses to reset if HEAD has moved since that update, protecting later user commits.
- The updater records the commit created by `git stash`; rollback never auto-applies local changes, but reports the exact stash object and safe `git stash apply <sha>` command.
- Snapshot integrity accounting excludes all metadata files, while the snapshot now also includes tracked `.bat` and `.ps1` launch/maintenance scripts.
- Implementation is complete on `new-main`. Windows CMD/PowerShell acceptance tests are intentionally assigned to the repository owner and have not been run by this agent.


## TASK-022 / TASK-023 implementation follow-up (2026-11-30)

### TASK-022 — safe streaming startup retry
- Added bounded same-route retry while opening a stream and waiting for its first non-empty provider chunk. It uses the existing maximum of two retries with 250 ms / 500 ms exponential backoff and records retry telemetry.
- Retry is allowed only before any provider content chunk is received. After the first raw chunk, the stream is never replayed or failed over, even if LeakGuard has not released visible text yet; this prevents duplicate answer fragments.
- Same-target safety remains provider-specific. Google LLM requests that may consume quota on failure are not replayed; the router may still fail over to a different eligible route.
- Native function-call retries remain inside HybridRouter.chat_with_tools; the ToolAgent only receives the final structured result and executes its calls after that method returns. A partial streamed tool block is rejected on interruption and is never executed.
- Added regressions for transient pre-token recovery, retry telemetry and zero retries after partial output. Tests are authored but not executed.

### TASK-023 — concrete Gemini Cloud TTS
- Added GeminiTTSBackend (gemini_cloud) using the existing google-genai dependency and the Google connection selected by gemini_live_provider; credentials are read at call time and are not copied into character profiles.
- Added the gemini_tts_model setting (default gemini-2.5-flash-preview-tts), supported voice discovery, and distinct default voices for Kira (Kore), Ren (Charon) and Mika (Aoede). Per-character profile voice IDs override those defaults.
- Registered the backend in VoiceApplicationService, exposed it in the voice settings default-backend selector, and added an asynchronous Speaker sentence-synthesis path. Returned WAV payloads are validated, staged in Speaker's managed temporary directory and played through the existing Qt audio queue; network synthesis runs off the Qt thread.
- Emotion labels are translated to Gemini TTS delivery-style instructions. Cloud streamed replies remain buffered and are synthesized once at final completion; cancellation discards the buffer.
- Added adapter, service-routing, UI-selector and Speaker-worker regression tests. Tests and live Google API / Windows playback acceptance are not executed in this remote-only environment; both tasks remain in progress pending runtime verification.

## Selective authority-cutover fixes transferred from legacy `کیرا-rust` (2026-11-30)

- [x] Selective transfer completed on `new-main`: 5 of the 11 legacy commits were ported as compatible fixes; no branch merge/cherry-pick was performed.
- **Transferred fixes:** `dd926ce` moves self-model bootstrap outside the per-character integration lock to prevent lock-order inversion; `0f430c3` makes repeated authority activation clear a stale rollback-disable marker when explicitly requested.
- **Transferred durability set:** `7cb32e1` adds durable marker unlink; `070839c` uses it for authority marker cleanup; `020ecf8` safely handles an absent marker directory. Directory fsync remains POSIX-only by design; Windows uses unlink without directory fsync.
- **Excluded after audit:** `30dbf75` and `77fcf59` target the retired Python runtime guard; `9180e40` and `02ccc8e` are stale Stage 5 tracker edits; `f2c19a0` and `2eca64b` duplicate explicit native-extension failure handling already present on `new-main`.
- Static fetch-back review confirms all five fixes are present on `new-main`. Tests are intentionally left to the repository owner; no claim of runtime verification is made.

- Gemini Developer API audio payloads are raw mono 16-bit PCM by default; the adapter wraps them as 24 kHz WAV before Speaker playback. TTS retries are limited to transient server/transport failures; permanent API errors and malformed audio are not retried.

- ToolAgent catalog-expansion retry now checks whether any tool actually executed. A successful `windows_control_info` result is never replayed merely because the full catalog was not attached; regression added.

## Authority marker clarity follow-up (2026-11-30)

- Added `RustMoodShadowIntegration.has_active_authority_marker(character_id)` to expose a lock-protected check for the durable active-authority marker without duplicating its path logic.
- Clarified the missing-native-extension exception in `RustSelfAwarenessShadow.create()` to state that production emotion cutover cannot proceed without the Rust extension.
- No tests were run; runtime verification remains with the repository owner.


## High-risk audit remediation (2026-11-30)

- [~] **Database recovery rollback:** recovery restores the original quarantined database and its -journal / -wal / -shm sidecars if quarantine movement, backup merge, or replacement write fails. A failed partial replacement is removed before the original files are returned. Regression coverage is authored; execution remains pending.
- [~] **Rust integration lock ordering:** classification facade bootstrap enters mood.character_scope() before acquiring the per-character integration lock, removing the lock-order inversion in user-message and feedback classification. tests/test_rust_integration_lock_safety.py asserts the integration lock is not held during mood-scope bootstrap and verifies idle lock collection.
- [~] **Idle lock retention:** the per-character lock registry uses weak values. Idle locks can be collected instead of being retained for every character ID ever seen. The native Rust aggregate uses owned state values; no Arc / Rc reference-cycle graph was found in the inspected core, so no speculative Rust ownership rewrite was made.
- [~] **Test/CI coverage:** added a manual-only core safety workflow for Rust formatting/tests/Clippy and focused Python persistence/integration regressions. It is intentionally not triggered automatically, preserving the repository owner's GitHub Actions quota.
- [~] **Tracker/source consistency:** restored the complete RustMoodShadowIntegration implementation that the eef2d6b commit had replaced with the retired 191-line runtime adapter. The restored implementation retains has_active_authority_marker; production kira/mood.py call sites require this facade. Current lock regressions live in tests/test_rust_integration_lock_safety.py. The older tests/test_rust_runtime_integration.py targets a retired API and is intentionally excluded from the manual workflow pending migration.
- **Verification:** regression tests are authored but not executed. No GitHub Actions run was triggered. Keep these items in progress until the owner authorizes local/native verification.


## Legacy learning import compatibility fix (2026-11-30)
- Fixed the native legacy importer so learned personality traits from older Python profiles are clamped to the current Rust learning band (using the active native default policy) rather than aborting the entire character import.
- The migration retains the nearest allowed learned value for each trait; invalid/non-numeric values and invalid evidence continue to fail closed.
- Added a Rust regression covering both upper and lower band overflow for `assertiveness` and `warmth`, then restores the generated learning payload through the native validator.
- Verification: regression authored; Rust tests/build were not executed in this GitHub-only environment. Owner-run tests remain pending.

## Legacy learned-trait startup migration fix (2026-11-30)

- Fixed first-start Rust Authority migration when a legacy `personality_traits` snapshot contains drift but has no corresponding `feedback_evidence.applied` record. Previously the native importer rejected the entire character import and aborted Kira startup.
- The importer now refuses to invent feedback provenance: unverified trait drift falls back to the character's canonical baseline while existing feedback evidence records are retained. Verified learned traits with applied evidence continue through the existing bounded/clamped migration path.
- Added a Rust regression covering drift with only observed (not applied) feedback evidence and asserting both baseline restoration and evidence preservation.
- Tests/build/PyO3 import were not run; owner verification remains required on Windows.


## Character voice regression — focused delivery (2026-11-30)

- Root cause: Rust's default delivery scoring made high patience/carefulness dominate the `focused` behaviour even in ordinary chat (notably Ren). In task mode, the previous +48 focused bonus and strong penalties against playful/teasing/flirty/sarcastic delivery further flattened every character. The Python prompt then explicitly told the model to keep personality subtle.
- Fixed on `new-main`: reduced the baseline focused score so carefulness does not imply a permanently restrained voice; reduced task-mode suppression while retaining focused task organization; rewrote the focused delivery guide to preserve each character's normal warmth, wit and conversational voice.
- Added Rust regression coverage asserting Ren's baseline selects curiosity rather than permanently defaulting to focused.
- Test/build status: NOT RUN by request; user will run local tests and rebuild the Rust extension on Windows. The Rust source change requires rebuilding the native extension before it affects the running app.


## Ren/Mika conversational voice follow-up (2026-11-30)

- Verified the character prompt pipeline: `main_window_chat.py` creates `character_context`; `ContextRequest` carries it; `ContextBuilder` appends it to the final system prompt. The persona layer was not missing from this path.
- Follow-up hardening: added explicit everyday-voice guidance in `kira/personas.py` so Ren remains calm and analytical without sounding like a formal news bulletin, and Mika remains warm, lively and expressive without defaulting to a clinical/medical-professional register in casual chat.
- Added regression assertions in `tests/test_characters.py` to ensure each voice guide is present only for its intended character.
- The earlier Rust delivery scoring and focused-prompt changes remain in place. The attempted extra mood-trait projection was reverted; existing per-character `character_scope` already receives profile traits, and the Rust baseline remains the source of truth.
- Tests/build: NOT RUN by request. User-owned Windows verification remains pending; rebuild the Rust extension to include the earlier Rust delivery change.
