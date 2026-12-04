# KSE-07.1 — Repair Fault Taxonomy & Evidence Thresholds

Implementation: `kira/kse/repair_policy.py`. Eligibility only; no repair is executed.

| Fault class | Reason codes | Required reproducible evidence | Confidence / occurrences | Preconditions |
|---|---|---|---|---|
| GENERATED_CACHE_CORRUPT | CACHE_MISSING, CACHE_CORRUPT | integrity_check, source_available | 0.95 / 2 | generated cache, no user data, regenerable |
| DERIVED_INDEX_STALE | INDEX_STALE | revision_mismatch, source_available | 0.95 / 1 | derived index, clean revision, regenerable |
| CACHE_METADATA_INVALID | CACHE_METADATA_INVALID | schema_validation, source_available | 0.95 / 2 | non-secret, no user data, regenerable |
| WORKER_CRASH_RECOVERABLE | PROBE_WORKER_EXITED, WORKER_CRASHED | exit_record, restart_history | 0.90 / 1 | stateless, restart budget, no unknown outcome |
| CONFIG_SCHEMA_MISMATCH | CONFIG_SCHEMA_MISMATCH | schema_validation, migration_registered | 1.00 / 1 | reversible migration, verified backup, owner approval |

Unknown, ambiguous, inactive or under-evidenced faults are `REPORT_ONLY`. Preconditions are caller assertions; KSE-07.3 must verify them before executing anything. Reason codes other than `PROBE_WORKER_EXITED` have no detector emitting them yet. KSE-07.2 now defines the immutable plan/handler allowlist in [KSE Repair Plans](KSE_REPAIR_PLANS.md); actual detection remains a separate implementation boundary.
