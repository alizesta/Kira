# KSE-06.1 — Validation Tiers & Machine-Readable Reports

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/validation.py`  
**Wire contract:** `kira/kse/schemas/v1/workflow.schema.json` → `$defs.ValidationReport`  
**Typed contract:** `kira/kse/models.py`

## Execution boundary

The validation registry is declarative. It records exact proposed commands and accepts owner-/supervisor-supplied results; it does not spawn processes, import the project under test, invoke tests, install packages, or contact the network. A later execution adapter must require an explicit `process.execute_bounded` / `tests.invoke` capability and policy approval. Owner-only hardware checks are manual and have no command string.

Command text is a reproducibility label, not permission to execute. The report stores short summaries and evidence references, not raw stdout/stderr, prompts, credentials, or environment dumps. Raw output belongs in separately bounded, access-controlled evidence storage and should be referenced by digest.

## Validation tiers

| Tier | Baseline check | Proposed command / evidence |
|---|---|---|
| STATIC | `static.diff_check` | `git diff --check` |
| IMPORT_SYNTAX | `python.compileall` | `python -m compileall -q kira` |
| FOCUSED_TESTS | `kse.focused_tests` | `python -m unittest discover -s tests/kse -p "test_*.py"` |
| REGRESSION_TESTS | `python.full_tests` | `python -m unittest discover -s tests -p "test_*.py"` |
| PACKAGE_BUILD | `python.dependency_consistency` | `python -m pip check` |
| PACKAGE_BUILD | `rust.workspace_check` | `cargo check --manifest-path rust/Cargo.toml` |
| OWNER_HARDWARE | `windows.owner_smoke` | Owner-run Windows startup, hardware, voice and data-preservation evidence; no executable command |

The registry may be extended with task-specific checks, but check IDs must remain unique and stable. A command is never inferred from an arbitrary model-provided string. New command definitions require code review and an explicit policy/execution adapter.

## Result semantics and promotion

Each expected check is always emitted in the report. If no result is supplied, its status is `NOT_RUN`; absence of output can never become `PASS`.

- `PASS`: the check completed successfully and has at least one evidence reference.
- `FAIL`: the check completed and failed. Any failure makes the report fail.
- `BLOCKED`: execution could not proceed due to a prerequisite, permission, environment or toolchain barrier.
- `NOT_RUN`: no execution result was supplied.
- `INCONCLUSIVE`: execution produced no defensible pass/fail conclusion.
- `WAIVED`: an optional check was explicitly waived with a reason. Mandatory checks cannot be waived.

Every check carries its tier, mandatory flag, owner-only flag, exact command label (when applicable), bounded detail, evidence references, optional exit code and duration, and optional start/end timestamps. A waiver reason is serialized only for `WAIVED`.

Overall report aggregation is deterministic:
1. Any `FAIL` → `FAIL`.
2. Any mandatory `BLOCKED` → `BLOCKED`.
3. Any mandatory `NOT_RUN` → `NOT_RUN`.
4. Any mandatory `INCONCLUSIVE` → `INCONCLUSIVE`.
5. Otherwise → `PASS`.

A mandatory `WAIVED` result is rejected when building the report. Optional blocked/not-run/inconclusive results remain visible without silently changing their status; optional failures still fail the report. Promotion is allowed only when the overall report is `PASS`. The current default registry marks all baseline checks mandatory, including the owner-only Windows check; a release can therefore not be promoted until the owner supplies its evidence or an explicitly optional policy is defined for that release.

## Compatibility

The schema extension is additive: new check metadata fields are optional for older v1 report readers, and `WAIVED` is an additional per-check enum value. Existing overall report statuses and required top-level fields are unchanged. Readers that enforce enums must be updated before they consume reports containing `WAIVED`. Security-sensitive readers must reject unknown tier values and must not treat absent `mandatory` metadata as permission to promote; the producer-side registry always emits it.

## Verification boundary

Regression-test source is in `tests/kse/test_validation.py`. It covers tier coverage, implicit `NOT_RUN`, evidence-required passes, optional waiver, mandatory-waiver rejection, mandatory blocking, failure aggregation, unknown IDs, duplicate definitions and schema metadata. Tests, builds, command execution and GitHub Actions were not run by the implementation agent, in accordance with the tracker owner-verification policy.

## Deployment evidence handoff (KSE-06.2)

A candidate bundle must include `validation-report.json` as a manifest-listed payload file. The report bytes are re-read through a safe file handle and checked against the exact manifest length and SHA-256 before the supervisor considers activation. The report is therefore bound to the owner-trusted candidate manifest; a separately supplied or model-asserted status is not accepted.

For deployment, the report must:
- use schema `1.0`, mode `OWNER_LOCAL`, and aggregate status `PASS`;
- set `source_revision` to the exact 40- or 64-character candidate source commit;
- include all seven default baseline checks (`static.diff_check`, `python.compileall`, `kse.focused_tests`, `python.full_tests`, `python.dependency_consistency`, `rust.workspace_check`, `windows.owner_smoke`) as mandatory and `PASS`;
- attach at least one well-formed evidence reference to every passing check; the Windows hardware check must be `owner_only=true` and tier `OWNER_HARDWARE`.

A missing report, stale source revision, failed/incomplete mandatory check, missing evidence, non-owner-local mode, or incompatible schema blocks activation before immutable materialization begins. The owner creates and includes this report only after carrying out the required local verification; the KSE validation registry itself does not execute commands.
