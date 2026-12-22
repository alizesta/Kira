# Host startup phases (OPT-077)

`Host::start_with_crash_evidence_sink` in `rust/kira_host/src/bootstrap.rs` is the single Composition Root.
It used to be one ~700-line function. It now only calls the private phase functions below, in this exact
order. The bodies were moved verbatim; no service, registry, runtime, store or event hub was added or
duplicated, and the public `Host` API is unchanged.

**Order is load-bearing. Do not reorder phases.** In particular Settings recovery and the legacy-credential
migration (SEC-003/SEC-014, phase 8) run before provider reconciliation (phase 10), and the Runtime
(phase 7) starts before the chat store opens (phase 9). Each phase function has a one-line responsibility
comment in the source.

| # | Function | Kind | Responsibility |
|---|----------|------|----------------|
| 1 | `open_credential_vault` | persistence | data directory, Host-owned OS credential vault |
| 2 | `create_safety_services` | construction | event hub, request registry, startup health, crash evidence |
| 3 | `create_profile_session_diagnostics` | construction | character profiles, sessions, diagnostics + profile probe |
| 4 | `create_settings_service` | construction | Settings service with vault and event sink |
| 5 | `create_media_services` | construction | voice, device inventory, capture, vision-live, brain |
| 6 | `create_memory_emotion_domain` | persistence | Memory/Emotion services with legacy sidecar files |
| 7 | `build_and_start_runtime` | wiring | register all services in fixed order, build and start the Runtime |
| 8 | `recover_settings_secrets` | recovery | Settings recovery, then legacy-credential journal |
| 9 | `open_chat_store` | persistence | chat transcript database |
| 10 | `load_provider_routing` | persistence | route table/registry, reconciliation, orphan cleanup |
| 11 | `build_gateway_and_planner` | wiring | model gateway and per-turn route planner |
| 12 | `create_presence_prompt` | persistence | Presence and shared prompt |
| 13 | `open_kode` | persistence | Kode service |
| 14 | `install_live_memory_provider` | wiring | Live voice memory block (OPT-085) |
| 15 | `open_projects` | persistence | project store |
| 16 | `create_chat_service` | wiring | chat service + Memory, crash evidence, Kode approvals |
| 17 | `create_tool_setup` | wiring | Chat tool factories (Kode, diagnostics, screenshot, desktop) |
| 18 | `attach_chat_runtime` | wiring | attachment file, Brain, Emotion, voice turn clock |
| 19 | `register_host_ipc` | IPC | command dispatcher and its handlers |
| 20 | `register_skills_and_mcp` | IPC | Skills and MCP; MCP tool factory joins the Chat tool set |
| 21 | `install_composite_tools` | wiring | composite Chat tools, Live tool executor (OPT-081) |
| 22 | `register_settings_and_brain_ipc` | IPC | Settings and Brain-reflection commands |

Handles are passed to phases as clones; values the original code moved (stores, registries, services)
are still moved. The non-`Send` application `Runtime` is returned by phase 8 and stays on the caller's
main-thread stack frame, as before.

## Evidence and current verification (2026-12-22)

The following Linux results are historical execution evidence for the recorded scratch-clone revision, not a claim about the current HEAD:
- `cargo test -p kira-host --lib`: 281 passed, 1 ignored.
- Integration suites `bootstrap` (19), `device` (16), `domain_parity` and `app_domain_parity`: all passed.
- `tests/bootstrap_phases.rs` contains 2 failure-semantics tests: startup aborts when the data directory cannot be created and when the chat database has an unknown layout.

Current CI context:
- Windows Installer run `50899803282` on HEAD `c6ca768` is pending with no Job started at the last check; it has not confirmed the current full Host/Bootstrap suite. Run `50899048545` on `7627244` was cancelled before a job started; earlier run `50896930609` on `766686e` was still running Product Rust/Host tests.
- The previous Installer run `50896893442` stopped in the App test suite because three schema fixtures were stale; later commits `440fd89` and `766686e` updated them to the current schema v16. A fresh Windows run must confirm the correction.
- Do not treat the earlier 19/19 Bootstrap result on commit `abc81c12` as verification of the current code.

## Remaining work

- OPT-077's named phase extraction is present in source and documented above. A deterministic test for the required Settings recovery → legacy credential migration order is still missing. The task remains deferred by owner instruction; do not expand or reorder phases without reactivation.
- OPT-076 instrumentation is now present in `bootstrap.rs`: each named phase records elapsed milliseconds and emits the timings after the telemetry sink is installed. It records phase names and durations only.
- The UI-ready boundary (process start to main window shown) is not yet recorded, and no owner Windows baseline of at least 5 cold + 5 warm launches has been supplied. Therefore no startup improvement or deferrable phase may be claimed.
- OPT-078 remains conditional and deferred until those measurements show a deferrable bottleneck; security, credential recovery, persistence and startup-health phases must not be deferred.
