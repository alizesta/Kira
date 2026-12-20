# Kira Agent Instructions

**MANDATORY: Read this entire file before doing anything. These rules apply to every agent, every tool, and every session.**

## 1. GitHub source of truth and safe local verification

- The only writable project source of record is `alizesta/Kira` on branch `new-main`. Make every code, tracker, Bugsbunny, and documentation source change through GitHub-native tools.
- The local repository is **read-only for tracked project source**. Agents may inspect it and may execute local verification; local execution does not grant permission to edit tracked source files.
- **Allowed local verification:** Rust builds and tests (`cargo build`, `cargo check`, `cargo test`, Clippy), UI builds/tests/typechecks, relevant integration and smoke tests, read-only diagnostics, and validation scripts. Run focused checks after changes and broader suites when practical.
- Build and test outputs may be written only to ignored build/cache directories (for example `target/` or ignored dependency/cache folders) or temporary directories. Do not let local verification modify tracked source, documentation, tracker files, generated source, or dependency lockfiles. For formatters and code generators, use check/dry-run modes or a temporary output and review the result; apply source changes through GitHub-native tools.
- **NEVER** create, edit, patch, format, generate, delete, rename, or move tracked project source files in the local checkout.
- **NEVER** stage, commit, push, pull, fetch, stash, reset, clean, checkout, switch, merge, rebase, cherry-pick, or create branches in the local repository. Read-only file inspection and diagnostics such as `git status`, `git log`, and `git diff` are allowed.
- Do not run migrations, installers, cleanup scripts, or other commands that modify user data, credentials, system configuration, or external services merely because they are free. Such actions still require task scope, a safe rollback/backup where applicable, and the relevant owner approval.
- Never download/copy GitHub files into the local checkout for editing. If GitHub-native tools cannot safely perform a source change, **STOP and report the blocker**. Never fall back to local source editing.
- Target `new-main` only. Before each GitHub write, re-fetch the exact target file and verify the current branch HEAD. Preserve concurrent and unrelated work; on a conflict, refresh and reconcile. **Never force-overwrite or force-push.**
- **GitHub Actions on this public repository:** standard GitHub-hosted runners (such as `ubuntu-latest`, `windows-latest`, and standard `macos-latest`) are free and unlimited for public repositories. Agents may run relevant existing workflows at any task stage; do not wait for the tracker to be empty. When existing coverage is insufficient, add or improve a permanent reusable project workflow rather than a throwaway workflow. Do not select paid Larger Runners or paid external services without explicit owner approval. Do not add `[skip ci]` merely to suppress free CI.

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

- Run relevant local builds/tests and permanent GitHub Actions workflows; use standard public GitHub-hosted runners for Windows/Linux/macOS verification when useful. Do not leave a task unverified merely because tests are executable locally or CI is available.
- Record platform-specific gaps, especially Windows-only behavior, in the relevant tracker entry. Static inspection is not a substitute for an executed test; distinguish checks that actually ran from source inspection.
- Report briefly: task/result, GitHub files changed, commit reference, exact local/remote checks actually run and their outcomes, and remaining blockers.

## Local Tester handoff

- When a task or Bugsbunny finding has completed implementation and all agent-runnable checks/CI are complete, and **the only remaining acceptance is an owner-run local Windows test**, append this exact final line to that task/bug entry: `کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.`
- Add or update the matching entry in the root `LOCAL_TESTER.md`, including its ID, a concise Windows test checklist, and the acceptance/closure condition. Keep the entry in its canonical source (`PROJECT_TRACKER.md` or `Bugsbunny.md`) as the status authority; `LOCAL_TESTER.md` is only the owner execution checklist, never a parallel tracker.
- Do not use this handoff while implementation, root-cause analysis, CI, or any non-local verification remains. Do not mark the item `[x]`; Windows acceptance is still unverified. Release an agent claim and use the repository's owner-hold convention where applicable.

## Current project context

- Phase: debugging.
- `PROJECT_TRACKER.md` is the **only** task tracker. Do not create parallel trackers or separate `COMPLETED`/`ARCHIVE` editions. Remove completed entries from the active queue; keep only unfinished/claimed/unverified work there.
- `Bugsbunny.md` is the active defect ledger. Do not maintain separate completed/status archive files. Remove resolved findings from its active list once completion is actually verified.
- Active claims — do not take:
  - `[~]` Bugsbunny BUG-044 — GPT-6 (OWNER OVERRIDE, 2026-12-20): implement and verify production Self-Observation and Windows Bootstrap lifecycle on `new-main`. Source commits include `a798e4a`, `51b6ff0`, `1213d43`, `7b4b734`, `9d13f27`, `40bc5e5`, `585c1be`, `4313f5f`, `4cef2be`, `3d918f1`, `c799b66`, `d0b733f`, `99561d7`, `2024c05`, `9395730`, `bac06de`, `51a0edc`, `94b4f75`, `ae5abda`, `f6bbb93`, `4bf66e9`, `5ffa503`, `246a9dc`, and `10147ed`. Self-Observation cancellation is checked before Cache access, at Cache Hit, after diagnostic execution, and before Cache insertion; late evidence is not replayed/stored. Regression covers cached cancellation, post-adapter cancellation, cancellation at the Cache insertion boundary, all-live cancellation, worker join and Bootstrap request cleanup; latency test reports p50/p95/p99 for intent resolution and guidance. Root lifecycle defect found: Chat workers were detached and Host shutdown did not cancel/join them; Host now gates admission, cancels live requests, joins all background workers before Runtime teardown, and publishes terminal events after registry/session cleanup. Windows Workflow commits `58d272d`, `833fbd0`, `616821c`, `84cdd4b`, `cbf2eba`, `9cf9f69`, `b5fa77a`, and `8d4a8df`, and `cdad5c3` configure WER dumps, isolate Bootstrap tests after suite failure, attempt CDB stack extraction, upload dump/symbols/logs, and format the modified lifecycle sources. Do not close until Windows formatter/build/full Host tests pass, actual percentile output is recorded, Bootstrap is rerun without `0xc0000005` (or its dump stack identifies/fixes the remaining fault), and installed-Windows validation is recorded. CI review/cleanup remains assigned to the parallel agent.
  - `[~]` Windows Installer CI regression cleanup (IPC + Desktop + Capture test-only) — GPT-6 (OWNER OVERRIDE, 2026-12-20). Scope includes the confirmed stale IPC contract-count assertions in `rust/kira_ipc/tests/ipc.rs`; update only test expectations to the canonical schema counts (121 commands, 37 events, 120 unimplemented after one registered test handler), with no production IPC behavior changes. Test fixes committed: Scroll assertions `ab1f6e3` (Desktop Pointer Regression passed `50607760158`); click-guidance assertion `9c63a01`; FakeCaptureAdapter 2 ms timing `4474299`; stale Host reliability fixtures migrated from the intentionally retired Ollama route to the supported Gemini route with an in-memory credential vault in `c347f2c`. No production Desktop/Vision/Capture/routing behavior changed. The parallel Bootstrap compile blocker was fixed in `bcaec4f` and `12c11a7`. Windows Installer `50614096611` on `c347f2c` passed workspace/Host formatting, `cargo check`, Desktop tests and spoken fast-path tests (step 11); focused AIWU News/Host IPC tests (step 13); BUG-044 p50/p95/p99 measurement (step 14); and Windows Bootstrap (19/19 tests, no crash dump; step 15, artifact `17360899340`). The full product Rust security/storage/Host suite is still running at step 17, including the three reliability regressions. ASR host build, Tauri bridge tests, UI checks and NSIS installer stages remain pending in that run. Latest branch then advanced with UI-only `e76cf3e` (UI Checks `50614208419` passed; its Windows Installer run `50614208484` is queued) and tracker-only `a62914d`. The last Desktop Pointer Regression `50612748919` passed on `12c11a7`; subsequent commits changed only Host reliability tests, UI and tracker files, not pointer control sources. Follow-up validation, GPT-6, 2026-12-20: `ddeb9ca` stabilizes the capture worker's millisecond timestamp assertion; `ed099b7` increases the Windows PowerShell process-memory sampler deadline from 3s to 10s after run `50631886047` exposed a baseline-sampler timeout; `467043a` fixes the typed `SessionContext` field access introduced by the fast-path scroll-repeat follow-up. Desktop Pointer Regression `50634040769` passed on `2b8a98f` (Raw/Pointer 16/16, Desktop 12/12, Host alias/click guidance). Windows Installer run `50634047549` on `6e801cee` passed formatting, desktop build/tests, focused AIWU News/Host IPC, Self-Observation measurement, and Windows Bootstrap; full Rust security/storage/Host tests are still in progress. The run is the current validation gate; do not close the claim until all remaining installer stages pass. Keep this claim open until step 17 and the remaining Windows Installer stages pass on the latest relevant branch. Underlying BUG-095/OPT-051/OPT-073/OPT-081 feature scopes remain with their owners.
  - `[~]` Bugsbunny completion — Claude 6, 2026-12-17: BUG-029 leftovers, BUG-031 stream channel, BUG-032..041 and BUG-043 splits.
- The former `[~]` tracker items closed by owner instruction on 2026-12-16 are not active claims. `[a]` items remain unverified; see `PROJECT_TRACKER.md`.

## Known Linux-only test limitation

Do not chase this on Linux: `kira-host --test memory`, test `provider_registry_crud_persists_and_protects_built_ins`; `remove_provider` fails closed because Linux has no Windows vault. Verify on Windows.
