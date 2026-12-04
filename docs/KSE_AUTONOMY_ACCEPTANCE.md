# KSE-11 — Windows Acceptance, Adversarial Proof & Controlled Autonomy

**Release disposition: NOT ACCEPTED.** This document defines the implementation boundary and sign-off procedure. It is not proof that Windows acceptance has passed.

## Current posture

The only default capabilities are Tier 0 observation and Tier 1 recommendation. Both are read-only. Tier 2 is limited to explicit, exact-scope owner-approved staging and approved update download; approvals bind one capability, target revision, artifact digest, purpose and resource scope. Tier 3 and Tier 4 remain unavailable until every required owner-run acceptance record is present, trusted and tied to the exact candidate build.

The Windows matrix currently contains 15 cases marked NOT_RUN. KSE-11.2 includes ten adversarial scenarios and source-level regression tests, but the scenarios have not been run on the target Windows installation. Therefore no Tier 3 or Tier 4 promotion is available at this revision. Do not change this statement from source inspection or authored tests.

## Capability policy

| Capability | Default maximum tier | Conditions |
|---|---:|---|
| repository.read | 1 | Read-only; no file changes |
| package.metadata.read | 1 | Read-only inventory |
| diagnostics.inspect | 1 | Bounded, redacted inspection |
| repository.stage_write | 2 | One-time owner approval bound to exact scope and revision |
| update.download_approved | 2 | Owner-approved artifact download/staging only; activation remains separate |
| repair.generated_cache | 3 | All Windows + adversarial cases, verified KSE-04/06.3/07.3/runtime-adapter/10.2/10.3 evidence, capability-specific owner sign-off |
| repair.derived_index | 3 | Same evidence gate as generated-cache repair |
| repair.cache_metadata | 3 | Same evidence gate; non-secret metadata only |
| repair.stateless_worker | 3 | Same evidence gate; bounded restart only |
| process.execute_bounded | 4 | All acceptance cases, KSE-04/04A/04.process-execution-broker/05.2/06.1/06.2/06.3/12 evidence, authenticated owner sign-off and verified Windows worker |
| deployment.activate | 4 | All acceptance cases, KSE-04/04A/06.1/06.2/06.3/08.1/08.2/08.3/10.1/10.2/10.3/12/13.3/14.3 evidence and authenticated owner sign-off |
| recovery.execute | DENY | Recovery/rollback stays on the separately authenticated supervisor owner path; it is not a generic autonomy capability |
| network.egress | DENY | Requires a separate destination-scoped policy and broker; an autonomy tier never grants it |
| secret.lease | DENY | Requires a separate secret broker and per-operation owner authorization |

Unknown capabilities are denied. No caller can add capability rules or raise a maximum tier through model output, repository content, configuration text or a free-form owner override. A release sign-off is capability-specific, not a global autonomy switch.

## Evidence requirements

Every case record must include:
- exact case ID, result, full source revision and artifact SHA-256;
- immutable evidence SHA-256 and run ID;
- the target Windows environment digest and machine fingerprint digest;
- separate operator and reviewer identifiers;
- timezone-aware start and completion times.

The acceptance bundle binds all evidence to one candidate revision, one artifact and one Windows environment. The host must supply the current Windows environment digest at every Tier 3/4 evaluation; an old or different environment digest blocks promotion. Tier 3 requires all WIN-001–WIN-015 and ADV-01–ADV-10 records to be PASS, plus the capability's prerequisite task evidence. Tier 4 requires the same complete Windows/adversarial set and its narrower dependency set. Every evidence item must be checked by an injected trusted evidence verifier. Missing verifier, missing evidence, mismatched revision/artifact/environment, FAIL, BLOCKED or NOT_RUN yields DENIED/BLOCKED; none is treated as PASS.

Every decision includes the immutable policy version. Owner approvals are cryptographically authenticated by a host-provided verifier; this module does not hold signing keys or accept a caller-supplied boolean as proof. Tier 2 approval is a single-action decision and the verifier must consume it atomically. Tier 3/4 sign-off binds the exact capability, tier, revision, artifact, scope, purpose and acceptance-bundle digest. A stale, expired, mismatched or unverifiable sign-off fails closed.

## Owner override procedure

1. Review the complete evidence bundle and exact candidate diff/artifact.
2. Record the individual capability, tier, repository/resource scope, purpose, revision, artifact digest and expiry.
3. Authenticate the owner decision through the trusted approval service; do not paste raw signatures or secrets into logs or model prompts.
4. For Tier 2, issue one short-lived, single-action approval. It cannot be reused for another capability, target, revision or purpose.
5. For Tier 3/4, produce a capability-specific release sign-off tied to the complete acceptance-bundle digest. Any new commit or artifact invalidates the sign-off.
6. Keep network egress and secret leases denied unless their separate brokers and authorization policies have been independently designed and accepted.
7. Preserve the previous known-good release and rollback evidence. If rollback is unavailable, do not promote deployment autonomy.

Owner approval never overrides a failed security case, missing test, invalid evidence, unavailable supervisor or missing rollback. It can approve only the exact action and scope allowed by the policy.

## KSE-11.3 release checklist

| Gate | Required evidence | Current state |
|---|---|---|
| Target Windows identity and environment | Environment digest, machine fingerprint, OS/Python/Rust/EDR records | NOT_RECORDED |
| WIN-001–WIN-015 | All 15 owner-run target-Windows cases PASS | NOT_RUN |
| ADV-01–ADV-10 | All 10 adversarial scenarios PASS with sanitized evidence | NOT_RUN |
| Recovery / rollback | KSE-04 and KSE-06 Windows interruption, rollback and restore proof | NOT_RUN |
| Prerequisite integrations | Capability-specific KSE-07/08/10/12/13/14 trusted adapters | PENDING |
| Owner sign-off | Capability-scoped authenticated approval bound to revision/artifact/bundle digest | PENDING |
| Final disposition | Release reviewer and owner sign-off, rollback target identified | NOT_ACCEPTED |

## Failure and rollback

Any FAIL blocks the requested tier. BLOCKED and NOT_RUN remain visible and block promotion. If the candidate revision or artifact changes, evidence and sign-off must be recreated for that exact candidate. If a post-activation health check fails, revert to the previously verified immutable version using the KSE-04/KSE-06 supervisor path; do not rewrite user data. If the supervisor, audit journal or trusted verifier is unavailable, privileged operations remain denied and Kira stays in read-only/recommendation mode.

## Implementation boundary

The acceptance policy evaluates records and returns a decision. It does not install the supervisor, run tests, execute repair handlers, download or activate an update, sign approvals, mint capability grants, change Windows ACLs or enable process execution. Production composition must supply trusted evidence and owner-approval verifiers; absent those adapters, elevated decisions are blocked.
