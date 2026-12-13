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
