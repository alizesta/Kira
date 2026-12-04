# KSE-06.3 — Data Migration Safety & Recovery Protocol

**Status:** Implementation slice complete — owner verification pending  
**Branch:** `new-main`  
**Code:** `kira/kse/migration.py`  
**Contracts:** `kira/kse/models.py`, `kira/kse/schemas/v1/workflow.schema.json`  
**Tests:** `tests/kse/test_migration.py` and focused Rust supervisor tests in `rust/kse-supervisor/src/deployment.rs`

## Scope and trust boundary

KSE-06.3 separates application-version rollback from user-data migration recovery. The Rust Recovery Supervisor owns immutable application versions, active-pointer switching and deployment recovery. Python KSE owns the migration plan, owner-approval gate and migration evidence contract. A database adapter may execute a migration only after the coordinator returns `READY`; it must report every side effect and result back through the typed lifecycle.

`MigrationCoordinator` is deliberately a pure policy/state machine. It does not open files, issue SQL, run callbacks, create backups, restore data, start processes or grant permissions. No generic executor is introduced. `persist_migration_record(record, audit_journal)` writes each serialized checkpoint into the existing KSE-05.3 hash-chained `AuditJournal`. Before appending, it replays the verified journal and rejects a changed plan/correlation identity, regressed timestamps, non-initial first state, or illegal state transition; this prevents a caller from durably poisoning the migration history. Audit append errors propagate; the caller must not continue to a protected side effect without the durable receipt. This adds no second journal or database. `recover_migration_record(audit_journal, migration_id)` replays the latest matching checkpoint from `AuditJournal.events()`, which verifies the journal hash chain first. Replay validates the plan digest, nested evidence shapes, source revision, correlation ID, timestamps and allowed state transitions. It never resumes an uncertain migration write; `APPLYING`/`APPLIED` must enter the restore-only recovery path. The outer event uses the immutable workflow correlation ID required by KSE-05.3; the checkpoint payload retains its separate migration correlation ID. Replay verifies both at their respective boundaries, so migration checkpoints can be appended to an already-running workflow without creating a parallel journal.

## Migration lifecycle

`BACKUP_REQUIRED → AWAITING_APPROVAL | READY → APPLYING → APPLIED → VERIFIED`

Failure or interruption while a write may have happened transitions to `ROLLBACK_PENDING`. Only exact restore evidence can move that record to `ROLLED_BACK`; a partial, failed or mismatched restore becomes `FAILED`. Missing or unverified recovery evidence becomes `BLOCKED`.

The plan digest covers migration identity, target store, source and target schema versions, source commit, exact data scope, risk, transaction/idempotency mode, rollback strategy and character identity. Approval binds to that exact digest, has an expiry and cannot be issued by a model/agent. Any change to scope or plan content changes the digest and invalidates the approval.

## Backup requirements

Before any migration is allowed to start, backup evidence must match:
- exact migration ID and data-store ID;
- exact source schema version;
- exact sorted data scope;
- SHA-256, non-zero byte count and file count;
- integrity verification **and** a successful restore test.

A backup that is merely present or copied is not enough. The pre-migration state hash supplied by the executor must equal the verified backup hash. After migration, the adapter must report the observed target schema, post-state SHA-256 and a validation evidence reference. A mismatch enters rollback; it is not a warning that can be ignored.

The existing `kira.storage.backup_user_data` is a rolling convenience backup and currently does not emit a migration-scoped signed/hash manifest or a restore-test receipt. It is therefore **not yet sufficient** to satisfy this KSE migration gate by itself. The legacy data migration is copy-only and does not provide transactional schema migration evidence. The KSE coordinator refuses to treat either mechanism as stronger than the evidence actually available.

The current exact Windows release allowlist still excludes the `kira/kse/` package and its schemas. This migration coordinator is therefore source/contract work on `new-main`, not yet part of an installed Windows release. Only the exact required KSE runtime modules and schema resources should be added to the release allowlist in a separately reviewed packaging change.

## Owner approval and data boundaries

- Every migration touching user/character data requires owner approval, even when marked reversible.
- Destructive and irreversible migrations always require owner approval.
- Credentials, provider secrets, passwords, API keys and private keys are explicitly outside this migration protocol. They are never represented as migration scope or evidence payload.
- Character-scoped migrations must name exactly one `character_id` (`kira`, `ren` or `mika`). A cross-character migration cannot be represented by one plan; it requires separately scoped plans and approvals.
- The migration must declare either transactional or idempotent semantics and a rollback strategy. No wildcard scope is accepted.
- The approval is valid only for the exact plan hash and bounded expiry. Expired, denied or stale approvals block the migration.
- `MigrationApproval` is a typed policy input, **not a cryptographic identity proof**. A trusted owner UI/IPC adapter must derive it only after authenticating the actual owner and must never accept a model-supplied approver ID as authority. No such migration execution/approval adapter is currently enabled, so this contract alone cannot authorize a data write.

## Restart and rollback behavior

1. A restart while a migration is `APPLYING` or `APPLIED` is treated as an uncertain side effect. KSE never resumes it automatically; it moves to `ROLLBACK_PENDING` only when a verified, restore-tested backup exists.
2. The adapter restores only the approved store/scope from the named backup, verifies the restored SHA-256 against the backup evidence, and verifies all out-of-scope data remained unchanged.
3. KSE records the rollback ID, migration ID, plan digest, backup ID, restore result and evidence reference. Exact restoration yields `ROLLED_BACK`; a partial restore, wrong hash, wrong backup or changed out-of-scope data yields `FAILED` and owner intervention.
4. If no restorable backup exists, the record becomes `BLOCKED`. No guessed repair, destructive retry or forward migration is permitted.
5. Application binaries and user data remain separate. The supervisor rolls back immutable application versions; the migration adapter restores only its explicitly approved data scope. A binary rollback must never overwrite user data, credentials, character identity or audit records.

## Deployment rollback correction

The supervisor now selects the **previous** known-good release when the latest journal entry is itself the active known-good release. For an uncommitted candidate it continues to select the current known-good release. The selected immutable version is re-verified before the pointer changes. A stable first installation with no previous release returns an error and leaves its active pointer unchanged rather than reporting a no-op rollback as success.

If the service stops after journaling `ROLLBACK_PENDING`, startup reconciliation uses the same target-selection rule. It therefore completes a stable-release rollback to the previous known-good version instead of switching back to the version being rolled back. Repeated reconciliation after the durable restore is idempotent.

## Verification boundary

Regression-test source was added for:
- rollback of an already-reported stable release to its previous known-good version;
- refusal to claim rollback success when a stable first release has no previous target;
- service interruption immediately after durable stable rollback intent and idempotent restart reconciliation;
- interruption after a partially materialized but not activated candidate while preserving the previous known-good version;
- exact backup/scope matching, restore-test requirements and owner approval expiry;
- pre-state and post-state hash/schema mismatch;
- interruption during an uncertain migration and restore-only recovery;
- exact backup-bound rollback evidence and failure on partial restoration.
- strict checkpoint hydration, plan-digest tampering rejection, replay after reopening the existing hash-chained audit journal, rejection of a validly chained but illegal migration-state rewind, and rejection of that invalid rewind before the public persistence API appends it;
- interrupted `APPLYING` recovery through durable `ROLLBACK_PENDING` and exact backup-bound `ROLLED_BACK` evidence.

Tests are authored but not executed. The coordinator and audit checkpoint/replay path are source-implemented, but no database adapter, migration executor, backup writer or automatic restore operation is wired. No local tests, Rust tests, Cargo build/check, Clippy, CI, GitHub Actions, PowerShell execution, Windows service runtime or power-loss drill was run by this implementation agent.

## Owner acceptance still required

1. Run the KSE Python tests and the focused Rust supervisor tests on the owner-controlled checkout.
2. Build the Windows MSVC target and verify the Rust rollback-target selection against a real immutable previous release.
3. Inject service termination after each durable journal phase and verify the active pointer resolves to the same previous known-good release after restart.
4. Test disk-full/partial-copy and power-interruption scenarios on the target filesystem.
5. Before enabling any database migration adapter, produce a migration-scoped backup manifest and demonstrate restore verification without touching credentials or out-of-scope user data.
6. Verify all audit events are retained through the existing KSE-05.3 lifecycle; do not introduce a parallel database.

Until these checks pass, the protocol is implementation-complete only at the source/contract layer. It does not authorize automatic data migration, process execution or unattended deployment.
