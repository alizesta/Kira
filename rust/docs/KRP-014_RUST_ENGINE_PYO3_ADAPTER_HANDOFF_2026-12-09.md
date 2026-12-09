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


## Addendum — 2026-12-09: cancellation, approval integrity and bridge hardening

The source bridge and caller wiring have continued beyond the initial handoff:

- The PyO3 verifier adapter now distinguishes a missing verifier (`None`) from a verifier that raises or returns an invalid type (`Some(false)`). A verifier failure can no longer be silently treated as a successful unverified action.
- A subsequent source review removed an accidentally duplicated `ActionPort::verify` method definition in `python_engine.rs`; the crate previously had two implementations of the same trait method and could not compile. The retained implementation preserves the missing-verifier/failed-verifier distinction above. This source correction has not yet been compile-verified.
- PyO3 `cancel()` sets the atomic signal before attempting a nonblocking lock. It returns immediately when an active Engine owns the lock, allowing a Python callback to cancel its own Run without deadlocking. A paused Run is transitioned to Cancelled immediately and its durable pending row is consumed.
- Cancellation is not reset on `submit` or `resume`; the per-Run Engine is one-shot. A cancel signal set before admission is honoured and prevents the model provider from running.
- Restoring into an Engine that already owns a Run is rejected. This prevents a second checkpoint from replacing a live or paused in-memory Run.
- The Chat/Background adapter feeds the original Background request to ModelGateway even when history is empty. Stop, global stop, expiry, user decline and replacement by a new request cancel paused in-memory Runs rather than leaving an approval executable.
- The Agent no longer deletes an in-memory RunStore pending row before Rust `resume()`. Rust consumes the old approval ticket; the UI mapping is cleared after completion, or retained only if the same Run paused again for a new approval.
- `RunStorePending` protects the entire signed approval metadata set (tool, args, summary, ticket, nonce, expiry and checkpoint). Missing/malformed records and modified fields fail closed. For a secret-bearing or oversized checkpoint, the durable payload contains only `checkpoint_unavailable`; no raw args/ticket/nonce are written. The marker remains available for an in-memory approval in the current process, but cannot be restored after restart and the UI save path cannot replace it with raw fields.
- Capability-ticket hashing is factored into `kira/harness/capability_digest.py`, shared by old and new adapters without importing the legacy execution loop.
- The explicit legacy fallback remains in `adapters_chat.create_runtime()` only when the installed extension does not expose `HarnessEngine`. The legacy `kira/harness/runtime.py` has not been deleted.

### Current source/test inventory

Changed source paths in this increment include:
- `rust/kira_harness_core/src/python_engine.rs`, `src/engine.rs`, `src/lib.rs`, `Cargo.toml`, `Cargo.lock`
- `kira/harness/adapters_chat.py`, `native_runtime.py`, `capability_digest.py`, `store.py`
- `kira/tools/agent.py`
- `tests/test_harness_native_runtime.py`, `test_harness_native_pending_store.py`, `test_harness_native_engine.py`
- `rust/kira_harness_core/tests/engine_loop.rs`

Current authored Python test inventory: 30 adapter/Agent methods, 11 pending-store methods and 7 extension integration methods. Rust test source inventory: 22 `engine_loop.rs` cases and 7 `verify_native_handoff.rs` cases. These counts describe source test cases, not passing test results.

### Remaining acceptance gates

1. Build/import the extension using the repository's supported maturin packaging workflow and fix every compiler/import issue.
2. Execute the focused Rust and Python tests, including the PyO3 integration tests; then run the wider supported suites and record exact counts/failures.
3. Exercise real Chat streaming, Background requests, Stop during model/tool calls, paused approval, restored approval, secret-bearing approvals and restart recovery.
4. Migrate Plan and Kode's custom loops without wrapping their existing Python loops as opaque tools or bypassing the single Rust transition/policy owner.
5. Prove parity, character/session isolation and zero production callers before deleting the legacy runtime.

No Cargo/rustc toolchain or local repository checkout is available in this execution environment. None of the newly authored tests, extension builds/imports, Windows checks or GitHub Actions were run. KRP-014 remains in progress; no acceptance claim is made.


## Addendum — approval ticket integrity and recovery semantics

A further review found that the previous Rust `resume()` took the in-memory pending value before checking the durable row. If the row had already been consumed or removed, the method returned `ApprovalConsumed` while leaving the Run in a paused state with no pending ticket. That could permanently occupy the single-Run `HarnessEngine`.

The implementation now clones the live pending value first, calls `RunStore::take_pending`, and only then clears the in-memory pending value. If the storage operation itself fails, the in-memory ticket remains intact so the caller can retry. If the row is missing, malformed, or its signed fields do not match the live pending value, Rust clears the pending field, records a safe error/output, and transitions the Run to terminal `recovery_required`; the capability is never called.

For the deliberately non-restorable `checkpoint_unavailable` path, the durable row is accepted only when it is exactly the one-field boolean marker. This permits the current process to consume the already-held in-memory approval without writing the secret-bearing arguments/ticket/nonce to disk. The marker contains no material from which an approval can be reconstructed after restart.

Additional caller/lifecycle hardening:
- The Chat Run compatibility view now exposes the durable Run sequence in `state.run.sequence`.
- Direct-result formatting imports and calls the standard outcome classifier; a dedicated test covers that Chat hook.
- Approval normalization uses the correct whitespace regex.
- When a transient bridge error leaves a Run paused, the Agent restores the same approval/session mappings instead of orphaning the still-persisted ticket.
- Session/global Stop handles restored approvals without a live paused tuple. If scoped cancellation cannot commit, the pending mapping remains available for retry; global Stop uses `RunStore.stop_all` before clearing remaining UI/store mappings.
- A restored or copied approval whose durable row has already been consumed now ends in `recovery_required`, rather than retaining a dead paused Engine.

Current Python test source counts after these additions: 30 adapter/Agent tests, 11 pending-store tests and 7 extension integration tests. Rust test source counts: 22 `engine_loop` cases and 7 `verify_native_handoff` cases. No execution result is implied by these counts.


## Addendum — Plan/Kode caller audit and adapter context

Source audit: [KRP-014 Custom Loop Migration Audit](KRP-014_CUSTOM_LOOP_MIGRATION_AUDIT_2026-12-09.md).

The Chat/Background adapter also propagates the active cancellation event through the existing cancellation_scope for ModelGateway and capability handlers. During submit/resume it installs the Run ID in request_trace only when no outer request ID exists, then resets the context on exit.

Plan and Kode are not migrated to HarnessEngine:
- plan_profile.run_planned_turn still records coarse states around a Python PlanLoop callable. The Python PlanLoop owns plan validation, step dependencies, retry/replan, per-step verification and final review.
- kode_profile.run_mission still instruments the Python AutoAgent/kode_loop with a Python RunRecorder. The Python loop owns action parsing, cycle/error guards, finish gates and mission checkpoints.
- These profile wrappers do not move the model/action loop to Rust. Wrapping either whole loop inside a single ActionPort would retain the second loop and fail the single-runtime objective.

Current source test inventory after the latest fetch: tests/test_harness_native_runtime.py — 30 methods; tests/test_harness_native_pending_store.py — 11; tests/test_harness_native_engine.py — 7; rust/kira_harness_core/tests/engine_loop.rs — 22 cases; rust/kira_harness_core/tests/verify_native_handoff.rs — 7 cases. All counts are source inventory, not pass results.

## Addendum — planned Run character binding

A source review of the real ToolAgent caller found that run_planned_turn was called without its optional character_id, while the helper defaulted every such Run to `kira`. The active `_turn_session_id` is explicitly the character scope used by ToolAgent, TaskPlan and system-access policy. This caused planned Run records for Ren/Mika to be attributed to Kira.

The helper now infers the Run's character from the active session when no override is supplied, with the existing Kira fallback retained for ownerless turns. An explicit `character_id` remains authoritative. Added parameterized Ren/Mika regression cases and an explicit-override case in `tests/test_harness_plan_profile.py`.

Source commits:
- `8466e32175ced18a1a06aa1bec930ce1d5aa74d7` — fix planned Run character binding.
- `537a16fbb5fa39062bbff8af66226a64e97ddfa9` — add character-scope regressions.

These tests are authored but not executed in this environment; no Rust/PyO3 build or runtime acceptance is claimed. KRP-014 remains in progress, and the Plan/Kode model/action loops are still Python-owned. Also added `test_terminal_store_failure_does_not_mask_original_plan_error`: when a Plan raises and persisting its terminal FAILED state also fails, the original Plan exception remains the exception observed by the caller. Source/test commit: `8a4e90e5642b83acb6f63cddcea7e6dca5b87de9`. Kode's `run_mission` received the same fail-closed exception treatment: a failure while writing terminal `FAILED` is traced by exception type without masking the original Kode agent exception. Regression: `test_terminal_store_failure_does_not_mask_original_kode_error` in `tests/test_harness_kode_profile.py`. Source/test commits: `6529cf5edbb76f0d0f672e4a2f6c357891b87c54`, `185d4cb90b780cfe76173b77962be0b33f96990c`. Also added `test_run_store_admission_failure_blocks_kode_execution`, proving the Kode agent is not entered when the initial durable Run transition fails. Test commit: `067c8b2ebe94aaf52118c97bed47d5ab050ff98e`. Both tracked wrappers now validate loop output type before applying the terminal success/stop decision: non-dictionary Plan/Kode results are converted into typed `TypeError` failures and their Run is moved to `FAILED`. Tests: `test_invalid_turn_result_is_recorded_as_failed` (`71775104368d19d302142bd6a2dfb3bdf061d7c2`) and `test_invalid_kode_result_is_recorded_as_failed` (`4673a2e04ce1ccfd65d0d6191b9ecba1cd37a2e0`); source commits: `e85468f873adee45ea3168ddcd2eec21e0665b12`, `2d58d174b1365aea821db0520f760c10226eeff3`. A further source review confirmed that `TaskStore.save()` reports persistence failure by returning `False`, not necessarily by raising. `run_planned_turn` now checks that result, fails the Run before reporting completion, and preserves the original exception if the FAILED transition itself cannot be committed. Regression: `test_task_plan_binding_save_failure_marks_run_failed` (`374c631abe45a1a0772a67675a9cdd0a4b93cd9c`); source commit: `da6df7a1cec459d7e4f3d0f5e1b132671f008ab7`. This closes the TaskStore `False` return path as well as exception-based failures; the test injects a `False` result explicitly. On either `False` or an exception, the in-memory `TaskPlan.run_id` is restored to its previous value before the Run is failed; regression assertion is in `test_task_plan_binding_save_failure_marks_run_failed` (follow-up commits `6efa16e1cb0e53718beb1e85e6544d97463a2c7d`, `4ffbde08e0f05eebc27bd331bd83278fc15d9728`). Both the Plan transition helper and shared `RunRecorder.to()` now reject an explicit `False` from a RunStore adapter as failed persistence (production PyO3 RunStore raises on store errors and returns a sequence on success). Added tests proving that false-return during initial admission prevents the Plan callable and Kode agent from starting: `test_false_run_store_transition_blocks_the_planned_turn` (`bb9e339d54679ef63af5085022ab127273118f64`) and `test_false_run_store_transition_blocks_kode_execution` (`b259d1a9c22ff917f067351c146c781646e35257`). Source commits: `f64862b533e2b4d6fa811c4b82cfce0d0ca4fcdd` (Plan), `b490c218acbffb3530d1cdfd045335eeccb628c3` (shared RunRecorder).


A partial Kode admission failure was also covered. `run_mission` now includes the initial `ADMITTED`/`CONTEXT_READY` transitions and the coarse `MODEL_TURN` transition inside the same failure boundary as `agent.run()`. If a later admission write fails after an earlier state was committed, the wrapper attempts to persist `FAILED`, then re-raises the original persistence error; the Kode agent is never entered. Added `test_partial_run_admission_failure_records_failed_before_reraising`. Source commit: `1ad17a10f728a0ad02fb1b6413e661d74ecbc371`; test commit: `dcf702df64ff0b893d7a3d335202643896f1e901`. This focused regression is authored, not executed.

Kode terminal-state persistence now shares the same fail-safe handling as startup and execution. If the final `CANCELLED`/`FAILED`/`FINALIZING`/`COMPLETED` write fails, `run_mission` attempts to persist `FAILED`, records any secondary failure by exception type, and re-raises the original terminal-write error. Added `test_failed_terminal_transition_marks_run_failed_before_reraising`, which simulates a rejected `COMPLETED` transition after `FINALIZING` and verifies the fallback `FAILED` transition. Source commit: `b60efbd3fd7f94330a4b6a77e21ed4707b3a4da9`; test commit: `eb5144234b25675f13ee032d171883c5cb00a140`. Authored, not executed.

Added `test_terminal_fallback_failure_does_not_mask_completed_write_error`: when persisting `COMPLETED` and the compensating `FAILED` transition both fail, `run_mission` preserves the original `COMPLETED` write error and records the secondary attempt only through the safe trace path. Test commit: `54f2b9f331eba429a232f84a350f74a1342af4ed`. Authored, not run.

Plan terminal-state persistence now follows the same failure boundary as Kode. If persisting `CANCELLED`, `SAFE_STOP`, `FINALIZING` or `COMPLETED` fails after the turn and TaskPlan binding succeeded, `run_planned_turn` attempts `FAILED`, traces any secondary storage failure by exception type, and re-raises the original terminal-write error. Added `test_failed_terminal_transition_marks_plan_run_failed_before_reraising` and `test_terminal_fallback_failure_does_not_mask_completed_plan_write_error` in `tests/test_harness_plan_profile.py`. Source commit: `02870ea05877f2eed98875bc2e16614e95629c0c`; test commit: `a8882f3ce0a7eb3bc871b8cd9414aca525dc9238`. Authored, not run.

Kode instrumentation is now scoped to exactly one Run. `_instrument` snapshots the Agent's original `mission`, `_exec` and `approve` instance attributes and returns a restoration callback; `run_mission` invokes it in `finally`, including when execution or terminal persistence fails. This prevents process/approval hooks that close over an earlier `_Mission` from being stacked onto a later Run using the same Agent instance. Added `test_kode_instrumentation_is_restored_before_agent_reuse`, which leaves the first Run in `POLICY_CHECK` when `FAILED` persistence is rejected, then reuses the same Agent and proves no transition is written to the old Run and the original methods are restored. Source commit: `e8a1e7dc647b3a3ed01eb092d83a5b4eb251b667`; test commit: `67c74a5abf652d35d69393f6b1b7eb989c359291`. Authored, not run.

## TaskPlan ↔ Harness Run crash-window and character-isolation hardening — 2026-12-09

The previous Plan wrapper bound `TaskPlan.run_id` only after `turn()` returned. A process crash after TaskStore had already saved a newly created plan, but before the wrapper's final binding write, could leave the durable plan attached to no Run or an older Run. The adapter also relied on `_turn_plan_ids`, although the session-scoped TaskStore must remain the source of truth when that mapping is absent.

Changes:
- Added `harness_run_scope(run_id, session_id)` in `kira/tools/tasks.py`, backed by a `ContextVar`. `TaskStore.new()` stamps the active Run ID only when the new plan's session matches the current scope. This keeps concurrent Kira/Ren/Mika turns isolated and avoids patching shared TaskStore methods.
- `ToolAgent` now passes the actual `plan.resume` flag into `run_planned_turn()`. Only an explicit resume binds and saves an existing active TaskPlan before entering `MODEL_TURN`; a fresh request cannot steal the Run binding of an older paused plan.
- Newly created plans inherit the Run ID during their owning turn, so any successful TaskStore save inside the turn already carries the correct binding.
- `ToolAgent.begin_turn()` clears `_turn_plan_ids` before each request; PlanLoop repopulates the map only for the plan participating in that turn. When that map is absent, final binding falls back to `TaskStore.latest(session)` **only when its `run_id` exactly matches this Run**. Wall-clock timestamps are not used as identity.
- Final binding is persisted even if TaskStore.new already set `run_id`; a failed save restores the previous in-memory Run ID and fails the Run closed.

Added seven Plan regressions in `tests/test_harness_plan_profile.py`:
- `test_new_task_plan_run_id_is_saved_during_the_turn`
- `test_task_plan_is_bound_before_a_resumed_turn_starts`
- `test_task_plan_run_binding_survives_a_mid_turn_failure`
- `test_task_run_scope_only_binds_the_matching_character`
- `test_task_run_scope_is_restored_after_an_exception`
- `test_latest_plan_fallback_uses_run_id_not_plan_timestamp`
- `test_fresh_turn_does_not_rebind_an_existing_paused_plan`

The Plan test inventory is now **20 methods authored, 0 run here**; Kode remains **14 methods authored, 0 run here**. Source commits: `72239b893fdcbd5cb32e6e26d2f7cb9d25fb174b` (context-local TaskStore binding), `e6fdb32b1204b43509770bd5213f06ee56951dd9` (Plan wrapper integration), `f3686fcbc3e36fa63df0ee5d6a4dda636ba6c112` (explicit-resume binding), `e89baa37fb682e8279a48299a83d243a23a09087` (ToolAgent resume propagation), `f6914a5bbe58cdfc30f84189c3ef0c6d1b4176dc` (initial three regressions), `434d4fe74eaceb9866ad1c484ec0e1fcc505096e` (character-scope and ContextVar cleanup regressions), `392bb2655005e3f378f502893a0574cfcb4254c3` (fresh-turn isolation regression), `00773de97a9029ca38389eb7fb587ab7b42ec879` (exact-Run-ID fallback), and `802394c7dc9eb711eae6b4df75ae75cc7edb8e21` (fallback regression naming). No GitHub Actions were run. Cargo/rustc and a local checkout remain unavailable; no runtime acceptance is claimed.
