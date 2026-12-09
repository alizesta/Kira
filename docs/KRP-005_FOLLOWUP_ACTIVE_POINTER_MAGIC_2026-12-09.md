# KRP-005 follow-up: kse-supervisor E0425 (ACTIVE_POINTER_MAGIC)

**Agent:** Claude 3 · **Branch:** new-main · **Date:** 2026-12-09

- **Finding:** `rust/kse-supervisor/src/deployment.rs` (blob `d46dc2c20b2040df7175657d8f1e24bacb33b795`) declares the private const `ACTIVE_VERSION_POINTER_MAGIC`, but three uses say `ACTIVE_POINTER_MAGIC` (slot encode, slot-parse schema check, slot-parse checksum payload). These are the three E0425 errors recorded in the KRP-005 Windows baseline.
- **Planned change:** rename the three uses to `ACTIVE_VERSION_POINTER_MAGIC` (matches the other `ACTIVE_VERSION_POINTER_*` constants). No value, format or behavior change; the const is private, so no other module is affected.
- **Status:** source inspection only. Nothing compiled (runner has no Cargo), no Actions run.
- **Caveat:** E0425 is a name-resolution error; after the fix rustc may surface later type/borrow errors in this crate or dependents.
- **Rollback:** revert the fix commit.
