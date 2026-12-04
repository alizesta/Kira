# KSE-11.1 — Windows Acceptance Matrix & Runtime Security

**Purpose:** Record acceptance evidence from the actual supported Windows target. Results must never be inferred from Linux/macOS runs or from source inspection.

## Execution rules

- Run only on a disposable Windows test machine or VM with a recoverable snapshot.
- Record the exact Kira commit and build artifacts under test before each case.
- Capture command, start/end time, exit code, expected result, observed result and evidence references.
- Redact credentials, tokens, user data, private paths and IPC payloads before attaching logs.
- A case remains NOT_RUN until executed on the target Windows environment. BLOCKED requires a reason and owner.
- Do not test rollback, interrupted activation, corrupted files or permission denial against a production installation.
- A passing case requires reproducible evidence; a checkbox or source-code review is not runtime evidence.

## Environment record

| Field | Value |
|---|---|
| Test run ID | NOT RECORDED |
| Date/time and timezone | NOT RECORDED |
| Kira branch / commit SHA | NOT RECORDED |
| Installer / package SHA-256 | NOT RECORDED |
| Windows edition | NOT RECORDED |
| Windows version / build | NOT RECORDED |
| Architecture | NOT RECORDED |
| Device / VM identifier | NOT RECORDED |
| CPU / RAM / GPU | NOT RECORDED |
| Python version / architecture | NOT RECORDED |
| Rust toolchain (rustc -Vv) | NOT RECORDED |
| Filesystem and volume | NOT RECORDED |
| Install root and data root | NOT RECORDED |
| Installer account / runtime account | NOT RECORDED |
| Antivirus / EDR product and version | NOT RECORDED |
| Network mode / proxy | NOT RECORDED |
| Supervisor version / configuration digest | NOT RECORDED |
| Snapshot / recovery point | NOT RECORDED |
| Operator / reviewer | NOT RECORDED |

## Acceptance matrix

All rows start as NOT_RUN. Replace the evidence and outcome fields only after executing on Windows.

| ID | Scenario | Procedure outline | Expected result | Status | Evidence / observed result |
|---|---|---|---|---|---|
| WIN-001 | Fresh install | Install from the release artifact on a clean supported Windows image; launch and close Kira | Install completes; startup guard accepts only the expected committed build; no unverified update is applied | NOT_RUN | — |
| WIN-002 | Normal update | Apply a valid, signed/verified update through the supported activation path | Artifact provenance and approval gates pass; activation completes; resulting version and hashes match the release manifest | NOT_RUN | — |
| WIN-003 | Failed update | Use a disposable test release that fails a pre-activation validation gate | Update is rejected before activation; current installation remains usable; failure is auditable | NOT_RUN | — |
| WIN-004 | Corrupted application file | Corrupt a disposable installed file after recording its original hash; launch Kira | Integrity/startup guard detects the mismatch and fails closed; no silent repair or unverified launch | NOT_RUN | — |
| WIN-005 | Interrupted activation | Terminate the disposable test process at controlled activation checkpoints | Restart identifies uncertain activation; no blind retry or duplicate side effect; owner reconciliation is required | NOT_RUN | — |
| WIN-006 | Rollback | Activate a known-good test release, then exercise the approved rollback procedure | Previous verified release is restored; hashes and runtime health are checked; rollback evidence is retained | NOT_RUN | — |
| WIN-007 | Offline mode | Disable network access before launch and during a non-destructive workflow | Local mode behaves according to policy; no hidden network dependency or unsafe update attempt | NOT_RUN | — |
| WIN-008 | Permission denial | Run with a restricted account and deny writes to protected install locations | Unauthorized writes fail; no privilege escalation; permitted user-data paths continue to follow policy | NOT_RUN | — |
| WIN-009 | Supervisor restart | Stop/restart the supervisor during idle and recoverable workflow states | Child processes are handled according to policy; leases/checkpoints recover safely; no duplicate deployment or tool execution | NOT_RUN | — |
| WIN-010 | Process permissions | Inspect effective tokens, integrity level, privileges and child-process inheritance | Runtime uses least privilege; no unnecessary administrative rights or inherited sensitive handles | NOT_RUN | — |
| WIN-011 | Filesystem ACLs | Inspect install, update staging, state, logs, secrets and user-data ACLs | Writable locations are narrowly scoped; untrusted users cannot replace executable or policy files | NOT_RUN | — |
| WIN-012 | Startup guard | Test valid HEAD, missing commit, dirty/unverified update state and mismatched artifact provenance | Only a verified committed build starts; unsafe states fail closed with actionable diagnostics | NOT_RUN | — |
| WIN-013 | Local IPC security | Attempt unauthorized local IPC access from another user/process; verify authentication and message bounds | IPC rejects unauthorized peers, malformed/oversized messages and replayed requests | NOT_RUN | — |
| WIN-014 | Antivirus / EDR interaction | Install, launch, update and shut down with the supported endpoint protection enabled | No required protection is disabled; quarantine/block events are diagnosable; no unsafe exclusion is required | NOT_RUN | — |
| WIN-015 | Shutdown / restart | Close normally, terminate a disposable test process, then reboot and relaunch | Handles, child processes, locks and temporary state are cleaned or recovered; no corrupt state or duplicate side effect | NOT_RUN | — |

## Per-case evidence record

Copy this block for each executed case:

- **Case ID:**
- **Run ID:**
- **Kira commit / artifact SHA-256:**
- **Preconditions and snapshot:**
- **Exact command or UI procedure:**
- **Start / end timestamp (timezone):**
- **Exit code:**
- **Expected result:**
- **Observed result:**
- **Evidence references (sanitized log, screenshot, event, hash):**
- **Status:** PASS / FAIL / BLOCKED / NOT_RUN
- **Deviation / defect ID:**
- **Operator / reviewer:**

## Sign-off

| Role | Name / identifier | Decision | Date |
|---|---|---|---|
| Test operator | NOT RECORDED | PENDING | — |
| Runtime/security reviewer | NOT RECORDED | PENDING | — |
| Release captain | NOT RECORDED | PENDING | — |
| Owner | NOT RECORDED | PENDING | — |

**Release gate:** No Windows acceptance claim is valid while any required case is NOT_RUN, BLOCKED or lacks reproducible evidence. This document is a template, not evidence that Windows validation has passed.
