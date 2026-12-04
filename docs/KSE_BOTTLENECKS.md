# KSE-09.2 — Bottleneck Diagnosis & Optimization Proposals

Implementation: `kira/kse/bottleneck.py`.

- A bottleneck is a `MEASURED` metric whose p95 exceeds an owner-supplied budget. No default budgets exist.
- A proposal requires scope, profile evidence hash, expected p95, regression risk, measurement method and rollback.
- One proposal is selected at a time (worst ratio). Nothing is applied; before/after gating is KSE-09.3.
- No real bottleneck has been demonstrated, so no optimization candidate is proposed.
