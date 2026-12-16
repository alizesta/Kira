# Optimization and Integrity Evidence Archive

> Consolidated optimization review, baselines, blockers, execution traces, SLO proposal, status and ownership/integrity evidence. Dated measurements remain historical snapshots, not current performance claims.


---

# Source: `docs/OPTIMIZATION_ARCHITECTURE_REVIEW_2026-12-13.md`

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


---

# Source: `docs/OPTIMIZATION_BASELINE_2026-12-13.md`

# Kira Optimization Baseline — 2026-12-13

**Task:** OPT-001 — Freeze the optimization baseline and acceptance environment  
**Status:** INITIAL STATIC BASELINE; target-machine/runtime measurements pending  
**Branch:** `new-main`  
**Source commit:** `0e929c529d368738cd5741b14cc03f627f3b3aa8`  
**Commit subject:** `fix(core): compact finished request records (audit #9)`  
**Source tree:** `cc09eddc2f3d35471873a3672e1d637eaedb722c`  
**Captured:** 2026-12-13  
**Method:** GitHub source inspection only. No local checkout, Windows process, device, or WebView2 runtime was available to this session. No tests or benchmarks are represented as executed.

## 1. Source and repository baseline

- Repository: `alizesta/Kira`
- Active branch: `new-main`; branch HEAD was read directly from the remote branch ref immediately before this baseline.
- HEAD: `0e929c529d368738cd5741b14cc03f627f3b3aa8`.
- Latest commit at capture: `fix(core): compact finished request records (audit #9)`.
- Recursive source tree: 1,026 entries; GitHub reported the tree as not truncated.
- Main implementation roots: `rust/` (Rust workspace), `ui/` (React/Vite Web Shell and Tauri host), `kira/` (remaining Python adapter/optional components), `docs/`, `assets/`, and `scripts/`.
- The Rust workspace manifest is `rust/Cargo.toml`; it declares 21 workspace members.
- The desktop Tauri project is `ui/src-tauri/`; the Tauri configuration and frontend package are under `ui/`.
- `build_kira.bat` sets `CARGO_TARGET_DIR=rust/target`, runs `npm ci`, invokes `npm run tauri:build -- --no-bundle`, then builds `kira-voice-asr-host` in release mode.
- The repository root has no `Cargo.toml`; Rust commands must run from `rust/`.
- The current recursive tree has no root `tests/` directory. The root README's Python unittest command therefore needs reconciliation with the current source tree before it is treated as a valid gate.

## 2. Declared toolchain and package versions

| Component | Repository declaration | Runtime observation |
|---|---|---|
| Rust | Workspace crates declare MSRV 1.85; no repository rust-toolchain pin found | Actual `rustc` / `cargo` versions not queried |
| Cargo workspace | Rust 2021; 21 members; lockfile format v4 | `cargo metadata` not executed |
| Node.js | `ui/.nvmrc`: 22.15.0; package engine `>=22.12.0 <23` | Actual `node --version` not queried |
| npm | `packageManager: npm@10.9.2`; engine `>=10.9.0 <11` | Actual `npm --version` not queried |
| Tauri CLI | `@tauri-apps/cli 2.13.0` | Not executed |
| Tauri Rust | `tauri = 2.8.0`; `tauri-build = 2.4.0` | Not built |
| React / React DOM | 19.3.0 | Not executed |
| TypeScript | 5.9.3 | Not executed |
| Vite | 8.4.1 | Not executed |
| WebView2 | Required by the Windows desktop host | Installed runtime version not available |
| Python | README describes Python as optional local-voice support, not the main app runtime | Actual Python version/environment not queried |

The versions above are declarations from tracked manifests and lockfiles, not proof that these versions are installed on the target machine.

## 3. Supported target and hardware profile

- Product documentation identifies Windows 11 as the supported desktop target.
- Last user-reported target machine profile (not re-queried during this capture): Windows 11 Pro build 26300.9974; Intel Core i3-12100F; AMD Radeon RX 6600 XT; 32 GB DDR5.
- Exact Windows revision, GPU driver, display resolution/refresh rate, power plan, storage model/free space, audio devices, WebView2 runtime version and background-process load must be captured again on the actual acceptance machine.
- Linux/macOS behavior is not considered Windows acceptance evidence.

## 4. Test inventory (static file inventory, not test results)

The recursive source tree contains:
- 50 Rust integration-test source files (`.rs`) under workspace crate `tests/` directories.
- 6 JavaScript UI test files (`.test.js`).
- 0 Python test files matching `test_*.py` / `*_test.py` in the current tree.
- Inline Rust unit tests and other test-like fixtures are not included in these file counts.
- One JSON fixture exists under Rust integration-test directories; it is not counted as an executable test source.

No test suite was run during this capture. Pass/fail counts are therefore **not measured**.

## 5. Reproducible local verification commands

Run from the repository root on the target Windows machine. Record shell, exact tool versions, exit code, duration and full log for every command.

### Rust workspace

```powershell
cd rust
rustc --version
cargo --version
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

### Web Shell

```powershell
cd ui
node --version
npm --version
npm ci --no-audit --no-fund
npm run contracts:check
npm run typecheck
npm test
npm run build
```

### Windows desktop build

```powershell
cd ui
npm run tauri:build -- --no-bundle
```

The repository's `build_kira.bat` is the higher-level Windows build path and additionally builds the local ASR host. Its warning/exit behavior for the optional ASR stage must be recorded separately from the desktop build result.

### Python compatibility / optional components

Do not treat the root README's `python -m unittest discover -s tests -t .` as a current passing gate until the missing root `tests/` directory discrepancy is resolved. Python-only optional voice checks must be identified from the actual adapter/test ownership and run separately.

## 6. Known risks carried into this baseline

The new tracker explicitly carries forward findings from the previous source audit. These are **revalidation targets**, not claims that every issue still reproduces at this HEAD:

- Provider identity/routing and route-configuration propagation.
- Attachment envelope, content visibility, payload limits and edit/regenerate attachment continuity.
- IPC response-shape mismatches, including delete-result handling.
- Request cleanup/finalization and worker-panic paths.
- SQLite error propagation and recovery behavior.
- History pagination and Voice event polling.
- Keyboard shortcuts while editing.
- JS/JSX static checking coverage.
- MCP/tool approval and remaining real-handler/placeholder behavior.

The most recent HEAD commit adds bounded reaping for finished request records in `rust/kira_app/src/cancel.rs`; its runtime effect and regression suite still require local execution.

The current task handoff history repeatedly records that local repository tests could not be run in prior remote sessions because a checkout was unavailable. This is a known verification gap, not a failing test result.

## 7. Performance baseline — pending target-machine capture

No valid startup, CPU, memory, UI, Chat, Voice or long-session measurements were available to this remote source-inspection session. Do not substitute estimates or values from a different machine.

Capture the following on the same target machine, power profile and build. Preserve raw CSV/JSON/ETW logs and the exact commit hash.

| Metric | Measurement protocol | Result |
|---|---|---|
| Cold startup | 10 launches after reboot/controlled cold state; process start to Core-ready and first interactive frame, record each sample | NOT MEASURED |
| Warm startup | 10 launches after one successful start; same endpoints | NOT MEASURED |
| Idle CPU/RAM | Wait 2 minutes after readiness, sample process + child processes for 5 minutes at 1-second intervals | NOT MEASURED |
| Peak CPU/RAM | Capture during a fixed Chat + UI + Voice workload; record process tree and system-wide load | NOT MEASURED |
| UI responsiveness | 30 repeatable interactions; record input-to-visible-response latency and dropped/stalled interactions | NOT MEASURED |
| Chat TTFT / stream | At least 20 requests per configured route using fixed prompts; record request-to-first-token and completion latency, provider/model and failures | NOT MEASURED |
| Voice end-to-end | At least 10 fixed utterances; record capture start, ASR result, TTS start and first audible output; separate local/cloud route | NOT MEASURED |
| Memory growth | 30-minute idle and 30-minute mixed workload; record working set/private bytes and handle/thread counts at 1-second intervals | NOT MEASURED |
| Long session | 60-minute scripted multi-character chat/stream workload; record memory slope, failures, latency and resource counts | NOT MEASURED |

No provisional numeric budgets are set here. OPT-001 requires owner agreement on workload, measurement endpoints and budgets before these become pass/fail thresholds; targets must not be retrofitted after observing results.

## 8. Environment and verification limitations

- This capture used remote GitHub source APIs; it did not have a mounted working tree or access to the user's Windows desktop.
- Actual Rust, Node, npm, WebView2 and GPU-driver versions remain unverified.
- Cargo metadata, Rust format/test/clippy, npm install/test/typecheck/build and Tauri packaging were not executed.
- No GitHub Actions workflow was started.
- No startup/idle/peak/latency/long-session benchmark was run.
- Windows audio, capture, GPU, DPI, tray/companion, updater and shutdown behavior remain unverified by this capture.

## 9. OPT-001 exit checklist

- [x] Exact remote branch and source commit recorded.
- [x] Workspace/package layout and declared toolchain constraints inventoried.
- [x] Static test-file inventory recorded.
- [x] Reproducible local verification/build commands documented.
- [x] Known inherited audit risks and verification limitations documented.
- [ ] Actual target-machine tool versions and WebView2 version captured.
- [ ] Rust/UI tests and Windows desktop build executed with exact results.
- [ ] Startup, idle/peak resource, UI, Chat, Voice and long-session raw measurements captured.
- [ ] Owner-approved provisional budgets and measurement workload recorded.

**Disposition:** OPT-001 remains **IN PROGRESS**. The static baseline is recorded, but acceptance is not met until the target-Windows measurements and execution evidence above are attached. No 10/10 or test-pass claim is made.


---

# Source: `docs/OPTIMIZATION_BLOCKER_RECONCILIATION_2026-12-13.md`

# Optimization — Archived Blocker Reconciliation

**Date:** 2026-12-13  
**Repository:** `alizesta/Kira`  
**Branch:** `new-main`  
**Scope:** Current-source re-audit of the nine legacy `[!]` tasks and their mapping into OPT-001–OPT-040.

## Executive outcome

The nine old `[!]` markers were a historical tracker status, not proof that the implementation was absent. Source inspection found real implementation slices in eight of the nine items. **KRP-061 is superseded** by the later KRP-066–069 production cutover and should not remain active migration work. None of the other eight should be treated as wholly empty; each has specific integration, parity, release or verification gaps.

The source branch was changing during this review. Concurrent changes were preserved and reviewed, including extraction of profile bootstrap, transcript path selection, Chat prompt, Settings events, Identity/Session, Provider registry/switch and Host composition wiring. The new dependency-direction checker was also inspected. The archive was not modified.

**This is a source-level audit.** No local Cargo/npm/Tauri/Windows/build/benchmark/recovery/security tests were executed in this review, and GitHub Actions were not run. Authored tests and test results recorded in existing commits/docs are distinguished from tests freshly executed here.

## Status classification

- **Implemented slice; acceptance open:** real code exists, but end-to-end or target-platform verification is missing.
- **Partial:** some named capabilities work, other required capabilities or contracts remain incomplete.
- **Release/infrastructure blocked:** implementation hardening exists but packaging, signing, endpoint or deployment infrastructure is missing.
- **Superseded:** later implementation/cutover removed the original blocker from active scope.
- None of these classifications automatically means the corresponding active OPT task is complete.

## Reconciliation of all nine historical blockers

| Archived task | Current classification | What code exists | What remains open | Active OPT mapping |
|---|---|---|---|---|
| **KRP-032 — Qt window and OS services** | Implemented slices; Windows acceptance open | Tauri 2 native host, window/tray controls, clipboard, dialogs/filesystem, notifications, shortcuts and per-window capability manifests. | Full Tauri/UI build and real Windows validation of tray, DPI, drag/drop, clipboard, notifications and window lifecycle. | OPT-012–015, OPT-039 |
| **KRP-035 — Tauri capabilities and release plumbing** | Partial; release infrastructure blocked | Capability hardening and restricted native surfaces exist. | `bundle.active` remains false; no verified signed updater endpoint/key/rollback flow. Normal install/start/update does not activate the documented KSE Supervisor path; documented startup guard script is absent. | OPT-013, OPT-020, OPT-031–035, OPT-039 |
| **KRP-047 — Eye Vision, Perception and Game Mode** | Partial; active capture path bounded | One-shot capture is the only Vision input and is delivered as an explicit Chat attachment; Host enforces Eye Mode and privacy rules. The unconsumed EyeStream worker/IPC/UI was removed. Game Mode is status-only/default-deny and Game Audio cannot start without an owner. | Full model/Brain vision semantics and Windows capture acceptance remain open; Game Mode needs a reviewed owner/policy before any capability is enabled. | OPT-012, OPT-014–015, OPT-023–024, OPT-033, OPT-039 |
| **KRP-048 — AIWU, News and Journal** | Backend implemented; AIWU UI parity incomplete | Guarded News collection, model-authored posts, scheduled refresh, `news.list` and `news.refresh`; refresh controls in Settings and Chat. | AIWU page only reloads stored items and still says live refresh is unavailable; Host list uses limit rather than cursor; article detail/body and full paging flow are not evidenced. | OPT-012, OPT-014–015, OPT-025, OPT-030, OPT-039 |
| **KRP-049 — Kode, tools, projects and diagnostics** | Project/Kode/Provider slices implemented; MCP execution integrated for stdio | Project CRUD/selection, Kode scoped execution and approval, diagnostics; Provider/route registry CRUD and switching for Ollama/Gemini plus custom OpenAI-compatible/Anthropic drivers. MCP stdio launch/handshake/tool discovery and allow/deny filtering; Chat ToolFactory tools/call now uses Capability Broker and shared owner approval. | HTTP MCP unsupported; full Rust/UI/Windows verification and malicious-server/replay/stale-grant tests remain open. Provider secret lifecycle and ID contract tests remain part of OPT-025/031–033. | OPT-012–013, OPT-015, OPT-025, OPT-031–033, OPT-039 |
| **KRP-050 — Memory, Gallery and routes** | Memory slice implemented; Gallery partial | Core-backed Memory list/add/update/delete/forget; static portrait lightbox. | Gallery is a fixed list of three bundled portraits, not a dynamic user-media Gallery/API. Memory “load more” is client-side slicing, not server pagination. | OPT-011–012, OPT-021–022, OPT-026, OPT-030, OPT-039 |
| **KRP-053 — Deterministic/offline Web UI** | Partial; Tauri reproducibility open | UI lockfile, pinned Node/npm metadata, relative Vite assets, local fonts and restrictive CSP. | Separate `ui/src-tauri/Cargo.lock` is absent; bundle is disabled; clean/offline install/build/launch acceptance not demonstrated. | OPT-001, OPT-009, OPT-013, OPT-027, OPT-039 |
| **KRP-061 — Remaining legacy UI slice** | **Superseded** | Later KRP-066–069 cutover removed the former Qt/PySide application UI/runtime from the current product tree. Remaining Python is the narrow optional Piper adapter/setup and tooling, not a second application Core. | Keep final installed-package proof that Qt/PySide is absent and Python is not a required application Core dependency. | OPT-002, OPT-007, OPT-039–040 |
| **KRP-065 — Startup, settings, installer and update paths** | Partial; data/release acceptance open | Rust/Tauri launcher and data-root resolver; fast-forward update script; SQLite chat DB path selection moved into adapter; legacy profile defaults/import moved into Application domain with a focused test; Host adapters extracted into focused modules. | If both `kira_memory.sqlite3` and `chat.db` exist with unique records, code selects one and does not merge them. Profile parity for avatar/image/gender and remaining resource/initiative metadata is not evidenced. Rollback uses detached HEAD and has not been drilled; signed bundle/update and KSE integration remain open. | OPT-006–007, OPT-020, OPT-027–028, OPT-035, OPT-039 |

## Concrete source findings

### Vision capture and Game Mode — superseding update 2026-12-13

- `rust/kira_host/src/capture.rs` remains the bounded one-shot foreground-window capture adapter.
- The unused `rust/kira_host/src/eye_stream.rs` worker and `eye_stream.*` / `vision.cancel_session` IPC/UI/schema surface were removed because no production consumer drained its latest-frame mailbox.
- `vision.capture_attachment` now requires `desktop_vision_enabled=true`, explicit user confirmation, and existing allow/block/freshness budget checks. ChatWorkspace refreshes Host state before capture and sends the result as a Chat attachment.
- `vision.get_state` now includes `eye_mode_enabled`; Settings derives the Vision capture permission from service availability plus the Eye Mode setting.
- Game Mode remains status-only/default-deny with `reason=no_game_mode_owner`; Host rejects `game_audio.start` and the Settings panel exposes no audio start control while denied.

Remaining gaps are full model/Brain vision semantics, supported-Windows capture validation and a future reviewed Game Mode owner/policy. The old EyeStream mailbox gap is closed by removal, not by introducing a second frame-delivery path.

The commit message for `e03ce913bbf362a74f1ef3e04784d9d61bfb5782` records 38 Host library tests passing, including six new tests. This is historical commit evidence, not a current rerun. No Windows capture/loopback test was executed here.

### News and AIWU

- `rust/kira_news/src/service.rs` contains guarded collection, model-backed post generation, asynchronous refresh and background scheduling.
- Host bootstrap starts the six-hour scheduler when online; `rust/kira_host/src/news.rs` registers `news.list` and `news.refresh`.
- Settings and Chat both expose refresh actions.
- `ui/src/pages/AIWUPage.jsx` still only reloads saved items and contains a stale “live refresh unavailable” message.
- Host list accepts a numeric limit, not a cursor. AIWU does not expose a complete article-detail/body or cursor-based paging flow.

### Providers, Kode and MCP

- 2026-12-13 superseding update: MCP stdio `tools/call` is now exposed through Chat's existing ToolFactory and routed through the Capability Authorizer/ExecutionBroker. Action/sensitive tools require the shared ApprovalBoard/`coding.approve` path; read tools remain read-only. Input schemas/arguments/results are bounded, invalid schemas fail closed, external results are tainted and requests support cancellation. HTTP transport remains unsupported.
- `rust/kira_host/src/providers.rs` now owns a persistent user route registry, Provider/route CRUD, planner routes and runtime switching for built-in Ollama/Gemini and custom OpenAI-compatible/Anthropic drivers.
- `RouteRegistry::open` falls back to an empty registry if JSON is malformed; a later save risks overwriting the old registry. This must become explicit recoverable corruption handling.
- `providers.remove_provider` removes the registry item and routes; deletion/retirement of that Provider's Settings secret must be verified as part of the same lifecycle.
- `rust/kira_host/src/kode.rs` already contains scoped `coding.start`/`coding.approve` and Capability Authorizer/ExecutionBroker integration. Do not duplicate Kode approval.
- `rust/kira_host/src/mcp_runtime.rs` launches stdio processes, handshakes and lists filtered tools; `rust/kira_host/src/mcp.rs` explicitly says Host tool calls and owner approval are unavailable. A call API in a separate Research/App module is not proof of an end-to-end Host capability.

### Gallery and Memory

- `ui/src/pages/MemoriesPage.jsx` calls Core-backed Memory operations.
- Its “load more” slices already-loaded data client-side.
- `ui/src/pages/GalleryPage.jsx` uses exactly three bundled portraits and a lightbox; no dynamic Gallery API/media store/upload contract exists.

### Build, install, migration and rollback

- Canonical UI dependency lock: `ui/package-lock.json`.
- Tauri crate is separate at `ui/src-tauri`; no `ui/src-tauri/Cargo.lock` exists in the inspected tree.
- `ui/src-tauri/tauri.conf.json` has `bundle.active: false`; build script uses `--no-bundle`.
- `start_kira.bat` starts the Rust/Tauri executable directly; `update_kira.bat` fetches and fast-forward merges `new-main`, then rebuilds. The KSE Supervisor/startup guard described by older docs is not in this normal path.
- `rollback.bat` uses `git checkout --detach` and rebuilds; no disposable-copy rollback drill has been recorded.
- `SqliteChatStore::preferred_path` centralizes path selection and has an authored regression test, but it does not merge two databases.
- `kira_app::character_profile_bootstrap` now owns legacy profile import/defaults and has a test using the real Mika default profile plus a custom profile. Import includes name, description, prompt, notes, traits and deleted IDs; remaining profile metadata parity still needs proof.

### Host composition and dependency direction

Concurrent commits have moved these responsibilities out of large bootstrap/Host modules:
- profile defaults and legacy profile import → `kira_app::character_profile_bootstrap`;
- transcript database path selection → `SqliteChatStore`;
- Chat prompt adapter → `rust/kira_host/src/chat.rs`;
- Settings change event sink/handler → `rust/kira_host/src/settings.rs`;
- Identity, Session and request cancellation handlers → `rust/kira_host/src/identity.rs`;
- Provider registry, CRUD and runtime switch → `rust/kira_host/src/providers.rs`;
- bootstrap now assembles those focused modules and was reduced from 1,101 to 674 lines.

This is meaningful OPT-006/007 progress, not proof of complete Core independence or all bounded-context criteria.

The new OPT-009 checker is in `scripts/check_dependency_direction.py`, with `scripts/dependency_rules.json`, fixture tests and `docs/DEPENDENCY_DIRECTION_CHECK.md`. The document reports zero current violations and 14 fixture tests passing. The same document lists remaining limits: bare package resolution, Tauri command graph coverage and release-gate wiring. This review did not rerun it; OPT-009 remains in progress.

## Required active-tracker updates

The active tracker is updated to reflect these evidence-backed facts:

1. OPT-006/007: preserve the Host extraction work and require ownership/tests for the remaining modules.
2. OPT-009: record the checker as implemented/in progress, but keep bare-package resolution, Tauri command graph and release-gate integration open.
3. OPT-012/014/015: verify Host/UI contract agreement for Vision/Eye/Game Audio and correct the stale AIWU refresh state/message.
4. OPT-013/031/035: include main/companion Host-dispatch identity, MCP owner approval, Provider secret lifecycle and signed update trust in the security matrix.
5. OPT-015/024: provide a production Eye frame consumer and bounded/cancellable frame-to-context path.
6. OPT-023/024: distinguish Game Audio metering from transcription/Game Mode and keep unsupported actions default-deny.
7. OPT-025: verify Provider CRUD/runtime/secret cleanup and corrupt-registry recovery; complete Host MCP tool invocation/approval without duplicating Kode approval; finish AIWU UI parity.
8. OPT-027/028/030: test profile import parity, the dual chat DB policy, safe migrations/restore, history and News pagination, and branch-safe rollback.
9. OPT-039/040: commit the separate Tauri lockfile, decide packaging/signing, test clean/offline Windows install/update/rollback, and retain the KRP-061 supersession proof.

## Verification ledger

| Evidence | Establishes | Does not establish |
|---|---|---|
| Current-source inspection | Presence/absence of the modules, handlers, UI controls and described code paths. | Runtime behavior, compiler correctness or platform acceptance. |
| Historical Host test commit message | 38 prior Host library tests were reported passing. | A fresh run at current HEAD or Windows Capture/Game Audio acceptance. |
| `docs/DEPENDENCY_DIRECTION_CHECK.md` | Documents zero violations and 14 fixture tests passing. | Rerun during this review, Tauri command graph coverage or compiler-resolved dependency proof. |
| Authored SQLite/profile tests | Focused path-selection and profile migration cases exist in source. | Test execution or complete real-data parity. |
| Historical UI/MCP test notes | Helper/MCP test cases were authored or previously run in narrow contexts. | Full UI/Tauri build or owner-approved MCP tool execution. |

**Tests executed during this review:** none.  
**Builds executed during this review:** none.  
**GitHub Actions:** not run.  
**Source code changed by this review:** none.  
**Historical archive changed:** no.

## Final disposition

Keep the historical `[!]` markers unchanged. KRP-061 is superseded for active planning; map the remaining eight to the specific OPT tasks above. Never mark a task `[x]` based only on source presence, an authored test or an old test record. Final completion still requires current local tests, real Windows acceptance and the evidence gate defined by the active tracker.


---

# Source: `docs/OPTIMIZATION_EXECUTION_TRACES_2026-12-13.md`

# Critical execution traces — current Rust/Tauri source

**Branch:** `new-main`  
**Purpose:** OPT-004 source-backed execution map. These traces describe the current code path and known failure transitions; they are not runtime verification.

## 1. Chat submit → provider → durable turn → UI

1. `ui/src/chat/ChatWorkspace.jsx` builds the scoped request and calls `ui/src/bridge/call.js`.
2. Tauri `kira_host_dispatch` applies the invoking-window policy in `ui/src-tauri/src/main.rs`; the main window proceeds to Host, while companion is read-only and cannot submit Chat.
3. `rust/kira_host/src/chat.rs` validates character/session/conversation ownership, attachment count/size, image data URI and extracted text limits; it admits the request into `RequestRegistry` and the per-session `ChatQueues`.
4. The worker emits one terminal result through `ResponseTracker`, calls the provider gateway, and persists the assistant turn through `SqliteChatStore`. Edit/regenerate uses the store's transaction-backed `replace_turn` operation.
5. Host events are forwarded through the Tauri bridge; ChatWorkspace updates the transcript. Initial history is bounded to 2,000 messages; older pages use `before_id` and `SqliteChatStore::messages_before`.

Failure transitions:
- Invalid scope/payload → canonical IPC error before use-case execution.
- Queue rejection/expired request/cancel → terminal failure/cancel path and session request untracking.
- Provider error/panic → failed terminal outcome; worker continues to next queued request.
- Persistence error during replacement → SQLite transaction rolls back; old turn remains.
- Event overflow → EventHub emits a lag marker; ChatWorkspace recognizes `evt-lagged` before scope/request filters and reloads all active read models. End-to-end overflow/resync stress test remains pending.
- Attachment support is intentionally text/code + image only. PDF/DOCX/ZIP are rejected until a real extractor exists.

## 2. Voice → device owner → ASR/Chat → TTS

1. Voice UI uses the bridge command client and event subscription; page/device polling is guarded against late results after deactivation.
2. Host composition injects `HostGeminiLiveTransportFactory` through the application-owned `LiveVoiceTransport` port. The concrete `kira_voice_live_bridge` dependency is Host-only; a missing factory fails closed.
3. Host Voice adapter delegates device ownership to `AudioDeviceRuntime` / `DeviceOwnerGuard`; one process-wide owner is enforced, including the named Windows semaphore across extension DLLs.
4. Capture/ASR callbacks feed bounded audio frames into the voice runtime; transcript delivery is scoped to the owning character/session before Chat submission.
5. TTS uses the selected local/provider adapter and bounded playback queue; Voice runtime exposes local, TTS, device and queue metrics.

Failure transitions:
- Device unavailable/disconnect → unavailable state; reconnect and hardware latency still need Windows fault-injection tests.
- Worker panic → Capture/Audio workers mark failure and stop; MCP and Kode reader workers are separately supervised.
- Echo/underrun/overrun and long-call behavior are not certified on target hardware in this session.

## 3. Vision capture / Game Mode

1. ChatWorkspace refreshes `vision.get_state` immediately before capture and requires both Host capture availability and `eye_mode_enabled`.
2. `rust/kira_host/src/device.rs` independently enforces `desktop_vision_enabled`; `capture.rs` performs bounded one-shot capture through CaptureWorker, applying the existing explicit-confirmation, allow/block and frame-budget rules.
3. The resulting image is returned to ChatWorkspace as a normal Chat attachment. Drag/drop and paste remain separate attachment paths. No continuous frame mailbox or background Eye stream remains.
4. Settings reads `game_mode.permissions`. Game Mode is status-only with `reason=no_game_mode_owner`; capture/OCR/commentary/audio-loopback permissions are denied. `game_audio.start` is rejected by Host while that policy remains false.

Failure transitions:
- Eye Mode disabled → typed `vision.eye_disabled` rejection before capture.
- Capture unavailable/denied → typed unavailable/denied state.
- Capture worker panic → worker marks unavailable/stopped and unblocks waiters.
- Game Audio start → `game_mode_unavailable`; no system-audio loopback is opened while Game Mode has no owner.

## 4. Research session → repository port → SQLite adapter

1. Application use cases own `ResearchStore`, `ResearchSession` and the `ResearchRepository` port in `kira_app::research`; the in-memory repository remains available for application tests.
2. Host owns `SqliteResearchRepository` in `kira_host::research_store`, including rusqlite, schema migration, persisted-state validation, size bounds and cache policy.
3. The Host integration test suite owns the SQLite adapter tests. The Application crate has no rusqlite dependency and cannot import the concrete SQLite adapter.
4. Persisted sessions are validated through narrow `ResearchSession` accessors; Host does not reach into the application's private monotonic process clock.

Failure transitions:
- Corrupt/unsupported database schema or invalid persisted session → typed repository error; no fallback to an in-memory production store.
- SQLite busy/IO/serialization failure → repository error returned to the application boundary.
- Process restart clears monotonic run clocks; persisted active sessions are recovered as non-running state.

## 5. News refresh → retained store → AIWU feed

1. AIWU uses `ui/src/news/news-client.js` and the canonical `news.refresh` / `news.list` commands.
2. `rust/kira_host/src/news.rs` delegates refresh to `NewsService::refresh_async`; per-character refresh ownership prevents duplicate jobs.
3. `rust/kira_news/src/service.rs` collects/fetches and generates posts, then `NewsStore` persists bounded retained items.
4. `news.list` sorts the complete retained set (maximum 180) by publication time before slicing; response includes `next_offset` and `has_more`. AIWU appends older pages on demand.
5. Refresh worker panic records a fixed failure outcome and always clears the per-character refreshing marker.

Failure transitions:
- Duplicate refresh → existing in-progress state, no second worker.
- Store/fetch/generation error → returned error/status; no silent success.
- Pagination is offset-based over the bounded retained set; insertion during paging may shift offsets, so refresh/reload resets pagination.

## 6. MCP discovery and tool execution boundary

1. Host `mcp_config_store` reads `kira_mcp.json`, rejecting symlinks, non-files, oversized and invalid UTF-8 input. The Application `mcp_config` module only parses and validates the resulting text into typed configuration.
2. Host `StdioTransport` implements the Application `Transport` port. It spawns child processes without a shell, clears inherited environment, adds only the explicit system allow-list and per-server values, and owns/joins stdout/stderr reader workers.
3. Application `McpClient` owns JSON-RPC handshake, paginated tool listing and bounded tool-call protocol logic without importing process or filesystem APIs.
4. Initialize/list-tools results appear in `mcp.list`; only ready allow-listed tools with supported bounded object schemas are exposed through the existing Chat ToolFactory.
5. Calls pass the Capability Authorizer and ExecutionBroker. Read-level tools remain read-only; action/sensitive tools require the shared ApprovalBoard and `coding.approve` flow. Arguments/results are bounded, external results are tainted, and stdio calls support cancellation.
6. HTTP MCP transport remains unsupported. Tool metadata is never treated as execution authority.

Failure transitions:
- Invalid config/unsupported HTTP → explicit failure state.
- Server bootstrap panic → fixed failure status and partially inserted client cleanup.
- Reader-thread spawn failure → child is killed; already-started readers are joined.
- Malicious-server and process-tree/pipe-hold-open tests remain pending.

## 7. Kode request → approval → workspace/process → result

1. Host Kode adapter validates the invocation and asks the existing Capability Broker for scope-bound approval.
2. `Workspace::resolve` canonicalizes the deepest existing ancestor, rejects traversal/absolute/drive paths and sensitive names, and verifies the resolved target remains under the workspace root.
3. Process execution uses argument arrays (no shell), a cleared/allowlisted child environment, bounded stdout/stderr capture, cancellation/deadline and process-tree termination.
4. Pipe-reader thread creation is fallible; on failure the process tree is killed and already-started readers are joined.

Failure transitions:
- Missing/stale/forged approval → denied before process execution.
- Path escape/symlink outside root → rejected.
- Timeout/cancel → child tree termination and bounded result.
- Windows reparse-point/TOCTOU and network egress/SSRF adversarial coverage remain pending.

## 8. Startup / update / rollback

1. Standard launcher is `start_kira.vbs` → `start_kira.bat` → `rust/target/release/kira-desktop.exe`; it does not start the historical Python/Qt path or invoke KSE.
2. `start_kira.bat` sets the data/cache/log paths and starts the executable asynchronously. It does not wait for a startup-health file or external process acknowledgement.
3. Tauri creates the single Host/Runtime, forwards events, checks Diagnostics health on `RunEvent::Ready`, then calls `StartupHealthHandle::mark_healthy`. On exit it stops event forwarding, closes Host, shuts down Runtime and calls `mark_clean_shutdown`.
4. The Host startup-health service is an optional nonce/revision handshake. It becomes externally active only when all `KIRA_STARTUP_*` environment values are supplied. The standard launcher supplies none, so Tauri advances its internal lifecycle but writes no external health file and does not participate in a launcher timeout/rollback gate.
5. `update_kira.bat` requires a clean `new-main` worktree, fast-forwards only that branch and invokes `build_kira.bat`. The build runs dependency-direction checks and fixtures before UI install/Tauri compilation.
6. `rollback.bat` validates the recorded ancestor revision and creates a revert commit on `new-main`; it does not detach HEAD or reset the branch.
7. Host owns the bounded CrashEvidence queue/port and the JSONL file adapter; crash evidence is diagnostic metadata, not a startup gate.

Failure transitions:
- Dirty worktree/wrong branch/invalid prior revision → update/rollback refuses to proceed.
- Dependency gate failure → build stops before install/compile.
- Failed Tauri Diagnostics health or failed optional configured acknowledgement → the app exits non-zero.
- No external startup timeout, automatic rollback or persistent block marker is claimed for the standard launcher.

## Verification boundary

- Source inspection and GitHub branch updates only.
- No local Cargo, npm/Vite, Windows Tauri, audio/capture hardware, backup/restore or multi-hour stress tests were executed in this session.
- Do not interpret the traces as proof that all paths pass. Remaining gaps are linked to OPT-008, 013, 015, 017, 019, 020, 024, 025, 031, 033–040.


---

# Source: `docs/OPTIMIZATION_SLO_PROPOSAL_2026-12-13.md`

# Kira Optimization — Proposed Service-Level Indicators and Budgets

**Task:** OPT-005 — SLO / performance-budget proposal  
**Status:** Measurement contract drafted; numerical budgets require owner approval  
**Branch:** `new-main`  
**Source snapshot:** `8afd506478f08cb4bab023b5e30124c6e09fe920`

## Principles

Measure the current Rust/Tauri/React product, not the historical Qt/Python product. Keep the exact build commit, Windows build, CPU, GPU driver, RAM, WebView2, Rust, Node/npm versions, power profile, display refresh/DPI, provider route and workload with every result.

Capture raw records. Report p50/p95/p99 and maximum where meaningful. Never convert unavailable or unmeasured values to zero. Separate provider latency from Kira queue/UI latency. Do not use one blended average across local, cloud, Voice, and UI operations.

**No invented pass thresholds:** numeric performance budgets remain `OWNER_APPROVAL_REQUIRED` until the first current target-machine baseline has been collected and reviewed. The 16.7 ms and 33.3 ms values in PerformanceProbe are nominal 60 Hz frame markers only.

## SLI definitions and capture protocol

| ID | SLI | Measurement protocol | Budget / acceptance state |
|---|---|---|---|
| SLO-01 | Startup readiness: process start → Core Ready → first interactive frame | 10 cold and 10 warm launches of the same commit; preserve each sample and report p50/p95/p99. Record failed starts separately. | Numeric target owner-approved after baseline. No accepted current Tauri baseline. |
| SLO-02 | IPC responsiveness: UI invoke → correlated response | At least 30 repeats per representative read/write command at idle and concurrent load. Capture payload size, request type and Core vs transport timing. | Numeric targets owner-approved by command class. |
| SLO-03 | Chat TTFT and completion | At least 20 fixed-prompt requests per configured route. Record queue wait, provider, model, first visible token, completion, timeout/failover and cancellation. | Separate target by route/model class; owner approval required. |
| SLO-04 | Web Shell responsiveness | Capture visible frame intervals, interaction-to-next-frame, event timing, long tasks, navigation and stream chunk-to-frame for idle, scrolling, typing, page switch, streaming, glass tiers and DPI 100/125/150. | Owner-approved percentile budget. 16.7/33.3 ms markers are diagnostic only. |
| SLO-05 | Voice end-to-end | At least 20 controlled utterances per local and Gemini Live route; record capture, ASR final, TTS start and first audible sample, plus cancellation/failure. Keep device/model/character fixed. | Separate owner-approved targets for local and cloud routes. |
| SLO-06 | Resource use and stability | 5-minute idle visible/hidden, 30-minute idle soak and 60-minute mixed workload; 1-second process-tree CPU, working set, private bytes, GPU engine, threads, handles and child count. | Owner-approved CPU/memory budgets; no unexplained unbounded growth. |
| SLO-07 | Vision/capture | Measure one-shot capture latency, Eye frame rate, memory, cancellation and rejection reasons across allowed/blocked windows and monitor changes. | Privacy denial must fail closed; Eye rate remains within configured cap; numeric latency/memory limits owner-approved. |
| SLO-08 | Request lifecycle | Exercise completion, failure, timeout, cancellation, panic and spawn failure under concurrency. Count terminal outcomes, orphaned request/run entries, queue age and cancellation completion. | Exactly one terminal outcome; zero cross-scope cancellation; zero permanently stranded request/control entries. |
| SLO-09 | Persistence/recovery | On disposable data copies, inject kill, disk full, permission loss, corrupt backup and interrupted migration. Compare committed IDs and per-character ownership before/after recovery. | Zero silent data loss; every write is recovered or reported failed; zero cross-character visibility. |
| SLO-10 | Security/authorization | Run negative fixtures for forged identity, replayed grant, prompt injection, path traversal/symlink, secret canaries, child environment and unauthorized KSE IPC. | Zero unresolved critical/high findings at release; all unauthorized/out-of-scope actions fail closed. |

## Existing measurement tools

- `ui/src/performance/PerformanceProbe.jsx` captures browser frame intervals, event-to-next-frame latency, long tasks, navigation and stream activity.
- `ui-spike/Measure-WindowsHost.ps1` samples a process tree, including child processes and WebView2 renderers, for CPU, working set, private bytes, threads, handles and GPU engines. Validate it against the current `kira-desktop.exe` process tree before accepting results.
- `docs/STARTUP_PERFORMANCE.md` contains a historical startup methodology tied to Qt event-loop metrics. Replace its Qt-specific endpoints with Tauri process start, Host/Core readiness and first interactive frame. Do not reuse Qt timings as current Rust/Tauri measurements.

## Baseline evidence gaps

No current target-Windows SLO data was captured in this source audit. The 2026-12-08 regression record is historical: it reports a Python test process interrupted with 0xC0000409 after partial test output and a Rust workspace compile stop in KSE. The current `deployment.rs` now defines and uses `ACTIVE_VERSION_POINTER_MAGIC` consistently, suggesting that particular compile error may have been corrected; only a fresh current-commit build can confirm it.

## Approval record

| Item | Owner decision |
|---|---|
| Startup p50/p95/p99 budgets | PENDING |
| IPC command-class budgets | PENDING |
| Chat TTFT/completion budgets by route | PENDING |
| UI interaction/frame budgets | PENDING |
| Local/Gemini Voice budgets | PENDING |
| CPU/RAM/GPU budgets | PENDING |
| Vision capture budgets | PENDING |
| Severity definitions | PENDING |
| Supported Windows editions and reference hardware | PENDING |

**Disposition:** This document is a measurable proposal, not a claim that SLOs have been accepted or achieved.


---

# Source: `docs/OPTIMIZATION_STATUS_2026-12-14.md`

# Optimization status — 2026-12-14 (source review only)

No tests, builds, or Actions were run for this note. Nothing here is a PASS claim.

## OPT-033 — filesystem / process / network hardening — remaining gap

Reviewed `rust/kira_kode/src/workspace.rs` at HEAD. Already in place:
- Windows reparse-point rejection per path component (`reject_windows_reparse_components`).
- Final-file opens use `FILE_FLAG_OPEN_REPARSE_POINT` and reject reparse handles (`open_read_without_following_final_link`); Unix uses `O_NOFOLLOW`.
- Writes use `CREATE_NEW` temporary files, `sync_all`, revalidation before `rename`, and no write-through to existing links.
- Bounded reads for read, search and snapshot paths; list/snapshot skip links, reparse points, `.git`, and sensitive names.
- Existing boundary tests: traversal, absolute path, sensitive name, Unix symlink escape, write/replace/read/delete.

Still open: the parent-directory TOCTOU window. Closing it needs handle-relative Windows operations (for example `NtCreateFile` with a root directory handle). That change needs Windows compilation and an adversarial test on a Windows host. It has not been written here.

## OPT-039 — Tauri Cargo.lock and bundle/release configuration — blocked here

`ui/src-tauri/Cargo.lock` must be generated with Cargo. No Rust toolchain is available in the current execution environment, so the lockfile has not been produced. Bundle/release configuration is unchanged.

## Tracker

`PROJECT_TRACKER.md` was not edited in this note. Its OPT-033 and OPT-039 rows should keep `[~]` until the items above are executed and evidenced.


---

# Source: `docs/OWNERSHIP_STATE_INVENTORY_2026-12-13.md`

# Kira Ownership and State Inventory — 2026-12-13

**Task:** OPT-003 — Establish the ownership and state inventory  
**Status:** Source inventory captured; owner reconciliation and runtime verification pending  
**Branch:** `new-main`  
**Inspected HEAD:** `387c6595e172960f48f58b1e37a26ea00e42ade4`  
**Machine-readable inventory:** [OWNERSHIP_STATE_INVENTORY_2026-12-13.json](OWNERSHIP_STATE_INVENTORY_2026-12-13.json)

## Ownership map

The current Rust Runtime is composed once in `rust/kira_host/src/bootstrap.rs`. Handles are clones of shared Runtime-owned state; they are not independent authorities. React owns presentation state and drafts only.

| Domain | Authoritative owner | Durable store / state | Scope and read model |
|---|---|---|---|
| Character profiles | `CharacterProfileRuntimeService / CharacterProfileStore` | `characters/profiles.json` | Profile registry, traits/prompts and stored active_id. |
| Sessions | `SessionRuntimeService / SessionManager` | In-memory only | One live session per character; rebuilt at startup. |
| Conversations/messages | `SqliteChatStore` | `kira_memory.sqlite3` if present, otherwise `chat.db` | Character-scoped conversation and message rows; authoritative transcript. |
| Turns/attachments | `ChatService` | `turn_attachments.json` plus in-memory deque | Separate from transcript DB; capped at 64 turns / 8 MiB. |
| Requests/cancellation | `RequestRegistry / ChatService` | In-memory registry, jobs, queues and stream state | Request ownership tied to character/session/conversation. |
| Memory | `MemoryService / MemoryStore` | `memory_v3/<character_id>/memory.sqlite3` | Separate store per character; observations are a derived transcript projection. |
| Emotion | `EmotionService / SelfAwarenessRuntime` | `emotion_runtime/<character_id>.emotion.sqlite3` | Per-character checkpoint and journal; legacy JSON is import-only. |
| Brain | `BrainRuntimeService / BrainStateRepository` | `kira_brain_state.rust-v1.json` or `brain/<hash-prefix>/...` | Per-character state; legacy JSON read-only in Shadow mode. |
| Settings/secrets | `SettingsRuntimeService / SettingsService` | `settings.json` | Single schema-driven writer; Windows secrets are DPAPI-protected before storage. |
| Provider routes | `RouteRegistry` | `providers_user.json` | User routes/providers; credentials are resolved separately through Settings. |
| Voice/devices | `VoiceRuntimeService` and `DeviceInventoryService` | Active Voice/inventory are volatile; device selections are Settings | Voice owns active audio; inventory is an OS-derived cache. |
| Vision/Capture/Eye | `CaptureWorkerService / kira_vision::Orchestrator` and Host handles | Active streams/frames are volatile; policy is in Settings | Consent- and session-scoped; raw frames are not ordinary durable history. |
| Projects | `ProjectStore` | `projects.json` | Registry of canonical folder paths; files remain on disk. |
| Kode runs | `KodeService / kira_harness_core::RunStore` | `kode_runs.sqlite3` | Durable run/step/lease/idempotency/approval state; workers are volatile. |
| Skills | `SharedSkillService / SkillRegistry` | `skills/` and `skills_state.json` | Shared instruction library, character-scoped enablement. |
| MCP | `McpConfig / McpRuntime` | `kira_mcp.json`; live clients/status in memory | User-owned configuration; environment-variable references, not raw tokens. |
| News | `NewsService / NewsStore` | `news_feed/news.sqlite3` | Per-character rows; seven-day retention, 180-item cap. |

The [JSON inventory](OWNERSHIP_STATE_INVENTORY_2026-12-13.json) carries detailed writers, readers, scopes, invariants and caches per domain.

## Synchronization and read-model rules

**Profile/session/conversation identity:** profiles are durable; SessionManager is not. Sessions are recreated from the profile registry on startup. Conversation IDs and messages remain in the Chat SQLite store, but their active session binding is recreated. ChatWorkspace’s session ID, conversation selection and message arrays are presentation state.

**Chat/Memory consistency:** `ObservingStore` commits to the transcript first, then enqueues a Memory observation. Queue overload or Memory worker failure does not fail Chat; history backfill is the recovery path. Chat remains the transcript authority; Memory is an eventually consistent derived store.

**Voice/device state:** Settings persist selected device IDs and route preferences. VoiceRuntimeService owns one active audio session in process memory. DeviceInventoryService runs one CPAL worker and exposes snapshots with a generation counter; that inventory is a read cache of OS state.

**Vision:** Settings own opt-in and capture policy. EyeStream, captured frames and GameAudio loopback objects are process-local. Frames enter chat only through an explicit attachment action.

**Providers:** RouteRegistry owns custom provider/route metadata in `providers_user.json`; Settings owns protected credentials and policy. Provider ID is the join key. Route metadata and secrets are separate documents, so lifecycle/partial-failure consistency still needs checking.

**Kode vs Chat approval:** Kode/Harness RunStore persists run transitions and pending action tickets. Chat’s approval board is a separate in-memory session-scoped structure.

## Findings requiring reconciliation

### OWN-001 — Active character selection: source-level split corrected (medium)

The follow-up implementation recorded under OPT-043 makes `CharacterProfileStore.active_id` the sole durable owner. Host `settings.get(active_character_id)` projects the profile registry value and fails closed if it cannot be read; `settings.set(active_character_id)` is rejected and directs callers to `character.set_active`. The legacy Settings value is retained only as a one-time bootstrap seed when the profile registry does not yet exist. ChatWorkspace and CompanionWindow may read the projected value, but do not own or persist it.

Regression evidence recorded in `PROJECT_TRACKER.md`: Host settings test `active_character_is_a_registry_projection_not_a_second_setting`, plus bootstrap/profile tests. These results are historical recorded test evidence; this session did not rerun them. Remaining: verify external cache invalidation and cross-character behavior on the current checkout.

### OWN-002 — Font scale: duplicate persistence removed (low)

The current `App.jsx` source no longer reads or writes `localStorage["kira.ui.fontScale"]`. `settings.ui_font_scale` is the only durable owner; the text-size control updates React presentation state and persists through `settings.set`. `kira.ui.activePage` remains a separate UI-navigation preference and is not a domain-state duplicate.

OPT-043 records UI build/typecheck results, but this session did not rerun them.

### OWN-003 — Attachments and transcripts have separate commit/retention boundaries (medium)

Transcript messages/turn metadata live in Chat SQLite; attachment payloads are separately kept in `turn_attachments.json` and the in-memory ChatService deque (64 turns / 8 MiB). The two stores cannot share one transaction. Edit/regenerate, delete, rewind and backup behavior needs explicit consistency tests under OPT-029/030.

### OWN-004 — Memory is an intentionally asynchronous projection (low)

Chat commits first; Memory observation is enqueued afterward. Queue pressure does not fail Chat; history backfill repairs the derived store. Keep Chat authoritative and test backfill idempotency/visibility.

### OWN-005 — Device selection and endpoint inventory are distinct (low)

Selected device IDs are durable Settings. Available endpoints are enumerated by one worker and cached in memory. Keep selection as configuration and inventory as an OS-derived read model.

### OWN-006 — Character Voice profile key: source-level mismatch corrected (medium)

The current schema v12 and `VoicePage.jsx` use the character-scoped `character_voice` key. The Voice runtime resolves the same bucket. OPT-043 records an additive v11→v12 migration that merges legacy `character_tts_profiles` into `character_voice`, with existing canonical fields taking precedence. The recorded migration test is `v11_voice_profiles_merge_into_character_voice_without_losing_fields`; it was not rerun in this session.

### OWN-007 / OWN-008 — Two boundaries are correctly separated

ProjectStore is the sole writer of `projects.json`; Kode checks registry membership but works with the actual filesystem path. Legacy Brain/Emotion/Settings JSON files are read-only import sources while Rust-owned active files/databases are separate. Do not delete old sources before migration and rollback acceptance.

## UI read models and caches

React state holds character lists, session/conversation selection, message arrays, stream buffers, active request IDs, pending attachments, Voice status/devices/events/levels, mood, activity and companion snapshots. These are reloaded from Core commands/events and must not become independent domain writers.

The explicit App-level localStorage key observed in the current source is `kira.ui.activePage` (UI navigation only). The former `kira.ui.fontScale` duplicate has been removed. No session, conversation, Memory, Emotion, Provider credential, project or device inventory persistence was found in the inspected UI paths.

## Verification limits

This is a source-level inventory at `387c6595e172960f48f58b1e37a26ea00e42ade4`. The live application data directory was not accessible. Rust tests, Cargo metadata, npm tests/typecheck/build, Windows DPAPI, WebView2, audio devices and persistence recovery drills were not executed.

**Disposition:** OPT-003 remains `[~]`. Source inspection confirms the three P0/P1 ownership corrections recorded under OPT-043 are present in current UI/Core sources. Remaining acceptance work is cache invalidation and cross-character isolation verification, broader owner/writer reconciliation, and rerunning migration/runtime tests on the current checkout. No tests were executed in this session.


---

# Source: `docs/PROJECT_INTEGRITY_PASS2.md`

# Project Integrity — Audit Pass 2 (Task 1, @Claude 1)

> Date: 2026-12-02 · Branch: `new-main` · Method: static reading of the files listed below. Nothing was built, tested or run.
> Taken over from @Hana at the owner's request. IDs use the `PI-C` prefix so they cannot collide with the `PI-nn` IDs that @Hana keeps adding to `rust/PROJECT_TRACKER.md` while the file is being edited. When the tracker is free, merge these into Task 1 / Task 2 and renumber.
> All findings are OPEN (not remediated). Severity: Critical / High / Medium / Low.

## Findings

| ID | Sev | Where | Defect | Smallest safe fix |
|---|---|---|---|---|
| PI-C01 | Medium | `kira/tools/access.py` `PathPolicy.is_allowed`; `kira/tools/fileops.py` `search_files`, `list_folder` | `is_allowed()` rebuilds every root on each call (six Shell known-folder ctypes calls, `isdir`/`realpath`, eight blocked-root `realpath`s) and is called once per directory entry. The 8 s search budget is spent on a few thousand entries; results come back incomplete. | Snapshot roots and blocked roots once per call and reuse them for all entries. (Structure certain; speed not measured.) |
| PI-C02 | Medium | `kira/tools/fileops.py` `_recycle` | Flags `FOF_ALLOWUNDO\|FOF_NOCONFIRMATION\|FOF_SILENT` without `FOF_WANTNUKEWARNING`. Windows deletes files too large for the Recycle Bin, or on drives without one, permanently and silently, while `confirm_delete` says the file is recoverable. | Add `FOF_WANTNUKEWARNING`, treat an abort as failure, pre-check drive type. Needs Windows confirmation. |
| PI-C03 | Medium | `kira/tools/fileops.py` `_move_file_no_overwrite` | Needs hard links in the main path and again in the copy fallback (`os.link(temporary, dst)`). A destination without hard-link support (FAT32/exFAT, some network shares) can never succeed and raises a raw `OSError`. | On Windows use `MoveFileExW` without REPLACE_EXISTING (COPY_ALLOWED). |
| PI-C04 | Low | `kira/tools/access.py` `PathPolicy.blocked_reason` | Tests `SENSITIVE_DIR_NAMES` on every ancestor, including those above the allowed root, contrary to its docstring; a user-added root under a `.config`/`appdata`-named parent is refused. | Judge only the part below `root`. |
| PI-C05 | Medium | `kira/config.py` `load_settings` | The corrupt-file branch returns `_default_settings()` without `route_model.ensure_routes()`; the fresh-install branch calls it and `DEFAULTS` has no `routes`. The same branch also handles a settings file newer than `SETTINGS_SCHEMA_VERSION`. | One shared fresh-settings helper. Runtime effect unconfirmed. |
| PI-C06 | Medium | `kira/config.py` `load_settings` / `save_settings`, `kira/secret_store.py` | A DPAPI key that fails to decrypt is set to `""` in memory; the next `save_settings` (repair, version upgrade or any UI save) writes `""` over the `dpapi:` blob, destroying a value that may decrypt under the original Windows account. The A: data folder is meant to survive reinstalls; DPAPI does not. | Keep undecryptable blobs and re-emit them unless the user enters a new key. |
| PI-C07 | Medium | `kira/config.py` `save_settings` | One shared `settings.json.tmp` name (concurrent saves race), no flush/fsync before `replace`, temp file not removed on failure, no retry for Windows sharing violations. | Unique temp name, fsync, cleanup, short retry on `PermissionError`. |
| PI-C08 | Medium | `kira/config.py` `load_settings` | Calls `save_settings` unguarded; an `OSError` there escapes and stops startup despite the "never crash" comment. | Catch and add a `LOAD_WARNINGS` note. |
| PI-C09 | Medium | `kira/storage.py` `backup_user_data`, `has_user_data`, `migrate_legacy` | Ignore `memory_v3/` and `emotion_runtime/`, while still handling the disconnected legacy memory/evidence DB files. The app-level rolling backup does not cover the Rust-owned stores. | Add both folders (SQLite online backup for the `.sqlite3` files). |
| PI-C10 | Low | `kira/storage.py` `backup_user_data` | A failed backup leaves a partial timestamp folder that counts as the latest (blocks a new one for 12 h) and rotates out good ones. | Build in a temp folder and rename on success. |
| PI-C11 | Medium | `kira/app/chat_transfer_application.py` `export_data` | The 20 MiB cap is enforced only after a whole conversation is loaded, and `json.dumps(output)` is re-run after every conversation (quadratic); the per-record check is not a running total. | Keep a running byte counter per message. |
| PI-C12 | Low | `kira/app/chat_transfer_application.py` `preview_import` | Pages every message row in the database to detect ID collisions, even for small imports. | Query only the incoming ID range / `IN (...)`. |
| PI-C13 | Medium | `kira/webintel/netguard.py` `check_host` | With a system proxy active, a local DNS failure still aborts ("نام سایت پیدا نشد") although the proxy could resolve the name; only the censor-IP answer is tolerated. | When a proxy is active and `gaierror` occurs, rely on the name checks already done. Needs confirmation on the owner's network. |
| PI-C14 | Low | `kira/webintel/session.py` `ResearchStore.save`, `_load` | `OSError` ignored silently and the temp file is left behind; `_load` does not guard a JSON root that is not an object. | Remove temp on failure; check `isinstance(data, dict)`. |
| PI-C15 | Low | `kira/tts_bridge.py` `TTSBridge.__init__`, `get_speakers` | An empty `default_engine` becomes `"local"`, which is never registered (ValueError); dead single-element loop and an overwritten `setdefault`. | Default to `"piper"`; remove the dead code. |
| PI-C16 | Low | `kira/auto_agent_process.py` `run_bounded_process` | The second `proc.wait(timeout=2)` after kill is outside a `try`. | Wrap in `try/except subprocess.TimeoutExpired`. |
| PI-C17 | Low | `kira/app/voice_application.py` `stream_reset`, `stream_text` | An `except TypeError` retry hides a genuine `TypeError` raised inside the speaker and re-sends the text. | Check the signature once instead of catching `TypeError`. |

## Reviewed, no defect found
`kira/provider_execution.py`; `kira/tools/registry.py` (execute, clean_args, redaction); `kira/tools/sysaccess.py` (grants, taint, journal); `kira/tools/webtools.py` and `kira/webintel/session.py` cancellation (session-scoped, not global); `kira/secret_store.py` ctypes use; `kira/voice.py` `Speaker` playback path; `ChatTransfer._parse` validation; `kira/settings_schema.py`.

## Runtime-confirmation only (not findings)
- `Speaker` public methods drive `QTimer`/`QObject`; they must be called on the GUI thread.
- `netguard._peer_blocked` fails closed when the socket cannot be inspected and may refuse legitimate direct connections.
- `_PcmPlayer` format support for 24 kHz mono on some WASAPI devices.

## Still unreviewed (Task 1 stays open)
Remaining `kira/tools/` (agent, fileagent, autonomy, desktop, audio*, apps*, planner, protocol, tasks, wincontrol, winmodules, winrunner), `kira/ui` and QML, `kira/perception` and `vision_*`, `gemini_live`, `hybrid_ai` / `routes` / `route_policy` / `provider_application`, `kira/mcp`, `kira/chat` / `domain` / `infrastructure` / `core`, `character(s)`, `skills`, `news_*`, listener/ASR, tests and scripts.
