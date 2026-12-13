# Kira Optimization — Architecture, Threat Model and SLO Review

**Task:** OPT-005 — Ratify target architecture, threat model and SLOs  
**Status:** Review draft prepared; owner sign-off and Windows evidence pending  
**Branch:** `new-main`  
**Inspected source HEAD:** `8afd506478f08cb4bab023b5e30124c6e09fe920`  
**Risk register:** [OPTIMIZATION_ARCHITECTURE_RISK_REGISTER_2026-12-13.json](OPTIMIZATION_ARCHITECTURE_RISK_REGISTER_2026-12-13.json)  
**SLO proposal:** [OPTIMIZATION_SLO_PROPOSAL_2026-12-13.md](OPTIMIZATION_SLO_PROPOSAL_2026-12-13.md)

## Executive finding

The accepted 2026-12-08 platform decision remains the correct target and is substantially reflected in the current source: one modular Rust Runtime, a single Rust Host/Dispatcher, one React Web Shell, a thin Tauri 2/Windows WebView2 adapter, explicit IPC contracts and domain-owned stores. The standard launcher now starts the Rust/Tauri desktop executable; the product does not require Python merely to launch.

However, source inspection does **not** justify a 10/10 architecture or Windows security acceptance. There are material integration gaps between the KSE recovery design and the actual install/start/update scripts, a lack of per-window command separation at the Host dispatch boundary, Chat attachment/response contract mismatches, worker finalization gaps, incomplete MCP execution, and no owner-approved quantitative SLOs.

The existing architecture ADR is not being reversed. This review adds an implementation-state and threat-model reconciliation to it. New policy choices and numeric budgets remain owner decisions.

## 1. Ratification of the existing target

The following target decisions are reaffirmed:

- **One application authority:** one Rust Runtime constructed by the Host composition root; no second scheduler, tool dispatcher, RunStore or application runtime.
- **One desktop boundary:** Tauri 2 is the thin native host and Windows WebView2 is the desktop rendering surface. Native commands transport user intent; they do not own domain policy.
- **One Web Shell:** React owns presentation, interaction, navigation and disposable view state. It must not become a second writer for character identity, conversations, provider configuration, Memory, Emotion or device ownership.
- **Modular monolith:** retain bounded Rust contexts and explicit ports/adapters. Do not introduce microservices or split crates merely to increase the layer count.
- **Typed, scoped IPC:** one canonical schema, strict v1 envelope validation, explicit character/session/conversation/request scope, bounded payloads, and stable error semantics.
- **Least privilege:** tool/process operations pass through typed authorization and execution boundaries; untrusted content, external tools and child processes remain separate trust domains.
- **Legacy retirement:** Qt/PySide6 is not a fallback product host. Python is not a required application backend. Optional Python Piper voice remains an explicit migration exception, not a second Core.

### Evidence that aligns with the target

The standard `start_kira.bat` launches `rust/target/release/kira-desktop.exe`; `install.bat` builds the Rust/Tauri app and describes Python as optional for the Piper host. `ui/src-tauri/src/main.rs` creates one `kira_host::Host`, while `Host::start_with_file_sinks` builds one `RuntimeBuilder` and one `Dispatcher`. The headless `kira-hostd` entrypoint shares the same Host implementation rather than duplicating domain policy.

The Tauri invoke surface contains four native commands. Product commands pass through `kira_host_dispatch` into `rust/kira_ipc`. The current schema contains 103 domain commands and 34 event definitions, and the static local Cargo path-dependency graph has no detected cycle. These are source-level facts; no compiler-generated dependency graph or current runtime test was run.

## 2. Critical architecture and security reconciliation

### A. KSE recovery design is not integrated with the everyday launcher

This is the highest-priority architecture mismatch in this review.

The current `start_kira.bat` starts the Tauri executable directly. `install.bat` runs `build_kira.bat` and optional Piper setup; it does not invoke `scripts/install_kse_supervisor.ps1`. `update_kira.bat` performs a Git fetch, fast-forward merge and rebuild. The current recursive source tree does not contain `scripts/startup_guard.ps1`.

By contrast, `docs/KSE_STARTUP_GUARD.md` still specifies `start_kira.bat → scripts/startup_guard.ps1 → .venv/Scripts/pythonw.exe -m kira.main`, a Python/Qt launch contract. `docs/KSE_RECOVERY_SECURITY.md` describes a more advanced protected service, but the normal install/start/update path does not establish that the installed user actually uses it.

Therefore the protected KSE service should be described as a separately implemented security/recovery component, **not as an active guarantee for every normal Kira launch or update**. The launcher, update path and service protocol must be reconciled before the deployment architecture can be certified.

### B. Per-window native authorization is incomplete

Both `main-window.json` and `companion-window.json` grant `allow-kira-host-dispatch`. The native `kira_host_dispatch` function receives the Host and raw JSON but no `WebviewWindow` or window label. The Tauri edge therefore cannot currently distinguish a main-window command from a companion-window command.

The Rust Dispatcher validates command names and payload shapes, and use cases still perform scope checks. This is not evidence that a permission bypass has occurred. It is an architectural gap relative to the target's per-window least-privilege rule: the companion and main window share the same product-command transport permission.

**Required direction:** pass a host-verified window identity into dispatch or expose separate narrowly scoped command surfaces. Keep domain authorization inside Rust; a UI-supplied window name is not proof of caller identity.

### C. Existing domain contract findings remain open

OPT-004 found:
- ordinary UI attachment limits exceed the standard IPC envelope cap;
- non-image Base64 content is not shown to reach the Chat context extractor;
- attachment retrieval and deletion response envelopes differ from UI expectations;
- Regenerate metadata differs from the Core contract;
- detached Chat and Kode worker failures may leave a request/control without a terminal outcome;
- MCP discovery works, but `tools/call` and owner approval are not connected.

These are implementation blockers, not architecture alternatives. Resolve them under OPT-012, OPT-016–018, OPT-021, OPT-025 and OPT-029 rather than adding compatibility transports.

### D. Python remains in one optional product feature

The current desktop app starts without Python. The Rust Piper backend still launches `python -m kira.piper_tts_host`. The installer labels that dependency optional, so it is not a second application Core; nevertheless, full local Piper Voice remains dependent on Python. The architecture decision requires the final installed product to have no required Python runtime. Keep this as a documented feature exception until the owner confirms the migration/removal decision.

### E. Current IPC documentation needs synchronization

The existing `docs/PLATFORM_IPC_CONTRACT_V1.md` still says the production transport is Qt WebChannel, points to generated TypeScript under `ui-spike`, and reports an 85-command snapshot. The current product path is Tauri → Rust Dispatcher, generated TypeScript is under `ui/src/bridge/contracts.ts`, and the live schema has 103 commands / 34 events. The schema remains the canonical v1 source; the transport/path descriptions and old count are stale.

### F. KSE threat model and executable assurance are incomplete

`docs/KSE_THREAT_MODEL.md` is a short legacy threat list centred on older sysaccess/GitHub/self-commit workflows. It does not consolidate the current Tauri window capabilities, Rust CapabilityBroker, MCP subprocess discovery, Python Piper child, per-character data, desktop capture and KSE service boundaries.

`docs/KSE_RECOVERY_SECURITY.md` is substantially more mature and explicitly keeps arbitrary process execution, direct restore, network egress and secret leasing denied. Its AppContainer worker is not connected to `process.execute`. That is the correct fail-closed stance while Windows acceptance is pending. The KSE document reports 67 Rust tests authored but not executed; the Windows acceptance matrix remains NOT_RUN throughout.

The capability code also needs deadline validation: `ExecutionBroker` calls an adapter synchronously and compares elapsed time after the adapter returns. Hard timeout enforcement therefore relies on the adapter honoring cancellation or another supervising layer; the broker's post-return comparison alone cannot interrupt a stuck adapter.

## 3. Provisional severity definitions

These definitions are proposed for the Optimization defect register and require owner confirmation:

| Severity | Definition |
|---|---|
| Critical | Credible unauthorized privileged side effect, cross-character exposure, secret compromise or unrecoverable user-data corruption. Release blocker. |
| High | Core workflow loss, approval bypass, worker/resource leak that strands work, or unsafe update/recovery path without reliable containment. Must be fixed before release. |
| Medium | Major contract mismatch, recoverable isolation/security gap, incomplete fail-closed capability or missing current verification evidence. |
| Low | Localized UI/documentation issue with a safe workaround. |
| Informational | No immediate functional/security impact; context or traceability item. |

Severity labels in the JSON register are provisional until owner review. A finding marked Medium is not evidence that its impact has been runtime reproduced.

## 4. Threat model baseline

### Assets

Provider credentials and tokens; conversations and attachments; per-character Memory/Emotion/Brain state; voice audio and selected devices; screen/game captures; registered projects and source trees; Kira binaries and update/recovery state; user profile and Windows account; signed-release trust policy and supervisor audit journal.

### Untrusted inputs

User text and uploaded files; model-generated tool arguments; provider responses; websites, news/RSS and logs; MCP server names, tool descriptions and results; project files and repository content; package metadata/downloads; child-process output; event payloads; local IPC callers; update staging bundles.

### Trust boundaries

1. React Web Shell ↔ Tauri command/event transport.
2. Tauri Host adapter ↔ Rust Dispatcher and domain use cases.
3. Domain authorization ↔ CapabilityBroker/backend adapters.
4. Kira ↔ provider/network endpoints.
5. Kira ↔ MCP, Kode, Piper, ASR and other child processes.
6. Kira ↔ Windows microphone, output, display capture and OS filesystem.
7. Kira user process ↔ separate KSE Windows service and authenticated named pipe.
8. Git working copy/updater ↔ immutable signed-release staging and installed version.
9. Per-character state ↔ UI read models/caches and asynchronous Memory projections.

### Current controls evidenced in source

- Strict v1 envelope and payload allowlist; 8 MiB standard request cap and 16 MiB absolute cap.
- Dispatcher command registration is checked against the canonical schema; handler panic is caught at the dispatch boundary.
- Use-case identity and session checks; typed Capability Authorizer, one-shot digest-bound grants and taint tracking for external content.
- One ExecutionBroker with bounded output, redaction, repeat protection and per-capability backend lists.
- Kode process execution uses a scoped workspace/approved capability boundary; MCP stdio clients use a separate process transport and currently do not execute discovered tools.
- KSE recovery service has protected trust-policy, service SID, authenticated named-pipe, immutable version and journal designs; privileged process execution and direct restore remain denied.
- Main and companion Tauri permissions are separated for native APIs, but both currently share the broad Host dispatcher permission (ARCH-002).

### Required adversarial validation

Add/retain fixtures for forged or mismatched character/session/conversation/run IDs; cross-character reads/writes; companion-window invocation of main-only commands; malformed/oversized JSON and Base64 attachments; attachment traversal/MIME mismatch; prompt injection from files/web/MCP; one-shot grant replay; tainted-session approval; symlink/reparse-point traversal; secret canaries in logs and child environments; MCP server protocol abuse; worker panic/spawn failure; deadline non-cooperation; interrupted database migration; crash during update; invalid signature/sequence rollback; and unauthorized named-pipe callers.

## 5. SLO proposal

The attached SLO document defines measurable service-level indicators and capture workloads. It deliberately does **not** invent performance thresholds. Numerical budgets must be set after the current target-Windows baseline is captured and approved by the owner. The nominal 16.7 ms / 33.3 ms frame markers in PerformanceProbe are diagnostics, not approved acceptance SLOs.

## 6. Traceability

The JSON register links each risk to the future tasks that own its remediation. Key assignments:

- KSE startup/update integration: OPT-020, OPT-028, OPT-039.
- Tauri per-window permissions and authorization: OPT-013, OPT-031.
- IPC/attachments/edit/regenerate: OPT-012, OPT-021, OPT-029.
- worker finalization/deadlines: OPT-016–018, OPT-020, OPT-034.
- MCP execution/approval: OPT-025, OPT-031.
- Core layering and optional Python voice: OPT-006, OPT-007, OPT-009, OPT-023.
- State and Voice schema consistency: OPT-003, OPT-021, OPT-023, OPT-026, OPT-027.
- security/privacy/recovery: OPT-028, OPT-031–035.
- current Windows/runtime and measurable performance: OPT-001, OPT-036–039.

## 7. Decisions still requiring owner approval

1. Approve the proposed severity definitions.
2. Approve profile registry as the single durable active-character owner and Settings as the durable font-scale owner.
3. Decide the final disposition of Python-backed Piper and the canonical per-character Voice settings key.
4. Approve the per-window Host dispatch authorization model.
5. Confirm whether the KSE Supervisor is mandatory for standard install/start/update and authorize the corresponding migration plan.
6. Approve numeric startup, UI, Chat, Voice, resource and reliability budgets after the first current Windows measurements.
7. Confirm the supported Windows editions and the owner-run KSE installation/activation test environment.

**Disposition:** OPT-005 remains `[~]`. The architecture is reconciled and the threat/risk/SLO proposals are recorded. Owner decisions and real Windows evidence are required before this task can be marked complete; the current source review is not a certification.
