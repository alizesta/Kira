# Harness acceptance and freeze (HNS-171)

Gates that define "done"; each is enforced by a test, not by this text.

| Gate | Enforced by |
|---|---|
| One execution authority (`registry.execute` only from known call sites) | tests/test_harness_architecture_guards.py |
| One process owner (`subprocess` only in the broker) | tests/test_harness_architecture_guards.py |
| One dispatch, one store, one model gateway | tests/test_harness_freeze.py, tests/test_harness_chat_bridge.py |
| Retired paths stay gone (WorkflowLifecycle, MaintenanceCoordinator, worker_host) | tests/test_harness_freeze.py |
| Approvals bound to run, args, tool contract, policy version | tests/test_harness_fault_matrix.py, tests/test_harness_taint_policy.py |
| KSE: ten phases, patch binding, cleanup, supervisor-only activation | tests/test_harness_kse_service.py, tests/test_harness_kse_cleanup.py |
| Characters isolated (runs, memory paths, voice, workspaces, context) | tests/test_harness_character_isolation.py |
| Retirements reversible | every change is a git commit; rollback is `git revert` |

Live checks that need the owner's machine: run `python -m tests.harness_eval.run_eval out.json`, judge the null `ok` rows,
and score with `score.py` (HNS-172). Re-run it after every major change; `self_tuning.decide` compares two such files.
