# KSE-05.1 — Repository Evidence & Change Planning

**Status:** Implementation slice — owner verification pending  
**Module:** \`kira/kse/change_planner.py\`  
**Depends on:** KSE-02 repository index, KSE-04 safety boundary, KSE-12 GitHub delivery integration

## Responsibility and trust boundary

\`SelfChangePlanner\` converts a bounded change intent into an immutable, revision-pinned plan. It consumes only a complete \`IndexSnapshot\` produced by KSE-02. It does not read arbitrary paths, retain source text, modify files, create patches, execute commands, grant capabilities, authorize commits or update the installed Kira copy.

A plan records the exact base Git revision and index snapshot ID; expected behavior, non-goals, compatibility risks, acceptance checks and rollback impact; exact ADD/MODIFY/DELETE path operations; dependencies and bounded implementation steps; file SHA-256 evidence with optional exact symbol/line evidence; and mandatory owner review of the complete diff plus separate owner approval to commit.

Plans are proposals, not permissions. \`repository.stage_write\` describes a later requested capability; it is not granted by this module. Only \`repository.read\` and \`repository.stage_write\` may appear in planned steps. Process execution, network, secret leases, deployment, recovery and policy modification are rejected.

## Fail-closed validation

Planning is blocked when the index is incomplete, the caller's current revision differs from the snapshot, evidence is missing, a requested symbol cannot be resolved, or a source hash is malformed. MODIFY/DELETE require direct evidence for that exact path. ADD requires an absent target under a directory represented by tracked evidence. Duplicate/case-colliding paths, traversal, absolute paths, backslashes, drive prefixes, wildcards, sensitive/private path names, Git metadata, Windows reserved device names, update/recovery scripts and protected supervisor/policy paths are rejected.

The plan digest is SHA-256 over canonical UTF-8 JSON with sorted keys. Validation rechecks the digest, snapshot ID, source revision, file hashes, symbol references, path operations, capability list and approval gates. A changed repository must be re-indexed and re-planned; plans are not silently rebased.

## Example A — documentation-only plan

\`\`\`python
intent = ChangeIntent(
    goal="Document the existing KSE planning contract.",
    expected_behavior="A maintainer can identify the evidence and approval gates.",
    non_goals=("No production code changes.",),
    compatibility_risks=("Documentation may lag implementation if the contract changes.",),
    acceptance_checks=("Review links and examples.", "Confirm no executable files are in scope."),
    rollback_impact="Revert the documentation-only commit.",
    authorized_paths=(AuthorizedPath("docs/KSE_CHANGE_PLANNING_EXAMPLE.md", "ADD"),),
    dependencies=("docs/KSE_CONTRACTS.md",),
    evidence=(EvidenceTarget("docs/KSE_CONTRACTS.md"),),
    steps=(PlanStepInput("Add the bounded documentation example.", "LOW"),),
)
plan = SelfChangePlanner().create_plan(intent, snapshot, current_revision=current_revision)
\`\`\`

## Example B — bounded bug-fix plan

\`\`\`python
intent = ChangeIntent(
    goal="Correct a confirmed edge case in BehaviorService.",
    expected_behavior="Valid input produces the documented deterministic result.",
    non_goals=("No public API redesign.", "No UI or persistence changes."),
    compatibility_risks=("Callers may rely on the previous edge-case behavior.",),
    acceptance_checks=("Add a focused regression test.", "Preserve the public method signature."),
    rollback_impact="Revert the single service-file commit; no data migration is involved.",
    authorized_paths=(AuthorizedPath("kira/services/example.py", "MODIFY"),),
    dependencies=("kira.kse.introspection",),
    evidence=(EvidenceTarget("kira/services/example.py", ("BehaviorService",)),),
    steps=(PlanStepInput("Apply the minimal fix and add a focused regression case.", "LOW"),),
)
plan = SelfChangePlanner().create_plan(intent, snapshot, current_revision=current_revision)
\`\`\`

The examples are illustrative contracts; they are not claims that these exact target files or behaviors exist in every checkout. The planner requires actual paths and symbols from the caller's current complete snapshot.

## Verification ownership

Focused tests are authored in \`tests/kse/test_change_planner.py\`. They are not executed here. Owner-run Python tests, Windows verification and end-to-end KSE integration remain separate acceptance steps.
