# KSE-07.2 — Typed Repair Plans & Allowlisted Registry

**Status:** Source/contract implementation — owner verification pending  
**Branch:** new-main  
**Implementation:** kira/kse/repair_registry.py, kira/kse/repair_policy.py  
**Contracts:** kira/kse/models.py, kira/kse/schemas/v1/evidence.schema.json  
**Tests:** tests/kse/test_repair_registry.py

## Scope and execution boundary

KSE-07.2 converts an evidence-backed KSE-07.1 fault assessment into an immutable, hash-bound repair plan. It defines a fixed built-in handler registry, logical resource scopes, backup requirements, post-repair validation, rollback strategy, transaction semantics, expiry and owner-approval state.

The registry is declarative. RepairHandlerSpec contains no callable, command, arbitrary file path or process argument. Building or hydrating a plan never executes a repair, creates a backup, writes a file, restarts a worker, applies a migration, grants a capability or commits an approval. KSE-07.3 owns separately authorized execution, independent precondition verification, audit intent/outcome and rollback orchestration.

## Initial handler allowlist

| Fault class | Permitted action | Target scope | Transaction | Backup | Rollback | Required post-validation |
|---|---|---|---|---|---|---|
| GENERATED_CACHE_CORRUPT | REBUILD_GENERATED_CACHE | Generated cache only | Idempotent | Not required; output must be regenerable and contain no user data | Discard partial output | Cache integrity; source availability |
| DERIVED_INDEX_STALE | REBUILD_DERIVED_INDEX | Derived index only | Atomic generation swap | Not required; previous index generation is retained until verification | Restore previous generation | Index integrity; source revision match |
| CACHE_METADATA_INVALID | RECREATE_CACHE_METADATA | Non-secret cache metadata only | Transactional | Integrity-verified and restore-tested target backup | Restore verified backup | Metadata schema; secret scan clear |
| WORKER_CRASH_RECOVERABLE | RESTART_STATELESS_WORKER | Explicit stateless worker only | Bounded single restart | Not applicable to stateless worker | Stop restarted worker | Worker health; no unknown outcome |
| CONFIG_SCHEMA_MISMATCH | MIGRATE_APPLICATION_CONFIG_SCHEMA | Non-secret application metadata only | Transactional | KSE-06 READY migration record with exact verified/restore-tested backup | Restore verified backup | Target schema; user preferences unchanged; secrets unchanged |

The action/target/backup/validation/rollback/transaction mapping is fixed in source. The registry cannot dynamically add handlers, change a registered action, or select a handler from model-generated code.

## Planning and evidence rules

A plan is admitted only when:
- the fault maps to exactly one KSE-07.1 policy and its confidence, occurrence count, active status, reproducible evidence and required preconditions satisfy that policy;
- each evidence record belongs to the exact fault and carries a valid SHA-256 digest;
- the logical target type matches the handler allowlist;
- the base source revision is a full 40- or 64-character Git commit ID;
- backup policy is satisfied by a matching target-scoped receipt when required;
- all handler-defined post-validation checks, rollback strategy and transaction mode are embedded in the plan;
- creation and expiry timestamps are explicit and expiry is no more than 60 minutes after creation.

Plan hashing uses canonical JSON and SHA-256 across the full plan body, including target scope, evidence, backup receipt, preconditions, validation checks, rollback/transaction policy, state, expiry and correlation ID. Hydration rejects unknown/missing fields, unknown handlers/actions, policy mismatches and digest tampering.

## Protected content boundaries

RepairTargetScope accepts only five logical target types: generated cache, derived index, non-secret cache metadata, stateless worker and non-secret application configuration. It accepts a logical resource_id, not a caller-supplied filesystem path. A later resolver must map that ID to a trusted path/process through its own fixed policy.

No plan can target:
- user-authored files or preferences;
- conversation history or long-term user/character memory;
- credentials, API keys, provider secrets or private keys;
- character identity, personality or character preferences.

The config-schema action is owner-gated and remains AWAITING_OWNER_APPROVAL; a caller-supplied owner_approved string is deliberately discarded. Its required backup must come from a KSE-06 MigrationRecord in READY, reversible, application_metadata-only scope with an exact verified/restore-tested backup and matching source revision/store. A separate trusted KSE-01 owner approval is still required before any execution.

Backup evidence in a repair plan is a metadata receipt, not proof that the current on-disk backup bytes are safe. KSE-07.3 must independently open and verify the actual backup artifact, enforce path/ACL policy and ensure its restore test is authentic. Caller-supplied booleans and precondition labels are not capabilities or authorization.

## Owner verification and remaining work

Eighteen focused regression tests are authored for allowlist boundaries, all five planning modes, backup requirements, exact config-migration binding, owner approval gating, unknown/under-evidenced faults, protected logical scopes, plan hash/hydration and schema shape. They are **not executed**. No Python tests, compile/import check, build, Clippy, GitHub Actions or Windows runtime validation was run for this task.

The exact Windows release packaging allowlist still needs a separate reviewed change to include the required KSE source/schema files; this plan registry must not be assumed to be installed or active in the current Windows release. No repair executor or elevated permission is enabled by this task.

