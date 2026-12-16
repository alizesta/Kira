# Engineering Audit, Regression and Migration History

> Consolidated dated audits, source baselines, regression evidence, dependency reviews, QA reports and implementation handoffs. These are historical records and must not be treated as current test results.


---

# Source: `docs/DEPENDENCY_AUDIT_2026-12-13.md`

# Kira Dependency and Layering Audit — 2026-12-13

**Task:** OPT-002 — Build the complete dependency and layering graph  
**Status:** Initial source-level graph captured; compiler/package-manager verification pending  
**Branch:** `new-main`  
**Source HEAD at inspection:** `7e20b0c3837d0993a02f875020667965e49b0027`  
**Machine-readable graph:** [DEPENDENCY_GRAPH_2026-12-13.json](DEPENDENCY_GRAPH_2026-12-13.json)  
**Method:** Read-only remote source inspection. No local build, package installation, or Windows runtime test was run.

## Scope and inventory

The recursive Git tree contained 1,027 entries. The Rust workspace declares 21 members; the separate Tauri desktop crate lives at `ui/src-tauri`. The tree contains 349 Rust source files, 50 Rust integration-test source files, 6 UI JavaScript test files, and 10 Python source files (including installer/setup scripts).

The graph records:
- all 21 Rust workspace crates and the separate Tauri crate;
- local Cargo path dependencies, including dev, optional-feature and Windows-only edges;
- crate-root module inventories for the workspace;
- seven npm workspace packages and their internal source imports;
- all four native Tauri invoke commands and the canonical domain IPC flow;
- 103 domain commands and 34 events declared by the shared IPC schema;
- retained Python adapters, requirement groups and local imports;
- identified process boundaries and their protocols.

## Graph-check results

- Cargo local path graph: 35 edges; 0 cycles found by static directed-graph check.
- UI workspace package graph: 12 internal package edges; 0 package cycles found.
- UI source graph: one type-only settings cycle is present: `index.tsx -> domain-panels.tsx -> type SettingGroup from index.tsx`. No runtime cycle was identified in the inspected route/component imports.
- Tauri: exactly four commands are passed to `generate_handler!`; the React bridge calls `kira_host_dispatch` for product commands. Product IPC is then validated and routed by the Rust Dispatcher.
- Domain IPC: the shared schema declares 103 commands and 34 event definitions. All 103 command names have a source registration owner after accounting for tuple-driven registration loops and the fail-closed `game_mode.permissions` registration. The runtime `Host::unimplemented()` result was not executed, so this is source mapping, not a runtime assertion.
- MCP: `mcp.list` is deliberately installed through fallback, configuration and runtime replacement layers; this is not three simultaneously active handlers.

## Findings requiring traceability

| ID | Severity | Finding | Follow-up |
|---|---|---|---|
| DEP-001 | Medium | `kira-emotional-engine` and `kira-memory-engine` keep unconditional PyO3 dependencies and Python bridge modules in the default Rust graph, although the product documentation now describes Python as optional local voice. | OPT-007 / OPT-009 |
| DEP-002 | Medium | `requests`, `google-genai` and `ddgs` remain in root `requirements.txt`, but no import was found in the 10 tracked Python source files. They may be stale after Python application-core retirement. | OPT-003 / OPT-009 |
| DEP-003 | Medium | Several React features call the low-level bridge directly rather than using feature-domain clients. | OPT-011 |
| DEP-004 | Medium | `@kira/i18n` imports React but does not declare React as a peer or direct dependency in its package manifest. Root hoisting currently masks the incomplete package contract. | OPT-009 |
| DEP-005 | Low | Settings package has a type-only source cycle between its public index and domain-panels. | OPT-010 |
| DEP-006 | Medium | `kira-app` depends directly on `rusqlite` and `kira-voice-live-bridge`, potentially coupling application services to storage/transport implementations. Actual use should be traced before refactoring. | OPT-007 |
| DEP-007 | Low | Component catalogue declares `@kira/glass`, but no source import was observed in the catalogue entry files. | OPT-009 |
| DEP-008 | Informational | Tauri and `kira-hostd` are separate entrypoints over the same Host bootstrap; no duplicated Host implementation was found. | OPT-004 / OPT-020 |
| DEP-009 | Informational | `mcp.list` uses an intentional replacement/wrapper chain. Preserve order and cover it in contract/runtime tests. | OPT-012 |

Findings are not silently converted into completed work. Their owner fields identify logical package/crate ownership only; no human maintainer was inferred.

## Ownership and dependency interpretation

Every local crate edge has a named target crate and a declared package purpose in the JSON graph. Third-party direct dependencies are grouped under the crate/package that declares them. The highest-fan-in shared node is `kira-core` (9 inbound local edges, including one dev-only edge); that is expected for shared identity/contracts but makes its public API a critical compatibility boundary.

The Host is intentionally the integration composition point and therefore depends on many domain crates and concrete infrastructure. That is not automatically a layering defect. The more important boundary questions are the application crate's concrete SQLite/Live transport dependencies and the remaining PyO3 compile-time edges.

## Explicit limits

This is a source-level baseline, not a compiler-produced dependency graph. The following remain unverified:
- `cargo metadata` / `cargo tree`, feature-resolution and target-specific resolved dependency graph;
- Rust intra-module `use` edges and compiler-resolved module cycles;
- `npm ls`, lockfile consistency, test/typecheck/build;
- Python import execution and installer resolution;
- Windows Tauri/WebView2, Voice/ASR/TTS, MCP and Kode process integration.

No tests, builds, benchmarks or GitHub Actions are claimed as executed. OPT-002 must remain in progress until compiler/package-manager evidence closes these gaps and the ownership review is accepted.


---

# Source: `docs/DEPENDENCY_DIRECTION_CHECK.md`

# Dependency-direction check (OPT-009)

Release-gate command (Rust crate `rust/kira_dev_checks`, no Python, no network, no GitHub Actions). `build_kira.bat` runs both commands before `npm ci`/Tauri compilation and stops on any checker or fixture failure:

```
cargo run -p kira-dev-checks --bin check_dependency_direction   # exit 0 clean, 1 violations, 2 could not run
cargo test -p kira-dev-checks
```

Rules: `scripts/dependency_rules.json`.

**Cargo** (`cargo metadata --offline --no-deps`): every workspace crate must have a layer
(kernel, domain, application, adapter, composition); dependencies may only point to allowed
layers; kernel/domain/application crates may not depend on concrete platform/driver crates
(tauri, windows, rusqlite, ureq, cpal, pyo3, ort, ...); dependency cycles and duplicate
package names/manifest directories fail. Dev-dependencies are exempt from edge/driver rules.

**UI** (`ui/src`, `ui/packages`, `ui/catalogue/src`): `@tauri-apps/*`, `node:*` builtins and
`__TAURI__` are allowed only in `ui/src/platform/` and `ui/src/bridge/tauri-ipc.js` (tests
exempt); `tauri-ipc.js` may only be imported by `bridge/call.js`; packages may not import
`ui/src`; file-level import cycles (static, dynamic `import()`, `require`) and workspace
package cycles fail. Bare imports of another workspace package must be declared by the
importing package in dependencies/peerDependencies (or optionalDependencies); test files may
also use devDependencies. This catches undeclared cross-package edges that a manifest-only
graph misses. Type-only imports are erased at build time and are not cycle edges.

**Exceptions** must carry a `reason` and a `task`, and a stale exception (one that no longer
matches a violation) is itself an error, so debt can only shrink. Current exceptions record real
debt: SQLite/pyo3 inside kernel/domain crates and `kira-app` (OPT-007/022), `kira-app` linking the
voice runtime/live bridge (OPT-023), and direct `__TAURI__` use in `ChatWorkspace.jsx` and the
settings package (OPT-011/013).

**Historical verification (before bare-import enforcement):** the checker reported 0 violations
and 14 fixture tests passed. The current checker adds two fixture tests for undeclared workspace
imports and test-only devDependencies (16 fixture tests total); these expanded tests and the
current repository scan have not yet been executed. Also not verified: full external bare-package
module resolution and the Tauri command graph (OPT-012/013). Release-gate wiring remains pending.


---

# Source: `docs/REBUILD_SOURCE_BASELINE_2026-12-08.md`

# Kira Platform Rebuild — Source Baseline and Ownership Evidence

**Task:** KRP-000  
**Captured:** 2026-12-08  
**Repository:** `alizesta/Kira`  
**Branch:** `new-main`  
**Commit:** `3ed79138081ec5beb10f8a4fa48784d0935f1ee4`  
**Git tree:** `34882fec9ac192bf2605a4401e2df73764a2e1e7`  
**Evidence class:** GitHub-tracked source snapshot and static cross-reference to the platform inventory, runtime lifecycle map, architecture ADR, workspace audit and regression baseline.

## 1. Snapshot integrity

The branch reference was resolved to the commit above and its commit object reported the exact tree SHA above. The recursive tree response was complete (`truncated=false`).

| Measure | Observed |
|---|---:|
| Tree entries (files + directories) | 1,775 |
| Tracked file blobs | 1,621 |
| Directories | 154 |
| Python files (`.py`) | 921 |
| Rust files (`.rs`) | 187 |
| Markdown files (`.md`) | 204 |
| JSON files (`.json`) | 46 |
| TOML files (`.toml`) | 19 |
| YAML workflow/config files (`.yml`) | 14 |
| JavaScript files (`.js`) | 10 |
| TypeScript files (`.ts`) | 5 |
| TSX files (`.tsx`) | 7 |
| CSS files (`.css`) | 11 |
| HTML files (`.html`) | 3 |
| Windows batch files (`.bat`) | 8 |
| PowerShell files (`.ps1`) | 10 |
| VBS files (`.vbs`) | 1 |

Counts are from tracked Git tree entries, not the owner's working directory. Generated output, fixtures, vendored/embedded assets and historical documents are included in extension totals. This is not a count of production modules or executable imports.

## 2. Root layout and active technology surfaces

The tracked root contains the Python product under `kira/`, the Rust workspace under `rust/`, two separate frontend roots (`ui/` and `ui-spike/`), tests, scripts, assets and documentation.

| Surface | Evidence at this snapshot | Ownership interpretation |
|---|---|---|
| Windows product launch | `start_kira.vbs` → `start_kira.bat` → `scripts/startup_guard.ps1` → `kira.main` / `kira.ui.bootstrap` | Python + Qt remain the production startup/composition path |
| Python application | 921 tracked `.py` files across application, adapters, tests, tooling and fixtures | File count is not production-code count; KRP-002 maps the production module graph and lazy ownership |
| Rust | 13 workspace members declared in `rust/Cargo.toml` | Existing domain/engine owners, but no single product composition root at this snapshot |
| React shared packages | `ui/package.json` workspaces: `packages/*`, `catalogue` | Shared tokens/glass/icons/i18n/settings and catalogue |
| React app spike | `ui-spike/package.json`, Vite app and `src-tauri/` | Separate app workspace; Tauri folder is still a scaffold, not the production host |
| Legacy bridge | `kira/ui_bridge/` and canonical `ui-bridge-v1.schema.json` | Python-owned bridge and generated contracts; KRP-004 documents the v1 transport semantics |
| Tests | `tests/`, Rust crate tests, UI scripts | Executable baseline remains blocked; source presence does not establish passing tests |

## 3. Key file identity (Git blob SHA)

These hashes pin the main composition, workspace, frontend and tracker entry points to this snapshot.

| Path | Blob SHA |
|---|---|
| `start_kira.bat` | `25a068da413e18e02ea1496c628cdc160bd9af09` |
| `start_kira.vbs` | `1cc3d7195994cf025bd9497742fff44cd551920a` |
| `kira/ui/bootstrap.py` | `3d9b92a4d03fc4aa39448455d929a4b676b166fc` |
| `rust/Cargo.toml` | `7a8fb202abd2a1e01bf72499382f7f58230b63df` |
| `rust/kira-core/Cargo.toml` | `8aa1c5314fe5fe1b77a25ca1784f25d36ae680d5` |
| `ui/package.json` | `4fa69b135f259210552f36ef38493c5240854345` |
| `ui-spike/package.json` | `b9dfc255373039ab036969603a1b96cdf81f1a62` |
| `ui-spike/src-tauri/tauri.conf.json` | `18e026dceedc694e06a383d7b533a3faf3fb41f0` |
| `rust/PROJECT_TRACKER.md` | `ad9f160cf9a5b519b6bf2a08b21db01cb3a3b929` |
| `docs/PLATFORM_REBUILD_ARCHITECTURE.md` | `49201fd245c689469ca7c28103728bc9ac1896af` |
| `docs/PLATFORM_ARCHITECTURE_DECISION_RECORD_2026-12-08.md` | `b8dbfada1330756d42a2608d92550536373d8616` |

Blob SHA values identify Git objects; they are not file-system checksums for an unobserved local checkout.

## 4. Import and ownership inventory references

A raw repository-wide import grep would mix production code with tests, fixtures, migration scripts, code generators and optional adapters. The authoritative production dependency inventory is therefore the source-derived call graph in [Runtime Dependency and Lifecycle Map](PLATFORM_RUNTIME_DEPENDENCY_LIFECYCLE_MAP_2026-12-08.md), not the raw `.py` extension count.

That map records:
- the current Python composition root and its 24 declared production feature modules, including lazy/optional loading and shutdown registration;
- Qt MainWindow controller/page registries and QWebChannel bridge ownership;
- worker, timer, audio, capture, persistence and provider lifecycle paths;
- the 13-crate Rust workspace and its direct ownership boundaries;
- the separate, not-yet-integrated Tauri scaffold.

The [Platform Feature/UI Inventory](PLATFORM_FEATURE_UI_INVENTORY_2026-12-08.md) maps user-visible feature surfaces to their current Qt/Python, React and Rust owners. The [Architecture Decision Record](PLATFORM_ARCHITECTURE_DECISION_RECORD_2026-12-08.md) freezes the intended single Rust Runtime + Tauri host + React UI and one-way Qt/Python retirement rules. The [Rust Workspace Audit](../rust/docs/RUST_WORKSPACE_AUDIT_KRP-010_2026-12-08.md) records all 13 Cargo members and the inspected direct path-dependency graph.

This task does not claim a complete per-file Python import graph or prove runtime reachability for every tracked file. Those require executable tooling and owner-environment verification; production dependency ownership is documented in KRP-002 and crate path edges in KRP-010.

## 5. Executable baseline and owner-only verification

The current executable test status is **BLOCKED / NOT RUN**. See [Regression Baseline](REGRESSION_BASELINE_2026-12-08.md) for the exact reproducible command matrix.

- No local Windows checkout, worktree status, untracked-file list, Python virtualenv, Rust toolchain, Node installation, native device state or installed dependencies were exposed in this session.
- No local test command was executed. Test pass/fail counts remain unknown; zero commands were run in this session.
- GitHub Actions were not triggered. No quota was consumed.
- No claim is made about local changes, untracked assets, user-specific settings, hardware/device readiness, runtime startup, audio/camera behavior or Windows/WebView2 rendering.
- The owner must run the baseline commands on the supported Windows environment and append exact versions, logs and counts before KRP-005 can close.

## 6. Baseline maintenance rule

Any implementation task that changes architecture-critical ownership must record its resulting commit and affected file paths in its task evidence. Re-capture the branch HEAD and tree SHA before each new write; this report is a pinned historical snapshot, not a claim that the branch will remain unchanged. Never use GitHub's tracked tree to infer the state of the owner's local worktree.


---

# Source: `docs/REGRESSION_BASELINE_2026-12-08.md`

# Regression Baseline — 2026-12-08

## Status

**EXECUTED BASELINE CAPTURED — regressions and an interrupted suite are recorded.** KRP-005 is complete as a baseline-capture task. This status does not mean every regression gate passed.

- Repository: `alizesta/Kira`
- Branch: `new-main`
- Tested source commit: `2caec8ca01fa1822b814dd46a101569c36f4e608`
- Workflow commit/test harness: `2caec8ca01fa1822b814dd46a101569c36f4e608`
- Workflow run: [KRP-005 Windows Regression Baseline — run 4](https://github.com/alizesta/Kira/actions/runs/48087037809)
- Runner: GitHub Actions `windows-latest`, MSVC target `x86_64-pc-windows-msvc`
- Artifact: `krp005-windows-baseline-48087037809`, artifact ID `16178064848`; complete logs retained by GitHub Actions until 2027-01-07.
- Test commands were actually invoked. The Python process terminated with Windows status `0xC0000409` before unittest emitted its final summary; Rust compilation failed with three source errors. These failures are part of the baseline and must not be interpreted as green checks.
- No production source, schema, runtime behavior or dependency manifest was changed for this baseline. Changes for KRP-005 are limited to the workflow and this evidence/tracker.

## Exact runner environment

Recorded by the Windows runner before tests:

| Tool | Version / target |
|---|---|
| Python | 3.12.10 |
| pip | 26.3 |
| Node.js | v22.23.5 |
| npm | 10.9.9 |
| rustc | 1.100.1 (20ddd0171, 2026-11-25) |
| Cargo | 1.100.1 (3acc79c0c, 2026-11-05) |
| Rust host/target | `x86_64-pc-windows-msvc` |
| LLVM | 23.1.5 |
| Rust toolchain | `stable-x86_64-pc-windows-msvc` |

Python runtime and development requirements installation succeeded on the runner.

## Commands executed and results

All commands were run from the checked-out `new-main` source revision above.

| Area | Command | Result |
|---|---|---|
| Python full suite | `python -m unittest discover -s tests -t . -v` with `QT_QPA_PLATFORM=offscreen` | **INTERRUPTED / FAIL** — process exit `-1073740791` (`0xC0000409`); no final `Ran N tests` summary |
| Python ↔ UI bridge | `python -m pytest -q --disable-warnings --no-header tests/test_ui_bridge_dispatcher.py tests/test_ui_bridge_events.py tests/test_ui_bridge_protocol.py tests/test_ui_bridge_vision_adapter.py` | **PASS** — 34 passed in 0.43s |
| Bridge generated contracts | `python -m kira.ui_bridge.codegen --check` | **PASS** — exit code 0 |
| Rust workspace | `cargo test --workspace --locked` from `rust/` | **FAIL** — compilation stopped in `kse-supervisor` with three E0425 errors |
| ONNX dependency diagnostic | `cargo tree --locked -i ort-sys` | **PASS** — confirms `ort-sys → ort → kira-voice-ezafe-host` dependency path |
| Canonical UI dependencies | `npm ci` from `ui/` | **PASS** — 31 packages added, 0 vulnerabilities |
| Canonical UI typecheck | `npm run typecheck` from `ui/` | **PASS** — exit code 0 |
| Canonical UI build | `npm run build` from `ui/` | **PASS** — Vite 8.4.1 production build completed |
| UI spike dependencies | `npm ci` from `ui-spike/` | **PASS** — 24 packages added, 0 vulnerabilities |
| UI spike build | `npm run build` from `ui-spike/` | **PASS** — Vite production build completed |

### Python full-suite failure detail

The unittest process terminated while running `tests.test_motion_manager.MotionManagerTests.test_parallel_group_animates_multiple_properties`. The process exit code was `-1073740791` (`0xC0000409`), and the runner did not produce the normal final unittest summary. The captured output before termination contains:

- 1,416 tests reported `ok`
- 107 tests reported `FAIL`
- 138 tests reported `ERROR`
- 2 tests reported `skipped`

These are **partial-output counts only**, not the final suite totals. The entire log is preserved in the workflow artifact. The crash point and Windows status are recorded so a future rerun can determine whether the fatal exit reproduces.

### Rust workspace failure detail

`cargo test --workspace --locked` failed compiling `kse-supervisor`. The compiler reported three E0425 unresolved-name errors in `rust/kse-supervisor/src/deployment.rs`:

| Source line | Unresolved name |
|---|---|
| 853 | `ACTIVE_POINTER_MAGIC` |
| 887 | `ACTIVE_POINTER_MAGIC` |
| 903 | `ACTIVE_POINTER_MAGIC` |

The file declares `ACTIVE_VERSION_POINTER_MAGIC` near line 25, but these three uses refer to `ACTIVE_POINTER_MAGIC`. This is a source compile failure, not a missing Windows SDK or runner prerequisite. Seven additional compiler warnings were emitted. No production code was changed as part of this baseline task.

## Interpretation and handoff

KRP-005's deliverable is an executable, source-pinned regression baseline with exact environment details, real command outcomes and retained logs. That deliverable is now captured, so the task is complete even though the Python and Rust regression gates are red.

The outstanding defects are not silently waived:

1. Investigate the Windows fatal exit in the Python full suite and obtain a complete test summary on rerun.
2. Correct and test the three unresolved constant references in `kse-supervisor` in the owning Rust implementation task.
3. Keep the 34 focused Bridge tests, codegen check and both UI build/typecheck results as the passing comparison baseline.

The full regression failures must remain visible for later regression/fault-triage work. KRP-005 does not repair application defects and does not constitute target-machine visual, audio, GPU, WebView2 or hardware acceptance.

## Historical source-only inspection

The earlier source inventory and command matrix were prepared before a Windows runner was available. They are superseded by the executable evidence above. The initial isolated agent runner still had no local Kira checkout or Rust toolchain; that limitation did not prevent the GitHub-hosted Windows run from executing the baseline.


---

# Source: `docs/REGRESSION_BASELINE_LINUX_SUPPLEMENT_2026-12-08.md`

# Regression Baseline — Linux supplement (non-authoritative)

Supplements `REGRESSION_BASELINE_2026-12-08.md` (Windows run 4, authoritative). Run on an Ubuntu 24.04 agent runner, 2026-12-08, against `new-main` at about `9aeb204`. Rust 1.91.1, Python 3.12.3, PySide6 6.12.1 (offscreen), Node 22.23.5.

## Why it matters

The Windows Rust gate stopped at the `kse-supervisor` compile error, so no Rust test counts exist there. This run tested the other buildable crates:

`cargo test --locked --no-fail-fast -p kira-core -p kira-app -p kira-harness-core -p kira-emotional-engine -p kira-memory-engine` → **375 passed, 11 failed, 5 ignored.**

The 11 failures are all in `kira-emotional-engine` integration tests, where a backward-time input is accepted but the test expects an error (not clock-dependent):
- `aggregate_snapshot.rs`: 3
- `contracts.rs`: 4
- `self_awareness.rs`: 4

They are pre-existing, untouched, and must be triaged with the emotional-engine owner task.

## Other results (agree with the Windows run)

- Bridge: 34 passed; `codegen --check` exit 0.
- `ui/` and `ui-spike/`: `npm ci` and build pass; `ui/` typecheck passes.
- `kse-supervisor` fails with the same 3 E0425 errors.
- Python full suite (pytest, parallel): 3100 passed, 728 failed, 22 skipped, 23 collection errors. Most failures are missing native modules (`kira_emotional_engine` 173, `kira_harness_core` 76), not logic defects. The process did not crash on Linux.
- Not run: voice crates (`ort-sys` download blocked), fmt, clippy.


---

# Source: `docs/PROJECT_WORK_HISTORY_2026-12-04.md`

# Kira Work History and Verification Ledger — 2026-12-04

**Branch:** `new-main`  
**Purpose:** Preserve the previous Kira work plans and their recorded completion/verification states while the unified Harness tracker becomes the only active implementation plan.

> This is an index and status interpretation document. The dated archives below are the original evidence snapshots and must not be rewritten to make old work appear to be Harness work. An archived task marked complete is not automatically a Windows/runtime/test pass.

## 1. Active plan

- [Unified Harness Implementation Tracker](../PROJECT_TRACKER.md) — the only active implementation tracker. New work uses HNS IDs only.
- [Kira Harness Architecture — English](KIRA_HARNESS_ARCHITECTURE.md) · [Persian](KIRA_HARNESS_ARCHITECTURE_FA.md) — the one target architecture.
- [Architecture Master](ARCHITECTURE_MASTER.md) and [Module Ownership](MODULE_OWNERSHIP.md) — current source-derived ownership baseline, subordinate to the Harness target where execution ownership is concerned.

## 2. Preserved historical task archives

| Historical workstream | Original archive | Status recorded in the archive snapshot | What remains unproven |
|---|---|---|---|
| Self-Evolving Engine (KSE) | [KSE tracker archive, 2026-12-04](KSE_TRACKER_ARCHIVE_2026-12-04.md) | The archive retains the complete prior tracker, parent epics, all 27 decomposed subtasks, implementation notes, verification caveats and active claims. Its task status markers include 36 `[x]` entries and 2 `[~]` entries in that snapshot. KSE-14.3 was recorded as in progress under @Claude2; some parent epics were already decomposed into subtasks. | Many `[x]` entries mean source/contract/documentation work complete with owner verification pending. Tests often were authored but not executed; Windows sandbox, supervisor, updater, power-loss, GitHub token scope and runtime acceptance were not established by that archive. |
| Desktop UI and Voice Settings UI | [UI tracker archive, 2026-12-03](UI_TRACKER_ARCHIVE_2026-12-03.md) | The original UI task scopes, progress and handoffs are retained. The snapshot contains 13 `[x]` and 4 `[~]` status entries. UI Tasks 4, 5, 8 and 9 retain explicit owner runtime/visual/persistence/performance/cutover gates. | UI Task 9 did not authorize default Web cutover or legacy deletion. Windows rendering, visual parity, RTL, settings persistence and performance acceptance remain separate from code-completion markers. |
| Native Voice Runtime | [Voice runtime tracker archive, 2026-12-03](VOICE_RUNTIME_TRACKER_ARCHIVE_2026-12-03.md) | The complete voice tracker is retained, including Tasks 0, 0B, 1, 1B, 1C, 2–8 and the optional/gated 6B transport. Source/code work was marked complete in the archive. | Owner builds, lockfile resolution, PyO3 import, Python/Rust parity, device/hardware behavior, Windows packaging and latency measurements remain pending or were explicitly waived without a PASS claim (Voice Task 8). |

The counts above describe status markers in those exact snapshots; they are not counts of independently verified production capabilities and are not recalculated as work progresses.

## 3. Supporting implementation inventories and evidence

- [UI Inventory](UI_INVENTORY.md) — source-derived page, controller and UI ownership inventory.
- [UI Visual Specification](UI_VISUAL_SPEC.md) — source-derived visual values; not a screenshot or target-machine render acceptance.
- [Voice Stack Audit](../rust/VOICE_STACK_AUDIT.md) — source-derived audio ownership and migration map.
- [Voice Engine Spike](../rust/VOICE_ENGINE_SPIKE.md) — native engine, hosting, Windows and license decisions; executable probes remain owner-gated where stated.
- [Rust Architecture](../rust/ARCHITECTURE.md), [Memory Architecture](../rust/MEMORY_ARCHITECTURE.md) and [Python Bridge](../rust/PYTHON_BRIDGE.md) — domain and cross-language ownership references.
- [KSE capability architecture](KIRA_SELF_EVOLVING_ARCHITECTURE.md) — KSE domain capabilities, now executed as one Harness profile rather than a separate agent runtime.

## 4. Rules for interpreting historical completion

1. Preserve original archive wording and statuses. Correct an old status only by adding a dated, attributable evidence record; never silently rewrite history.
2. Distinguish **authored test**, **test actually executed**, **CI job with a real runner**, **Windows owner acceptance**, **hardware measurement**, and **user-approved cutover**.
3. A source diff, test file, merged commit, empty CI job or static inspection does not prove runtime success.
4. Historical KSE/UI/Voice task IDs are read-only references. Do not reopen them for new execution; create a small HNS task that names the relevant archive evidence and remaining migration/acceptance gate.
5. The Harness migration preserves already-built UI, Voice, Emotion, Memory, provider, vision and KSE capabilities. This is a transfer of execution ownership, not a feature deletion program.
6. Retire a legacy path only after call-site and persistent-data migration, parity evidence, rollback validation and owner acceptance.

## 5. Harness migration relationship

| Existing work | Harness treatment |
|---|---|
| KSE review, repair, self-edit, deployment and update | Retain domain rules, schemas, patch/validation evidence and supervisor boundary; move lifecycle, approvals, run budgets and checkpoints under the single Harness/RunStore. |
| UI shell, controllers, Settings and visual system | Retain presentation and device lifecycle; connect to one Run event/approval surface. UI is not a second runtime or policy authority. |
| Rust Voice runtime and bridges | Retain as the single voice/audio domain runtime and hardware owner. Harness coordinates user turns and cancellation through an adapter; it does not reimplement real-time audio. |
| Rust Memory and Emotional engines | Retain as the sole authoritative engines for their respective per-character domains. They are not replaced by RunStore. |
| ChatPersistence and settings | Retain transcript and settings ownership; RunStore stores execution state, not the whole application database. |

**Archive integrity:** the three historical tracker files listed above are preserved as snapshots. The active tracker is [`rust/PROJECT_TRACKER.md`](../PROJECT_TRACKER.md).


---

# Source: `docs/QA_TASKS_001_015_REGRESSION_REPORT.md`

# TASK 001–015 Regression Campaign

**Repository:** `alizesta/Kira`  
**Target:** `new-main`  
**Base SHA at campaign start:** `b54d092a330b6383ca4244320ffaeec9267db561`  
**Campaign branch:** `qa/audit-tasks-001-015`

## Scope

This campaign checks the merged implementation for TASK 001–014 and the architecture claims recorded by TASK 015. TASK 016 remains in its own PR/branch and is deliberately outside this change set.

The Windows workflow uses full `unittest discover` across the repository. The portable workflow is expanded to include the chat architecture boundary, lifecycle, organization, search and transfer suites that were not previously in its explicit regression command.

## Coverage added or restored

- `tests/test_app_architecture.py` — application boundary and shared EventBus.
- `tests/test_chat_conversation_lifecycle.py` — archive, restore, soft delete, group atomicity and permanent-delete authorization.
- `tests/test_chat_organization.py` — character ownership, metadata preservation, tag/folder operations, filters, events and validation.
- `tests/test_chat_search.py` — lifecycle status filtering and repository contract errors.
- `tests/test_chat_transfer.py` — global message-ID collision preview and `trashed` status acceptance.
- `tests/test_chat_persistence_contract.py` — atomic lifecycle batch rollback, message preservation, expected-status guard and foreign-key dependency refusal.

The Lifecycle tests were converted from pytest to unittest because the Windows full-suite job uses `python -m unittest discover` and does not install pytest.

## Static findings fixed

- Organization labels now reject control characters before whitespace normalization.
- Organization metadata rejects NaN and infinite floating-point values, keeping stored metadata JSON-compatible.
- Optional organization descriptions can be cleared using an empty value.

## Validation status

**Automated tests have not executed. No PASS result is claimed.**

GitHub Actions was triggered on the campaign PR, but both the Linux portable and Windows full-suite jobs repeatedly failed before runner allocation:
- Run `44026332580` (commit `4cb28c4884b3165cda9954e00d00288a9c6726a7`): `windows-full-suite` and `portable-regression` each had `runner_id=0`, empty runner name, `steps=[]`, and completed in approximately 1–2 seconds. Job logs returned `BlobNotFound`.
- Run `44026619704` (commit `6f1a8eb9f00e75b5350d878208669cd5f006b182`): both jobs repeated the same pre-step runner failure after retry.
- Run `44027280850` (commit `e222c390ef3ca4dd6a0537fd6ee4629cabfbfa18`): both jobs again failed before runner allocation.
- Run `44027851341` (current campaign commit `73d6037b2b25e18bfebff7919eab4030c1e10602`): both jobs failed on the first attempt and again after one retry. Latest job IDs: Windows `133852579329`, Linux `133852579192`; both reported `runner_id=0` and `steps=[]`.

This is a GitHub Actions runner-provisioning failure, not a failed test assertion. The tests added below are pending execution on a functioning runner. The local runtime does not contain an accessible repository checkout, so no local test/compile/import result is claimed.

## Known architecture debt retained

- TASK 015's audit notes that `kira/oldmain.py` / MainWindow still owns application policy beyond the target thin-shell architecture. This is a migration item, not a regression to expand during this test campaign.
- TASK 014 documents that bulk organization tag/folder changes are currently per-conversation operations, not one cross-conversation transaction. This campaign checks current behavior; it does not silently claim atomic bulk organization updates.
- GUI behaviour and actual Windows desktop interaction still require the Windows/offscreen suite and, where applicable, manual Windows 11 smoke checks.


---

# Source: `docs/ARCHITECTURE_IMPLEMENTATION_HANDOFF_2026-11-18.md`

# Kira Architecture Implementation Handoff — 2026-11-18

**Repository:** `alizesta/Kira`  
**Target branch:** `new-main`  
**Source baseline:** `e398ed518ef446600ef758288f1dca2803845d98`  
**Starting point:** `6aaa9ce3955dc0ebdf8429255819128e01ee5897`  
**Change range:** https://github.com/alizesta/Kira/compare/6aaa9ce3955dc0ebdf8429255819128e01ee5897...e398ed518ef446600ef758288f1dca2803845d98

## 1. Executive status

This change set completes the principal source-level application-policy extractions that were outstanding around TASK 017–020. It does **not** claim runtime acceptance. Python tests, imports, bytecode compilation and desktop startup have not been executed in an environment available to this implementation session.

| Scope | Source status on `new-main` | Verification boundary |
|---|---|---|
| TASK 016 | Historical architecture/static audit and roadmap retained | Documentation/static scope only |
| TASK 017 — Session Application Orchestration | `SessionApplicationService` and composition factory added and wired | Unit/wiring tests added; not executed |
| TASK 018 — Web Search Application Policy | Existing `WebSearchApplicationService` retained and expanded earlier in the branch; UI delegates planning/parsing/diagnostics/evidence | Focused tests exist; not executed |
| TASK 019 — Voice and Game Mode | Existing `VoiceApplicationService` and `GameModeApplicationService` boundaries retained; per-character voice override handling added to Voice service | Focused tests exist; not executed |
| TASK 020 — MainWindow Feature Dependency Boundaries | Nine feature support modules remain scoped; Provider/Vision/Coding Agent/Runtime Settings/Character policies now have service owners | Static import-name audit and wiring tests added; no Python import/compile run |

The original task definitions and their merged PR states are not rewritten by this handoff. This report documents the additional source-level delta on `new-main`.

A follow-up source fix on `new-main` also makes `ServiceModule.dispose()` unregister its DI service even when the service cleanup hook raises, with a dedicated regression test. Chat attachment fallback composition and the per-message attachment limit are exposed by `ChatApplicationService`; Chat UI no longer imports the low-level attachment module for those policies. The remaining MainWindow command/attachment work is UI sequencing and presentation, not an unowned payload-composition rule.

The selective ModuleManager audit found no justified additional registrations: policy-only services are stateless, while Voice/Vision worker lifetimes remain tied to UI adapters. The current resource-owning module registrations are retained.

A subsequent multi-character hardening pass moved ToolAgent turn caches, memos, results, cancellation, AccessManager intent/taint/grants and pending confirmations into per-character state. Tool plans carry their owner through the background execution context. WebIntel uses one persisted research store per character and a session-scoped cancellation facade; Web-capable ToolAgent calls are serialized so executor threads cannot observe another character's cancellation. Closing a drained Session releases ephemeral state and cached stores while retaining resumable task/research files. TaskStore retains the last five completed plans plus active plans independently for each character. Brain reply hints, turn counters and Reflection rate limits are isolated per character; the legacy Kira state file keeps its original location, while the Memory Writer cursor remains shared for the shared history stream. Chat UI passes the active character ID into prompt enrichment, after-turn reflection and Clear Chat reset. Focused regression tests were added in `tests/test_tool_agent_session_isolation.py`; they are source-level additions and are not described as executed.

## 2. Files and responsibilities added or changed

### Session application

- `kira/app/session_application.py`
- `kira/app/session_composition.py`
- `tests/test_session_application.py`

`SessionApplicationService` coordinates initial activation, conversation-ID binding through `ChatApplicationService`, Session state-event translation, profile-to-session synchronization, history restoration, pending-work checks and disposal. `SessionManager` remains the canonical runtime Session state machine. Qt view/timer/tab construction is supplied as a callback by the UI adapter; the service does not import Qt.

Production wiring was updated in:

- `kira/app/bootstrap.py`
- `kira/ui/main_window.py`
- `kira/ui/main_window_composition.py`
- `kira/ui/main_window_session.py`
- `kira/ui/main_window_runtime.py`
- `tests/test_chat_application_wiring.py`
- `.github/workflows/chat-session-lifecycle.yml`

### Provider and routing application policy

- `kira/app/provider_application.py`
- `tests/test_provider_application.py`

The service owns provider/API registry operations, route mutations, Ollama URL validation and client creation, router creation, and per-session router replacement. The router replacement method constructs all replacement routers before mutating Session references, avoiding a partial set if a factory fails.

Provider settings, lifecycle settings and voice settings UI adapters now call the service rather than directly invoking route/API policy modules or constructing the Ollama client.

### Vision application policy

- `kira/app/vision_application.py`
- `tests/test_vision_application.py`

The service owns capture eligibility, policy/cadence, busy-state admission, frame deduplication, result deduplication and latency statistics. Qt screen capture, timers, worker instances and result presentation remain in the UI adapter.

### Coding Agent application boundary

- `kira/app/coding_agent_application.py`
- `tests/test_coding_agent_application.py`

The service owns attachment-free turn interception, completion of the local Chat request after successful handoff, and stop delegation. The existing Coding Agent runtime is reused; it was not duplicated or replaced.

### Runtime settings application policy

- `kira/app/runtime_settings_application.py`
- `tests/test_runtime_settings_application.py`

The service owns propagation of settings to shared runtime consumers (ToolAgent, evidence memory and usage). Settings widgets and collection remain in the UI.

### Character profile and voice preferences

- `kira/services/character_service.py`
- `kira/services/mood_service.py`
- `kira/app/voice_application.py`
- `tests/test_character_profile_service.py`
- `tests/test_voice_application.py`

Character profile create/update/delete, character-scoped preference/resource normalization and personality trait/note updates are delegated to `CharacterProfileService`. `MoodStateService` exposes active-character trait updates. `VoiceApplicationService.apply_character_settings` applies only the allowed per-character voice overrides to a copy of shared settings, without mutating the base settings dictionary.

### UI dependency and CI audit

- `tests/test_application_policy_wiring.py` — source-level ownership assertions for Session, Provider, Vision, Coding Agent, Runtime Settings and Character/Voice policy.
- `tests/test_provider_application.py` — includes Ollama dialog client construction.
- `kira/ui/main_window_*_support.py` — nine scoped feature dependency modules remain in use.
- `kira/ui/main_window_composition.py`, `main_window_session.py`, `main_window_lifecycle.py`, `main_window_voice_settings.py` — stale imports of moved policy dependencies were removed.
- `.github/workflows/chat-session-lifecycle.yml` and `.github/workflows/kira-release.yml` — focused Qt-free tests and compile-file lists were updated.

## 3. Responsibilities intentionally retained in UI

The following remain UI/adapter responsibilities and were not moved into Qt-free services:

- QWidget construction and widget state.
- Qt signal connections and event-loop/timer integration.
- Worker and device object construction/lifetime.
- Dialog presentation and user confirmation.
- Screen capture and image transport to a Vision worker.
- Rendering chat messages, status and tool/agent progress.
- Adapting UI input values into service requests.

This is intentional separation, not evidence that those behaviors were ignored. Remaining non-UI command/attachment orchestration should only be extracted where a stable policy boundary exists.

## 4. Static checks performed

The GitHub source was inspected after changes. A static audit parsed the support-import clauses for all nine MainWindow mixins and the composition module and compared referenced imported symbol names against the corresponding support module source. At the last check, no imported symbol was missing from its paired support module.

The following checks were added to repository automation:

- Session service unit tests and Chat wiring assertions.
- Provider service tests (including route mutation, rollback, router replacement and Ollama client construction).
- Vision policy tests.
- Coding Agent handoff/stop tests.
- Runtime settings propagation tests.
- Character profile/preferences/personality tests.
- Voice override tests.
- Application policy wiring checks.
- Python `py_compile` file list includes the new services and wiring tests.

These are **checks configured**, not checks executed. The static source audit does not substitute for the Python interpreter's import resolution or execution.

## 5. CI execution blocker

GitHub Actions runs were created by the pushes to `new-main`, but the inspected jobs terminated before an actual runner was assigned. For example, the inspected Chat Session Lifecycle job reported:

- `runner_id = 0`
- `steps = []`
- no runner name
- job marked failed within seconds of creation

The job log endpoint returned `BlobNotFound`. This is not evidence that a test failed; it is evidence that the job did not begin executing steps. No test or compile pass can be inferred from these runs.

The reviewer should first obtain a working Actions runner or run the workflow commands in a Python 3.12 environment with the project's declared dependencies. Then inspect actual assertion, import, integration and GUI failures.

## 6. Reviewer checklist

Please review the change range above and specifically verify:

1. Python import and syntax correctness for all changed `kira/app`, `kira/services` and `kira/ui/main_window_*.py` modules.
2. Session factory construction in Bootstrap and the exact SessionManager/SessionApplicationService/ChatApplicationService lifecycle, including close/reopen, failed Session replacement, history restoration and shutdown disposal.
3. Session state event names/payloads and the absence of duplicate subscriptions or duplicate event publication.
4. Provider API wrapper signatures against the underlying `api_manager` functions, provider registry cleanup, route mutation rollback and router replacement behavior with live sessions.
5. Vision capture policy behavior for disabled Game Mode, disallowed profiles, busy Chat/provider, duplicate frames/results and worker errors.
6. Coding Agent behavior with and without attachments, with empty/no-op agents, request IDs and stop calls.
7. Runtime settings propagation ordering and failure behavior; confirm that shared settings are not partially applied unexpectedly.
8. Character profile behavior for built-in/custom profiles, deletion while a Session is active, unknown settings keys, resource normalization, voice overrides and personality notes.
9. Whether tests exercise production wiring rather than only checking source text; expand integration tests where the existing fakes do not represent actual contracts.
10. Full test discovery, compile checks, Windows/offscreen GUI behavior and a real application startup/shutdown cycle.

## 7. Known verification limit

This handoff is a source-level implementation report. It intentionally does not label TASK 017–020 runtime-verified or claim that the test suite passes. Any bug found in review should be corrected on `new-main` with a focused regression test and a fresh executable verification run.
