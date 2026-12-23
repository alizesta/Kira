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
- **GitHub Actions / CI budget:** CI is not a per-commit or per-task routine. Each agent identity gets at most **one CI run per UTC calendar day**, across the repository's workflows; a run consumes that agent's daily allowance even if it fails, is cancelled, or is retried. Use that single run either for a genuinely large/high-risk change when its result is needed, or as the agent's end-of-day verification run. Batch the agent's completed work and relevant checks before spending the allowance. Do not start additional workflows, rerun failed jobs, or request another CI run that day; diagnose and fix locally, then include the fixes in the next permitted daily run. Coordinate so parallel sessions using the same agent identity share the same allowance. Local focused checks remain expected and do not consume this CI allowance. Standard GitHub-hosted runners are available for this public repository; do not select paid Larger Runners or paid external services without explicit owner approval. Do not add `[skip ci]` merely to suppress CI.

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

- Run relevant local builds/tests for each task. Trigger GitHub Actions only within the CI budget in Section 1: at most one run per agent per UTC day, reserved for a genuinely large/high-risk change or the end-of-day batch. A task does not automatically entitle its agent to a separate CI run. If the daily allowance has been used, record CI as pending and carry it into the next permitted run; never bypass the limit with another workflow, retry, or agent session under the same identity.
- Record platform-specific gaps, especially Windows-only behavior, in the relevant tracker entry. Static inspection is not a substitute for an executed test; distinguish checks that actually ran from source inspection.
- Report briefly: task/result, GitHub files changed, commit reference, exact local/remote checks actually run and their outcomes, and remaining blockers.

## Local Tester handoff

- When a task or Bugsbunny finding has completed implementation and all agent-runnable checks/CI are complete, and **the only remaining acceptance is an owner-run local Windows test**, append this exact final line to that task/bug entry: `کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.`
- Add or update the matching entry in the root `LOCAL_TESTER.md`, including its ID, a concise Windows test checklist, and the acceptance/closure condition. Keep the entry in its canonical source (`PROJECT_TRACKER.md` or `Bugsbunny.md`) as the status authority; `LOCAL_TESTER.md` is only the owner execution checklist, never a parallel tracker.
- Do not use this handoff while implementation, root-cause analysis, CI, or any non-local verification remains. Do not mark the item `[x]`; Windows acceptance is still unverified. Release an agent claim and use the repository's owner-hold convention where applicable.

## Product scope — Kira-only (2026-12-23)

- Kira is the only exposed product identity. Do not reintroduce Ren/Mika selectors, profile activation, character-scoped UI, or character creation. Ren/Mika are excluded from the active profile registry; preserve their separate conversation and memory data directories and do not delete them as a side effect.
- The Kira Code agent, IDE/workspace, project registry and code-writing tool path are retired. Do not add source-write, shell, compile or test execution tools to Kira's Chat. If code changes are needed, they are external development work, not a Kira product capability.
- Kira may inspect its own source checkout only through bounded kira_source_read and kira_source_search, and runtime logs through diagnostics tools. This path is strictly read-only and must reject arbitrary paths, traversal, symlinks outside the checkout and oversized reads.
- No Live2D/VRM/2D/3D character model, dance, emote, mood card, visual emotion controller or character-presence service belongs to the current product. Keep the internal Memory and Emotion domains; they are cognitive state, not visual performance.
- The Chat identity card may show one **static Kira portrait** at `ui/public/avatars/kira.jpg`. This still image is not a living character, avatar runtime or animation. Keep this Kira-only portrait; do not restore Ren/Mika portraits, avatar selection, emotes, motion or other visual performance systems.
- Do not alter the floating orb/aura presentation as part of this scope. It is explicitly deferred for a separate overhaul.

## Current project context

- Phase: debugging.
- `PROJECT_TRACKER.md` is the **only** task tracker. Do not create parallel trackers or separate `COMPLETED`/`ARCHIVE` editions. Remove completed entries from the active queue; keep only unfinished/claimed/unverified work there.
- `Bugsbunny.md` is the active defect ledger. Do not maintain separate completed/status archive files. Remove resolved findings from its active list once completion is actually verified.
- Active claims — do not take:
  - `[~]` Bugsbunny BUG-044 — GPT-6 (OWNER OVERRIDE, 2026-12-20): implement and verify production Self-Observation and Windows Bootstrap lifecycle on `new-main`. Source commits include `a798e4a`, `51b6ff0`, `1213d43`, `7b4b734`, `9d13f27`, `40bc5e5`, `585c1be`, `4313f5f`, `4cef2be`, `3d918f1`, `c799b66`, `d0b733f`, `99561d7`, `2024c05`, `9395730`, `bac06de`, `51a0edc`, `94b4f75`, `ae5abda`, `f6bbb93`, `4bf66e9`, `5ffa503`, `246a9dc`, and `10147ed`. Self-Observation cancellation is checked before Cache access, at Cache Hit, after diagnostic execution, and before Cache insertion; late evidence is not replayed/stored. Regression covers cached cancellation, post-adapter cancellation, cancellation at the Cache insertion boundary, all-live cancellation, worker join and Bootstrap request cleanup; latency test reports p50/p95/p99 for intent resolution and guidance. Root lifecycle defect found: Chat workers were detached and Host shutdown did not cancel/join them; Host now gates admission, cancels live requests, joins all background workers before Runtime teardown, and publishes terminal events after registry/session cleanup. Windows Workflow commits `58d272d`, `833fbd0`, `616821c`, `84cdd4b`, `cbf2eba`, `9cf9f69`, `b5fa77a`, and `8d4a8df`, and `cdad5c3` configure WER dumps, isolate Bootstrap tests after suite failure, attempt CDB stack extraction, upload dump/symbols/logs, and format the modified lifecycle sources. Windows Formatter/Build/full Host tests, p50/p95/p99 output, and Bootstrap 19/19 without 0xc0000005 are now verified by run 50646387060; only installed-Windows audio/hardware validation remains. The parallel Windows Installer CI cleanup claim is released.
  - `[~]` Bugsbunny BUG-109 — GPT-6, 2026-12-22: complete the Eye → Gemini Live readiness/rollback path and simplify the primary Voice page without editing the active BUG-035 `VoicePage.jsx` implementation; retain advanced voice settings behind an on-demand collapsed section.\n  - `[~]` Bugsbunny BUG-119 — GPT-6, 2026-12-23: implement the read-only Eye live-frame → Chat tool, bounded conversation-scoped previous screenshot reuse, Vision-capable route enforcement, and terminal Chat activity cleanup; Rust/Windows verification remains pending.
  - `[~]` Bugsbunny completion — Claude 6, 2026-12-17: BUG-029 leftovers, BUG-031 stream channel, BUG-032..041 and BUG-043 splits.
- The former `[~]` tracker items closed by owner instruction on 2026-12-16 are not active claims. `[a]` items remain unverified; see `PROJECT_TRACKER.md`.

- Released claim: Windows Installer CI regression cleanup. Full Windows Installer run 50646387060 on code revision abc81c12 completed success across all stages; no active CI cleanup claim remains.

## Known Linux-only test limitation

Do not chase this on Linux: `kira-host --test memory`, test `provider_registry_crud_persists_and_protects_built_ins`; `remove_provider` fails closed because Linux has no Windows vault. Verify on Windows.

## 5. Efficient agent execution (quality per token)

- **Define the finish line first.** Before editing, extract the requested outcome, in-scope paths, constraints, and observable acceptance checks from the task. If the task is already clear, do not ask for confirmation or restate it at length. Ask only when a missing decision blocks safe progress.
- **Outcome-first, not step-by-step prompting.** Choose the smallest safe implementation that satisfies acceptance criteria. Do not invent extra architecture, refactors, features, documentation, or cleanup. Preserve all unmentioned behavior and existing user decisions.
- **Inspect narrowly.** Start with the relevant tracker entry, ownership instructions, call sites, and directly related tests. Search for symbols and read bounded file ranges; do not dump whole repositories, large files, logs, or trackers when targeted inspection answers the question. Expand the search only when evidence requires it.
- **Reuse evidence.** Do not re-read unchanged files, re-run passing checks, repeat searches, or rediscover facts already established in the current task. Re-fetch only what safety requires (especially branch HEAD and each file immediately before a write). Keep command output bounded; capture only relevant errors, summaries, and test results.
- **Use the right verification budget.** For a localized low-risk change, run focused tests/checks once, then the relevant broader suite once at the end. For migrations, concurrency, security, lifecycle, data-loss, or hard-to-reproduce defects, add regression/integration coverage and verify the risky boundaries. Do not benchmark, run unrelated suites, or repeat successful tests without a concrete reason.
- **Acceptance must be executable.** Prefer explicit assertions, regression tests, reproducible commands, and CI evidence over subjective claims. Establish the baseline when performance or behavior is being optimized; retain an optimization only when measurements or tests show it improves the target without regressions. For visual/UI work, render and inspect the actual result; automated checks alone do not prove visual quality.
- **Review proportionally.** Use an independent reviewer/subagent only for high-risk, broad, ambiguous, or user-visible work where independent critique can catch meaningful defects. Give the reviewer the acceptance criteria and changed surface, not the entire conversation. Do not spawn agents for trivial tasks or duplicate the same investigation. Treat reviewer feedback as evidence to assess, not an instruction to obey blindly.
- **Parallelize only independent work.** Parallel agents are justified only when tasks have separate files/ownership and can progress without conflicting writes. One agent owns each file/task; coordinate interfaces before parallel implementation. Avoid parallel exploration that repeats the same search or increases context/token cost.
- **Handle changed requirements precisely.** Apply only the explicitly changed requirements; preserve prior accepted behavior and all unmarked constraints. If requirements conflict, identify the exact conflict and ask one focused question rather than silently choosing a different goal.
- **Stop on verified completion.** Once acceptance checks pass and the required handoff/report is complete, stop. Put unrelated findings in a short separate note; do not fix them in the same task. If blocked, report the exact blocker, evidence, and smallest owner action needed—never claim completion.
- **Keep communication compact.** Send a short progress note only before a long operation, at a material milestone, or when the plan/blocker changes. Final reports must list changed paths, commit, checks actually run with outcomes, and remaining gaps. Never emit long internal reasoning, generic plans, or repeated summaries.

## 6. Model and effort selection

- Use the least expensive capable model/effort for the task. Reserve the strongest model for unclear root causes, architecture/security decisions, risky migrations, or work whose failure cost is high. Routine bounded edits, formatting, summaries, and mechanical checks should use a faster/cheaper capable worker.
- Keep orchestration lean: one owner/coordinator, and only the minimum number of specialized workers needed. Do not fan out by default. A reviewer is a separate role, not another implementation agent duplicating the same work.
- Do not add generic "think carefully" or "be thorough" instructions when they do not add a concrete check. Replace them with explicit acceptance criteria and verification commands.
- For long-running work, state the next checkpoint and what constitutes a blocker. Do not interrupt a healthy run for status alone; do not let an agent continue after acceptance is met.

