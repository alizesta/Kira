# Agent playbook (read this first, keep it short)

## Active claims (small tasks with no tracker line; do not take these)
- `[x]` UI dependency check: declare `@kira/tokens` in `ui/package.json` — Claude 3, 2026-12-16 (`npm ci` and dependency check pass locally).
- [x] Bugsbunny BUG-053,054,057..059,080,081,083,084,090..092 — Claude 4, 2026-12-16 (rest: 077-079, 085-089, 094 open)
- [x] Bugsbunny BUG-077..079,085..089,094 — Claude 5, 2026-12-16 (done: 077-079, 087, 088, 094; 085 partial; 086, 089 open)
- [~] Bugsbunny remaining: 086,089,085,029,031,051,032..043 — Claude 6, 2026-12-16
- `[x]` Stale `kira-ipc` tests (`rust/kira_ipc/tests/ipc.rs`) — Claude 3, 2026-12-16 (`cargo test -p kira-ipc` passes locally).

## Owner approval and verification, 2026-12-16
The owner approves the pending Windows and owner sign-offs for the `[~]` tasks. This is a waiver, **not** a Windows test: where only Windows/owner checks remain, mark `[a]`, not `[x]`. It does not waive unfinished code or failing tests.

Linux run by Claude 3 (ONNX and Sherpa crates excluded): the only failure still open is the Linux-only one below; the vision and research failures seen in the full run pass after later commits (rechecked: vision, research, providers). UI tests 143/143, typecheck (no new errors), contracts check and build pass.

- Ready for `[x]` (pending test runs are now done): SEC-002, SEC-013, SEC-019, SEC-023.
- Ready for `[a]` (only Windows/benchmark left): OPT-033, SEC-003, SEC-018, SEC-021, SEC-022.
- Still `[~]`, work left: SEC-006 (remaining sinks), SEC-007 (lifecycle/canary coverage), SEC-011 (parity check), SEC-024 (live settings temp write), OPT-050 (visual check), OPT-051 (Windows runtime smoke and source audit), OPT-052 (kill-switch UI, key/drag, tests).

## Known Linux-only test failure (do not chase)
- `kira-host` `--test memory` `provider_registry_crud_persists_and_protects_built_ins`: `remove_provider` fails closed ("could not retire provider credentials") because there is no Windows vault on Linux. Verify on Windows.

## GitHub Actions (owner rule)
- Run Actions **only after all tracker tasks are finished**. Never use them to apply, commit or test a single task.
- Until then, end every commit message with `[skip ci]` (pushes to `new-main` otherwise start workflows).
- Commit directly to `new-main` (git push or the GitHub file tools). Do not add temporary workflows.
- Test locally; record anything you could not run in the task's tracker entry.

## Rules
1. Claim first: see the claim-before-work rule in `PROJECT_TRACKER.md`. One task per session.
2. Never read the whole tracker or large files. Use `grep -n` / `sed -n` for the needed part.
3. Run `git log --oneline -10 origin/new-main` before starting and again before committing.
4. Split big tasks; commit each working step and note what is left in the task's tracker entry.
5. Cap command output (`| tail -30`, `cargo test -q`). Do not paste logs or code into chat.
6. Stay inside the claimed task. Note other defects in the tracker instead of fixing them.
7. Reply to the owner briefly: result, what is unverified, next step.

## Skills (recipes)
- **Find work:** `grep -nE '^- \[ \]' PROJECT_TRACKER.md | cut -c1-160`
- **Rust check:** `cd rust && cargo test -q -p <crate> 2>&1 | tail -30`
- **UI check:** `cd ui && npm test && npm run typecheck && npm run contracts:check`
