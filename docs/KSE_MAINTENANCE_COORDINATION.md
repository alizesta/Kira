# KSE-10.2 — Budgets, Checkpoints and Single-Writer Coordination

## Persistent coordinator

MaintenanceCoordinator stores task budgets, worktree leases, monotonic fencing tokens and step checkpoints in a SQLite database configured for WAL and FULL synchronous durability. Each mutation is wrapped in an immediate transaction and requires a successful append to the KSE-04 hash-chained AuditJournal before database state is committed.

## Budget dimensions

BudgetLimits bounds wall time, model tokens, model cost in integer micro-units, active processes, disk reservations, retries and concurrent process slots. Consumption is persistent and atomic. A cancelled or expired task cannot reserve additional budget or start new work; an already-running process can still release its slot. Disk reservations can be explicitly released.

## Single writer and stale-worker fencing

A canonical worktree path is hashed into a lease key. SQLite BEGIN IMMEDIATE serializes acquisition. Only one unexpired owner can hold a worktree lease. Expired leases may be reclaimed, but every acquisition increments a durable per-worktree fencing token. Renew, release, checkpoint preparation, side-effect start and commit all validate the current token and expiry. A stale worker cannot commit coordinator state after a newer worker acquires the lease.

Fencing is a coordination contract, not a substitute for OS permissions. Any downstream side-effect adapter must pass the fencing token to its own guarded operation or re-check the lease immediately before acting.

## Checkpoints and idempotency

Every step has a stable step ID and idempotency key. A committed step is returned as already committed and cannot execute again. A failed step that never crossed the side-effect-start boundary may be retried with the same key. Once a side effect is marked started, interruption or failure produces UNKNOWN; automatic retry is blocked until owner-authorized reconciliation records APPLIED or NOT_APPLIED with evidence. Reconciliation uses a trusted one-time verifier, never a caller-supplied boolean.

## Cancellation and audit

Task cancellation blocks new reservations and side effects. Process slots can still be released during cleanup. Audit failure aborts the corresponding database transaction. The coordinator never launches processes, applies migrations, performs deployments or grants capabilities.

## Verification boundary

Focused regression tests are authored in tests/kse/test_maintenance_coordination.py. Tests, crash/power-loss injection, multi-process contention and Windows worktree/junction validation remain owner-run. The SQLite file and parent path reject symlinks/junctions, but database ACLs and the OS worktree permissions must still be provisioned by the host application.
