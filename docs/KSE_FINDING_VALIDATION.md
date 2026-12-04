# KSE-13.2 — Finding Validation, Deduplication & Prioritization

**Status:** Implementation complete — owner verification pending  
**Implementation:** `kira/kse/review_validation.py`  
**Input:** KSE-13.1 `SelfReviewReport` plus the exact KSE-02 `IndexSnapshot`  
**Wire contract:** `$defs.FindingAssessment` and `$defs.ReviewValidationReport`

## Evidence trust boundary

The assessor requires the current source revision and the exact index snapshot ID used by the source review. It revalidates every source reference against that snapshot: the path must be in the reviewed paths, the line-range URI must be well-formed, and the file SHA-256 must match the indexed file. A mismatch cannot support confirmation.

Additional evidence is typed as `TEST_SOURCE`, `TEST_RESULT`, `CALL_SITE`, `CONTRACT` or `FAULT`. `TEST_SOURCE` means a test exists in source but has not necessarily been executed; only `TEST_RESULT` can independently corroborate confirmation. Each item carries a revision, digest, reference kind, URI, relation (`SUPPORTS`, `CONTRADICTS`, `NEUTRAL`) and an asserted verification bit. The asserted bit is not trusted by itself: additional evidence is accepted only when an injected trusted `evidence_verifier` callback validates it against the current snapshot and finding. With no verifier, all externally supplied corroboration is rejected and counted in `ignored_evidence_count`. External evidence cannot assert its own `SOURCE` or `INDEX_CONTEXT` proof.

Evidence kinds are constrained:
- source/call-site/contract → file reference;
- test source → file reference;
- executed test result → validation or tool-result reference;
- fault → log, event or metric reference;
- index context → event reference tied to the exact snapshot.

## Finding disposition

- `CONFIRMED`: revision-matched source evidence plus independently verified supporting test-result or fault evidence, with no contradictory evidence.
- `LIKELY`: source-backed finding supported by call-site/contract evidence, source evidence alone, or a mixture of supporting and contradictory evidence.
- `HYPOTHESIS`: no validated source anchor, or the source review already labels the candidate as an unverified hypothesis. Confidence is capped at 0.35 when source evidence is absent.
- `REFUTED`: source-backed finding with verified contradictory evidence and no supporting corroboration.

Reviewer-supplied `CONFIRMED` is never trusted by itself. A finding without independent test/fault corroboration cannot become confirmed. Contradictory evidence is retained and surfaced; a conflict downgrades the result to `LIKELY` rather than hiding one side.

## Deduplication

The deterministic fingerprint combines normalized affected paths, affected symbols and normalized summary text. Findings with the same fingerprint are collapsed into one assessment. All original finding IDs and all distinct verified evidence references are retained; evidence is not discarded merely because the finding is duplicated. The report records input count and deduplicated count.

## Prioritization

Each assessment receives a reproducible 0–100 score:

`score = 100 × (0.25×severity + 0.25×impact + 0.20×exploitability + 0.20×confidence + 0.10×regressionRisk)`

Severity weights: CRITICAL 1.00, HIGH 0.80, MEDIUM 0.60, LOW 0.35, INFO 0.10. Impact, exploitability and regression risk are explicit owner/reviewer-supplied values in [0,1]; if absent, conservative neutral defaults of 0.5 are used. Priority bands: P0 ≥85, P1 ≥70, P2 ≥45, otherwise P3. Results sort by descending score with fingerprint as a stable tie-breaker.

## Safety and verification

The service does not execute tests, inspect raw logs, modify source, stage patches, or commit changes. It only consumes revision-bound evidence objects. A missing verifier, stale evidence, malformed evidence, unknown finding ID or mismatched index snapshot fails closed or is explicitly counted as ignored. No automatic fix behavior is present.

Regression-test source is in `tests/kse/test_review_validation.py`; it covers evidence-required confirmation, untrusted corroboration rejection, contradiction handling, deduplication with evidence preservation, revision/snapshot mismatch, no-source hypotheses and priority ordering. Tests, builds, runtime execution and GitHub Actions were not run by the implementation agent.
