# Kira Agent Instructions

**MANDATORY: Read this entire file before doing anything. These rules apply to every agent, every tool, and every session.**

## 1. GitHub-only development — absolute prohibition on local work

- The only writable project source is `alizesta/Kira` on branch `new-main`. Make every code, tracker, Bugsbunny, and documentation change through GitHub-native tools.
- The local repository is **READ-ONLY**. It may be inspected for diagnosis or comparison only.
- **NEVER** create, edit, patch, format, generate, delete, rename, or move any local project file.
- **NEVER** run local builds, tests, scripts, migrations, installers, code generators, formatters, or commands that create/modify project artifacts.
- **NEVER** stage, commit, push, pull, fetch, stash, reset, clean, checkout, switch, merge, rebase, cherry-pick, or create branches in the local repository. Read-only file inspection and diagnostics such as `git status`, `git log`, and `git diff` are allowed.
- Never download/copy GitHub files into the local checkout for editing. If GitHub-native tools cannot safely perform an operation, **STOP and report the blocker**. Never fall back to local development.
- Target `new-main` only. Before each GitHub write, re-fetch the exact target file and verify the current branch HEAD. Preserve concurrent and unrelated work; on a conflict, refresh and reconcile. **Never force-overwrite or force-push.**
- Until all tracker tasks are complete, end every commit message with `[skip ci]`. Run existing GitHub Actions only after all tracker tasks are finished. Never add temporary workflows or run Actions for an individual task.

## 2. Task ownership and scope

- Work on **one claimed task per session**. Inspect only the relevant tracker section and source files; do not read the entire tracker or unnecessarily large files.
- Claim before implementation: mark the task `[~]` with agent identity and date directly on GitHub. Never take another agent's `[~]` task or any completed/archived task.
- Stay within the claimed task. Record unrelated defects in the appropriate audit/tracker; do not fix out-of-scope issues.
- Re-check the current GitHub `new-main` HEAD and relevant source before acting on an older finding or editing a file.
- Status meanings: `[ ]` open · `[~]` claimed · `[a]` owner-waived but **unverified** · `[x]` completed with relevant tests actually run.

## 3. Engineering and evidence

- No destructive migration without a backup and rollback path.
- No production `unwrap()`, `expect()`, or silent fallbacks.
- Respect architecture ownership, security boundaries, consent rules, and task-specific placement constraints. Do not create parallel runtimes, stores, schedulers, or event buses without owner approval.
- Bugsbunny findings must have affected paths, root cause, impact, and verifiable acceptance criteria. Check current source before duplicating or changing a finding.
- **Implemented does not mean verified.** Never mark work complete or claim a test passed without an actual relevant execution result.

## 4. Verification and reporting

- Local builds and tests are prohibited. Use existing remote verification evidence where available; otherwise mark checks **UNVERIFIED** and state exactly what was not run.
- Record platform-specific gaps, especially Windows-only behavior, in the relevant tracker entry. Static inspection is not a substitute for an executed test.
- Report briefly: task/result, GitHub files changed, commit reference, actual verification, and remaining blockers.

## Current project context

- Phase: debugging.
- `PROJECT_TRACKER.md` is the **only** task tracker. Do not create parallel trackers or separate `COMPLETED`/`ARCHIVE` editions. Remove completed entries from the active queue; keep only unfinished/claimed/unverified work there.
- `Bugsbunny.md` is the active defect ledger. Do not maintain separate completed/status archive files. Remove resolved findings from its active list once completion is actually verified.
- Active claims — do not take:
  - `[~]` Bugsbunny BUG-044 — Claude (this session), 2026-12-18: verification follow-up for Self-Observation intent/evidence orchestration and Chat wiring. Owner reports the focused Windows tests and `kira-host` compile pass; remaining gates are full `cargo test -p kira-host`, Rust formatting, Preflight p50/p95/p99 measurement, historical `0xc0000005` root-cause evidence, and installed-Windows integration confirmation.
  - `[~]` Bugsbunny completion — Claude 6, 2026-12-17: BUG-029 leftovers, BUG-031 stream channel, BUG-032..041 and BUG-043 splits.
  - `[~]` Bugsbunny BUG-085 — DeepSeek V4.1 Flash, 2026-12-17: Web fetch body reader abort and absolute deadline lifecycle.
- The former `[~]` tracker items closed by owner instruction on 2026-12-16 are not active claims. `[a]` items remain unverified; see `PROJECT_TRACKER.md`.

## Known Linux-only test limitation

Do not chase this on Linux: `kira-host --test memory`, test `provider_registry_crud_persists_and_protects_built_ins`; `remove_provider` fails closed because Linux has no Windows vault. Verify on Windows.
