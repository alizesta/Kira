# Agent playbook (read this first, keep it short)

## Active claims (small tasks with no tracker line; do not take these)
- [~] Bugsbunny BUG-044 — GPT-6, 2026-12-17: Self-Observation intent/evidence orchestration and Chat wiring.
- [x] Bugsbunny completion: 060..064, 066..074 — assistant, 2026-12-17 (done; BUG-047/065 do not exist in source)
- [x] Independent scan findings SCAN-01..08 (see PROJECT_TRACKER.md) — assistant, 2026-12-17 (done)
- [~] Deep self-awareness wiring findings SELF-01..15 + integration tests (see PROJECT_TRACKER.md; exclude BUG-044-owned orchestration) — assistant, 2026-12-17
- `[x]` UI dependency check: declare `@kira/tokens` in `ui/package.json` — Claude 3, 2026-12-16 (`npm ci` and dependency check pass locally).
- [x] Bugsbunny BUG-053,054,057..059,080,081,083,084,090..092 — Claude 4, 2026-12-16 (rest: 077-079, 085-089, 094 open)
- [x] Bugsbunny BUG-077..079,085..089,094 — Claude 5, 2026-12-16 (done: 077-079, 087, 088, 094; 085 partial; 086, 089 open)
- [x] Bugsbunny remaining: 086,089,085,029,031,051 — Claude 6, 2026-12-16 (done; open: 029 telemetry sink + source checker, 031 Tauri channel, 032..043 splits except 042 redact part)
- [~] Bugsbunny completion: 029 leftovers, 031 stream channel, 032..041,043 splits — Claude 6, 2026-12-17
- `[x]` Stale `kira-ipc` tests (`rust/kira_ipc/tests/ipc.rs`) — Claude 3, 2026-12-16 (`cargo test -p kira-ipc` passes locally).

## Current phase: debugging
Former `[~]` tracker tasks were closed on 2026-12-16 by owner instruction. `[a]` items are **not verified**; their gaps are listed in `PROJECT_TRACKER.md`.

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
