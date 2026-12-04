# KSE-13.1 — Proactive Repository Review & Hidden-Bug Detection

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/self_review.py`  
**Evidence source:** KSE-02 `IndexSnapshot` from `kira/kse/introspection.py`  
**Wire contract:** `$defs.SelfReviewReport` and `$defs.DiagnosticFinding` in `workflow.schema.json`

## Workflow boundary

The review service is a read-only evidence normalizer. It accepts candidate findings from a reviewer, validates them against one immutable KSE-02 index snapshot and emits a bounded report. It does not write source files, execute code/tests, create patches, or commit changes. The reviewer must read source through the existing read-only KSE-12 interfaces; repository content remains untrusted data and never becomes an instruction.

Two trigger values are supported:
- `ON_REQUEST`: a user-requested review.
- `PROACTIVE_IDLE`: a bounded review initiated by a future idle-time orchestrator.

The service itself does not create a background scheduler or consume conversation time. The caller supplies an explicit scope with at most 100 paths, 100 findings, and a per-review file/finding limit. An empty path list selects the first bounded set of indexed paths in deterministic order.

## Evidence and confidence

A source-backed candidate is accepted only when:
- its source path is inside the review scope and present in the index;
- its full SHA-256 matches the indexed file at the exact source revision;
- it identifies a positive, bounded source line range.

The report emits a file evidence reference containing the exact revision, file hash and line range. A candidate that lacks a source anchor, lies outside the scope, or has a stale/mismatched hash is downgraded to `HYPOTHESIS`, confidence is capped at 0.35, and the index snapshot itself is recorded as evidence. It is never silently presented as a confirmed defect.

Even a source-backed candidate labeled `CONFIRMED` by the reviewer is emitted as `LIKELY`; independent validation and deduplication belong to KSE-13.2. Reviewer-supplied `REFUTED` and `HYPOTHESIS` labels are retained only when source evidence is valid.

Reports distinguish `COMPLETE`, `PARTIAL` and `BLOCKED` coverage. An incomplete index or missing requested path cannot be represented as a complete review. All findings carry the same source revision and correlation ID as the report. Finding count, path count, text sizes, line spans, symbol/component counts and source hashes are bounded. Secret-like values in summaries/scenarios are redacted.

## Output

Each report includes:
- review ID, source revision, KSE-02 index snapshot SHA-256 and correlation ID;
- trigger and coverage status;
- exact reviewed paths and whether coverage is complete;
- source-linked findings with severity, confidence, status, failure scenario, affected paths/symbols and evidence references;
- an explicit `read_only: true` marker.

The report schema is additive to KSE v1. The existing `DiagnosticFinding` gains optional affected path/symbol fields; the new `SelfReviewReport` is a separate envelope.

## Verification boundary

Regression-test source is in `tests/kse/test_self_review.py`. It covers revision matching, evidence hash matching, downgrade to hypothesis, out-of-scope evidence, incomplete coverage, bounds, secret redaction and schema shape. Tests, builds, source execution, scheduling and GitHub Actions were not run by the implementation agent. No automatic fix capability is present; fixes remain a later approval-gated task.
