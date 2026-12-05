# Task state inventory (HNS-095)

Owner today: `TaskStore` (`kira/tools/tasks.py`) writing `kira_tasks.json`, version 1. Users: `lazy_tool_agent.py`, `tools/autonomy.py`.
Harness `RunStore` (`kira_harness_runs.db`) holds only Run status and pending approvals.

Rules an import into RunStore must keep:
- Records carry `session_id` (missing means `kira`); never merge across sessions.
- RUNNING/PLANNING/WAIT_CONFIRM plans load as paused and interrupted; confirmations never survive restart.
- REVIEW steps become unmet/uncertain; actions are not repeated blindly.
- `done_sigs` / `fail_sigs` are the replay guard and must move with the plan.
- Step args and raw results are memory-only and must stay off disk; text is redacted.
- A damaged file or record blocks overwriting; the original is preserved.
- History: all active plans plus a few finished ones per session.

Import is deferred to cutover: copying earlier would create a second writer. The JSON file must remain untouched for rollback.
