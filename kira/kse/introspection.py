"""Bounded, read-only repository intelligence for KSE-02.

The index stores metadata (paths, hashes, symbols and imports), never source
text. Only Git-indexed files are considered; no fallback walks untracked data.
"""
from __future__ import annotations

import ast
import hashlib
import json
import os
import re
import stat
import subprocess
import time
import tomllib
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path, PurePosixPath
from typing import Literal

INDEX_VERSION = "1"
MAX_TRACKED_LIST_BYTES = 8 * 1024 * 1024
DEFAULT_MAX_FILES = 20_000
DEFAULT_MAX_FILE_BYTES = 2 * 1024 * 1024
DEFAULT_MAX_TOTAL_BYTES = 128 * 1024 * 1024
DEFAULT_TIMEOUT_SECONDS = 20.0
SKIP_DIRS = frozenset({
    ".git", ".hg", ".svn", "__pycache__", ".venv", "venv", "env",
    "node_modules", ".mypy_cache", ".ruff_cache", ".pytest_cache",
    ".tox", ".nox", "site-packages", "dist", "build", "target",
    "coverage", ".coverage", ".idea", ".vscode",
})
PRIVATE_DIRS = frozenset({
    "data", "storage", "logs", "attachments", "backups", "backup_prev",
    "models", "downloads", "cache", "caches", "secrets", "credentials",
    "memory", "memories", "persona", "personas", "profile", "profiles",
    "session", "sessions", "conversation", "conversations", "user_data",
    "userdata", "user-data", "private", "snapshots", "exports",
    ".ssh", ".aws", ".azure", ".kube", ".docker", ".config",
})
SENSITIVE_NAME = re.compile(
    r"(?i)(?:\.pem$|\.key$|\.pfx$|\.p12$|\.ppk$|\.kdbx?$|\.keystore$|"
    r"\.jks$|\.gpg$|\.asc$|^id_(?:rsa|dsa|ecdsa|ed25519)|^\.env(?:\..*)?$|"
    r"^\.npmrc$|^\.netrc$|^\.git-credentials$|password|passwd|credential|"
    r"secret|api[-_ ]?key|private[-_ ]?key|seed[-_ ]?phrase|recovery[-_ ]?code)",
)
ALLOWED_SUFFIXES = frozenset({
    ".py", ".rs", ".toml", ".md", ".yaml", ".yml", ".ts", ".tsx",
    ".js", ".jsx", ".html", ".css", ".qss", ".bat", ".cmd", ".ps1",
})
SPECIAL_JSON = frozenset({"package.json", "tsconfig.json"})
SPECIAL_RUNTIME_FILES = frozenset({".python-version", ".node-version", "rust-toolchain", "rust-toolchain.toml"})
SPECIAL_TEXT = re.compile(r"^(?:requirements(?:[-_][a-z0-9_-]+)?\.txt|constraints(?:[-_][a-z0-9_-]+)?\.txt)$", re.I)
PY_SYMBOLS = (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)
RUST_SYMBOL = re.compile(r"\bpub(?:\([^)]*\))?\s+(?:async\s+)?(fn|struct|enum|trait|mod|type|const|static)\s+([A-Za-z_][A-Za-z0-9_]*)")
RUST_IMPORT = re.compile(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?use\s+([^;]+);")
JS_SYMBOL = re.compile(r"\bexport\s+(?:default\s+)?(?:async\s+)?(?:function|class|const|let|var|interface|type|enum)\s+([A-Za-z_$][\w$]*)")
JS_IMPORT = re.compile(r"""\bimport\s+(?:[^;]*?\s+from\s+)?["']([^"']+)["']""")
MANIFEST_NAMES = frozenset({
    "cargo.toml", "pyproject.toml", "package.json", "requirements.txt",
    "requirements-dev.txt", "requirements-test.txt", "constraints.txt",
})


class IntrospectionError(RuntimeError):
    """A safe, typed failure while collecting a repository snapshot."""


@dataclass(frozen=True)
class SymbolRef:
    name: str
    kind: str
    line: int


@dataclass(frozen=True)
class ImportRef:
    module: str
    line: int


@dataclass(frozen=True)
class RuntimeRef:
    runtime: str
    version: str
    source: str
    line: int


@dataclass(frozen=True)
class IndexedFile:
    path: str
    sha256: str
    size_bytes: int
    kind: str
    symbols: tuple[SymbolRef, ...] = ()
    imports: tuple[ImportRef, ...] = ()
    is_entry_point: bool = False
    runtime_versions: tuple[RuntimeRef, ...] = ()
    diagnostics: tuple[str, ...] = ()


@dataclass(frozen=True)
class OwnershipRef:
    task: str
    module: str
    public_api: str
    line: int


@dataclass(frozen=True)
class IndexSnapshot:
    snapshot_id: str
    source_revision: str
    index_version: str
    scanned_at: str
    files: tuple[IndexedFile, ...]
    ownership: tuple[OwnershipRef, ...]
    diagnostics: tuple[str, ...]
    complete: bool


@dataclass(frozen=True)
class QueryHit:
    path: str
    evidence: str
    source_revision: str
    sha256: str


@dataclass(frozen=True)
class IntrospectionResult:
    query: str
    mode: Literal["symbol", "dependency", "owner", "entry_point", "runtime"]
    source_revision: str
    snapshot_id: str
    hits: tuple[QueryHit, ...]
    complete: bool
    freshness: Literal["CURRENT", "STALE", "UNVERIFIED"]
    evidence_status: Literal["FOUND", "NOT_FOUND_COMPLETE", "UNAVAILABLE_INCOMPLETE"]


class SelfIntrospectionService:
    """Build and query a bounded index of tracked source and package metadata."""

    def __init__(
        self,
        repository_root: str | Path,
        source_revision: str,
        *,
        max_files: int = DEFAULT_MAX_FILES,
        max_file_bytes: int = DEFAULT_MAX_FILE_BYTES,
        max_total_bytes: int = DEFAULT_MAX_TOTAL_BYTES,
        timeout_seconds: float = DEFAULT_TIMEOUT_SECONDS,
    ) -> None:
        root = Path(repository_root).expanduser().resolve(strict=True)
        if not root.is_dir():
            raise IntrospectionError("Repository root is not a directory.")
        revision = str(source_revision or "").strip()
        if not revision or len(revision) > 128 or any(ord(ch) < 32 for ch in revision):
            raise IntrospectionError("A bounded source revision is required.")
        if not (1 <= max_files <= 100_000):
            raise ValueError("max_files is outside the supported bound.")
        if not (1 <= max_file_bytes <= 16 * 1024 * 1024):
            raise ValueError("max_file_bytes is outside the supported bound.")
        if not (1 <= max_total_bytes <= 1024 * 1024 * 1024):
            raise ValueError("max_total_bytes is outside the supported bound.")
        if not (0.1 <= timeout_seconds <= 120):
            raise ValueError("timeout_seconds is outside the supported bound.")
        self.root = root
        self.source_revision = revision
        self.max_files = max_files
        self.max_file_bytes = max_file_bytes
        self.max_total_bytes = max_total_bytes
        self.timeout_seconds = timeout_seconds
        self._previous: dict[str, IndexedFile] = {}
        self._snapshot: IndexSnapshot | None = None

    def build_index(self, *, force: bool = False) -> IndexSnapshot:
        started = time.monotonic()
        self._verify_source_snapshot()
        tracked = self._tracked_paths()
        diagnostics: list[str] = []
        indexed: list[IndexedFile] = []
        ownership: list[OwnershipRef] = []
        previous = {} if force else self._previous
        total_bytes = 0
        complete = True

        for rel in tracked:
            if time.monotonic() - started > self.timeout_seconds:
                diagnostics.append("SCAN_DEADLINE_EXCEEDED")
                complete = False
                break
            if not self._allowed_path(rel):
                continue
            if len(indexed) >= self.max_files:
                diagnostics.append("MAX_FILES_REACHED")
                complete = False
                break
            try:
                path = self._safe_file(rel)
                size = path.stat().st_size
            except (OSError, ValueError, IntrospectionError):
                diagnostics.append(f"UNREADABLE_OR_UNSAFE:{rel}")
                complete = False
                continue
            if size > self.max_file_bytes:
                diagnostics.append(f"FILE_TOO_LARGE:{rel}")
                complete = False
                continue
            if total_bytes + size > self.max_total_bytes:
                diagnostics.append("MAX_TOTAL_BYTES_REACHED")
                complete = False
                break
            try:
                with path.open("rb") as stream:
                    raw = stream.read(self.max_file_bytes + 1)
            except OSError:
                diagnostics.append(f"READ_FAILED:{rel}")
                complete = False
                continue
            if len(raw) > self.max_file_bytes:
                diagnostics.append(f"FILE_TOO_LARGE:{rel}")
                complete = False
                continue
            if total_bytes + len(raw) > self.max_total_bytes:
                diagnostics.append("MAX_TOTAL_BYTES_REACHED")
                complete = False
                break
            total_bytes += len(raw)
            digest = hashlib.sha256(raw).hexdigest()
            cached = previous.get(rel)
            if cached is not None and cached.sha256 == digest:
                entry = cached
                file_diags = list(entry.diagnostics)
                if rel == "docs/MODULE_OWNERSHIP.md":
                    ownership.extend(self._parse_ownership(raw.decode("utf-8", "replace")))
            else:
                entry, file_diags, ownership_rows = self._index_file(rel, raw, digest)
                ownership.extend(ownership_rows)
            diagnostics.extend(file_diags)
            if file_diags:
                complete = False
            indexed.append(entry)

        self._verify_source_snapshot()
        indexed.sort(key=lambda item: item.path)
        ownership.sort(key=lambda item: (item.task, item.module, item.line))
        manifest = "\n".join(f"{item.path}\0{item.sha256}" for item in indexed)
        state = "complete" if complete else "incomplete"
        snapshot_id = hashlib.sha256(
            f"{INDEX_VERSION}\0{self.source_revision}\0{state}\0{manifest}".encode("utf-8")
        ).hexdigest()
        snapshot = IndexSnapshot(
            snapshot_id=snapshot_id,
            source_revision=self.source_revision,
            index_version=INDEX_VERSION,
            scanned_at=datetime.now(timezone.utc).isoformat(timespec="seconds"),
            files=tuple(indexed),
            ownership=tuple(ownership),
            diagnostics=tuple(diagnostics),
            complete=complete,
        )
        self._previous = {item.path: item for item in indexed}
        self._snapshot = snapshot
        return snapshot

    def query(
        self, query: str, *, mode: Literal["symbol", "dependency", "owner", "entry_point", "runtime"] = "symbol",
        limit: int = 25, current_revision: str | None = None,
    ) -> IntrospectionResult:
        snapshot = self._snapshot or self.build_index()
        term = str(query or "").strip().casefold()
        if len(term) < 2:
            raise ValueError("Query must contain at least two characters.")
        if len(term) > 256:
            raise ValueError("Query must not exceed 256 characters.")
        if not (1 <= limit <= 100):
            raise ValueError("limit must be between 1 and 100.")
        hits: list[QueryHit] = []

        if mode == "symbol":
            for entry in snapshot.files:
                path_match = term in entry.path.casefold()
                symbol_matches = [symbol for symbol in entry.symbols if term in symbol.name.casefold()]
                if path_match:
                    hits.append(QueryHit(entry.path, "tracked_file", snapshot.source_revision, entry.sha256))
                    if len(hits) >= limit:
                        break
                for symbol in symbol_matches:
                    hits.append(QueryHit(entry.path, f"{symbol.kind}:{symbol.name}:{symbol.line}", snapshot.source_revision, entry.sha256))
                    if len(hits) >= limit:
                        break
                if len(hits) >= limit:
                    break
        elif mode == "entry_point":
            for entry in snapshot.files:
                if entry.is_entry_point and (term in entry.path.casefold() or term in Path(entry.path).name.casefold()):
                    hits.append(QueryHit(entry.path, "recognized_entry_point", snapshot.source_revision, entry.sha256))
                    if len(hits) >= limit:
                        break
        elif mode == "runtime":
            for entry in snapshot.files:
                for runtime in entry.runtime_versions:
                    if term in runtime.runtime.casefold() or term in runtime.version.casefold():
                        evidence = "{}:{}:line:{}".format(runtime.runtime, runtime.version, runtime.line)
                        hits.append(QueryHit(entry.path, evidence, snapshot.source_revision, entry.sha256))
                        if len(hits) >= limit:
                            break
                if len(hits) >= limit:
                    break
        elif mode == "dependency":
            target = term.replace(".", "/").strip("/")
            for entry in snapshot.files:
                matches = [
                    item for item in entry.imports
                    if term in item.module.casefold()
                    or target in item.module.casefold().replace(".", "/")
                ]
                if matches:
                    evidence = ",".join(f"{item.module}:{item.line}" for item in matches)[:512]
                    hits.append(QueryHit(entry.path, "imports:" + evidence, snapshot.source_revision, entry.sha256))
                    if len(hits) >= limit:
                        break
        elif mode == "owner":
            for row in snapshot.ownership:
                haystack = f"{row.task} {row.module} {row.public_api}".casefold()
                if term in haystack:
                    entry = next((f for f in snapshot.files if f.path == "docs/MODULE_OWNERSHIP.md"), None)
                    if entry:
                        hits.append(QueryHit(entry.path, f"task:{row.task}; module:{row.module}; api:{row.public_api}; line:{row.line}", snapshot.source_revision, entry.sha256))
                    if len(hits) >= limit:
                        break
        else:
            raise ValueError("mode must be symbol, dependency, owner, entry_point or runtime.")

        freshness = "UNVERIFIED" if current_revision is None else ("CURRENT" if current_revision == snapshot.source_revision else "STALE")
        evidence_status = "FOUND" if hits else ("NOT_FOUND_COMPLETE" if snapshot.complete else "UNAVAILABLE_INCOMPLETE")
        return IntrospectionResult(term, mode, snapshot.source_revision, snapshot.snapshot_id, tuple(hits), snapshot.complete, freshness, evidence_status)

    @staticmethod
    def read_head(repository_root: str | Path, timeout_seconds: float = DEFAULT_TIMEOUT_SECONDS) -> str:
        root = Path(repository_root).expanduser().resolve(strict=True)
        env = {
            "PATH": os.environ.get("PATH", ""),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_OPTIONAL_LOCKS": "0",
            "GIT_TERMINAL_PROMPT": "0",
        }
        for key in ("SYSTEMROOT", "WINDIR", "HOME", "USERPROFILE"):
            if os.environ.get(key):
                env[key] = os.environ[key]
        try:
            result = subprocess.run(
                ["git", "rev-parse", "--verify", "HEAD"],
                cwd=root, env=env, stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                timeout=timeout_seconds, check=False, shell=False,
            )
        except (OSError, subprocess.TimeoutExpired) as exc:
            raise IntrospectionError("Unable to read the installed Git revision.") from exc
        revision = result.stdout.decode("ascii", "strict").strip().lower()
        if result.returncode != 0 or not re.fullmatch(r"[0-9a-f]{40}", revision):
            raise IntrospectionError("Installed source does not expose a valid Git HEAD.")
        return revision

    def _verify_source_snapshot(self) -> None:
        env = {
            "PATH": os.environ.get("PATH", ""),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_OPTIONAL_LOCKS": "0",
            "GIT_TERMINAL_PROMPT": "0",
        }
        for key in ("SYSTEMROOT", "WINDIR", "HOME", "USERPROFILE"):
            if os.environ.get(key):
                env[key] = os.environ[key]
        try:
            head = subprocess.run(
                ["git", "rev-parse", "--verify", "HEAD"],
                cwd=self.root, env=env, stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                timeout=self.timeout_seconds, check=False, shell=False,
            )
            status = subprocess.run(
                ["git", "status", "--porcelain", "--untracked-files=no"],
                cwd=self.root, env=env, stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                timeout=self.timeout_seconds, check=False, shell=False,
            )
        except (OSError, subprocess.TimeoutExpired) as exc:
            raise IntrospectionError("Unable to verify the repository revision safely.") from exc
        if head.returncode != 0 or status.returncode != 0:
            raise IntrospectionError("Git could not verify the requested source snapshot.")
        head_sha = head.stdout.decode("ascii", "strict").strip().lower()
        requested = self.source_revision.lower()
        if len(requested) < 7 or not head_sha.startswith(requested):
            raise IntrospectionError("Requested source revision does not match the checked-out HEAD.")
        if status.stdout:
            raise IntrospectionError("Tracked working-tree changes exist; refusing to label mutable files with a commit revision.")

    def _tracked_paths(self) -> list[str]:
        env = {
            "PATH": os.environ.get("PATH", ""),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_OPTIONAL_LOCKS": "0",
            "GIT_TERMINAL_PROMPT": "0",
        }
        for key in ("SYSTEMROOT", "WINDIR", "HOME", "USERPROFILE"):
            if os.environ.get(key):
                env[key] = os.environ[key]
        try:
            result = subprocess.run(
                ["git", "-c", "core.fsmonitor=false", "ls-files", "--cached", "-z"],
                cwd=self.root,
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                timeout=self.timeout_seconds,
                check=False,
                shell=False,
            )
        except (OSError, subprocess.TimeoutExpired) as exc:
            raise IntrospectionError("Unable to obtain the tracked-file list within the configured bound.") from exc
        if result.returncode != 0:
            raise IntrospectionError("Git could not enumerate tracked files; refusing an untracked filesystem scan.")
        if len(result.stdout) > MAX_TRACKED_LIST_BYTES:
            raise IntrospectionError("Tracked-file listing exceeds the configured safety ceiling.")
        paths = {os.fsdecode(part) for part in result.stdout.split(b"\0") if part}
        return sorted(paths, key=lambda value: value.casefold())

    def _allowed_path(self, rel: str) -> bool:
        pure = PurePosixPath(rel.replace("\\", "/"))
        if pure.is_absolute() or not pure.parts or any(part in ("", ".", "..") for part in pure.parts):
            return False
        parts = [part.casefold() for part in pure.parts]
        if any(part in SKIP_DIRS or part in PRIVATE_DIRS for part in parts[:-1]):
            return False
        if any(SENSITIVE_NAME.search(part) for part in parts):
            return False
        name = parts[-1]
        suffix = Path(name).suffix
        if name in SPECIAL_RUNTIME_FILES:
            return True
        if suffix == ".json":
            return name in SPECIAL_JSON or name.endswith(".schema.json")
        if suffix == ".txt":
            return bool(SPECIAL_TEXT.match(name))
        return suffix in ALLOWED_SUFFIXES

    @staticmethod
    def _is_link_or_junction(path: Path) -> bool:
        if path.is_symlink():
            return True
        is_junction = getattr(path, "is_junction", None)
        if callable(is_junction) and is_junction():
            return True
        attributes = getattr(path.lstat(), "st_file_attributes", 0)
        reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
        return bool(reparse_flag and attributes & reparse_flag)
    def _safe_file(self, rel: str) -> Path:
        current = self.root
        for part in PurePosixPath(rel.replace("\\", "/")).parts:
            current = current / part
            try:
                if self._is_link_or_junction(current):
                    raise IntrospectionError("Symbolic links and junctions are not indexed.")
            except OSError as exc:
                raise IntrospectionError("Unable to inspect path components.") from exc
        resolved = current.resolve(strict=True)
        try:
            resolved.relative_to(self.root)
        except ValueError as exc:
            raise IntrospectionError("Tracked path escapes the repository root.") from exc
        if not resolved.is_file():
            raise IntrospectionError("Only regular tracked files can be indexed.")
        return resolved

    def _index_file(self, rel: str, raw: bytes, digest: str) -> tuple[IndexedFile, list[str], list[OwnershipRef]]:
        diagnostics: list[str] = []
        ownership: list[OwnershipRef] = []
        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError:
            return IndexedFile(rel, digest, len(raw), "binary_or_non_utf8", diagnostics=("NON_UTF8_SKIPPED:" + rel,)), ["NON_UTF8_SKIPPED:" + rel], ownership

        symbols: list[SymbolRef] = []
        imports: list[ImportRef] = []
        suffix = Path(rel).suffix.casefold()
        name = Path(rel).name.casefold()
        kind = self._file_kind(rel)
        runtime_versions = self._runtime_versions(rel, text)

        if suffix == ".py":
            try:
                tree = ast.parse(text, filename=rel)
            except (SyntaxError, ValueError) as exc:
                diagnostics.append(f"PYTHON_PARSE_FAILED:{rel}:{getattr(exc, 'lineno', 0) or 0}")
            else:
                for node in ast.walk(tree):
                    if isinstance(node, PY_SYMBOLS):
                        symbols.append(SymbolRef(node.name, type(node).__name__.lower(), node.lineno))
                    elif isinstance(node, ast.Import):
                        imports.extend(ImportRef(alias.name, node.lineno) for alias in node.names)
                    elif isinstance(node, ast.ImportFrom):
                        imports.append(ImportRef("." * node.level + (node.module or ""), node.lineno))
        elif suffix == ".rs":
            symbols.extend(SymbolRef(match.group(2), match.group(1), text.count("\n", 0, match.start()) + 1) for match in RUST_SYMBOL.finditer(text))
            imports.extend(ImportRef(match.group(1).strip(), text.count("\n", 0, match.start()) + 1) for match in RUST_IMPORT.finditer(text))
        elif suffix in {".ts", ".tsx", ".js", ".jsx"}:
            symbols.extend(SymbolRef(match.group(1), "export", text.count("\n", 0, match.start()) + 1) for match in JS_SYMBOL.finditer(text))
            imports.extend(ImportRef(match.group(1), text.count("\n", 0, match.start()) + 1) for match in JS_IMPORT.finditer(text))
        elif name == "module_ownership.md":
            ownership.extend(self._parse_ownership(text))

        if name in MANIFEST_NAMES or name in SPECIAL_JSON or (suffix == ".txt" and SPECIAL_TEXT.match(name)):
            try:
                imports.extend(ImportRef(dependency, 0) for dependency in self._manifest_dependencies(name, text))
            except (ValueError, TypeError, tomllib.TOMLDecodeError, json.JSONDecodeError):
                diagnostics.append(f"MANIFEST_PARSE_FAILED:{rel}")

        return IndexedFile(
            path=rel,
            sha256=digest,
            size_bytes=len(raw),
            kind=kind,
            symbols=tuple(sorted(set(symbols), key=lambda s: (s.name.casefold(), s.line, s.kind))),
            imports=tuple(sorted(set(imports), key=lambda item: (item.module.casefold(), item.line))),
            is_entry_point=self._is_entry_point(rel),
            runtime_versions=tuple(runtime_versions),
            diagnostics=tuple(diagnostics),
        ), diagnostics, ownership

    @staticmethod
    def _is_entry_point(rel: str) -> bool:
        name = Path(rel).name.casefold()
        return name in {
            "main.py", "__main__.py", "main.rs", "index.ts",
            "index.tsx", "index.js", "index.jsx", "start_kira.bat",
            "install.bat", "update_kira.bat",
        } or name.startswith(("vite.config.", "webpack.config."))

    @staticmethod
    def _runtime_versions(rel: str, text: str) -> list[RuntimeRef]:
        name = Path(rel).name.casefold()
        found: list[RuntimeRef] = []
        if name in {"install.bat", "install.cmd"}:
            for line_number, line in enumerate(text.splitlines(), 1):
                match = re.search(r"(?i)Python\s+(3\.\d+)\s*/\s*(3\.\d+)", line)
                if match:
                    found.append(RuntimeRef("python", f"{match.group(1)}-{match.group(2)}", rel, line_number))
        elif name == ".python-version":
            version = text.strip().splitlines()[0].strip() if text.strip() else ""
            if re.fullmatch(r"3\.\d+(?:\.\d+)?", version):
                found.append(RuntimeRef("python", version, rel, 0))
        elif name == ".node-version":
            version = text.strip().splitlines()[0].strip() if text.strip() else ""
            if re.fullmatch(r"v?\d+(?:\.\d+){0,2}", version):
                found.append(RuntimeRef("node", version.lstrip("v"), rel, 1))
        elif name == "rust-toolchain.toml":
            try:
                channel = tomllib.loads(text).get("toolchain", {}).get("channel", "")
            except (tomllib.TOMLDecodeError, AttributeError):
                channel = ""
            if isinstance(channel, str) and re.fullmatch(r"(?:stable|beta|nightly|\d+\.\d+(?:\.\d+)?)(?:-[A-Za-z0-9.-]+)?", channel):
                found.append(RuntimeRef("rust", channel, rel, 0))
        elif name == "rust-toolchain":
            channel = text.strip().splitlines()[0].strip() if text.strip() else ""
            if re.fullmatch(r"(?:stable|beta|nightly|\d+\.\d+(?:\.\d+)?)(?:-[A-Za-z0-9.-]+)?", channel):
                found.append(RuntimeRef("rust", channel, rel, 1))
        elif name == "cargo.toml":
            try:
                data = tomllib.loads(text)
            except tomllib.TOMLDecodeError:
                return found
            package = data.get("package") or {}
            workspace_package = (data.get("workspace") or {}).get("package") or {}
            version = package.get("rust-version") or workspace_package.get("rust-version")
            if isinstance(version, str):
                found.append(RuntimeRef("rust", version, rel, 0))
        elif name == "package.json":
            try:
                engines = json.loads(text).get("engines") or {}
            except (ValueError, TypeError):
                return found
            version = engines.get("node")
            if isinstance(version, str) and len(version) <= 80:
                found.append(RuntimeRef("node", version, rel, 0))
        elif name == "pyproject.toml":
            try:
                project = tomllib.loads(text).get("project") or {}
            except tomllib.TOMLDecodeError:
                return found
            version = project.get("requires-python")
            if isinstance(version, str) and len(version) <= 80:
                found.append(RuntimeRef("python", version, rel, 1))
        return found

    @staticmethod
    def _file_kind(rel: str) -> str:
        name = Path(rel).name.casefold()
        suffix = Path(rel).suffix.casefold()
        if name in SPECIAL_RUNTIME_FILES:
            return "runtime_manifest"
        if name in MANIFEST_NAMES or name in SPECIAL_JSON or (suffix == ".txt" and SPECIAL_TEXT.match(name)):
            return "package_manifest"
        if suffix == ".py":
            return "python_source"
        if suffix == ".rs":
            return "rust_source"
        if suffix in {".ts", ".tsx", ".js", ".jsx", ".html", ".css", ".qss"}:
            return "ui_or_web_source"
        if suffix in {".md", ".yaml", ".yml"}:
            return "documentation_or_config"
        if suffix in {".bat", ".cmd", ".ps1"}:
            return "entry_or_maintenance_script"
        return "metadata"

    @staticmethod
    def _manifest_dependencies(name: str, text: str) -> list[str]:
        if name == "package.json":
            data = json.loads(text)
            deps = set((data.get("dependencies") or {}).keys())
            deps.update((data.get("devDependencies") or {}).keys())
            return sorted(str(item) for item in deps)
        if name.endswith(".toml"):
            data = tomllib.loads(text)
            if name == "cargo.toml":
                deps: set[str] = set()
                for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                    deps.update((data.get(section) or {}).keys())
                for target in (data.get("target") or {}).values():
                    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                        deps.update((target.get(section) or {}).keys())
                workspace = data.get("workspace") or {}
                deps.update((workspace.get("dependencies") or {}).keys())
                deps.update("workspace-member:" + str(member) for member in workspace.get("members", []))
                package = data.get("package") or {}
                if package.get("name"):
                    deps.add(str(package["name"]))
                return sorted(str(item) for item in deps)
            project = data.get("project") or {}
            return sorted(str(item).split("[", 1)[0].strip() for item in project.get("dependencies", []))
        if name.endswith(".txt"):
            found = set()
            for line in text.splitlines():
                line = line.strip()
                if not line or line.startswith(("#", "-")):
                    continue
                match = re.match(r"([A-Za-z0-9_.-]+)", line)
                if match:
                    found.add(match.group(1))
            return sorted(found)
        return []

    @staticmethod
    def _parse_ownership(text: str) -> list[OwnershipRef]:
        rows: list[OwnershipRef] = []
        for line_number, line in enumerate(text.splitlines(), 1):
            if not line.lstrip().startswith("|"):
                continue
            cells = [cell.strip().strip("`") for cell in line.strip().strip("|").split("|")]
            if len(cells) < 4 or cells[0].casefold() in {"task", "---"} or set(cells[0]) <= {"-", ":"}:
                continue
            task, module, api = cells[0], cells[1], cells[2]
            if task and module and not set(task) <= {"-", ":"}:
                rows.append(OwnershipRef(task[:32], module[:512], api[:512], line_number))
        return rows


__all__ = [
    "ImportRef", "IndexSnapshot", "IndexedFile", "IntrospectionError", "IntrospectionResult", "RuntimeRef",
    "OwnershipRef", "QueryHit", "SelfIntrospectionService", "SymbolRef",
]
