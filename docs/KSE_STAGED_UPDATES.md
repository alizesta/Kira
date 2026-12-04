# KSE-08.3 — Staged Update Delivery

## Execution boundary

Application update delivery is split into three independently checked stages:

1. BoundedHttpsUpdateDownloader fetches a bundle from an explicit HTTPS hostname allowlist. It refuses redirects, bounds request time, retries, manifest/signature/file sizes, file count and aggregate payload size, rejects duplicate JSON keys and unsafe/reserved paths, verifies every downloaded file's declared length and SHA-256, and publishes the completed directory by same-volume rename. A failed or interrupted download removes its temporary directory; an existing bundle is never overwritten.
2. StagedUpdateDeliveryService binds the plan digest, source/target revisions, exact manifest digest, release version, bundle identity, owner approval and correlation ID. It requires a trusted KSE-08.1 bundle-verifier adapter, a one-time owner-approval verifier and durable KSE-05.3 audit before requesting activation. Caller-provided provenance booleans are not accepted as proof.
3. SupervisorProcessDeploymentAdapter invokes only the fixed KSE Supervisor CLI using an argument vector (shell=False). Rust remains responsible for protected trust-anchor verification, KSE-06 preflight, immutable materialization, deployment journal transitions, active-pointer mutation and known-good rollback.

The downloader's per-file hashes establish transfer integrity only. They do not establish publisher identity. STAGED is not VERIFIED, and no artifact is trusted until the KSE-08.1 verifier and the privileged Rust supervisor accept its signed manifest against the protected owner trust anchor.

## Offline and interruption behavior

- A local, complete, already-staged bundle can be delivered while NetworkState.OFFLINE; the service records the explicit network state.
- A missing/incomplete local bundle is not treated as an offline success.
- Network retries are limited by UpdateDownloadPolicy (default two retries, hard maximum five) and exponential backoff. Redirects and non-allowlisted hosts are rejected.
- Download uses a temporary sibling directory and atomic rename. A partial directory is removed after a caught failure; process/power interruption leaves only an unreferenced temporary directory, never an activated candidate.
- Activation is never blindly retried after an uncertain IPC outcome. The owner must inspect supervisor health/journal state first.
- Activation returns ACTIVATED_PENDING_HEALTH; the launcher startup health gate must independently commit the candidate healthy. KSE Supervisor retains the known-good rollback target.

## Approval and audit

The owner approval is one-time and bound to the plan ID/digest, source and target revisions, bundle ID, purpose, correlation ID and expiry. A normal update and a recovery downgrade use different purposes. A downgrade additionally requires a recovery channel bundle. Approval is consumed before activation. Audit storage is a hard prerequisite; missing or failed audit writes block activation.

## Remaining integration boundary

The production composition root must supply:
- A KSE-08.1 UpdateBundleVerifier that reads the local bundle and returns metadata only after cryptographic verification against the supervisor-owned trust anchor.
- An authenticated, one-time UpdateActivationApprovalVerifier.
- A durable KSE-05.3 UpdateAuditJournal.
- The elevated Windows SupervisorProcessDeploymentAdapter with the real installed supervisor path and owner token.

These security adapters are explicit dependencies, not permissive defaults. Missing adapters fail closed. The Python downloader is not a signature verifier and cannot authorize activation.

## Verification

tests/kse/test_update_delivery.py contains delivery, approval, digest-binding, offline, audit-failure, downloader-integrity, path-safety, and supervisor-process adapter regression tests. Tests and Windows integration are owner-run and were not executed by the implementation agent.
