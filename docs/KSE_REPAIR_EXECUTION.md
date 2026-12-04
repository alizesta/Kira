# KSE-07.3 — Repair Execution Controls, Audit & Exact-Probe Verification

**Status:** Source/contract implementation — owner verification pending  
**Branch:** new-main  
**Implementation:** kira/kse/repair_execution.py, kira/kse/health.py  
**Contracts:** kira/kse/models.py, kira/kse/schemas/v1/common.schema.json, kira/kse/schemas/v1/evidence.schema.json, kira/kse/schemas/v1/security.schema.json  
**Tests:** tests/kse/test_repair_execution.py, tests/kse/test_health.py

## Scope and execution trust boundary

KSE-07.3 supplies a bounded execution controller around the immutable five-handler plan registry from KSE-07.2. It verifies the plan hash and expiry, checks the current source revision, re-runs the exact named health probe, asks an injected trusted policy verifier for execution authorization, and requires a separately authenticated one-time owner approval for owner-gated configuration migration.

The controller does not resolve logical target IDs to arbitrary paths and does not provide built-in filesystem, process, metadata or database executors. A composition root must inject a trusted RepairExecutor for a specific allowlisted handler, a policy/authorization verifier and the current-revision provider. Owner-gated plans additionally require an ApprovalVerifier that authenticates the owner and durably consumes the exact approval. Missing dependencies deny execution. No caller-supplied precondition, plan state, actor label or approval-shaped JSON is itself a capability.

The plan's target and action are re-hydrated against the immutable registry before authorization. The executor receives the typed plan and a per-attempt idempotency key; it must still resolve the logical resource through a separate fixed allowlist and verify the actual backup bytes, path ACLs and protected-data boundary before performing a write. Its FAILED result is valid only when it can affirm that no target mutation was committed; any partial or uncertain side effect must be reported as UNKNOWN_OUTCOME so the controller latches the circuit instead of retrying.

## Exact health-probe contract

SelfHealthService.check_probe(component_id) runs only the exact registered component through its existing single-worker, bounded-queue and timeout slot. It does not create another worker when a probe is already running. The controller:

1. Runs the exact pre-repair probe. It proceeds only if the status is DEGRADED or UNHEALTHY and the reason code still equals the plan's diagnosed reason. UNKNOWN, a different fault, or an unregistered/stuck probe blocks the action.
2. Treats HEALTHY before execution as already recovered and records a skip; it does not run the action.
3. Persists the durable action intent before calling the executor.
4. After an APPLIED result, reruns the same component probe. SUCCEEDED is possible only when that probe reports HEALTHY.
5. If the exact probe remains unhealthy, degraded or unknown, it invokes the plan's fixed rollback strategy, verifies that the restored-state digest equals the recorded pre-action digest, and runs the same probe again. Partial, failed or mismatched restore evidence is not reported as successful rollback.

## Durable budgets and restart behavior

Attempt state is reconstructed from the existing KSE-05.3 hash-chained AuditJournal; no second counter database or scheduler is introduced.

The default policy is:

| Control | Default |
|---|---:|
| Sliding attempt window | 1 hour |
| Maximum attempts per fault/handler/target | 3 |
| Cooldown after each durable intent | 5 minutes |
| Consecutive failures before circuit breaker | 3 |

The attempt budget key binds the fault ID, component, reason code, handler ID and exact logical resource scope. A cooldown/budget decision is recomputed from verified journal entries after restart. Reusing the same plan digest is rejected after it has an execution intent.

After all revision, health, authorization, cooldown and budget checks pass, an owner-gated attempt uses the ordering below:

APPROVAL_CONSUMPTION_INTENT → external one-time owner verification/consumption → APPROVAL_ACCEPTED → ACTION_INTENT → ACTION_APPLIED → PROBE_RECHECK → ACTION_OUTCOME

A failed health recheck appends rollback intent/outcome and a second exact-probe record before the final action outcome. The audit journal is re-verified before each append; append failure prevents the next protected side effect.

If the process stops after ACTION_INTENT but before a final ACTION_OUTCOME, the attempt is UNKNOWN_OUTCOME. The controller never invokes the executor again for that fault/target while the intent remains unresolved and opens a latched circuit for owner intervention. If a failure threshold is reached, CIRCUIT_OPEN is persisted. No automatic circuit reset API is provided; an owner-reviewed reset must be a separate explicit operation.

The journal remains subject to KSE-05.3's single-writer requirement. Controllers sharing the same AuditJournal object reuse its re-entrant lock, serializing in-process budget checks, intent writes and outcomes. This is not a cross-process/distributed lock; one journal writer per workflow remains mandatory, and KSE-10.2 owns durable cross-process coordination. The plan's correlation ID and source revision must match the active workflow journal; a journal from a different workflow/revision is rejected.

## Approval contract

Owner-gated configuration plans remain AWAITING_OWNER_APPROVAL. The approval must:
- bind to the exact plan SHA-256;
- bind to the exact logical resource type and resource ID;
- contain only the single allowlisted action;
- identify a non-agent actor and a valid decision ID;
- have an explicit, unexpired approval interval and remain unconsumed.

The external ApprovalVerifier must authenticate the human owner and durably consume the one-time record. The controller writes APPROVAL_CONSUMPTION_INTENT first, and does not invoke the verifier until the revision, exact-probe, authorization, budget and cooldown gates have passed. A display name or actor string in the approval document is not authentication. An interrupted approval-consumption sequence is not treated as an action attempt; the verifier must reject a previously consumed record, and the owner may need to issue a fresh approval. The existing ApprovalRecord ResourceScope schema now includes the five logical repair target types so approval can bind to the exact target without introducing path prefixes or caller-controlled physical paths.

## Evidence and outcomes

The execution report carries the plan digest, final status, attempt count, exact pre/post probe status/reason, before/after evidence digests, rollback evidence digest and whether owner action is required. Raw exception messages, command strings, file paths, tool outputs and secrets are not persisted; only bounded identifiers, stable reason codes and SHA-256 evidence references are recorded.

An action is never promoted into a new handler or policy rule by success. KSE-07.3 only executes the existing KSE-07.2 allowlist; rule learning and promotion remain separate owner-reviewed work.

## Verification and remaining integration

Eighteen focused execution regression tests are authored for exact-probe success, stale-fault blocking, missing authorization, revision mismatch, unresolved intent replay, cooldown/budget reconstruction, circuit opening, rollback verification, unknown outcomes, owner-gated approval, approval-consumption ordering and audit failure. Three additional exact-probe tests are authored in tests/kse/test_health.py. Tests are **not executed**.

No Python tests, compile/import check, GitHub Actions, build, lint, Windows runtime, real file/cache/index/worker executor, policy/authorization verifier, owner approval service, backup validator or recovery adapter has been wired or tested. Until trusted composition-root dependencies are implemented and owner-verified, no production repair action is enabled. KSE-07.3 is source/contract implementation only; it is not proof of an active autonomous repair capability.
