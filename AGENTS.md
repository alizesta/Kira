# Kira Agent Instructions

Read this file before changing the repository. These rules apply to every agent and session.

## Source of truth and Git safety

- The only writable project source is `alizesta/Kira` on `new-main`. Make tracked source, test, tracker and documentation changes through GitHub-native tools.
- A local checkout is read-only for tracked files. Local inspection and verification are allowed; never edit, format, generate, stage, commit, push, pull, fetch, stash, reset, clean, switch, merge or rebase it.
- Before a GitHub write, re-fetch the target file and current `new-main` HEAD. Preserve unrelated/concurrent changes. Never force-push or overwrite a newer revision.
- If GitHub-native editing cannot be performed safely, stop and report the blocker. Do not fall back to local source editing.
- Do not run migrations, installers, cleanup scripts or commands that modify owner data, credentials, system configuration or external services without explicit task scope and approval.

## CI and verification policy

- There is no per-agent daily GitHub Actions quota. Agents may run CI whenever it is justified by the change; do not retain or recreate a once-per-day restriction.
- Small, low-risk changes (documentation, comments, isolated fixes and similarly scoped work) must not wait for GitHub Actions. Run the narrowest relevant local/static checks available, report exactly what was checked, and continue with the next task without waiting for an unrelated or slow workflow.
- Do not manually dispatch CI solely to validate a documentation-only or comment-only change. For small code changes, use focused local checks first; request/run CI only when the change affects integration boundaries or local checks cannot provide the needed evidence.
- Use CI for changes with meaningful cross-module, runtime, security, concurrency, protocol, dependency, build/release or platform-integration risk, and for broader integration verification. Prefer targeted workflows where available; do not run the entire workflow suite for every small change.
- An automatically triggered workflow may finish asynchronously. Do not block unrelated work on it. If its result is still pending when reporting, state that explicitly; never describe pending or skipped CI as passed.
- A failed required check must be investigated and fixed before declaring the affected change verified. Retry only when there is a concrete reason (for example, after a fix or a transient infrastructure failure); do not repeatedly rerun unchanged failures.
- Do not use `[skip ci]` as a substitute for appropriate verification. Do not select paid runners or services without owner approval.

## Task ownership and status

- `PROJECT_TRACKER.md` is the only task tracker. `Bugsbunny.md` is the active defect ledger. `LOCAL_TESTER.md` is only the owner-run Windows acceptance checklist.
- Work on one claimed task per session. Claim it before implementation; never take another agent's claim or restart a completed/deferred task.
- Statuses: `[ ]` open · `[~]` claimed · `[a]` owner-waived/unverified · `[x]` verified complete. Remove completed items from active queues; do not create parallel archives.
- Stay within the claimed scope. Record unrelated findings in the appropriate ledger instead of fixing them opportunistically.
- Re-check current source and tests before acting on an old finding. Merge overlapping tasks rather than creating duplicate IDs.

## Engineering, comments and evidence

- No destructive migration without a backup and rollback path.
- No production `unwrap()`, `expect()`, silent fallback or swallowed failure.
- Preserve one owner for each runtime, scheduler, store, event authority and composition root. Do not create parallel infrastructure without explicit approval.
- Write purposeful comments that explain intent and non-obvious constraints, not a line-by-line narration of self-explanatory code.
- Add Rustdoc (`///`) to public Rust APIs where their purpose, parameters, return values, errors, safety requirements or usage contracts are not otherwise obvious. Document externally observable behavior and important examples where useful.
- Add concise inline comments for non-obvious algorithms, invariants, ordering requirements, concurrency/locking assumptions, security boundaries, cancellation behavior, error semantics and performance trade-offs.
- Explain why a surprising implementation or constraint exists, especially when changing it could introduce a regression. Keep comments accurate and update or remove them whenever the code changes.
- Do not add redundant comments, restate the code, leave speculative explanations, or use comments as a substitute for clear naming and structure.
- Use `TODO`/`FIXME` only for genuine unfinished work; link it to the relevant tracker/bug ID when one exists. Remove stale markers after resolution.
- A source change, test definition or static inspection is not a passing test. Report only checks actually executed, with exact command, commit and environment.
- Findings must include affected paths, root cause, impact and executable acceptance criteria.
- Windows-specific behavior must be verified on Windows. Linux tests and CI compilation do not prove installed Windows behavior.

## Local Tester handoff

When implementation and all required agent-runnable checks are complete and only owner-run Windows acceptance remains:
1. Add the exact line `کدنویسی تکمیل شده؛ فقط تست لوکال ویندوز باقی مانده.` to the canonical task/bug entry.
2. Add a concise matching checklist to `LOCAL_TESTER.md`.
3. Do not mark the task `[x]`; owner acceptance is still unverified.
Do not use this handoff while implementation, root-cause analysis or any other required verification remains. CI is not automatically required for small, low-risk changes under the policy above.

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
