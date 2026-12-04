# KSE-08.3 — Staged Update Delivery, Offline Behavior & Activation

**Status:** Source/contract implementation complete — trusted adapter integration and owner verification pending.  
**Service:** \`kira/kse/update_delivery.py\`  
**Approval contract:** \`kira/kse/schemas/v1/update_activation_approval.schema.json\`  
**Tests:** \`tests/kse/test_update_delivery.py\`

## Trust and execution boundary

KSE-08.3 adds a narrow orchestration layer over the existing KSE-08.1 signed-release verifier and KSE-06 Windows Recovery Supervisor. It does not create another updater, trust store, signature verifier, downloader, package manager, installer, or activation mechanism.

The service accepts one already-staged local **application recovery bundle**. A trusted bundle-verifier adapter must verify that directory against the current protected supervisor trust anchor and return the bundle identity, source commit, manifest/signature/trust-policy digests and signed release provenance. The plan's target revision and manifest digest must match the verified bundle.

After a strict, unexpired, one-time owner approval bound to the complete update-plan digest, source/target revisions, bundle ID and workflow correlation ID, the service invokes only the injected KSE-06 deployment adapter. That adapter must call the elevated supervisor IPC operation which routes to \`WindowsDeploymentStore.activate_staged_candidate\`. The supervisor independently re-verifies the signed bundle against the protected owner trust anchor, checks the KSE-06 validation report, preflights free space and rollback readiness, materializes an immutable version, journals transitions and switches the active-version pointer. The service reports `ACTIVATED_PENDING_HEALTH`, not `ACTIVE`: the separate startup health gate must confirm the candidate before it is considered healthy. Python does not copy files into the installed version or change the pointer.

## Supported and deferred update classes

Only a single \`APPLICATION\` artifact is accepted by this first delivery slice. Python dependencies and models remain planning-only: they do not share the application recovery envelope and must not be installed by this service. System components remain blocked by KSE-08.2. A future dependency/model delivery path needs its own artifact provenance, package/model allowlist, exact hash, owner approval, isolated install/rollback and validation contract; it must not be smuggled through the application bundle route.

## Offline and retry behavior

The caller supplies an explicit \`ONLINE\`, \`OFFLINE\` or \`UNKNOWN\` network state. This service performs no network access and never downloads or retries. An offline machine can proceed only when the complete signed bundle is already present in the local staging directory and the protected trust policy is available to the supervisor. An unavailable trust anchor, missing bundle, stale plan, missing verifier, missing owner approval, missing durable audit or missing supervisor adapter fails closed.

A failure after the activation intent is recorded is treated as an uncertain deployment outcome. The service does not retry activation or infer that the previous version is active. The caller must query/reconcile the supervisor journal and active-version metadata, then request owner inspection. The supervisor's own startup recovery remains the authority for interrupted materialization/activation and rollback.

## Audit

The existing KSE-05.3 \`AuditJournal\` interface is required. Events record approval presentation/rejection, activation intent, signed provenance metadata, explicit network state, success or failure. No bundle contents, secrets, signature private material or approval credentials are written to audit. If audit is unavailable before activation, delivery is blocked. If the final audit cannot be persisted after the supervisor call, the service reports an uncertain outcome and requires supervisor reconciliation; it does not retry.

## Regression coverage and limits

Eleven focused tests are authored for offline local-bundle activation, explicit unknown network state, stale revisions, missing trusted adapters, non-application rejection, manifest digest mismatch, expired/mismatched approval, owner-verifier rejection, symlink staging roots and supervisor result mismatch.

**Not run by the implementation agent:** Python tests/imports/type checks, JSON Schema validation against the repository schema loader, Cargo/PowerShell/Windows builds, supervisor IPC integration, live signed-bundle verification, owner approval UI/IPC, disk-full/power-loss injection, actual activation, startup health gate or rollback drill. No production bundle verifier, authenticated owner approval adapter or elevated supervisor IPC adapter is wired by this task. Until those trusted adapters are supplied and owner-verified, the service fails closed and no update activation is enabled from this Python layer.
