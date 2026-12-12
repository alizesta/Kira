# KRP-028 Domain Parity — Implementation Handoff

**Date:** 2026-12-10  
**Branch:** `new-main`  
**Status:** IN PROGRESS — Research/Skills, Session and Brain behavior contracts authored; no test execution or acceptance claim.  
**Latest source commit:** `96838a292b2ed4ca140d0f06ea6f08af1abf55b0`

## Scope delivered

Extended `rust/kira_app/tests/domain_parity.rs` to six behavior-level integration tests (63 assertion macro invocations in source):

1. `research_success_failure_and_character_session_isolation_cover_kira_ren_mika`
   - Creates separate durable Research sessions for Kira, Ren and Mika using the same session identifier, plus a second Kira session.
   - Records independent source evidence and verifies each scope can open only its own source URLs.
   - Supplies a `file://` result and verifies the invalid provider result is rejected before the Ren session is mutated.
   - Checks topic/status and persisted search evidence per scope.

2. `shared_skills_keep_character_enablement_and_prompt_content_isolated`
   - Installs three instruction-only Skills into one shared library.
   - Applies global enablement, per-character additions and a per-character exclusion.
   - Verifies the resulting Kira/Ren/Mika enablement sets and the actual prompt text, not merely settings metadata.
   - Confirms all three Skills remain in one shared install library.

3. `timeout_cancellation_and_restart_recovery_preserve_research_outcomes`
   - Forces the bounded monotonic-time budget to expire without sleeping and verifies the session pauses with `time_budget`.
   - Cancels a Ren session and verifies the `cancelled` pause state.
   - Drops/reopens the SQLite repository and verifies those states survive; a previously Running Mika session is recovered as Paused because the process-local monotonic instant is not persisted.
   - Resumes and completes the cancelled session, then verifies a late cancellation/begin operation cannot reopen a terminal Done session.

4. `session_authority_keeps_character_conversation_and_request_ownership_isolated`
   - Opens independent Kira, Ren and Mika sessions through the real SessionManager.
   - Binds a conversation to Kira and verifies Ren/Mika cannot read or mutate it.
   - Attempts a character/session scope spoof and confirms indistinguishable NotFound.
   - Verifies one-live-session-per-character and that changing presentation focus does not change request ownership.

5. `brain_runtime_review_reset_and_restart_are_character_scoped`
   - Starts the real BrainRuntimeService in a Runtime and commits one review turn for Kira, Ren and Mika.
   - Verifies each character's durable turn counter advances independently.
   - Resets only Ren and confirms Kira/Mika state remains unchanged.
   - Recreates the Runtime over the same data directory and verifies all three character states survive restart.

6. `emotion_state_is_character_scoped_and_survives_runtime_restart`
   - Starts the real MemoryEmotionServices composition with Kira, Ren and Mika profiles and a deterministic clock.
   - Applies a typed "thank you" user signal only to Kira and checks the relationship projection changes only for Kira.
   - Verifies Ren and Mika retain their independent baselines.
   - Shuts down and recreates the Runtime over the same Emotion/Memory directories, then verifies all three projections recover their expected per-character values.

The file reuses the existing public Research SQLite repository/store, Skills service, SessionManager and BrainRuntimeService APIs. No production code, Python caller, Tauri/Host wiring or other agent's files were changed for KRP-028.

## Verification actually performed

- GitHub branch/file read confirmed the new file exists at the source commit and contains five integration tests with 52 assertion macro invocations.
- Existing Skills unit tests already cover per-character enablement precedence; this new file adds end-to-end shared-library/prompt checks alongside durable Research scopes and lifecycle.
- **No Cargo test, formatter, Clippy or workspace build was run.** This environment has no local Kira checkout or `cargo`/`rustc`. GitHub Actions were not dispatched. The tests are authored, not passed.

Required verification in a Rust environment:
```sh
cargo fmt --all --check
cargo test --locked -p kira-app --test domain_parity
cargo test --locked -p kira-app
cargo clippy --locked -p kira-app --all-targets -- -D warnings
```

## Remaining KRP-028 scope

- Extend behavior contracts across the remaining domains (Chat/Memory/Emotion/Settings/Voice/Vision/Diagnostics/Capabilities/MCP/Host IPC), using each domain owner's existing ports rather than adding duplicate services.
- Add failure/timeout/cancellation/recovery contracts for providers, Chat streams, Runtime shutdown and native worker faults where the real adapters are available.
- Prove cross-session and cross-character isolation through the actual Host/IPC composition, including user data persistence and migration. Current Research/Skills/Session/Brain/Emotion tests are library-level integrations, not full desktop acceptance.
- Run deterministic property/fault tests and the supported workspace suite; include Windows-specific path, SQLite and lifecycle acceptance.
- Coordinate remaining domain slices with their current owners. Do not modify another agent's in-progress implementation or claim parity based only on the six new tests.

## Rollback

Reverting `3a65384b45df782b352351fcba2952911b3265fa`, `c904d8a6aaecdd5211f40ce0ce90943cad99c729` and `b02825980b39183644e76425deafc757c24a0a1e` removes the Emotion test; reverting `96838a292b2ed4ca140d0f06ea6f08af1abf55b0` removes the Session/Brain additions; reverting the original `e71c2408588dd9726eb6d28ca675679065e5b2eb` removes the isolated integration test file. No user data, application state, production routing or legacy implementation was changed.


## Host/IPC Memory isolation slice (ChatGPT, 2026-12-12)

Added `rust/kira_host/tests/domain_parity.rs` with one Host-level integration test. It exercises `memory.add_note`, `memory.list` and `memory.delete_item` through the real Host dispatcher for Kira, Ren and Mika; checks private-note visibility, foreign item-ID deletion refusal, preservation of the owning character's note, and envelope/payload scope-mismatch rejection before write. The test uses an offline News configuration and a temporary Host data directory. Source-only review; Cargo/rustc unavailable, so no test/build/fmt/Clippy result is claimed. Commit: `eafeeab68fc63ee23a0b6efe8d33864f6cf35fc8`.


## Host/IPC Chat history isolation slice (ChatGPT, 2026-12-12)

Extended `rust/kira_host/tests/domain_parity.rs` with a second Host-level integration test. It creates a separate conversation for each built-in character, checks that `chat.list_conversations` exposes only the current character's entries, attempts cross-character `chat.update_conversation` using a known foreign conversation ID, and verifies the owner's title remains unchanged. Follow-up source review corrected the lookup to the actual `id` field emitted by `SqliteChatStore::list_conversations`. Source-reviewed only; Cargo/rustc are unavailable here, so no test/build/fmt/Clippy result is claimed.


## Host/IPC Session ownership slice (ChatGPT, 2026-12-12)

Added `host_session_ownership_rejects_cross_character_close_for_kira_ren_and_mika` to `rust/kira_host/tests/domain_parity.rs`. It creates live Host sessions for Kira, Ren and Mika; attempts to close foreign sessions using each real session ID under the wrong character scope; confirms all remain live; then closes Ren through its owner and verifies Kira and Mika remain. This is source-reviewed only; Cargo/rustc are unavailable here, so no execution/build/fmt/Clippy result is claimed.


## Host/IPC persistence and restart extension (ChatGPT, 2026-12-12)

Extended the Host-level Memory and Chat isolation tests to fully shut down the Host and Runtime, restart against the same temporary data directory, and verify that each character recovers its own durable memory item and conversation title without seeing either other character's records. Commit: `08b6a9c0c1f9c88472077fab6837db020cc38a31`. Source-reviewed only; Cargo/rustc/rustfmt are unavailable in this environment, so no test execution, formatting, Clippy or build result is claimed.


## Host/IPC Settings character-isolation slice (ChatGPT, 2026-12-12)

Added `host_settings_character_scope_isolated_and_persists_for_kira_ren_and_mika` to `rust/kira_host/tests/domain_parity.rs`. The test writes distinct `character_notes` values through the actual Settings IPC handler for Kira, Ren and Mika; verifies scoped reads return only the selected character's value; rejects a request whose envelope scope disagrees with the payload character; then closes/restarts Host and Runtime against the same data directory and verifies all three values persist without cross-character leakage. Commit: `d9fc6b95b3df6755eef0e551d04f37163b24d75b`. Source-reviewed only; no Cargo/rustc/rustfmt in this environment, so test execution, formatting, Clippy and build remain unverified.


## Host/IPC Chat submission ownership and Settings event contract (ChatGPT, 2026-12-12)

Extended `host_chat_history_isolation_holds_for_kira_ren_and_mika` to create live Kira/Ren/Mika sessions and attempt Chat submission with Kira's valid session and conversation IDs while claiming Ren or Mika ownership. The dispatcher must reject both before admitting a request. Commit: `8600b01ad44a66f6883f3a20a955fbab229d9deb`.

Extended the Settings character-scope test to inspect emitted `settings_changed` events: each event must carry the correct character scope, key, apply mode and revision, while never including the setting value. Commit: `52baab30dcbe3219c16bf7d6d8ed3427a7e5c6d4`.

Both additions are source-reviewed only; no Cargo/rustc/rustfmt in this environment, so test execution, formatting, Clippy and build remain unverified.


## Current Host parity suite inventory (2026-12-12)

`rust/kira_host/tests/domain_parity.rs` now contains four Host/IPC integration tests:

- `host_memory_isolation_holds_for_kira_ren_and_mika`: private Memory records, foreign-ID delete refusal, scope mismatch rejection, restart recovery and character isolation.
- `host_chat_history_isolation_holds_for_kira_ren_and_mika`: private conversation listings/titles, foreign update refusal, cross-character `chat.submit_message` rejection using real foreign session/conversation IDs, and restart recovery/isolation.
- `host_settings_character_scope_isolated_and_persists_for_kira_ren_and_mika`: character-scoped Settings writes/reads, envelope/payload mismatch rejection, metadata-only correctly scoped SettingsChanged events, and restart recovery/isolation.
- `host_session_ownership_rejects_cross_character_close_for_kira_ren_and_mika`: foreign session-close refusal and valid owner close behavior.

The existing Host suite also has adjacent contract coverage for Diagnostics health/readiness and shutdown (`tests/bootstrap.rs`), Voice call/mic-test lifecycle and fake-device failure (`tests/device.rs`), Vision protected settings and fail-closed capture defaults (`tests/device.rs`), MCP secret redaction (`tests/device.rs`), and Chat successful end-to-end turn/terminal event (`tests/bootstrap.rs`). These existing tests are referenced as coverage, not claimed as executed in this session. The KRP-028 acceptance scope still requires remaining failure/timeout/cancellation/recovery and cross-session cases to be mapped against every real domain adapter, and all relevant tests must execute in a Rust environment. No Cargo/rustc/rustfmt are installed in this execution environment; no tests/build/fmt/Clippy or Windows acceptance is claimed.


## Host/IPC live Chat turn isolation (ChatGPT, 2026-12-12)

Added `host_chat_turns_are_isolated_across_kira_ren_and_mika_sessions` to `rust/kira_host/tests/domain_parity.rs`. A local fake Ollama NDJSON endpoint serves deterministic responses through the real Host composition. The test creates and activates independent Kira/Ren/Mika sessions and conversations, submits one turn per character, waits for all terminal completion events, verifies each event carries the matching character/session scope, and checks persisted user/assistant transcript messages remain private to the owning character. Source changes: `c5578953fafd6f3c296e6ec090ea309d2d026244`; follow-up assertion formatting correction: `ee3aba975f18c02efec14349a926a9e276e55eb2`. Source-reviewed only; Cargo/rustc/rustfmt are unavailable in this environment, so no execution/build/fmt/Clippy result is claimed.


## Host/IPC Chat cancellation and partial persistence (ChatGPT, 2026-12-12)

Added `host_chat_cancellation_is_scoped_and_persists_only_the_user_turn`. A delayed local fake Ollama endpoint exposes an atomic request-received signal; the test waits for both the Host `request_started` event and actual provider socket acceptance before issuing `chat.cancel_request` under Ren's authenticated envelope/session. It then verifies the `request_cancelled` terminal event retains Ren/session scope, the user message remains durable, and the late assistant reply is not appended. Commits: initial test `166c4db10d9dc17366a8512922402ea46f31b017`; wait-for-in-flight synchronization `d7a3fc9e020c90f8a694af1647765494b01c5f93`; atomic provider-received gate `3e3013e8ab84acbbb5f168f139f4cd884716571f`; polling efficiency cleanup `65a374fc048e02b08a46934ee4033c5034a1170a`. Source-reviewed only; no Cargo/rustc/rustfmt in this environment, so test execution/build/fmt/Clippy are unverified.


## Host/IPC Chat provider failure and durable user message (ChatGPT, 2026-12-12)

Added `host_chat_provider_failure_keeps_user_message_and_emits_scoped_failure`. A local fake Ollama endpoint returns malformed NDJSON; the real Host Chat path must emit a terminal `request_failed` event correlated to the submitted request and scoped to Mika's session. The test verifies the user message remains persisted and no assistant reply is written. Commit: `44b3f331fa181165c9d9db75c1953511a8a5bab1`. Source-reviewed only; Cargo/rustc/rustfmt are unavailable here, so no test execution/build/fmt/Clippy result is claimed.


## Host/IPC completed Chat turn restart recovery (ChatGPT, 2026-12-12)

Extended `host_chat_turns_are_isolated_across_kira_ren_and_mika_sessions` to close the original Host and Runtime, restart against the same temporary data directory, and verify each character's completed user/assistant transcript is durable and still excludes the other characters' private turn markers. Commit: `2a344564db0a6001cb8c880f607cd9fa260bb892`. Source-reviewed only; Cargo/rustc/rustfmt are unavailable in this environment, so test execution/build/fmt/Clippy remain unverified.


## Additional owner-suite coverage mapped to KRP-028 (2026-12-12)

The remaining domain-owner suites provide behavior contracts consumed by the parity inventory (no files in those owner slices were modified):

- `rust/kira_capability/tests/capability.rs` has 13 tests covering invalid/duplicate capability declarations, deny-by-default and argument validation, scope/intent gates, exact-argument one-shot approval, external-content taint, broker execution/journaling, secret-safe parameter logging, output clipping, no blind repeat, backend fallback, missing adapter/cancellation, and adapter timeout.
- `rust/kira_host/tests/device.rs` includes Voice call/backend/mute lifecycle, microphone fake-device level/failure/device-loss behavior, Vision default-deny/protected settings, and MCP configured-server listing without environment secrets.
- `rust/kira_host/tests/bootstrap.rs` includes Diagnostics readiness/health/shutdown and a full Chat turn through the Host composition root.

These are source inventory references only. The new KRP-028 tests and the owner suites must be executed under KRP-029 before runtime parity is treated as verified.
