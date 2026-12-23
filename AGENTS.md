# Kira Agent Instructions

Read this file before changing the repository. These rules apply to every agent and session.

## Source of truth and Git safety

- The only writable project source is `alizesta/Kira` on `new-main`. Make tracked source, test, tracker and documentation changes through GitHub-native tools.
- A local checkout is read-only for tracked files. Local inspection and verification are allowed; never edit, format, generate, stage, commit, push, pull, fetch, stash, reset, clean, switch, merge or rebase it.
- Before a GitHub write, re-fetch the target file and current `new-main` HEAD. Preserve unrelated/concurrent changes. Never force-push or overwrite a newer revision.
- If GitHub-native editing cannot be performed safely, stop and report the blocker. Do not fall back to local source editing.
- Do not run migrations, installers, cleanup scripts or commands that modify owner data, credentials, system configuration or external services without explicit task scope and approval.

## CI budget

- Each agent identity may start at most **one GitHub Actions run per UTC calendar day** across the repository. A failed, cancelled or retried run still consumes the allowance.
- Spend that run only for a genuinely high-risk change when its result is needed, or as the agent's end-of-day batch verification. Batch relevant work first.
- Do not start another workflow, retry, or use another session under the same identity to bypass the limit. When the allowance is used, record CI as pending and continue with focused local checks.
- Do not add `[skip ci]` just to suppress CI. Do not select paid runners or services without owner approval.

## Task ownership and status

- `PROJECT_TRACKER.md` is the only task tracker. `Bugsbunny.md` is the active defect ledger. `LOCAL_TESTER.md` is only the owner-run Windows acceptance checklist.
- Work on one claimed task per session. Claim it before implementation; never take another agent's claim or restart a completed/deferred task.
- Statuses: `[ ]` open · `[~]` claimed · `[a]` owner-waived/unverified · `[x]` verified complete. Remove completed items from active queues; do not create parallel archives.
- Stay within the claimed scope. Record unrelated findings in the appropriate ledger instead of fixing them opportunistically.
- Re-check current source and tests before acting on an old finding. Merge overlapping tasks rather than creating duplicate IDs.

## Engineering and evidence

- No destructive migration without a backup and rollback path.
- No production `unwrap()`, `expect()`, silent fallback or swallowed failure.
- Preserve one owner for each runtime, scheduler, store, event authority and composition root. Do not create parallel infrastructure without explicit approval.
- A source change, test definition or static inspection is not a passing test. Report only checks actually executed, with exact command, commit and environment.
- Findings must include affected paths, root cause, impact and executable acceptance criteria.
- Windows-specific behavior must be verified on Windows. Linux tests and CI compilation do not prove installed Windows behavior.

## Local Tester handoff

When implementation and all agent-runnable checks are complete and only owner-run Windows acceptance remains:
1. Add the exact line `کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.` to the canonical task/bug entry.
2. Add a concise matching checklist to `LOCAL_TESTER.md`.
3. Do not mark the task `[x]`; owner acceptance is still unverified.
Do not use this handoff while implementation, root-cause analysis, CI or any other verification remains.

## Product scope — Kira only

- Kira is the only active product identity. Do not expose Ren/Mika profiles, selectors, activation, character creation or character-scoped UI. Preserve their legacy conversation/memory data; do not delete it as a side effect.
- Kira is not a coding agent or development environment. The Kira Code/Kode agent, IDE, writable project workspace/registry and source-writing tools are retired. Do not add shell, source-write, compile or test-execution capabilities to Chat.
- Kira may inspect only its own source checkout through bounded, read-only source search/read tools and may inspect runtime logs through diagnostics. Reject arbitrary paths, traversal, external symlinks and oversized reads.
- No living or animated character presentation belongs to the current product: no Live2D/VRM, 2D/3D model, dance, motion, emote, mood card, visual emotion controller or character-presence service.
- Remove floating aura/orb/light presentation. Internal Memory and Emotion remain cognitive domains, not visual performance systems. A single static Kira portrait may remain in the Chat identity card; it must not animate.
- Gemini Live is a voice/real-time provider session. It is unrelated to Live2D and remains governed by explicit consent and the current Voice/Vision runtime contracts.
- Preserve Chat, reasoning, providers, Memory, internal Emotion, Voice, Vision/Eye, authorized desktop capabilities, MCP and diagnostics unless a specific owner decision retires them.

## Architecture and workflow

Production flow: React/TypeScript UI → Tauri 2 → Rust Host → Rust Application Runtime → domain services/adapters. The UI uses the versioned bridge; Host owns concrete OS/persistence adapters; domains own their state and contracts.

- Define observable acceptance before editing. If the task is clear, do not ask for confirmation.
- Inspect narrowly; reuse current evidence and avoid dumping large files or repeating passing checks.
- Choose the smallest safe change. Preserve unmentioned behavior and user decisions.
- Run focused checks once, then relevant broader checks when practical. Use check/dry-run modes for formatters and generators.
- Parallelize only independent tasks with separate file ownership.
- Stop when acceptance is verified. Report changed paths, commit, checks and remaining blockers concisely.
