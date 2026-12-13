# Dependency-direction check (OPT-009)

Release-gate command (stdlib Python 3, no network, no GitHub Actions). `build_kira.bat` now runs both commands before `npm ci`/Tauri compilation and stops on any checker or fixture failure:

```
python scripts/check_dependency_direction.py        # exit 0 clean, 1 violations, 2 could not run
python -m unittest scripts/tests/test_check_dependency_direction.py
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
