# Engineering Verification and Audit History

This is the consolidated record of dependency audits, architecture reviews, execution traces, regression campaigns and optimization evidence. It replaces several overlapping historical archives. It is not a live defect list or a substitute for the active tracker.

## 1. Verification rules

Evidence must be classified accurately:

| Evidence | What it establishes | What it does not establish |
|---|---|---|
| Source inspection | A module, handler, policy or test exists in the inspected commit | Compilation, execution or runtime correctness |
| Static assertion/checker | The inspected source/config satisfies the checked rule | Unchecked behavior or platform acceptance |
| Authored test | A regression scenario is represented in code | That the test passed |
| Executed test | The exact command passed in the recorded environment | Other platforms, hardware or workflows |
| Owner acceptance | The owner accepted a stated risk or environment-only check | That an unrun test passed |

Every result should include commit, environment, command, exit status and relevant output. Old snapshots must not be presented as current measurements.

## 2. Architecture and dependency audits

The archived audits cover:
- Rust workspace and UI dependency direction, package ownership and cross-layer imports.
- Host composition, bootstrap size, service registration and lifecycle responsibilities.
- State ownership across character identity, Settings, Chat, Memory, Emotion, Voice, Research, providers and device resources.
- Public API visibility and integration-test compatibility.
- UI/Core command and event contracts, payload bounds and generated TypeScript parity.

The intended invariant is one composition root, one Runtime authority, one command/event contract and one durable owner per state domain. Domain/Application code must not depend on React, Tauri, Win32 APIs or concrete persistence/provider SDKs. Concrete platform adapters belong in Host.

Machine-readable dated evidence remains available as:
- [Dependency graph](DEPENDENCY_GRAPH_2026-12-13.json)
- [Ownership/state inventory](OWNERSHIP_STATE_INVENTORY_2026-12-13.json)
- [Critical flow traces](CRITICAL_FLOW_TRACES_2026-12-13.json)
- [Host composition audit](HOST_COMPOSITION_AUDIT_2026-12-13.json)
- [Architecture risk register](OPTIMIZATION_ARCHITECTURE_RISK_REGISTER_2026-12-13.json)

These are snapshots from their recorded dates. Recompute them before using them as current truth.

## 3. Critical execution paths

The historical source traces cover eight cross-layer paths:

1. Startup, event transport, health readiness and shutdown.
2. Chat submission, provider execution, persistence, streaming and cancellation.
3. Attachments and one-shot screen capture.
4. Voice device ownership, ASR/Chat/TTS and stop behavior.
5. Memory and Brain access with character scope.
6. Provider selection, protected credentials and failover.
7. MCP discovery and brokered tool execution.
8. Kode approval, workspace/process execution and result delivery.

The intended path is typed UI client → versioned bridge → Tauri command → Host dispatcher → Application use case/port → owning adapter/store → typed response. Every trace should include normal, failure, cancellation and recovery transitions.

## 4. Regression and harness evidence

Historical records include:
- Harness capability and tool-registry audit.
- Request/prompt assembly and task-state inventories.
- Host composition and lifecycle review.
- Python/Rust/UI regression baselines from dated environments.
- QA campaign for early task groups and architecture implementation handoffs.
- Headless Host integration coverage and focused Rust/UI suites.

Use the original test logs or CI run when a precise result is needed. A test inventory, old baseline or source-level assertion is not a fresh test run. Windows-only Tauri, Credential Manager, installer, audio/device, migration/restore and long-session checks require the supported Windows environment.

## 5. Optimization review

The archived optimization review examined:
- Layering and dependency direction.
- Runtime ownership, worker supervision, cancellation and event delivery.
- State ownership, persistence and data integrity.
- IPC limits, window authorization, MCP and process/network boundaries.
- Build, update, rollback and release trust.
- Performance instrumentation and candidate SLOs.

No numeric performance target should be invented from the proposal. Capture the target-machine baseline first, then set budgets and compare the same workload. The old baseline explicitly distinguished a static inventory from executed tests and had no valid target-machine performance numbers.

## 6. Known historical themes

The records repeatedly identified the following classes of work:
- Host/bootstrap responsibilities that needed extraction into owning modules.
- Typed contracts and parity between Rust schema and generated UI clients.
- Bounded cancellation/deadline handling and deterministic terminal request states.
- Event overflow/resynchronization and worker shutdown behavior.
- Character/session isolation and single-writer state ownership.
- Safe filesystem/process/network access and credential redaction.
- Transactional settings/database migration, bounded backups and rollback.
- Owner-only Windows acceptance and independent final architecture review.

These are historical themes, not a statement that every item remains open. Check the root tracker and current source.

## 7. Optimization baseline and SLO discipline

The 2026-12-13 baseline is a source inventory and test-command plan, not a measured runtime baseline. It records declared toolchains and test file counts but does not prove that those tests ran. The SLO proposal intentionally leaves numeric thresholds unset until measurements exist.

A valid performance record needs the exact commit, Windows build, toolchain, hardware/driver, power profile, workload, warm/cold state, raw measurements and p50/p95/p99. Do not compare fixture timings with hardware benchmarks or different environments.

## 8. Historical blocker reconciliation

The archived blocker reconciliation found that several older blockers had implementation slices and needed reclassification; it also identified superseded work and remaining acceptance gaps. Its table must not be copied as current status. Re-run the checks against current HEAD and update only the active root tracker.

## 9. AIWU and News evidence

The accepted AIWU implementation evidence is summarized in [Completed Implementation Summary](PROJECT_TRACKER_COMPLETED_2026-12-16.md). The archived Windows workflow reports 101 News tests passed and successful Host/UI/installer gates. Owner-machine WebView rendering, Read Aloud, live database migration/restore and representative hardware benchmarking were separate remaining checks at that time.

## 10. Historical verification boundary

This archive combines source audits and executed evidence from different dates and environments. It does not certify the current branch. Before closing a task:
1. Read the current source at the current commit.
2. Execute the focused tests and relevant regression suite.
3. Run platform-specific checks where required.
4. Preserve exact logs and distinguish waived checks from passed checks.
5. Obtain independent review for any gate that requires independence.

## 11. خلاصهٔ فارسی

این سند ممیزی‌های معماری، گراف وابستگی، مالکیت State، مسیرهای اجرای حیاتی، تست‌های Harness و بررسی بهینه‌سازی را یک‌جا نگه می‌دارد. گزارش‌های قدیمی وضعیت زنده نیستند. بررسی سورس، تست نوشته‌شده، تست اجراشده و پذیرش روی ویندوز چهار نوع مدرک متفاوت‌اند و نباید با هم اشتباه شوند. برای وضعیت امروز، ترکر ریشه و شواهد اجرای جدید ملاک است.

## 12. Historical focused audits

### Emotional-engine backward-time correction (2026-12-12)

The recorded KRP-082 correction addressed two restore defects:
- Snapshot capture had clamped expiry fields such as expires_at to capture time, causing valid reflection hints to expire and the restored self-model to reset. Expiry fields were excluded from the future-timestamp clamp.
- Aggregate restore decoded against the raw caller clock and could move learning timestamps backward. Restore now decodes against max(now, progression_reference).

The archived record reports 10 stale test functions updated to the repaired contract; invalid, non-finite and negative timestamps still return InvalidTimestamp. Recorded test results: kse-supervisor 66 passed; emotional-engine integration tests changed from 11 failures to all passing. These are historical results from the recorded toolchain/commit, not a fresh run on current HEAD.

### UI/Core contract audit (2026-12-13)

The dated audit recorded fixes for provider route response shape, keyboard shortcut input guards, attachment size parity, credential retirement on provider removal and fail-closed corrupt registry handling. It also recorded then-open mismatches in Chat edit/regenerate metadata, attachment response shape, route timeout/cooldown wiring, history-read fallback, pagination and JSX type coverage.

The audit ran cargo check -p kira-host --tests for the provider response change, but its integration suite was not fully green at that historical HEAD because chat.cancel_request was registered twice. The listed gaps and failure must be rechecked against current source; do not treat them as current defects or current passes.

### OPT-060 — Speculative ASR cross-platform CI (2026-12-20)

- **Implementation commit:** `ebd3fee1813288e5248a0c7997d0e99c230985d5` (`test(voice): pin long-utterance endpoint latency baseline`).
- **Workflow:** [Voice Runtime Speculative ASR #6](https://github.com/alizesta/Kira/actions/runs/50581008345), triggered by push on `new-main`; conclusion: **success**.
- **Linux job:** `Voice runtime tests (ubuntu-latest)` — **83 passed, 0 failed**.
- **Windows job:** `Voice runtime tests (windows-latest)` — **82 passed, 0 failed**.
- Both jobs completed successfully. The executed suite covers deterministic VAD/ASR lifecycle behavior, including speculative pause/resume cancellation and preservation of the existing endpoint contract.
- **Verification boundary:** this CI is deterministic automated coverage, not recorded-speech acceptance. Persian/English speech on installed Windows Kira, natural pauses, steady background noise, end-of-speech latency p50/p95 and early-cutoff counts remain owner-run acceptance in `LOCAL_TESTER.md`. OPT-060 must not be marked fully complete until that evidence is recorded.

## 13. Emotion persistence boundary verification (2026-12-20)

The Emotion persistence port and Host adapter passed cross-platform verification after correcting the legacy sidecar parity fixture:

- The kira-emotional-engine crate owns the typed EmotionCheckpointStore contract; kira-host owns EmotionSqliteCheckpointStore, SQLite schema/journal/checkpoint transactions, rotating backups and verified recovery. No SQLite dependency is reintroduced into the domain crate.
- The legacy sidecar migration fixture now uses kira_emotional_engine::learning::DEFAULT_BASELINE, matching the canonical trait set required by the Emotion domain. This is a fixture correction; production validation remains strict.
- GitHub Actions run [50583914833](https://github.com/alizesta/Kira/actions/runs/50583914833), source revision b92e8c8099d2, passed every step on both ubuntu-latest and windows-latest, including domain/App persistence-port consumers, Host SQLite adapter, durable recovery across Runtime restart, legacy sidecar migration/restart, and Chat Emotion persistence. Follow-up [50584060631](https://github.com/alizesta/Kira/actions/runs/50584060631), after the recovery-diagnostic logging change, also passed all 15 steps on both operating systems.
- This closes OPT-082's cross-platform CI criteria. It does not assert installed-user Windows acceptance beyond the tests executed in that workflow.

## 14. Self-Observation overhead benchmark (2026-12-20)

Windows Installer run [50584779301](https://github.com/alizesta/Kira/actions/runs/50584779301), revision fcb43cbb, executed all four required tests exactly once (the workflow now rejects zero-test filters). The observed values are nanoseconds:

| Path | p50 | p95 | p99 |
| --- | ---: | ---: | ---: |
| Ordinary system guidance | 7,400 | 7,400 | 8,100 |
| Diagnostic system guidance | 318,700 | 343,800 | 376,300 |
| Ordinary observation intent | 7,200 | 7,300 | 12,100 |
| Diagnostic observation intent | 317,600 | 342,400 | 369,800 |

Scope: this is a microbenchmark of ObservationPlan classification and RuntimeDiagnosticsTools::system_guidance, not end-to-end Chat latency. Chat calls system_guidance in the live turn path; preflight_observation remains a compatibility adapter and is not run as a separate preflight pass. Do not present these numbers as first-token latency or a complete request-time delta.

The same run still reproduced 0xc0000005 in turn_attachments_survive_a_restart. The stage-instrumented test and bounded fake-Gemini socket timeouts are queued in Windows Installer run [50585417904](https://github.com/alizesta/Kira/actions/runs/50585417904); BUG-044 remains open until the crash is localized and the restart suite passes.

## 15. Windows Bootstrap restart isolation (2026-12-20)

Windows Desktop Installer run [50586145885](https://github.com/alizesta/Kira/actions/runs/50586145885), revision `9d7e81eb`, passed architecture dependency checks, Rust formatting, desktop-control build/tests, focused AIWU/Host IPC tests, and all four guarded Self-Observation tests. The Bootstrap isolation step then ran all 19 integration tests in separate processes: 18 passed and only `turn_attachments_survive_a_restart` failed with `0xc0000005`.

The full Bootstrap test process also crashed after its first test completed successfully, before the next test body could run. The isolated restart test's stage markers show that Host1 closed, Runtime1 shut down, Host1 dropped, and Runtime1 dropped; the access violation then occurred inside the second `Host::start()` before its completion marker. Thus dropping Runtime1 before restart is necessary test hygiene but is not a sufficient fix.

Focused crash artifact [17350125601](https://github.com/alizesta/Kira/actions/runs/50586145838) contains an 84 MB ProcDump and matching Bootstrap PDB. A follow-up focused workflow is configured to run CDB/WinDbg analysis with bounded installation time and upload the native dump, symbols and analysis log; run [50586953887](https://github.com/alizesta/Kira/actions/runs/50586953887) is pending/in progress. No root cause is claimed until the native stack identifies the faulting module/function.
