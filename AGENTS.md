# Agent playbook (read this first, keep it short)

## Rules
1. Claim first: see the claim-before-work rule in `PROJECT_TRACKER.md`. One task per session.
2. Never read the whole tracker or large files. Use `grep -n` / `sed -n` for the needed part.
3. Run `git log --oneline -10 origin/new-main` before starting and again before committing.
4. Split big tasks; commit each working step and note what is left in the task's tracker entry.
5. Cap command output (`| tail -30`, `cargo test -q`). Do not paste logs or code into chat.
6. Do not poll CI for long; push, check once or twice, record the state.
7. Stay inside the claimed task. Note other defects in the tracker instead of fixing them.
8. Reply to the owner briefly: result, what is unverified, next step.

## Skills (recipes)
- **Find work:** `grep -nE '^- \[ \]' PROJECT_TRACKER.md | cut -c1-160`
- **Rust check:** `cd rust && cargo test -q -p <crate> 2>&1 | tail -30`
- **UI check:** `cd ui && npm test && npm run typecheck && npm run contracts:check`
- **No direct push:** put a patch script plus a temporary workflow on `bot/<task>`; CI applies it to `new-main`, tests, commits. Delete the workflow afterwards.
