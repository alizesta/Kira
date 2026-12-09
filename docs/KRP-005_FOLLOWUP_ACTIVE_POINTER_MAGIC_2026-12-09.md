# KRP-005 follow-up: kse-supervisor E0425 (ACTIVE_POINTER_MAGIC)

**Agent:** Claude 3 · **Branch:** new-main · **Date:** 2026-12-09 · **Status:** [x] FIX COMMITTED, NOT YET BUILT

- **Finding:** `rust/kse-supervisor/src/deployment.rs` (blob `d46dc2c20b2040df7175657d8f1e24bacb33b795`) declared the private const `ACTIVE_VERSION_POINTER_MAGIC`, but three uses said `ACTIVE_POINTER_MAGIC` (slot encode, slot-parse schema check, slot-parse checksum payload). These are the three E0425 errors recorded in the KRP-005 Windows baseline.
- **Change:** commit `c21d3f0f0ea570e75eca153008a889f09ed728b5` renames the three uses to `ACTIVE_VERSION_POINTER_MAGIC` (matches the other `ACTIVE_VERSION_POINTER_*` constants). New blob `0860669f230b76b186ef0274daa21557b8f21961`. Const value (`"KSE-ACTIVE/2"`) and on-disk pointer format are unchanged; the const is private, so no other module is affected.
- **Diff check:** GitHub reports 3 additions / 4 deletions: the 3 renamed lines plus one trailing blank line at EOF removed. No other line changed.
- **Not verified:** no Cargo/rustc on this runner, so nothing was compiled or tested; GitHub Actions were not run. E0425 is a name-resolution error, so after this fix rustc may surface later type/borrow errors in `kse-supervisor` or dependents.
- **Owner/next gate:** run `cargo test -p kse-supervisor` on Windows, or manually dispatch `krp005-regression-baseline.yml` (owner decision, per the Actions-quota rule). Record real results in KRP-005/KRP-082.
- **Tracker:** `rust/PROJECT_TRACKER.md` was not edited (very large file, concurrent writers); this document is the record for the KRP-005 row.
- **Rollback:** revert commit `c21d3f0`. Windows acceptance: owner-only. Next: triage the 11 `kira-emotional-engine` integration failures under KRP-021/KRP-028 once a build is available.
