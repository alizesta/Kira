# KRP-014 — Rust Harness Engine / PyO3 adapter handoff (2026-12-09)

## Status

**In progress; not accepted as complete.** The Rust Engine now has a source-level PyO3 bridge and a Python compatibility facade, and the Chat/background plus restored-approval entry points have been switched to that facade. The extension has not been compiled or imported in this environment, and the production Plan/Kode loops are not migrated. The legacy `kira/harness/runtime.py` is intentionally retained.

## Implementation added in this slice

### Rust boundary

- `rust/kira_harness_core/src/python_engine.rs` adds `HarnessEngine`, wrapping a shared `Arc<RunStore>` and the existing Rust `Engine`.
- Exposed operations: `submit`, `resume`, `restore`, `handoff`, `cancel`, `subscribe`, and `snapshot_current`.
- Provider and capability calls cross two narrow Python ports. Rust remains the Run transition, budget, approval-ticket, checkpoint, idempotency and persistence authority.
- Long-running calls use PyO3 `Python::detach`; callbacks reacquire the interpreter using `Python::attach`.
- `PyRunStore` now shares its `Arc<RunStore>` with `HarnessEngine`, so both views address the same SQLite connection/state.
- Cancellation is polled during model/action work and can also synchronously cancel a paused Run. The PyO3 cancel method releases the GIL while waiting for the active Run to relinquish its lock, then removes the pending approval through the normal Rust transition.
- A separate `ActionPort::final_result_output` hook keeps the user-facing result format when a persisted approval is resumed without another model turn.

### Python adapter and callers

- `kira/harness/native_runtime.py` implements `RustHarnessRuntime` and the Python `ModelPort`/`ActionPort` implementations. It converts the returned Rust snapshot into the existing chat-facing Run view.
- The Action port continues through the existing `Dispatcher`, `ToolAgent` capability facade, authorization/approval checks and verifiers. It does not execute tools directly.
- `kira/harness/adapters_chat.py` now imports the Rust facade for Chat and background Runs.
- `kira/tools/agent.py` now uses the Rust facade for restored approval handling.
- `kira/harness/store.py` preserves the exact JSON argument string bound into a Rust approval ticket when the UI saves its decoded dictionary view. A mismatch or malformed payload drops the pending approval fail-closed.
- The established capability digest helper is reused so ticket verification is stable across processes using this adapter.

## Regression coverage authored

- `tests/test_harness_native_runtime.py`: Python model/action ports, native/text call decoding, cancellation propagation, direct-result formatting, snapshot conversion, and Python-view synchronization after a paused Run is cancelled.
- `tests/test_harness_native_pending_store.py`: decoding for UI reads while preserving signed JSON args, and fail-closed behavior on changed args/tool names.
- `tests/test_harness_native_engine.py`: PyO3 extension integration for a plain Run, approval/resume exactly once, and immediate cancellation of a paused approval. These tests skip when the extension is not built.
- `rust/kira_harness_core/tests/engine_loop.rs`: a Rust regression covering removal of the durable approval when a paused Run is cancelled.

**None of these newly authored tests have been run in this environment.** They are source artifacts, not passing test evidence.

## Remaining work before KRP-014 can be accepted

1. Build/import the extension with `maturin develop --manifest-path rust/kira_harness_core/Cargo.toml --features python-extension` (or the repository's release packaging command); fix every compiler/import error.
2. Run `cargo test --locked -p kira-harness-core`, `cargo test --locked -p kira-harness-core --features python-extension` where supported, and the focused Python tests for the adapter/pending store. Record real results; do not infer them from authored tests.
3. Exercise the Chat stream, background queue, cancellation, approval, process restart/restore and character/session isolation against the built extension.
4. Migrate the Plan loop (`kira/harness/plan_profile.py` and `plan_loop.py`) and Kode mission loop (`kira/harness/kode_loop.py` and `kira/auto_agent.py`) without bypassing the single Rust execution/policy owner. Their current custom loops are still Python.
5. Prove parity and zero production callers of the legacy loop, then delete `kira/harness/runtime.py` and its runtime-only tests in the same cutover. Do not retain it as a production fallback.

## Compatibility and security boundaries

- Existing persisted Python approval tickets may not have the same Rust checkpoint shape/ticket digest. Restore must remain fail-closed for unsupported legacy tickets; do not rewrite a signed payload just to make it load.
- The production Dispatcher and Python ToolAgent capability facade remain temporary ports until the Rust capability/ACI/broker task (KRP-019) owns them. This slice does not claim that Python policy ownership has been retired.
- The Tauri command/event host is not wired by this adapter; that belongs to the Tauri/IPC tasks.
- No user settings, character profile data, model credentials or user database contents were accessed or migrated by this source change.

## Validation environment and owner gates

- Python 3.13.5 is available.
- `cargo` and `rustc` are not installed in the current runner; no local Kira checkout is mounted.
- GitHub Actions were not run.
- Therefore no Rust compile, Rust test, PyO3 import, Python project test, Windows test or runtime acceptance is claimed.
- Rollback: revert the new PyO3 module/registration and Python adapter/caller imports as a coordinated change; keep the existing legacy Runtime until the new path has passed the owner acceptance gates.
