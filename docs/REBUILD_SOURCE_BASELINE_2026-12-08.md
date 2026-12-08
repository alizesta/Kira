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
