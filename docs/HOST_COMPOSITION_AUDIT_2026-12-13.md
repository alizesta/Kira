# Kira Host Composition and Lifecycle Audit — 2026-12-13

**Task:** OPT-006 — Reduce Host to a composition root and lifecycle boundary  
**Status:** Source refactor committed; Rust/Windows verification pending  
**Branch:** `new-main`  
**Inspected HEAD:** `d0df8449299ab3ee02561e96cd5411d66318e34f`  
**Machine-readable report:** [HOST_COMPOSITION_AUDIT_2026-12-13.json](HOST_COMPOSITION_AUDIT_2026-12-13.json)

## Result

The current architecture already had the correct lifecycle owner: `kira_app::RuntimeBuilder`. It validates duplicate/missing/cyclic service dependencies, recovers services, starts them in dependency order and shuts them down in reverse order. The Host refactor preserves that single authority and does not introduce a second service registry, Runtime, Dispatcher or EventHub.

The source-level implementation slice reduced `rust/kira_host/src/bootstrap.rs` from **1,101 lines to 674 lines** (427 lines removed, approximately 38.8%). The extracted code now lives with the application profile domain or the Host adapter responsible for it.

## Responsibility moved to the correct module

| Responsibility | New owner | Change |
|---|---|---|
| Legacy chat DB path selection | `SqliteChatStore::preferred_path` in `sqlite_store.rs` | Storage compatibility policy now sits beside the SQLite adapter. Existing `kira_memory.sqlite3` preference and `chat.db` fallback are preserved. |
| Built-in Kira/Ren/Mika profiles and legacy profile import | `kira_app::character_profile_bootstrap` | Canonical trait defaults, stock profiles, active-character import, deleted-profile handling, legacy prompt/note/trait merge and seed generation move into the character-profile application domain. |
| Provider routing driver switch | `ProviderSwitch` in `providers.rs` | Ollama/Gemini/user-provider driver selection and Settings-backed secret lookup now live beside `RouteRegistry`. |
| Character-profile prompt adapter | `ProfilePrompt` in `chat.rs` | The adapter that implements Chat's `PromptPort` from `CharacterProfileHandle` lives with Chat. |
| Session cancellation adapter | `RequestRegistryCanceller` in `identity.rs` | The bridge from session close to RequestRegistry cancellation lives beside identity/session handlers. |
| Settings change event adapter | `HostSettingsChangeSink` in `settings.rs` | Settings revision/apply-mode events are mapped to the shared Host event stream by the Settings adapter module. |

The chat path selection logic was moved without changing its existing precedence: use `kira_memory.sqlite3` when present; otherwise reuse an existing `chat.db`; for a fresh data directory, select the legacy-compatible path without creating the file during resolution.

The character migration test now lives alongside the application migration logic and uses the real default Mika profile. It verifies that a hidden built-in is not reintroduced and that custom profile prompt, notes, traits and Mika's built-in specialty prompt survive import.

## What remains in Host bootstrap

`rust/kira_host/src/bootstrap.rs` now concentrates on:
- `HostConfig` and the Host shell-facing state;
- constructing the concrete application services and storage/provider/device adapters;
- registering those services once with the existing RuntimeBuilder;
- wiring the canonical IPC registry and the domain handler modules into one Dispatcher;
- exposing `handle`, `drain_events`, shutdown and diagnostic/health handles.

This is the correct role for the Host composition root. It should not become a domain service or a service locator. The remaining service construction can be factored into small pure factory functions later where that improves test injection; another registry or parallel Runtime is explicitly out of scope.

## Lifecycle and ownership

There are two process entrypoints, but they share the same Host implementation and one Runtime instance per process:

1. The Tauri adapter starts `Host`, keeps the returned Runtime on its main-thread stack, forwards EventHub events, then calls `Host.close()` followed by `Runtime.shutdown()`.
2. The headless `kira-hostd` adapter starts the same Host, handles JSON-lines requests and drains events, then closes the Host and shuts down Runtime on EOF.

The pair `(Host, Runtime)` is deliberately returned to the entrypoint. Tauri main-thread ownership is important; this refactor does not move Runtime to a background worker or change event-drain deadlines. A future lifecycle wrapper is not justified until tests prove it preserves these constraints.

## Existing test coverage found in source

The Host bootstrap test module contains 18 integration-test functions, including a complete Chat turn through the composition root, Settings reads/writes through Runtime-owned services, StartupHealth lifecycle, headless daemon behavior, canonical IPC command registration, and project scoping.

The reliability test module contains three integration-test functions, including provider-failure queue release, bounded per-session queue admission and a 50-turn streaming/long-session soak.

Two focused regressions were added or relocated:
- SQLite database precedence for a fresh directory, an existing Tauri-only database and the legacy database when both exist.
- Legacy profile migration using the real default Mika profile, preserving built-in specialty text and user-customized fields while respecting deleted built-ins.

**Important:** these are authored/located tests, not test results. No Cargo formatter, workspace test, clippy or Windows runtime test was executed in this session.

## Remaining OPT-006 issues

- The main composition method is still substantial. Its remaining contents are now primarily concrete wiring/registration, but the next review must ensure any further split remains a pure factory boundary and continues to use the one RuntimeBuilder.
- The HostConfig allows some test overrides (network policy, offline News and microphone test factory), but substitution of every concrete provider, database, device and Windows boundary has not yet been demonstrated.
- The separate Tauri and headless entrypoints both own Runtime shutdown. This is an explicit current lifecycle contract; do not collapse it or send Runtime to a worker without preserving Tauri thread affinity.
- `kira_app` still declares direct `rusqlite` and `kira_voice_live_bridge` dependencies. Their ownership belongs to OPT-007, not this Host refactor.
- The default stderr Crash Evidence sink remains in bootstrap as a process-level fallback; the production file sink is injected through `start_with_file_sinks`.

## Verification required before completion

Run from `rust/` on the repository checkout:

```powershell
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Then run the actual Tauri/Windows startup, normal close, tray close, companion close, headless EOF, interrupted start and restart acceptance cases. Record exact tool versions, test counts and exit codes.

**Disposition:** OPT-006 remains `[~]`. The main Host responsibility extraction is committed, but the required current-HEAD compile/test and target-Windows lifecycle evidence are still outstanding.
