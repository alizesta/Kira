# KSE-09.3 — Before/After Evaluation & Regression Gate

Implementation: \`kira/kse/regression_gate.py\`; exported from \`kira.kse\`. Wire contract: \`kira/kse/schemas/v1/regression-evaluation.schema.json\`.

## Comparison contract

The evaluator accepts two immutable KSE-09.1 benchmark reports. It rejects identical revisions, mismatched origins or environment fingerprints, mismatched metric/temperature sets, inconsistent units, non-finite values, missing P99, and invalid sample counts. It never runs a benchmark or invents missing measurements.

For every measured metric/temperature pair, it reports P50 (the baseline's median field), P95 and P99 values and percentage changes. The default regression tolerance is 5%; a caller may set a bounded 0–100% tolerance. Any percentile exceeding the tolerance marks that metric regressed. The current registered latency/resource metrics use lower-is-better semantics.

Unavailable metrics are explicitly recorded as reason codes and cannot support a performance claim. If no comparable measurements remain, the evaluation is BLOCKED.

## Non-performance regression gates

All four independent guardrails are mandatory:
- correctness
- reliability
- accessibility
- Kira/Ren/Mika character isolation

Each guardrail must carry status PASS plus at least one evidence reference containing a reference ID, kind and SHA-256. A failed guardrail makes the evaluation FAIL; missing or malformed evidence makes it BLOCKED. The supplied validation report must have status PASS, at least one check, and evidence references for every passing check; any other or absent status blocks promotion.

Result semantics:
- \`PASS\`: comparable measurements, no percentile regression beyond tolerance, all four guardrails pass, and validation status is PASS.
- \`FAIL\`: a measured performance regression or an explicitly failed guardrail.
- \`BLOCKED\`: missing/incomparable evidence, unavailable measurements, missing guardrail proof, or validation not PASS (unless another independent condition already establishes FAIL).

## Evidence persistence and limits

The result includes a deterministic evaluation ID, source revisions, environment, reason codes, percentile deltas, guardrail statuses and a SHA-256 digest. \`store_evaluation\` persists it as content-addressed write-once JSON.

No owner hardware measurements, before/after benchmark runs, correctness/accessibility/isolation drills, or Windows acceptance are fabricated or claimed here. Agent-container reports must never be mixed with owner-hardware reports. The task supplies the comparison/gate mechanism; the owner or an authorized runner must collect both reports and supply independently evidenced guardrail and validation results. No optimization is automatically applied, promoted or deployed.
