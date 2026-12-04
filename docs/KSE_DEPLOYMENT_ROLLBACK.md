# KSE-06.2 — Pre-Deployment Snapshot & Transactional Activation

**Status:** Implementation complete — owner verification pending  
**Branch:** `new-main`  
**Implementation:** `rust/kse-supervisor/src/deployment.rs`, `rust/kse-supervisor/src/windows_deployment.rs`, `rust/kse-supervisor/src/windows_audit.rs`  
**Related lifecycle:** `scripts/startup_guard.ps1`, `rust/kse-supervisor/src/windows_service.rs`

## Scope and boundary

KSE-06.2 hardens the deployment path already owned by the independent Rust Recovery Supervisor. It does not create a second deployment manager, database, scheduler, or application process. Activation remains an explicit owner action through the supervisor; the regular Kira process cannot elevate itself. The application version tree is separate from user data, character memory, credentials, and audit records.

This task completes the pre-deployment and activation slice. KSE-06.3 remains responsible for broader migration/power-loss drills and recovery evidence; actual Windows acceptance remains owner-managed.

## Preflight gates

Before a candidate is journaled or copied, the supervisor:

1. Requires a non-empty, bounded v1.0 manifest whose SHA-256 matches the protected-verification proof.
2. Requires a manifest-listed `validation-report.json`, re-reads it through a safe file handle, and verifies its length and SHA-256 against the verified manifest entry. The report must use schema v1.0, `OWNER_LOCAL` mode, `PASS` aggregate status, and the exact candidate source commit. All seven default KSE-06.1 baseline checks must be present, mandatory, passed, and backed by evidence; the Windows hardware check must be owner-only. Missing, failed, blocked, not-run, inconclusive, waived-mandatory, or stale-revision evidence blocks activation.
3. Checks that manifest identity, source commit, and file count match the verified proof.
4. Validates every relative path, rejects reserved supervisor metadata names, and requires the supported `kira/main.py` launch entry point.
5. Refuses to start another candidate while the preceding deployment has a non-terminal journal phase.
6. Verifies the existing immutable known-good version, including its manifest/file hashes and exact version-tree DACLs. On first install, it records that rollback is limited to the guarded compatibility worktree; it does not invent a known-good release.
7. Rejects a destination version directory that already exists. Version paths are derived from a SHA-256 label of the bundle ID and are never overwritten.
8. Checks the available disk space on the Versions volume before writing.

The free-space budget is calculated with checked arithmetic:

- candidate payload bytes;
- manifest bytes and the 64-byte immutable manifest digest;
- 4 KiB allocation allowance per payload/metadata file (including the two supervisor metadata files);
- a fixed 64 MiB free-space reserve.

The Windows query uses the available-to-caller space for the actual Versions path. Unknown, overflowed, or insufficient capacity fails closed. This is a conservative preflight estimate, not a hard filesystem quota; the copy path still handles write failures and preserves the previous known-good version.

## Snapshot and journal ordering

The deployment journal is append-only, sequence-checked, hash-chained, bounded, and synced after each transition. Candidate preparation now follows this order:

`PREPARED → materialize immutable candidate → VERIFIED → SNAPSHOTTED → ACTIVATION_PENDING`

The `PREPARED` intent is durable **before** the destination version tree is created. Each copied payload is read through a safe file handle, checked against the manifest length and SHA-256 while copying, flushed, and synced. The manifest and supervisor-owned `manifest.sha256` record are also written and synced. Files and directories receive the exact immutable DACLs; the completed tree is then re-opened and verified before the journal advances.

If materialization fails before activation, the journal records `ABANDONED → REPORTED`. A partially ACL-hardened orphan is never launched or activated; owner cleanup is required rather than weakening immutable permissions for automatic deletion. An interrupted PREPARED/VERIFIED/SNAPSHOTTED candidate is abandoned during supervisor startup reconciliation.

## Signed release provenance (KSE-08.1)

Newly staged recovery candidates require an Ed25519 detached envelope at `manifest.signature.json`. The signature binds the exact `manifest.json` hash, the owner-pinned trust-policy digest, release key/channel/version/sequence, bundle ID, source commit, platform/architecture, supervisor compatibility interval and issue/expiry times. The current fixed trust-anchor file pins `recovery-trust-policy.json`, which defines trusted public keys, allowed channels, revocations and per-channel minimum sequence and minimum release-version floors.

The supervisor verifies this signature and payload manifest before materialization. It writes the exact signature envelope and the policy snapshot alongside the immutable `manifest.json` and supervisor-owned `manifest.sha256` record, and applies the same exact immutable DACLs to all metadata sidecars. A later rollback revalidates a signed release against its immutable policy snapshot as of its signed issuance time; older versions installed before signed sidecars existed remain rollback-compatible through their per-version manifest digest. A half-present signature/policy sidecar pair fails closed.

The legacy trust-anchor filename `recovery-manifest.sha256` is retained but its value now pins the trust-policy bytes, not a candidate manifest. Initial installation and owner rotation require an explicit owner-provisioned trust policy. New releases must advance the owner-pinned channel sequence/version floor before signing; the signature alone is not a latest-version or downgrade oracle. See [KSE Trusted Releases](KSE_TRUSTED_RELEASES.md) for the v1.0 payload and signer contract.

The normal source ZIP manifest produced by `scripts/build_release.py` is still an allowlist/integrity inventory; this signed recovery envelope applies to the protected KSE recovery-deployment path and does not retroactively sign ordinary ZIP packages.

## Active-version pointer

The fixed `active-version.txt` file now uses two 320-byte slots (640 bytes total). Each slot includes a format marker, monotonically increasing generation, bundle ID, source commit, and SHA-256 checksum. The writer updates and syncs only the inactive/older slot; it does not truncate the currently valid generation first. The reader chooses the newest valid slot and ignores a torn inactive slot when the other slot remains valid. If neither slot is valid, it fails closed and the deployment journal drives reconciliation.

Legacy two-line pointers remain readable. Migration writes and syncs the legacy value into the backup slot before replacing the first slot with the v2 record. Startup's protected-file size gate explicitly permits the new 640-byte format.

The slot checksum detects accidental corruption and torn writes; it is **not** an authentication mechanism. Trust still comes from the protected service-owned directory/file DACLs, the verified immutable manifest, and the durable supervisor journal. The installer pre-provisions the pointer and journal; the service cannot create replacement state files or change their ACLs.

## Activation, health commit, and rollback

Activation re-verifies the immutable candidate and the known-good rollback target immediately before switching the pointer. The journal records activation intent before pointer mutation. A candidate is not promoted to known-good merely because files were copied or the pointer changed.

The startup guard launches only the immutable path returned by authenticated supervisor health metadata, validates the path against the bundle identity, checks the expected entry point, and waits for the bounded startup/crash-window health signal. Only the authenticated health report for the currently active bundle and source commit can transition the journal to HEALTHY. A failed startup requests supervisor rollback to the verified known-good version. If no known-good baseline exists, the candidate is abandoned and the guarded compatibility worktree remains the fallback.

Rollback never restores or overwrites user data. Immutable version pruning is an administrator operation and is outside this task.

## Authored regression coverage

Focused test source was added for:

- dual-slot pointer selection after a torn inactive-slot write;
- legacy pointer migration with a retained backup slot;
- fail-closed behavior when both pointer slots are corrupt;
- pre-materialization PREPARED intent and durable abandonment/reopen;
- free-space budget arithmetic, empty-payload rejection, and overflow rejection;
- the protected active-pointer reader accepting the 640-byte v2 format.

These tests are **authored but not executed**. No Cargo test/check/build, Clippy, PowerShell parse/execution, GitHub Actions, Windows service installation, Windows ACL/token integration, disk-full fault injection, power-loss simulation, live activation, startup health-gate, or rollback drill was run by the implementation agent. Owner verification is required on the target Windows installation.

## Owner verification checklist

1. Build the Windows MSVC target and run the focused supervisor tests.
2. Install/upgrade the service using the owner-run installer and verify the protected 640-byte pointer DACL and deployment journal DACL.
3. Activate a valid signed/trusted staged candidate with an existing known-good version; confirm the new immutable directory is read-only to the service and interactive Kira account.
4. Reject candidates with a missing entry point, incompatible manifest schema, duplicate/reserved paths, insufficient disk space, an existing destination, or an invalid known-good baseline.
5. Simulate a torn pointer slot, interrupted materialization, failed startup health, disk exhaustion, service restart, and power interruption. Verify the last durable known-good version remains selectable.
6. Verify first-install failure returns to the guarded compatibility worktree and that user data, credentials, character data, and audit records remain untouched.

Do not enable model-driven process execution or unattended deployment based on source implementation alone. Those capabilities remain separately gated by KSE-04/KSE-06 and owner acceptance.


---

## KSE-06.3 — Stable-release rollback and migration recovery

The rollback target is phase-sensitive:

- If the latest journal entry is an uncommitted candidate, restore the current last-known-good release.
- If the latest entry is itself the active last-known-good release, an explicit rollback selects the preceding known-good release.
- If no preceding release exists for a stable first install, rollback fails without changing the active pointer; it does not report the same release as a successful rollback.
- The supervisor verifies the selected immutable target before changing the pointer.
- If the service stops after writing `ROLLBACK_PENDING`, startup reconciliation selects the same target from the journal's known-good history. Re-running reconciliation after the restore is safe.

Failure-injection test source now covers stable-release rollback, no-previous-release refusal, crash after durable rollback intent, idempotent restart reconciliation, and partial pre-activation materialization while preserving the previous known-good version. These new tests are authored but not executed.

The data migration lifecycle, exact approval/backup binding, restore-test requirements, character boundaries, migration failure recovery and remaining owner acceptance steps are documented in [KSE Migration Safety](KSE_MIGRATION_SAFETY.md). Migration policy is source-implemented, but no database migration executor or automatic restore adapter is enabled. The migration checkpoint state is persisted/replayed through the existing KSE-05.3 workflow audit journal; no second journal is introduced. This remains a source/contract layer and does not create migration-scoped backups or perform actual database restores.
