# Kode Execution Migration Preflight — KRP-025

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-025 implementation is not started. KRP-005 and KRP-011–019 Runtime/RunStore/ACI/identity prerequisites remain open.
**Execution:** Source inspection only; no project workspace, source file, process, command, checkpoint, dependency or lockfile was changed; no tool/process/test/Cargo command or Action was executed.

## 1. Current execution owner

Kode is currently a Python autonomous coding engine coordinated by the Harness:
- kira/auto_agent.py owns the project-copy workspace, mission checkpoint, file tools, AST map, plan/check/review gates, diff/fingerprint tracking, action history, model messages and tool-error handling.
- kira/harness/kode_loop.py owns the actual model/action/finish-gate loop. It selects allowed tools, executes actions, records each turn/action through the mission recorder, enforces plan/check/review gates and checkpoints after every step.
- kira/harness/kode_profile.py instruments AutoAgent so RunStore records mission start, model turns, actions, approvals and outcome. This is currently an adapter around a Python loop, not Rust-owned execution.
- kira/auto_agent_workspace.py defines the workspace safety, plan/review parsers, file bounds, run/shell policy and tool schemas.
- kira/auto_agent_process.py runs bounded subprocesses, drains bounded output, enforces timeout and terminates the process group on stop.
- kira/auto_agent_workspace.py and kira/auto_agent.py maintain snapshots, before hashes, changed paths, review fingerprints and checkpoint restore.
- kira/code_agent.py is a separate read-only project analysis/edit-proposal assistant. It has no filesystem write or shell capability and must not be conflated with autonomous Kode execution.

## 2. Current Kode safety contract

### Workspace boundary
- Autonomous work is performed in a mission workspace copy, not by directly mutating the selected original project.
- Paths are resolved under the workspace root; traversal, symlinks and sensitive files/directories are rejected or skipped.
- The project tree/AST map is bounded; reads and search results are bounded and redacted.
- Writes/replacements require a prior evidence-based plan and the target file to have been read; path and content bounds are enforced.
- The mission records a pre-change snapshot and detects changes made outside the controlled file tools.

### Tools and process execution

The current tool set includes plan, list, map, diff, git, lint, review, memory, read, search, write, replace, delete, run, shell and finish. The exact tool surface is declared in AutoAgent; it is not an unrestricted command executor.

- Read-only mode exposes discovery tools only and cannot mutate project state.
- run accepts only a restricted Python-check command argument list (unittest, pytest, compileall and py_compile), never an arbitrary shell string.
- shell invokes the bounded PowerShell path and requires the user's explicit approval every time.
- deleting an entire folder also requires explicit approval.
- all Kode execution paths, including pre-plan AST mapping, pass through the app-level ToolRegistry execution guard; tools_mode=off and restricted modes must apply equally to run, shell and file edits.
- process execution uses a scrubbed environment, bounded output, timeout and process-group termination; it must not orphan children.

### Evidence and finish gates

Kode does not treat tool success as task success:
- A plan records observable success criteria and per-step postconditions.
- Dependencies prevent later steps from running before earlier prerequisites are done.
- Every tool result is marked for semantic review; a step is satisfied only when evidence quotes are present in the real tool output.
- A dirty workspace cannot finish until it has an evidence-based plan, successful checks and a review of the current diff/fingerprint.
- If external commands modify the workspace, plan/check/review gates are invalidated.
- On resume, the workspace is re-snapshotted; any changed files invalidate stale plan evidence, and every resumed mission must rerun checks and review even when no file changed.
- Final goal review is separate from step review; the agent cannot claim completion if final criteria are not proven.

Budgets currently include a maximum of 40 steps, a 120-second process timeout and bounded finish-gate retries. These are product semantics and must become explicit typed Runtime budgets, not scattered Python constants.

## 3. Current persistence

AutoAgent writes checkpoint.json in its mission session directory. The checkpoint stores bounded mission messages, step count/log/run history, workspace path and baseline/current fingerprints, plan/check/review flags, read evidence/ranges, action history, stats and related resumable state. Writes are atomic.

On restore, Kode validates the workspace path, compares the current workspace snapshot to the checkpoint, captures external baselines for changed paths, invalidates the plan when workspace drift is detected and always clears check/review success so they must run again.

RunStore records coarse Run lifecycle/turn/action/approval transitions through kode_profile, while detailed workspace/checkpoint metadata remains in the session directory. KRP-015 owns durable metadata migration. Project files, generated artifacts and diffs must remain in the project workspace/artifact owner, not be copied wholesale into RunStore.

## 4. Target Rust Runtime boundary

Rust Runtime owns the Kode mission state machine and model/action loop through the same Harness Run engine from KRP-014. Kode is a profile/strategy over the one Run lifecycle, not a second scheduler or agent runtime.

Required Rust-owned responsibilities:
- mission admission and explicit character/session/workspace/revision scope;
- plan validation, dependency graph, step status/attempt/review state and final-goal verification;
- tool/capability dispatch through KRP-019's single catalogue and broker;
- workspace root policy, path canonicalization, sensitive-file exclusion and snapshot/fingerprint lifecycle;
- bounded file reads/search/AST map and controlled write/replace/delete use cases;
- process execution request construction, allowed command grammar, worker isolation, budgets, cancellation and result collection;
- explicit approval for shell and destructive operations, with one-shot tickets bound to exact command/args/workspace fingerprint/policy version;
- checkpoint/restore/recovery through the existing RunStore/Run document APIs from KRP-015;
- diff/review/check evidence, gate invalidation on external mutation and verified final outcome;
- typed progress, cancellation and terminal events through KRP-016.

Language-specific tools (Python checks, Rust cargo, Node/TypeScript, build/test adapters) are explicit typed capabilities with their own command schemas, allowed working directories, environment, timeout, output limits and verification contract. Do not expose a generic arbitrary shell string to React or the model.

## 5. Migration sequence

1. KRP-011–019 establish shared IDs, clock/deadline/cancellation/events, one Harness Runtime, durable RunStore, identity and ACI broker.
2. Move workspace canonicalization/snapshot/path policy to a Rust domain service; keep Windows filesystem operations behind Tauri/native adapters.
3. Port plan/step/dependency/review/final-goal state into the single Rust Run engine. Reuse the current validated plan and evidence rules.
4. Port Kode's model/action loop into the one Rust Harness Runtime; use ModelGateway and CapabilityRegistry ports rather than a second Python router/ToolRegistry.
5. Port bounded file and AST tools as explicit workspace capabilities. Preserve the workspace-copy boundary and never write directly to the original project by default.
6. Port run/shell/delete as typed process capabilities with strict command allowlists and approval. Keep the existing worker isolation/process broker as the only process owner.
7. Move checkpoint metadata into the RunStore/Run documents using KRP-015 versioned atomic APIs; retain workspace files/artifacts and backup/restore semantics.
8. Integrate check/review/final-goal gates and invalidation on external changes; ensure resume always re-runs checks and review.
9. Adapt the UI to submit a Kode Run and render typed progress; remove Python AutoAgent/kode_loop only after parity and recovery tests pass.
10. Keep read-only CodeAgent as a separate user-facing use case only if explicitly in scope; do not silently give it write/shell powers as part of this migration.

## 6. Required correctness/security tests

- workspace copy is isolated from original; no path traversal, symlink escape, junction/UNC/device path or sensitive file read/write;
- read-only mode has no mutation capabilities; all tool paths pass the same ACI guard;
- write/replace requires plan and read evidence; delete folder/shell require explicit user approval each time;
- command parser rejects shell metacharacter/string bypass, unlisted executable/args, unsafe cwd and environment leakage;
- process timeout/cancellation kills full child tree, drains bounded output and does not report success for a terminated process;
- plan schema, step dependency, attempt count, duplicate tool call and no-blind-repeat behavior;
- review requires exact evidence from real output; model-invented or missing quotes cannot mark a step complete;
- workspace mutation outside file tools invalidates plan/check/review fingerprints;
- resumed mission always re-runs checks and review; no stale success survives crash/restart;
- checkpoint bounds, atomic write, corrupt checkpoint preservation, workspace mismatch and interrupted restore;
- RunStore sequence/idempotency/approval consistency and no second scheduler/RunStore/loop;
- per-character/session isolation for Kira/Ren/Mika and cross-workspace denial;
- final success is impossible until all final criteria are proven by a separate goal review.

## 7. Verification boundary

Reviewed: Harness Kode loop/profile, AutoAgent, AutoAgent process runner, workspace safety/parser module, CodeAgent, TaskStore plan/step semantics and existing RunStore integration.

No workspace was copied or modified, no command was executed, no review/test was run and no checkpoint was opened from the owner's machine. This preflight does not certify the current Windows process isolation or restore behavior. KRP-025 implementation remains ordered after KRP-011–019 and gated by KRP-005.

**No project files or user workspaces were modified.**