# Kira Architecture

**As-built architecture:** [Current Rust/Tauri implementation](docs/ARCHITECTURE.md)  
**Approved target:** [Platform rebuild architecture](docs/PLATFORM_REBUILD_ARCHITECTURE.md) · [Unified Harness architecture](docs/KIRA_HARNESS_ARCHITECTURE.md)  
**Active implementation and verification plan:** [PROJECT_TRACKER.md](PROJECT_TRACKER.md)  
**Branch:** `new-main` · **Documentation review:** 2026-12-15

This file is the repository-level entry point. It distinguishes the code that exists today from approved target architecture and dated historical audits. A target document or static source inspection is not evidence of a passing build or desktop acceptance.

## Start here

1. [As-built architecture](docs/ARCHITECTURE.md) — current product composition, crate ownership, runtime and IPC path, persistence boundaries, and known implementation gaps.
2. [Platform rebuild target](docs/PLATFORM_REBUILD_ARCHITECTURE.md) — one React UI, one Tauri host, one Rust application core, no Qt or Python application runtime.
3. [Unified Harness target](docs/KIRA_HARNESS_ARCHITECTURE.md) — one run authority and the contracts for policy, approvals, tools, execution and recovery.
4. [Active tracker](PROJECT_TRACKER.md) — the current ordered coding, security, reliability and verification queue.

## Historical references

- [Architecture Master](docs/ARCHITECTURE_MASTER.md) — historical Python/PySide6 architecture snapshot; not the current Rust/Tauri ownership map.
- [Module Ownership](docs/MODULE_OWNERSHIP.md) — historical module register from the earlier Python architecture.
- [Architecture Roadmap](docs/ARCHITECTURE_ROADMAP.md) — historical audit and migration evidence.
- [Architecture Decisions (2026-12-14)](docs/ARCHITECTURE_DECISIONS_2026-12-14.md) — dated decision snapshot; use current source and tracker to determine implementation status.
- [Platform tracker archive](docs/PROJECT_TRACKER_ARCHIVE_2026-12-13.md) and [KSE tracker archive](docs/KSE_TRACKER_ARCHIVE_2026-12-04.md) — historical status only.

## Verification rule

Report static source inspection, automated test execution, Windows runner execution, installer creation, and owner-machine desktop acceptance separately. Do not describe a task as complete because a file or test exists. The active tracker records unresolved work and the latest available evidence.
