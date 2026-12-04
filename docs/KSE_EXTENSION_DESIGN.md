# KSE-14.2 — Controlled Extension Design & Supply-Chain Review

**Status:** Design complete for the extension-acquisition workflow; owner review required before any feature implementation.  
**Branch:** `new-main`  
**Scope:** Define the reusable design and approval path that turns a KSE-14.1 capability-gap report into a safe, reviewable extension proposal. This is a workflow design, not a claim that any new user-facing capability has been implemented.

## 1. Decision

Keep capability acquisition inside the existing Kira Python process as a modular KSE workflow. Reuse the current capability specification/analyzer, tool registry, KSE contracts, change planner, staged-patch service and owner-approved GitHub commit path. Do not add a service, daemon, database, broker, scheduler, IPC channel, Rust component or external platform for this workflow.

The extension pipeline is:

`REQUEST → SPECIFY → INVENTORY → GAP REVIEW → DESIGN → SUPPLY-CHAIN / THREAT REVIEW → OWNER APPROVAL → STAGED IMPLEMENTATION → VALIDATION → OWNER-APPROVED COMMIT`

A model may prepare the request and design, but it cannot approve the extension, grant permissions, add dependencies or commit its own change.

## 2. Existing interfaces to reuse

| Concern | Existing source | Use and boundary |
|---|---|---|
| Request contract | `CapabilitySpec` in `kira/kse/capability_gap.py`; KSE v1 workflow schema | Preserve the bounded inputs, outputs, operations, data scope, permissions, external services, dependencies, threats and acceptance criteria. |
| Existing capability inventory | `ToolRegistry.all()` via `CapabilityGapAnalyzer` | Read registered tool metadata only. Never invoke candidate handlers during gap analysis. |
| Gap report | `CapabilityGapReport` | Treat lexical matches as triage evidence, not proof that a tool is semantically equivalent or safe. |
| Change design | KSE-05.1 `SelfChangePlanner` | Bind proposed file operations and acceptance checks to the exact indexed revision and evidence. |
| Staging and diff | KSE-05.2 `StagedPatchService` | Use the supervisor-provisioned disposable worktree; do not modify the live source tree. |
| Workflow/audit | KSE-05.3 lifecycle and audit contracts | Persist explicit state transitions and redacted audit metadata through the existing owner. Do not create a second journal. |
| Commit delivery | KSE-12 GitHub self-maintenance | Use the fixed repository/branch and exact-diff owner approval. No alternate branch, local source write or force-push. |
| Policy and recovery | KSE-01 contracts; KSE-04 independent supervisor | Reuse capability grants, deterministic policy, bounded worker and recovery boundary. This design does not bypass their availability or acceptance gates. |

Do not infer authorization from a schema-valid request, a positive lexical match, or an earlier approval. Approvals bind to the exact design/plan/diff digest and become stale when the base revision, paths, permissions, dependency set or patch changes.

## 3. Gap decision rules

- **NEEDS_CLARIFICATION:** stop. Return the missing operations, inputs/outputs or acceptance criteria. Do not invent a feature scope.
- **REUSE_CANDIDATE:** inspect the actual matched tool contract, handler and permission boundary. Prefer reuse; do not build a duplicate from the lexical score alone.
- **PARTIAL_REUSE:** map every requested operation to an existing tool or an explicitly missing operation. Consider composition only when the combined side effects and permissions are fully declared.
- **POTENTIAL_GAP:** this is not proof of absence. Confirm that the inventory is complete for the relevant runtime, inspect the likely semantic equivalents, and get an explicit owner request before designing a new module.

An incomplete, stale or unavailable inventory cannot justify a new capability. Preserve the analyzer's `NOT_IMPLEMENTED` status until a capability has actually been implemented and verified.

## 4. Required extension design record

Every future extension proposal must contain all of the following before implementation:

1. **Identity and provenance:** request ID, gap-report ID, source revision, author/agent, date and correlation ID.
2. **User outcome:** one measurable outcome, trigger, explicit non-goals and acceptance criteria.
3. **Reuse analysis:** candidate tools, their exact contracts, operation coverage, rejected alternatives and reason a new module is necessary.
4. **Module boundary:** Python/Rust owner, intended package/module, public typed interface, caller, lifecycle owner and dependencies on existing KSE contracts.
5. **Data boundary:** exact data classes read/written, retention, privacy classification and character isolation. User conversations, memory, settings, identity/personality, credentials and provider secrets are excluded by default.
6. **Capability request:** exact action, subject, resource scope, limits, duration, purpose and whether owner approval is required. No wildcards or ambient permissions.
7. **External-service request:** provider, hostname/API, protocol, data sent/received, authentication method, secret reference, redirect policy, rate/usage limits and failure behavior. Omit the entire section when no external service is needed.
8. **Supply-chain record:** each direct and transitive dependency, exact version, source/index, SPDX license, maintenance status, known vulnerability review, platform wheels/native components, integrity hashes and lock-file impact.
9. **Threat assessment:** untrusted inputs, prompt/repository injection, path and link attacks, data/secret exposure, privilege boundaries, dependency compromise, network abuse, denial of service and rollback failure.
10. **Failure and recovery:** timeouts, offline behavior, partial writes, cancellation, stale revisions, migration recovery, health gate and known-good fallback.
11. **Windows packaging:** CPython target, architecture, wheel/native requirements, exact release-allowlist additions, installer behavior and owner-only runtime checks.
12. **Validation plan:** contract/schema, unit, integration, adversarial, package-build and owner-Windows checks with expected evidence.
13. **Approval list:** every new permission, account, dependency, data scope, network route, migration and destructive effect that requires an explicit owner decision.

A missing field is a blocker, not an invitation for the model to guess.

## 5. Permission and data policy

**This design requests no new permission.** The workflow is read-only while it specifies and assesses a request. It must not enumerate secret stores, read private conversation content, copy user data into a prompt, execute tools, install packages, create accounts, access a new network destination, elevate privileges or change system policy.

If a future extension requires a permission, it must request the narrowest capability for one action and resource, with a bounded lifetime and resource limits. A denied or unanswered request remains denied. The extension cannot expand its own grant or reuse a grant issued for another plan.

Operations involving user-authored files, conversation history, memory, character identity/personality/preferences, secrets, migrations or deletion require separate, explicit owner approval. Character-scoped data must carry and enforce `character_id` for `kira`, `ren` and `mika`; no shared mutable character state is permitted.

## 6. Dependency, license and provenance review

**No new runtime or development dependency is proposed by this design.** No package was installed, vendored or copied, and no upstream implementation is adopted. Architecture references in the KSE reference document remain pattern references only.

Repository facts relevant to a future proposal:

- The repository's `LICENSE` declares original Kira materials proprietary and all rights reserved; third-party components remain subject to their own notices and licenses.
- Core runtime dependencies are declared in `requirements.txt`; optional feature groups use separate `requirements-*.txt` files.
- `constraints.txt` records supported direct compatibility pins. The documented resolver generates platform/Python-specific transitive locks with hashes for Windows x86-64 and CPython 3.11/3.12.
- A future dependency must be justified against the standard library and already-installed packages first. Its direct and transitive versions, source, license, vulnerability status, maintenance, Windows wheel/native-code impact and hashes must be reviewed. Lock inputs must be changed through the existing lock-generation workflow, never by hand-editing generated locks.
- Unknown, incompatible or unacceptable licensing, unverifiable artifacts, an unpinned VCS/source dependency, unresolved vulnerability or unavailable supported Windows wheel blocks approval.

No candidate-specific third-party license conclusion is claimed because no concrete package is requested or proposed.

## 7. Windows packaging and deployment findings

The release builder uses an **exact-file allowlist**, not an automatic package-directory inclusion rule. The current `scripts/release-allowlist.json` contains no `kira/kse/` entries. Therefore the KSE source package and its schema files are not currently selected by that release allowlist. This is a concrete packaging blocker for shipping a runtime extension that imports them.

Before any KSE feature is included in a Windows release, its required runtime Python files and schema resources must be explicitly added to the allowlist and validated through the existing release-manifest/build path. Add only the required files; do not allowlist the entire repository or tests/docs as runtime payload. The installer must keep user data outside immutable application versions.

Target compatibility remains Windows 11 x86-64 with CPython 3.11 and 3.12. A Python-only extension should remain in-process and add no native binary. If a native component is genuinely required, that is a separate architecture and supply-chain decision with both target wheels/build paths, signatures/hashes, packaging, uninstall and rollback reviewed first.

No release allowlist or installer change is made in KSE-14.2; those changes belong to the concrete, approved delivery task.

## 8. Persistence, migration and rollback

Default: no new persistent state and no schema migration. Use the existing workflow/audit contracts for proposal lifecycle; do not create a second task database or event store.

If an approved extension later needs durable state, its plan must define schema version, owner, migration preconditions, backup evidence, forward migration, compatibility window, recovery from partial migration and tested rollback. User data and character memories are never part of an application-binary rollback. Deployment must use the KSE-04/06 supervisor path and keep the previous known-good version until the health gate passes. If the required supervisor/transactional deployment capability is unavailable, the extension cannot be activated.

## 9. Threat and failure assessment

| Threat / failure | Required control | Fail-closed result |
|---|---|---|
| Prompt injection in user text, repository files or tool metadata | Treat all content as untrusted data; owner-controlled scope and policy | No permission or plan changes |
| False gap from lexical matching | Inspect actual contracts; require complete inventory and owner request | Reuse, clarify or report; no duplicate implementation |
| Dependency confusion / compromised package | Exact source/version, hashes, transitive lock, license and provenance review | Reject dependency and preserve current environment |
| Secret or private-data exposure | No secret values in schemas, prompts, diffs, events or logs; explicit data scope | Block the proposal |
| Path traversal / link substitution | Exact path allowlist and supervisor-provisioned staging; canonicalization at owning adapter | Reject plan or staging |
| Stale branch or changed source | Revision-bound plan and compare-before-commit | Re-read and re-approve; never overwrite another writer |
| Missing Windows package file or incompatible wheel | Exact release allowlist and target-specific build verification | Do not release or activate |
| Partial migration or failed update | Verified backup, durable deployment journal, health-gated activation and known-good rollback | Restore application version; preserve user data; request owner intervention if state is uncertain |

## 10. Delivery sequence and gates

1. Receive an explicit owner request and create a complete KSE-14.1 `CapabilitySpec`.
2. Run read-only inventory/gap analysis and inspect matched tool contracts.
3. Produce the complete design record in this document's required format, including permissions, data, supply chain, packaging, threats, tests and rollback.
4. Obtain owner approval of the design and each requested permission/dependency before code is written.
5. KSE-14.3 may then prepare a revision-pinned plan and exact staged diff through KSE-05; validate the diff and show it to the owner.
6. Deliver only through the existing KSE-12 exact-diff approval and fast-forward-only commit path to `new-main`.
7. Update the installed copy through the owner-controlled update flow; require supervisor health/rollback evidence before declaring success.

Any change to scope, dependency set, permission, data scope, base revision or patch digest invalidates the relevant approval.

## 11. Current decision record

| Item | Decision |
|---|---|
| Extension designed | Controlled capability-acquisition workflow around existing KSE-14.1/05/12 contracts |
| New user-facing capability | None selected; no concrete gap/request was supplied for this design task |
| Runtime language/process | Existing Python process; no new process or Rust code |
| New dependencies / licenses | None; no license or installation action required |
| New permissions / external accounts / network routes | None requested |
| Persistence / migration | None |
| Windows release | Blocked for KSE runtime until exact KSE files and schemas are explicitly allowlisted and release-verified |
| Implementation | Not started; requires a concrete owner-requested capability and approval of its design |
| Verification | Source/metadata review only; no tests, package build, Windows runtime or deployment tests run |

This design is intentionally conservative: it makes the extension pathway actionable without inventing a feature, granting authority or adding supply-chain risk. KSE-14.3 remains the delivery task after an owner-approved capability request exists.
