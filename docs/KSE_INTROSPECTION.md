# KSE-02 — Self-Introspection & Repository Intelligence

**Status:** Implementation complete — owner verification pending  
**Branch:** `new-main`  
**Implementation:** `kira/kse/introspection.py`  
**Depends on:** KSE-01 contracts

## Scope and relationship to existing tools

KSE-02 adds a repository-level metadata index. It does not replace `kira/tools/selfdiag.py`, which remains the existing bounded file tree/read/search surface, and it does not read runtime logs. Log inspection remains owned by the dedicated log reader. The new index is intended for deterministic symbol, dependency and module-ownership queries.

The service is not yet registered as a model-visible tool or wired into the application composition root. That integration is deliberately deferred until the read-only index contract and safety fixtures are complete.

## Snapshot contract

`SelfIntrospectionService` requires an explicit source revision and a repository root. Before and after scanning it verifies that:
- Git HEAD matches the supplied revision (full SHA or an unambiguous prefix of at least seven characters).
- The tracked working tree is clean.
- Git can enumerate the tracked file list.

If those checks fail, indexing stops. It never falls back to walking arbitrary files or assigning a commit revision to uncommitted source.

The index is deterministic for a fixed revision and indexed file content. The snapshot records:
- source revision and index version;
- per-file SHA-256, relative path, size and source category;
- parsed Python symbols/imports, Rust public symbols/imports, TypeScript/JavaScript exports/imports;
- package manifest dependency names, recognized entry-point markers and declared Python/Rust/Node runtime constraints where repository manifests state them;
- module ownership rows from `docs/MODULE_OWNERSHIP.md`;
- bounded scan diagnostics and a `complete` flag.

Cargo workspace members and shared dependencies are indexed from `Cargo.toml`; package dependency declarations are extracted from `package.json`, `pyproject.toml` and requirements files. Runtime queries use the installer’s explicit Python 3.11/3.12 constraint, `.python-version` / `pyproject.toml`, Cargo `rust-version` / Rust toolchain files and Node `engines` / `.node-version` when present. These are declared constraints, not proof of the interpreter currently running.\n\nThe snapshot identifier hashes the revision, index version, completeness state and sorted path/hash pairs. A query returns source revision, snapshot ID, evidence path, symbol/import line where available, and file hash. Freshness is `CURRENT`, `STALE` or `UNVERIFIED`; callers must supply the current revision to distinguish the first two. Query results also carry `evidence_status`: `FOUND`, `NOT_FOUND_COMPLETE` or `UNAVAILABLE_INCOMPLETE`. The latter prevents an empty result from an incomplete scan being presented as proof of absence. Manifest declarations without a stable source line report line `0` rather than inventing a line number.

## Privacy and resource controls

- Only Git-indexed files are considered. Untracked files are ignored.
- Private-data, cache, credential and secret-like paths are excluded before reading.
- Only source, documentation, selected package manifests and allowlisted configuration extensions are read. Arbitrary JSON, logs, databases, model files and binary artifacts are not indexed.
- Symlinks, Windows junctions/reparse points, path escapes, non-regular files and non-UTF-8 content are rejected or skipped with a diagnostic.
- Source text is parsed transiently; it is not retained in the index or query result. The index stores metadata, symbol/import names, line numbers and hashes only.
- File count, per-file bytes (including a bounded read), total bytes, tracked-list size and elapsed scan time are bounded. Parse and manifest failures mark the snapshot incomplete and their diagnostics survive incremental cache reuse.
- Git is invoked with fixed argument arrays, no shell, disabled terminal prompts and optional locks disabled. A dirty or moved source snapshot fails closed.
- Incremental reuse is in-memory and keyed by path plus content hash. No persistent index database or new dependency is introduced.

## Query modes

| Mode | Purpose | Evidence |
|---|---|---|
| `symbol` | Find symbol names and source paths | Path, symbol kind/name/line, revision and file hash |
| `dependency` | Find files importing a module/crate/package | Import name and source line (manifest entries use line 0) |
| `owner` | Find module ownership records | Ownership table row, source line, revision and file hash |
| `entry_point` | Find recognized application/package entry points | Path, marker, revision and file hash |
| `runtime` | Find declared runtime versions/constraints | Runtime, version constraint, manifest path/line, revision and file hash |

No hit is not proof that a behavior does not exist: unsupported languages, parse failures, excluded paths and incomplete snapshots must be reported as limitations. A snapshot with `complete=false` must never be presented as exhaustive.

## Remaining KSE-02 work

1. Add focused fixtures and unit-test source for traversal, symlinks/junctions, excluded paths, malformed source/manifests, dirty/stale revisions, scan limits and deterministic repeat indexing.
2. Review Python/Rust/UI import resolution and package-manifest coverage against the actual repository layout.
3. Add explicit version/entry-point ownership queries where the indexed repository metadata supports them.
4. Wire the service through a read-only KSE query facade only after the owner-facing capability and result contract is reviewed; do not grant file writes or process execution.
5. Update the tracker only after static review and owner-run verification caveats are recorded.
