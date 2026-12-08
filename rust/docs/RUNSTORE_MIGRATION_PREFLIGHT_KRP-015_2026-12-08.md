# RunStore and Durable State Migration Preflight — KRP-015

**Date:** 2026-12-08
**Branch:** new-main
**Status:** PREPARATORY / READ-ONLY. KRP-015 implementation is not started. KRP-005 executable baseline and KRP-011–014 contracts/runtime prerequisites remain open.
**Execution:** Source inspection only; no code, database schema, dependency, lockfile or test changes; no tests, Cargo commands, Python imports or GitHub Actions.

## 1. Existing durable owners

The project already has one Rust SQLite RunStore at kira_harness_runs.db. It is the only Run-state writer and is wrapped by Python compatibility adapters. Its current schema version is 3.

Current schema:
- runs: run_id, character, status, sequence, updated_at.
- pending: one serialized pending approval/checkpoint payload per Run.
- steps: step_id/status/updated_at per Run.
- leases: resource owner and expiry.
- idempotency: key, Run ID and optional result.
- docs: named JSON/text documents with update time; TaskStore uses the name tasks.

Current APIs include create/get/apply/stop_all, put_doc/get_doc, set_step/steps, acquire_lease/release_lease, claim_idempotent/record_idempotent/idempotent_result, save_pending/pending_all/take_pending. apply and take_pending use SQLite transactions; the RunStore already refuses a database schema newer than the running binary and recovers interrupted live Runs conservatively.

## 2. Current TaskStore migration state

kira/tools/tasks.py has already migrated the canonical TaskStore payload into RunStore.docs when a RunStore is supplied. The named document is tasks and the JSON payload currently uses version 1. On load, TaskStore reads the RunStore document first; if absent, it imports kira_tasks.json. The legacy JSON file is deliberately left untouched as a rollback source.

Important existing recovery semantics:
- malformed task data is not overwritten; TaskStore sets _load_failed and retains the original file.
- running/planning tasks become paused/interrupted after restart; running/awaiting steps return to pending.
- pending confirmation is never preserved across restart; the owner must be asked again.
- a step in review becomes unmet/uncertain because full tool output is memory-only.
- persisted goal_verified booleans are cleared after restart; goal evidence must be re-observed.
- history trimming preserves active plans per session and a bounded number of completed plans.

This is a useful first migration, but it is still Python-owned serialization and policy. TaskStore's entire plans array is replaced as one document write; Run status, step status and plan document are not yet one atomic checkpoint transaction.

## 3. Other execution state

### Harness Run and approval state
- Run transitions and sequence are persisted in the runs table.
- Pending approval payload contains owner, tool, args, expiry, nonce, ticket and bounded checkpoint data. It is stored in the pending table and consumed once.
- The Python JSON PendingStore fallback (kira_harness_pending.json) remains when the native RunStore is unavailable; this must not remain a second production persistence authority.
- The current checkpoint is attached to pending approval recovery; there is no general durable Run checkpoint API/table for every in-flight turn.
- Active-time budget, turns remaining and cancellation/timer state are currently held by Python/Rust in-memory budget objects and partially encoded in the approval checkpoint; the schema does not have a dedicated durable budget record.

### Steps, leases and idempotency
- The steps table stores only step_id/status/time, not typed step input, output reference, attempt count, verifier evidence or failure/recovery metadata.
- leases and idempotency tables exist, but callers must be audited for transaction coupling with the Run/step/checkpoint updates.
- A lease expiry is persisted as wall-clock time; the new contract must distinguish persisted UTC expiry from in-process monotonic deadlines.

### Kode mission state
- Kode creates a mission-specific workspace/session and stores checkpoint.json under its session directory. The checkpoint includes messages, step count, logs, run history, baseline snapshots and plan/check/review gate state.
- Workspace files, diffs, generated artifacts and project memory are separate user/project data; they must remain in the project workspace or approved artifact store, not be copied wholesale into RunStore.
- On resume, Kode compares the current workspace to its checkpoint, invalidates stale plan/check/review gates, and requires checks/review again. This fail-closed behavior is critical.
- kode_profile instruments Kode's existing Python loop and records coarse Run transitions; KRP-014 must move the loop, while KRP-015 must preserve mission checkpoint/recovery and artifact references.

### KSE and background
- KSE profile records phases as Run steps and uses a single-writer lease and idempotency keys for stage/deliver operations.
- BackgroundQueue and scheduled work are currently coordinated by Python; durable scheduling state and owner/session scoping must be traced before it is moved.

## 4. Data that must remain outside RunStore

Do not absorb or duplicate:
- canonical Chat transcript/history and conversation metadata (Chat domain owns them);
- long-term Memory records, vector indexes, ingestion watermarks or Emotion state/relationship journals;
- Settings, provider credentials, secrets or device preferences;
- raw screen/audio capture, unbounded model output or complete project working copies;
- arbitrary provider/tool response bodies without bounded, redacted artifact references.

RunStore may retain bounded execution metadata and a minimal redacted checkpoint required to safely resume a Run. Chat transcript and Run execution context are different records with different retention/authorization semantics.

## 5. Gaps to close in KRP-015

1. Define typed durable Run/Plan/Step/checkpoint/approval/lease/budget/idempotency/recovery records and schema versions; preserve current v1–v3 rows and legacy JSON import.
2. Persist explicit character/session/conversation/profile/policy scope, while keeping typed identity ownership in KRP-011/012 and avoiding breaking the existing database schema.
3. Add a general checkpoint/recovery model that records the last safe boundary and bounded state; do not imply that an interrupted side effect can be replayed safely.
4. Add transactional operations that atomically persist Run transition + step/checkpoint/approval/idempotency/lease changes where the domain invariant requires them. Existing individual methods are not sufficient to guarantee cross-record atomicity.
5. Persist remaining turns and active-time accounting safely across restart. Use wall-clock data only for persisted expiry; never serialize a monotonic Instant.
6. Replace whole-document TaskStore writes with a versioned, bounded, validated document or normalized tables where needed. Keep the existing import-only kira_tasks.json source intact until migration and rollback are proven.
7. Move Kode mission checkpoint metadata and gate state into the durable Run boundary while leaving workspace artifacts and project files in their proper storage owner. Preserve mandatory re-observation and re-review after restart.
8. Remove production JSON fallback for pending approvals only after native RunStore availability is a hard prerequisite and migration/backup/restore is proven.
9. Add backup integrity, interrupted migration, duplicate process, concurrent writer, corruption, newer-schema rollback and idempotent rerun tests.

## 6. Safe migration order

1. After KRP-005, KRP-011–014, capture a byte-level backup and schema fingerprint of existing kira_harness_runs.db and kira_tasks.json.
2. Add additive, versioned schema migrations only; refuse unknown newer versions; never rewrite or delete the original JSON source during the first import.
3. Import TaskStore JSON idempotently into the existing RunStore docs/table and record source hash, imported version and migration outcome transactionally.
4. Migrate Kode checkpoint metadata in a separate versioned step; verify workspace path, baseline hashes, artifacts and run_id associations before accepting a resumed mission.
5. Add atomic checkpoint APIs and recovery decisions, then test crashes between every write boundary.
6. Cut production reads/writes to the Rust-owned durable APIs; preserve a verified rollback backup and do not allow two concurrent writers.
7. Delete the JSON PendingStore fallback and legacy task file only after explicit compatibility acceptance and recovery drills; the old JSON file may remain read-only during the transition.

## 7. Required verification

Use temporary real SQLite files, not only in-memory stores. Test current v1/v2/v3 migrations, future-schema refusal, TaskStore import and source preservation, interrupted import, corrupted document preservation, concurrent claims, leases/expiry, approval take-once, checkpoint bounds, Kode workspace mutation/review invalidation, crash recovery, backup restore, and rollback to the previous supported release.

Run Python Harness/TaskStore tests and Rust RunStore tests against the same temporary DB and compare observable records. Verify that only one writer exists and that Chat, Memory, Emotion and Settings stores remain unchanged. Run the broader workspace gates only after KRP-005's owner-run baseline exists.

## 8. Evidence and limits

Reviewed: kira/tools/tasks.py, kira/harness/store.py, backup.py, plan_profile.py, kode_profile.py, kse_profile.py, auto_agent.py, auto_agent_workspace.py, run_recorder.py, rust/kira_harness_core/src/lib.rs and store.rs; plus focused RunStore/TaskStore recovery tests.

No runtime test or database migration was executed. This report does not claim that existing migrations pass in the owner environment or that all Kode/background/KSE persistence callers have been enumerated. The exact local DB contents, backups, user data and untracked files are not visible in this session.

**No source code or user data was modified.**