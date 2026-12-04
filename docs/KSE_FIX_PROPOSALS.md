# KSE-13.3 — Approval-Gated Fix Proposals & Graduated Auto-Fix

**Status:** Source/contract implementation complete — owner verification and trusted runtime adapter integration pending.  
**Implementation:** `kira/kse/fix_proposals.py`  
**Wire contract:** `kira/kse/schemas/v1/fix_proposal.schema.json`  
**Tests:** `tests/kse/test_fix_proposals.py`

## Scope and safety posture

KSE-13.3 converts a validated KSE-13.2 finding into either a report-only recommendation or a narrowly bounded proposal that can be staged only after a one-time owner approval. It does not execute generated code, modify the live repository, activate a deployment, or create a GitHub commit.

The implementation deliberately stops at owner-approved staging. No Tier-3 automatic repair or self-authorized write is enabled.

## Evidence and eligibility gates

The proposal service requires a complete KSE-13.2 report, a complete KSE-02 snapshot and an exact current source revision. The assessment must be present exactly in the supplied validation report. A trusted `assessment_verifier` callback is mandatory for staging eligibility; it must independently validate the assessment and evidence against the trusted report/snapshot. A missing, rejecting or failing verifier results in `REPORT_ONLY`.

Default staging eligibility is deliberately narrow:

- Finding status is `CONFIRMED`, with `SOURCE` plus independently verified `TEST_RESULT` or `FAULT` evidence and no evidence conflict.
- Severity is `LOW`, confidence is at least 0.85, and priority is `P2` or `P3` below the configured score ceiling.
- Every target path is an affected, revision-matched source path with a matching indexed SHA-256.
- The proposed change uses only exact-path `MODIFY` operations. `ADD`, `DELETE`, protected/private paths, out-of-scope files, more than eight paths, non-LOW plan steps and stale/incomplete snapshots are rejected.
- KSE-05 revalidates the complete plan against the exact index snapshot and source revision.

A rejected eligibility check remains visible as a stable reason code on a `REPORT_ONLY` proposal. The service does not silently lower a threshold or broaden a path allowlist.

## Proposal and approval binding

Each immutable proposal includes the source revision, originating validation report, finding fingerprint and IDs, risk disposition, reason codes, optional KSE-05 plan, correlation ID, audit state and a canonical SHA-256 proposal digest.

A stage approval must be a strict v1 object containing:
- one-time approval ID and `FIX_STAGE` purpose;
- proposal ID and the **complete proposal SHA-256**;
- exact KSE-05 plan SHA-256, source revision and workflow correlation ID;
- timezone-aware expiry.

The local validator rejects unknown fields, mismatched digests, stale revisions and expired approvals. A trusted `stage_approval_verifier` is still mandatory; its `verify_and_consume` implementation must authenticate the actual owner decision and consume the approval atomically exactly once. The local shape/digest checks are not an identity or signature verifier.

## Audit and staging flow

The service uses the existing KSE-05.3 `AuditJournal` interface. Durable audit is mandatory for owner-approved staging. It records the canonical proposal digest at creation, approval presentation/rejection, stage intent, the final staged-proposal digest, the staged patch digest, and failure/cleanup outcome. It stores metadata and hashes, not source contents or raw approval credentials. If initial audit is unavailable, the proposal is downgraded to report-only. If a later audit append fails, staging fails closed; a created isolated artifact is removed only after its identity and bounds are rechecked. If safe cleanup or the final audit cannot be established, the error explicitly tells the operator to inspect the isolated staging worktree.

After successful one-time approval, only KSE-05.2 `StagedPatchService` is invoked. It requires a caller-provisioned Git worktree outside the live repository, checks exact path scope and source hashes, creates a reviewable diff/manifest and verifies the artifact integrity. The live source tree remains untouched.

A `STAGED` proposal is not ready to commit. It still requires full diff review and the separate KSE-12 owner approval/commit path, followed by the KSE-06 validation/deployment gates. This service exposes no commit or activation method.

## Graduated autonomy

| Tier | KSE-13.3 behavior |
|---|---|
| Tier 1 — Recommend | Default for all findings that fail any staging gate; report only |
| Tier 2 — Owner-approved staging | Allowed only for a confirmed, low-risk finding after trusted assessment verification, durable audit and one-time owner approval |
| Tier 3 — Approved low-risk automation | **Not implemented or enabled** |
| Tier 4 — Deployment automation | Outside this task; remains subject to KSE-04/KSE-06/KSE-11 gates |

Any future Tier-3 work requires a separately reviewed immutable repair allowlist, deterministic policy and capability grants, isolated execution/validation, bounded attempt budgets, rollback evidence, post-action health verification, durable audit and owner acceptance. KSE-13.3 does not grant any of those authorities.

## Integration and verification limits

The Python API is exported from `kira.kse`. The proposal service is intentionally not registered as an active self-repair execution tool: this repository does not yet supply the authenticated owner-approval adapter or trusted KSE-13.2 assessment-verification adapter required by its staging path. Callers may construct the service with those trusted adapters, the existing KSE-05 services and a workflow-scoped `AuditJournal`; without them it fails closed to report-only or rejects staging.

Thirteen regression tests are authored in `tests/kse/test_fix_proposals.py`. They cover report-only fallback, trusted-verifier requirements/rejection, severity and finding disposition gates, exact path-plan scope, audit outage, expired and altered approvals (including the complete proposal digest), one-time verifier rejection, stale revision blocking, successful staging with an unchanged live source tree, and cleanup when the final staging audit cannot be persisted.

**Not run by the implementation agent:** Python tests, imports, type checks, package/build checks, GitHub Actions, Windows worktree/supervisor execution or runtime integration. These remain owner verification. The trusted assessment/owner verifier adapters, UI/IPC approval capture, KSE-12 delivery handoff and any future automated execution remain integration work rather than claimed deliverables.
