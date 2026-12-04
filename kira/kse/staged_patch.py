"""Bounded patch preparation inside a caller-provisioned staging worktree.

The service never writes to the live repository and never executes generated code.
The KSE-04 supervisor remains responsible for creating and protecting the worktree.
"""
from __future__ import annotations

import ast
import difflib
import hashlib
import json
import os
import re
import stat
import tomllib
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path, PurePosixPath
from typing import Mapping

from .change_planner import SelfChangePlan, SelfChangePlanner
from .introspection import IndexSnapshot

_SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
_REVISION_RE = re.compile(r"^[0-9a-fA-F]{7,64}$")
_HUNK_RE = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")
_MAX_PATH_BYTES = 1024
_MAX_FILE_BYTES = 2 * 1024 * 1024
_MAX_TOTAL_BYTES = 16 * 1024 * 1024
_MAX_PATCH_BYTES = 32 * 1024 * 1024
_MAX_FILES = 64
_PROTECTED_SEGMENTS = frozenset({
    ".git", ".hg", ".svn", ".github", "data", "storage", "logs",
    "attachments", "backups", "models", "downloads", "cache", "caches",
    "secrets", "credentials", "memory", "memories", "persona", "personas",
    "profile", "profiles", "sessions", "conversations", "private", ".ssh",
    ".aws", ".azure", ".kube", ".docker", ".config", "user_data", "userdata",
    "user-data", "snapshots", "exports",
})
_SENSITIVE_NAME = re.compile(
    r"(?i)(?:^\.env(?:\..*)?$|\.pem$|\.key$|\.pfx$|\.p12$|\.kdbx?$|"
    r"\.keystore$|\.jks$|\.gpg$|\.asc$|^id_(?:rsa|dsa|ecdsa|ed25519)$|"
    r"password|passwd|credential|secret|api[-_]?key|private[-_]?key|seed[-_]?phrase)"
)
_WINDOWS_RESERVED = re.compile(r"(?i)^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\..*)?$")


class StagedPatchError(RuntimeError):
    """A safe, typed failure while preparing or verifying a staged patch."""


@dataclass(frozen=True)
class PatchFileRecord:
    path: str
    operation: str
    base_blob_sha: str | None
    new_blob_sha: str | None
    diff_sha256: str

    def to_dict(self) -> dict[str, object]:
        result: dict[str, object] = {
            "path": self.path,
            "operation": self.operation,
            "diff_sha256": self.diff_sha256,
        }
        if self.base_blob_sha is not None:
            result["base_blob_sha"] = self.base_blob_sha
        if self.new_blob_sha is not None:
            result["new_blob_sha"] = self.new_blob_sha
        return result


@dataclass(frozen=True)
class PatchManifestRecord:
    schema_version: str
    patch_id: str
    base_revision: str
    head_revision: str
    files: tuple[PatchFileRecord, ...]
    patch_sha256: str
    protected_paths_touched: tuple[str, ...]
    created_at: str
    correlation_id: str

    def to_dict(self) -> dict[str, object]:
        return {
            "schema_version": self.schema_version,
            "patch_id": self.patch_id,
            "base_revision": self.base_revision,
            # No Git commit exists yet. KSE-12 replaces this with the committed
            # revision; until then the candidate is explicitly based on base_revision.
            "head_revision": self.head_revision,
            "files": [item.to_dict() for item in self.files],
            "patch_sha256": self.patch_sha256,
            "protected_paths_touched": list(self.protected_paths_touched),
            "created_at": self.created_at,
            "correlation_id": self.correlation_id,
        }


@dataclass(frozen=True)
class StagedPatchArtifact:
    manifest: PatchManifestRecord
    unified_diff: str
    diff_preview: str
    export_path: str
    manifest_path: str
    staged_files: tuple[str, ...]

    @property
    def patch_sha256(self) -> str:
        return self.manifest.patch_sha256


class StagedPatchService:
    """Create reviewable, hash-bound patch artifacts in a dedicated Git worktree."""

    def __init__(
        self,
        planner: SelfChangePlanner | None = None,
        *,
        max_files: int = _MAX_FILES,
        max_file_bytes: int = _MAX_FILE_BYTES,
        max_total_bytes: int = _MAX_TOTAL_BYTES,
        max_patch_bytes: int = _MAX_PATCH_BYTES,
    ) -> None:
        if not 1 <= max_files <= 256:
            raise ValueError("max_files must be between 1 and 256.")
        if not 1 <= max_file_bytes <= 16 * 1024 * 1024:
            raise ValueError("max_file_bytes is outside the supported bound.")
        if not 1 <= max_total_bytes <= 128 * 1024 * 1024:
            raise ValueError("max_total_bytes is outside the supported bound.")
        if not 1 <= max_patch_bytes <= 64 * 1024 * 1024:
            raise ValueError("max_patch_bytes is outside the supported bound.")
        self.planner = planner or SelfChangePlanner()
        self.max_files = max_files
        self.max_file_bytes = max_file_bytes
        self.max_total_bytes = max_total_bytes
        self.max_patch_bytes = max_patch_bytes

    def prepare_patch(
        self,
        plan: SelfChangePlan,
        snapshot: IndexSnapshot,
        changes: Mapping[str, str | None],
        *,
        repository_root: str | Path,
        staging_worktree: str | Path,
        current_revision: str,
        staging_revision: str,
        correlation_id: str | None = None,
    ) -> StagedPatchArtifact:
        """Validate changes, create a preview, and write only below staging_worktree."""
        self.planner.validate_plan(plan, snapshot, current_revision=current_revision)
        if not _REVISION_RE.fullmatch(staging_revision or "") or staging_revision != plan.base_revision:
            raise StagedPatchError("Staging worktree revision does not match the pinned plan revision.")
        if not isinstance(changes, Mapping) or not changes or len(changes) > self.max_files:
            raise StagedPatchError("Changes must be a bounded, non-empty mapping.")
        if len(changes) > len(plan.path_operations):
            raise StagedPatchError("Patch contains more files than the plan authorizes.")

        source_root = self._trusted_directory(repository_root, "repository")
        stage_root = self._trusted_directory(staging_worktree, "staging worktree")
        if source_root == stage_root or self._is_relative_to(stage_root, source_root):
            raise StagedPatchError("Staging worktree must be outside the live repository.")
        if self._is_relative_to(source_root, stage_root):
            raise StagedPatchError("Repository root must not be inside the staging worktree.")
        marker = stage_root / ".git"
        if self._is_link_or_junction(marker) or not (marker.is_file() or marker.is_dir()):
            raise StagedPatchError("A caller-provisioned Git worktree is required.")
        if marker.is_dir() and not (marker / "HEAD").is_file():
            raise StagedPatchError("Git metadata marker is malformed.")
        if marker.is_file():
            try:
                marker_text = marker.read_text(encoding="utf-8").strip()
            except (OSError, UnicodeError) as exc:
                raise StagedPatchError("Unable to read the Git worktree marker.") from exc
            if not marker_text.startswith("gitdir: ") or not marker_text[8:].strip():
                raise StagedPatchError("Git worktree marker is malformed.")

        if correlation_id is not None and (
            not isinstance(correlation_id, str)
            or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", correlation_id)
        ):
            raise StagedPatchError("Correlation identifier is invalid.")

        authorized = {item.path: item.operation for item in plan.path_operations}
        indexed = {item.path: item for item in snapshot.files}
        normalized: dict[str, tuple[str, str | None, bytes, bytes]] = {}
        seen: set[str] = set()
        total_bytes = 0

        for raw_path, replacement in changes.items():
            path = self._safe_path(raw_path)
            folded = path.casefold()
            if folded in seen:
                raise StagedPatchError("Patch contains duplicate or case-colliding paths.")
            seen.add(folded)
            operation = authorized.get(path)
            if operation is None:
                raise StagedPatchError(f"Patch path is outside the plan allowlist: {path}")
            if operation == "DELETE":
                if replacement is not None:
                    raise StagedPatchError(f"DELETE must not include replacement content: {path}")
            elif not isinstance(replacement, str):
                raise StagedPatchError(f"{operation} requires UTF-8 text content: {path}")

            original = b""
            source_file = indexed.get(path)
            source_path = self._safe_join(source_root, path, allow_missing=True)
            if operation == "ADD":
                if source_file is not None or source_path.exists():
                    raise StagedPatchError(f"ADD target already exists: {path}")
            else:
                if source_file is None:
                    raise StagedPatchError(f"Changed file is absent from the pinned index: {path}")
                try:
                    original = source_path.read_bytes()
                except OSError as exc:
                    raise StagedPatchError(f"Unable to read source file: {path}") from exc
                if len(original) > self.max_file_bytes:
                    raise StagedPatchError(f"Source file exceeds the configured size limit: {path}")
                if hashlib.sha256(original).hexdigest() != source_file.sha256:
                    raise StagedPatchError(f"Source file changed since the plan was created: {path}")

            try:
                original_text = original.decode("utf-8", errors="strict") if original else ""
            except UnicodeDecodeError as exc:
                raise StagedPatchError(f"Binary or non-UTF-8 source cannot be patched: {path}") from exc
            if original_text.startswith("\ufeff"):
                raise StagedPatchError(f"UTF-8 BOM is not accepted in staged source: {path}")

            new_text = "" if operation == "DELETE" else replacement
            if new_text is None:
                raise StagedPatchError("Replacement content is missing.")
            try:
                new_bytes = new_text.encode("utf-8", errors="strict")
            except UnicodeEncodeError as exc:
                raise StagedPatchError(f"Replacement is not valid UTF-8 text: {path}") from exc
            if b"\x00" in new_bytes or len(new_bytes) > self.max_file_bytes:
                raise StagedPatchError(f"Replacement contains NUL or exceeds the file size limit: {path}")
            bare_newlines = new_bytes.replace(b"\r\n", b"")
            if b"\r" in bare_newlines or (b"\r\n" in new_bytes and b"\n" in bare_newlines):
                raise StagedPatchError(f"Mixed or unsupported line endings are not accepted: {path}")
            self._validate_whitespace(new_text, path)
            if operation != "DELETE":
                self._validate_syntax(path, new_text)
            total_bytes += len(original) + len(new_bytes)
            if total_bytes > self.max_total_bytes:
                raise StagedPatchError("Patch input exceeds the total byte limit.")
            normalized[path] = (operation, new_text if operation != "DELETE" else None, original, new_bytes)

        if not normalized:
            raise StagedPatchError("Patch contains no authorized file changes.")

        patch_id = f"patch-{uuid.uuid4().hex}"
        correlation = correlation_id or plan.correlation_id
        diff_parts: list[str] = []
        records: list[PatchFileRecord] = []
        staged_files: list[str] = []
        for path in sorted(normalized, key=str.casefold):
            operation, new_text, original, new_bytes = normalized[path]
            old_lines = original.decode("utf-8").splitlines(keepends=True) if original else []
            new_lines = new_bytes.decode("utf-8").splitlines(keepends=True) if new_bytes else []
            diff_lines = list(difflib.unified_diff(
                old_lines, new_lines, fromfile=f"a/{path}", tofile=f"b/{path}",
                lineterm="\n", n=3,
            ))
            if not diff_lines:
                raise StagedPatchError(f"Proposed change has no content difference: {path}")
            diff_text = "".join(diff_lines)
            self._verify_diff_roundtrip(old_lines, diff_lines, new_lines, path)
            diff_bytes = diff_text.encode("utf-8")
            diff_parts.append(diff_text)
            records.append(PatchFileRecord(
                path=path,
                operation=operation,
                base_blob_sha=self._git_blob_sha(original) if operation != "ADD" else None,
                new_blob_sha=self._git_blob_sha(new_bytes) if operation != "DELETE" else None,
                diff_sha256=hashlib.sha256(diff_bytes).hexdigest(),
            ))

        unified_diff = "".join(diff_parts)
        patch_bytes = unified_diff.encode("utf-8")
        if not patch_bytes or len(patch_bytes) > self.max_patch_bytes:
            raise StagedPatchError("Generated patch is empty or exceeds the configured size limit.")
        created_at = datetime.now(timezone.utc).isoformat(timespec="seconds")
        payload = {
            "schema_version": "1.0",
            "patch_id": patch_id,
            "base_revision": plan.base_revision,
            "head_revision": plan.base_revision,
            "files": [item.to_dict() for item in records],
            "protected_paths_touched": [],
            "created_at": created_at,
            "correlation_id": correlation,
        }
        patch_digest = hashlib.sha256(self._canonical_json(payload) + b"\0" + patch_bytes).hexdigest()
        manifest = PatchManifestRecord(
            schema_version="1.0", patch_id=patch_id,
            base_revision=plan.base_revision, head_revision=plan.base_revision,
            files=tuple(records), patch_sha256=patch_digest,
            protected_paths_touched=(), created_at=created_at,
            correlation_id=correlation,
        )
        manifest_bytes = self._canonical_json(manifest.to_dict()) + b"\n"

        metadata_root = stage_root / ".kse"
        patch_root = metadata_root / "staged-patches"
        artifact_root = patch_root / patch_id
        try:
            for directory in (metadata_root, patch_root):
                if StagedPatchService._is_link_or_junction(directory):
                    raise StagedPatchError("Staging metadata path must not contain links or junctions.")
                if directory.exists() and not directory.is_dir():
                    raise StagedPatchError("Staging metadata path is not a directory.")
                directory.mkdir(mode=0o700, exist_ok=True)
            artifact_root = patch_root / patch_id
            artifact_root.mkdir(mode=0o700, exist_ok=False)
            worktree_copy = artifact_root / "worktree"
            worktree_copy.mkdir(mode=0o700)
            for path, (operation, _new_text, _original, new_bytes) in normalized.items():
                if operation == "DELETE":
                    continue
                destination = self._safe_join(worktree_copy, path, allow_missing=True)
                destination.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
                self._assert_no_links(worktree_copy, destination.parent)
                self._write_new_file(destination, new_bytes)
                staged_files.append(path)
            patch_path = artifact_root / "change.patch"
            manifest_path = artifact_root / "manifest.json"
            self._write_new_file(patch_path, patch_bytes)
            self._write_new_file(manifest_path, manifest_bytes)
        except (OSError, ValueError, StagedPatchError) as exc:
            self._remove_artifact_tree(stage_root, artifact_root)
            if isinstance(exc, StagedPatchError):
                raise
            raise StagedPatchError("Unable to persist the patch safely inside staging.") from exc

        return StagedPatchArtifact(
            manifest=manifest,
            unified_diff=unified_diff,
            diff_preview=unified_diff,
            export_path=str(patch_path),
            manifest_path=str(manifest_path),
            staged_files=tuple(sorted(staged_files, key=str.casefold)),
        )

    def cleanup_patch(
        self,
        patch_id: str,
        *,
        staging_worktree: str | Path,
        expected_patch_sha256: str | None = None,
    ) -> bool:
        """Remove one unhanded-off patch artifact from its verified staging worktree."""
        if not re.fullmatch(r"patch-[0-9a-f]{32}", patch_id or ""):
            raise StagedPatchError("Patch identifier is invalid.")
        if expected_patch_sha256 is not None and not _SHA256_RE.fullmatch(expected_patch_sha256):
            raise StagedPatchError("Expected patch digest is invalid.")
        stage_root = self._trusted_directory(staging_worktree, "staging worktree")
        marker = stage_root / ".git"
        if self._is_link_or_junction(marker) or not (marker.is_file() or marker.is_dir()):
            raise StagedPatchError("A caller-provisioned Git worktree is required for cleanup.")
        if marker.is_dir() and not (marker / "HEAD").is_file():
            raise StagedPatchError("Git metadata marker is malformed.")
        artifact_root = stage_root / ".kse" / "staged-patches" / patch_id
        self._assert_no_links(stage_root, artifact_root)
        if not artifact_root.exists():
            return False
        if not artifact_root.is_dir():
            raise StagedPatchError("Patch cleanup target is not a directory.")
        manifest_path = artifact_root / "manifest.json"
        if self._is_link_or_junction(manifest_path) or not manifest_path.is_file():
            raise StagedPatchError("Patch cleanup manifest is missing or unsafe.")
        try:
            manifest_size = manifest_path.stat().st_size
        except OSError as exc:
            raise StagedPatchError("Unable to inspect patch cleanup manifest.") from exc
        if manifest_size > 2 * 1024 * 1024:
            raise StagedPatchError("Patch cleanup manifest exceeds its size limit.")
        try:
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        except (OSError, UnicodeError, json.JSONDecodeError) as exc:
            raise StagedPatchError("Patch cleanup manifest is invalid.") from exc
        if (
            not isinstance(manifest, dict)
            or manifest.get("patch_id") != patch_id
            or (
                expected_patch_sha256 is not None
                and manifest.get("patch_sha256") != expected_patch_sha256
            )
        ):
            raise StagedPatchError("Patch cleanup manifest identity or digest mismatch.")
        expected_entries = {"worktree", "change.patch", "manifest.json"}
        try:
            actual_entries = {item.name for item in artifact_root.iterdir()}
        except OSError as exc:
            raise StagedPatchError("Unable to inspect patch cleanup target.") from exc
        if actual_entries != expected_entries:
            raise StagedPatchError("Patch cleanup target contains unexpected top-level entries.")
        file_count = 0
        total_bytes = 0
        for directory, dirnames, filenames in os.walk(artifact_root, followlinks=False):
            base = Path(directory)
            for name in tuple(dirnames):
                if self._is_link_or_junction(base / name):
                    raise StagedPatchError("Refusing to clean a patch containing linked directories.")
            for name in filenames:
                candidate = base / name
                if self._is_link_or_junction(candidate) or not candidate.is_file():
                    raise StagedPatchError("Refusing to clean a patch containing linked or non-regular files.")
                file_count += 1
                try:
                    total_bytes += candidate.stat().st_size
                except OSError as exc:
                    raise StagedPatchError("Unable to inspect staged artifact size.") from exc
                if file_count > (self.max_files * 2 + 2) or total_bytes > self.max_total_bytes + self.max_patch_bytes + 2 * 1024 * 1024:
                    raise StagedPatchError("Patch cleanup target exceeds the configured resource bounds.")
        import shutil
        try:
            shutil.rmtree(artifact_root)
        except OSError as exc:
            raise StagedPatchError("Unable to remove staged patch artifact.") from exc
        return True

    def verify_artifact(self, artifact: StagedPatchArtifact) -> None:
        if not isinstance(artifact, StagedPatchArtifact):
            raise TypeError("artifact must be a StagedPatchArtifact.")
        manifest = artifact.manifest
        if artifact.diff_preview != artifact.unified_diff:
            raise StagedPatchError("Diff preview differs from the exported patch.")
        if (
            manifest.schema_version != "1.0"
            or not re.fullmatch(r"patch-[0-9a-f]{32}", manifest.patch_id or "")
            or not isinstance(manifest.created_at, str)
            or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", manifest.correlation_id or "")
            or manifest.protected_paths_touched != ()
        ):
            raise StagedPatchError("Patch manifest identity or metadata is invalid.")
        patch_path = Path(artifact.export_path)
        manifest_path = Path(artifact.manifest_path)
        if self._is_link_or_junction(patch_path) or self._is_link_or_junction(manifest_path):
            raise StagedPatchError("Patch artifact paths must not be links or junctions.")
        try:
            resolved_patch = patch_path.resolve(strict=True)
            resolved_manifest = manifest_path.resolve(strict=True)
        except OSError as exc:
            raise StagedPatchError("Patch artifact files are missing.") from exc
        if (
            resolved_patch.parent != resolved_manifest.parent
            or resolved_patch.name != "change.patch"
            or resolved_manifest.name != "manifest.json"
            or resolved_patch.parent.name != manifest.patch_id
            or resolved_patch.parent.parent.name != "staged-patches"
            or resolved_patch.parent.parent.parent.name != ".kse"
        ):
            raise StagedPatchError("Patch artifact paths do not match the manifest identity.")
        worktree_root = resolved_patch.parent.parent.parent.parent
        worktree_marker = worktree_root / ".git"
        if self._is_link_or_junction(worktree_marker) or not (worktree_marker.is_file() or worktree_marker.is_dir()):
            raise StagedPatchError("Patch artifact is not inside a Git worktree.")
        try:
            stored_diff = resolved_patch.read_bytes()
            stored_manifest = resolved_manifest.read_bytes()
        except OSError as exc:
            raise StagedPatchError("Unable to read persisted patch artifacts.") from exc
        expected_manifest_bytes = self._canonical_json(manifest.to_dict()) + b"\n"
        if stored_diff != artifact.unified_diff.encode("utf-8") or stored_manifest != expected_manifest_bytes:
            raise StagedPatchError("Persisted patch artifact differs from its in-memory representation.")
        if not _REVISION_RE.fullmatch(manifest.base_revision or ""):
            raise StagedPatchError("Manifest base revision is invalid.")
        if manifest.head_revision != manifest.base_revision:
            raise StagedPatchError("Uncommitted patch must remain pinned to its base revision.")
        if not manifest.files or len(manifest.files) > self.max_files:
            raise StagedPatchError("Manifest file list is empty or exceeds the bound.")
        for record in manifest.files:
            if (
                record.operation not in {"ADD", "MODIFY", "DELETE"}
                or (record.base_blob_sha is not None and not re.fullmatch(r"[0-9a-f]{40}", record.base_blob_sha))
                or (record.new_blob_sha is not None and not re.fullmatch(r"[0-9a-f]{40}", record.new_blob_sha))
                or (record.operation == "ADD" and (record.base_blob_sha is not None or record.new_blob_sha is None))
                or (record.operation == "MODIFY" and (record.base_blob_sha is None or record.new_blob_sha is None))
                or (record.operation == "DELETE" and (record.base_blob_sha is None or record.new_blob_sha is not None))
            ):
                raise StagedPatchError("Manifest contains invalid blob identities or operation semantics.")
        if len({item.path.casefold() for item in manifest.files}) != len(manifest.files):
            raise StagedPatchError("Manifest contains duplicate or case-colliding paths.")
        manifest_paths = tuple(item.path for item in manifest.files)
        diff_paths = self._diff_paths(artifact.unified_diff)
        if diff_paths != manifest_paths:
            raise StagedPatchError("Unified diff contains missing or unexpected file paths.")
        expected_staged = tuple(sorted(
            (item.path for item in manifest.files if item.operation != "DELETE"),
            key=str.casefold,
        ))
        if artifact.staged_files != expected_staged:
            raise StagedPatchError("Staged file list does not match the manifest.")
        worktree_copy = resolved_patch.parent / "worktree"
        if self._is_link_or_junction(worktree_copy) or not worktree_copy.is_dir():
            raise StagedPatchError("Staged patch worktree copy is missing or unsafe.")
        actual_staged: list[str] = []
        for directory, dirnames, filenames in os.walk(worktree_copy, followlinks=False):
            base = Path(directory)
            for name in tuple(dirnames):
                candidate = base / name
                if self._is_link_or_junction(candidate):
                    raise StagedPatchError("Staged patch contains a linked directory.")
            for name in filenames:
                candidate = base / name
                if self._is_link_or_junction(candidate) or not candidate.is_file():
                    raise StagedPatchError("Staged patch contains a linked or non-regular file.")
                actual_staged.append(candidate.relative_to(worktree_copy).as_posix())
        if tuple(sorted(actual_staged, key=str.casefold)) != expected_staged:
            raise StagedPatchError("Staged worktree contains unexpected or missing files.")
        for record in manifest.files:
            staged_path = self._safe_join(worktree_copy, record.path, allow_missing=True)
            if record.operation == "DELETE":
                if staged_path.exists():
                    raise StagedPatchError(f"Deleted path remains in staged worktree: {record.path}")
            else:
                if not staged_path.is_file():
                    raise StagedPatchError(f"Staged file is missing: {record.path}")
                if self._git_blob_sha(staged_path.read_bytes()) != record.new_blob_sha:
                    raise StagedPatchError(f"Staged file content hash mismatch: {record.path}")
        diff = artifact.unified_diff.encode("utf-8")
        if len(diff) > self.max_patch_bytes:
            raise StagedPatchError("Patch exceeds the configured size limit.")
        expected_parts = []
        for record in manifest.files:
            path = self._safe_path(record.path)
            if record.operation not in {"ADD", "MODIFY", "DELETE"}:
                raise StagedPatchError("Manifest contains an unsupported operation.")
            if not _SHA256_RE.fullmatch(record.diff_sha256):
                raise StagedPatchError("Manifest contains an invalid per-file digest.")
            # A file's exact diff is reconstructed from the unified patch's file section.
            section = self._diff_section(artifact.unified_diff, path)
            if hashlib.sha256(section.encode("utf-8")).hexdigest() != record.diff_sha256:
                raise StagedPatchError(f"Per-file diff integrity check failed: {path}")
            expected_parts.append(record.to_dict())
        payload = {
            "schema_version": manifest.schema_version,
            "patch_id": manifest.patch_id,
            "base_revision": manifest.base_revision,
            "head_revision": manifest.head_revision,
            "files": expected_parts,
            "protected_paths_touched": list(manifest.protected_paths_touched),
            "created_at": manifest.created_at,
            "correlation_id": manifest.correlation_id,
        }
        expected = hashlib.sha256(self._canonical_json(payload) + b"\0" + diff).hexdigest()
        if expected != manifest.patch_sha256 or not _SHA256_RE.fullmatch(manifest.patch_sha256):
            raise StagedPatchError("Patch manifest digest verification failed.")

    @staticmethod
    def _canonical_json(payload: dict[str, object]) -> bytes:
        return json.dumps(payload, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")

    @staticmethod
    def _git_blob_sha(content: bytes) -> str:
        return hashlib.sha1(b"blob " + str(len(content)).encode("ascii") + b"\0" + content).hexdigest()

    @staticmethod
    def _is_relative_to(path: Path, parent: Path) -> bool:
        try:
            path.relative_to(parent)
            return True
        except ValueError:
            return False

    @staticmethod
    def _trusted_directory(value: str | Path, label: str) -> Path:
        candidate = Path(value).expanduser()
        try:
            absolute = candidate.absolute()
            current = Path(absolute.anchor)
            for part in absolute.parts[1:]:
                current = current / part
                if StagedPatchService._is_link_or_junction(current):
                    raise StagedPatchError(f"{label} root must not contain links or junctions.")
            resolved = candidate.resolve(strict=True)
        except OSError as exc:
            raise StagedPatchError(f"{label} root is unavailable.") from exc
        if not resolved.is_dir():
            raise StagedPatchError(f"{label} root must be a directory.")
        return resolved

    @staticmethod
    def _safe_path(value: str) -> str:
        if not isinstance(value, str) or not value:
            raise StagedPatchError("Patch path is empty or exceeds the path limit.")
        try:
            encoded_path = value.encode("utf-8", errors="strict")
        except UnicodeEncodeError as exc:
            raise StagedPatchError("Patch path is not valid UTF-8.") from exc
        if len(encoded_path) > _MAX_PATH_BYTES:
            raise StagedPatchError("Patch path is empty or exceeds the path limit.")
        if value.startswith("/") or "\\" in value or ":" in value or any(ord(ch) < 32 for ch in value):
            raise StagedPatchError("Patch path must be a safe repository-relative POSIX path.")
        parts = value.split("/")
        if any(part in {"", ".", ".."} for part in parts):
            raise StagedPatchError("Patch path contains an empty or traversal segment.")
        if any(part.casefold() in _PROTECTED_SEGMENTS or _SENSITIVE_NAME.search(part) or _WINDOWS_RESERVED.fullmatch(part) for part in parts):
            raise StagedPatchError("Patch path targets a protected, private or reserved path.")
        if any(part.endswith((".", " ")) for part in parts):
            raise StagedPatchError("Patch path contains a Windows-ambiguous segment.")
        return str(PurePosixPath(*parts))

    @staticmethod
    def _safe_join(root: Path, relative: str, *, allow_missing: bool) -> Path:
        candidate = root.joinpath(*PurePosixPath(relative).parts)
        current = root
        for part in PurePosixPath(relative).parts:
            current = current / part
            if StagedPatchService._is_link_or_junction(current):
                raise StagedPatchError("Links and junctions are not allowed in patch paths.")
            if current.exists() and not current.is_dir() and current != candidate:
                raise StagedPatchError("A parent path component is not a directory.")
        if candidate.exists() and not candidate.is_file():
            raise StagedPatchError("Patch target is not a regular file.")
        if not allow_missing and not candidate.exists():
            raise StagedPatchError("Patch target does not exist.")
        try:
            candidate.resolve(strict=False).relative_to(root)
        except ValueError as exc:
            raise StagedPatchError("Patch path escapes its root.") from exc
        return candidate

    @staticmethod
    def _is_link_or_junction(path: Path) -> bool:
        try:
            if path.is_symlink():
                return True
            is_junction = getattr(path, "is_junction", None)
            if callable(is_junction) and is_junction():
                return True
            metadata = path.lstat()
            # NTFS hard links are regular files, not reparse points. Reject them
            # in the staged tree so a second name outside the worktree cannot
            # alias a staged path and bypass the containment model.
            if stat.S_ISREG(metadata.st_mode) and metadata.st_nlink > 1:
                return True
            attributes = getattr(metadata, "st_file_attributes", 0)
            reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
            return bool(reparse_flag and attributes & reparse_flag)
        except FileNotFoundError:
            return False
        except OSError as exc:
            raise StagedPatchError("Unable to inspect a path component safely.") from exc

    @staticmethod
    def _assert_no_links(root: Path, target: Path) -> None:
        try:
            relative = target.relative_to(root)
        except ValueError as exc:
            raise StagedPatchError("Staging directory escaped its root.") from exc
        current = root
        for part in relative.parts:
            current = current / part
            if StagedPatchService._is_link_or_junction(current):
                raise StagedPatchError("Staging path contains a link or junction.")

    @staticmethod
    def _write_new_file(path: Path, content: bytes) -> None:
        if path.exists() or path.is_symlink():
            raise StagedPatchError("Refusing to overwrite an existing staging artifact.")
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
        flags |= getattr(os, "O_BINARY", 0)
        descriptor = os.open(path, flags, 0o600)
        try:
            with os.fdopen(descriptor, "wb") as stream:
                stream.write(content)
                stream.flush()
                os.fsync(stream.fileno())
        except OSError:
            try:
                os.close(descriptor)
            except OSError:
                pass
            raise

    @staticmethod
    def _remove_artifact_tree(stage_root: Path, artifact_root: Path) -> None:
        try:
            artifact_root.resolve(strict=False).relative_to(stage_root)
        except ValueError:
            return
        if artifact_root.is_symlink():
            return
        if artifact_root.exists():
            import shutil
            shutil.rmtree(artifact_root, ignore_errors=True)

    @staticmethod
    def _validate_whitespace(content: str, path: str) -> None:
        for number, line in enumerate(content.splitlines(), start=1):
            if line.endswith((" ", "\t")):
                raise StagedPatchError(f"Trailing whitespace in replacement: {path}:{number}")

    @staticmethod
    def _validate_syntax(path: str, content: str) -> None:
        suffix = Path(path).suffix.casefold()
        try:
            if suffix == ".py":
                ast.parse(content, filename=path)
            elif suffix == ".json" or path.endswith(".schema.json"):
                json.loads(content)
            elif suffix == ".toml":
                tomllib.loads(content)
        except (SyntaxError, ValueError, TypeError, json.JSONDecodeError, tomllib.TOMLDecodeError) as exc:
            raise StagedPatchError(f"Syntax-level validation failed for {path}.") from exc

    @staticmethod
    def _verify_diff_roundtrip(
        original: list[str], diff: list[str], expected: list[str], path: str,
    ) -> None:
        cursor = 0
        output: list[str] = []
        index = 0
        while index < len(diff):
            line = diff[index]
            if line.startswith(("--- ", "+++ ")):
                index += 1
                continue
            if line.startswith("\\ No newline at end of file"):
                index += 1
                continue
            match = _HUNK_RE.match(line)
            if match is None:
                raise StagedPatchError(f"Malformed unified diff hunk: {path}")
            old_start = int(match.group(1))
            old_count = int(match.group(2) or "1")
            new_count = int(match.group(4) or "1")
            target = old_start - 1 if old_count else old_start
            if target < cursor or target > len(original):
                raise StagedPatchError(f"Unified diff has an invalid source range: {path}")
            output.extend(original[cursor:target])
            cursor = target
            consumed_old = 0
            produced_new = 0
            index += 1
            while index < len(diff) and not diff[index].startswith("@@ "):
                item = diff[index]
                if item.startswith("\\ No newline at end of file"):
                    index += 1
                    continue
                if not item:
                    raise StagedPatchError(f"Unified diff contains an empty malformed line: {path}")
                prefix, body = item[0], item[1:]
                if prefix == " ":
                    if cursor >= len(original) or original[cursor] != body:
                        raise StagedPatchError(f"Unified diff context does not match source: {path}")
                    output.append(original[cursor])
                    cursor += 1
                    consumed_old += 1
                    produced_new += 1
                elif prefix == "-":
                    if cursor >= len(original) or original[cursor] != body:
                        raise StagedPatchError(f"Unified diff deletion does not match source: {path}")
                    cursor += 1
                    consumed_old += 1
                elif prefix == "+":
                    output.append(body)
                    produced_new += 1
                else:
                    raise StagedPatchError(f"Unified diff contains an invalid operation: {path}")
                index += 1
            if consumed_old != old_count or produced_new != new_count:
                raise StagedPatchError(f"Unified diff hunk counts are inconsistent: {path}")
        output.extend(original[cursor:])
        if output != expected:
            raise StagedPatchError(f"Unified diff does not reproduce replacement content: {path}")

    @staticmethod
    def _diff_paths(unified_diff: str) -> tuple[str, ...]:
        lines = unified_diff.splitlines()
        paths: list[str] = []
        index = 0
        while index < len(lines) - 1:
            if lines[index].startswith("--- a/") and lines[index + 1].startswith("+++ b/"):
                old_path = StagedPatchService._safe_path(lines[index][6:])
                new_path = StagedPatchService._safe_path(lines[index + 1][6:])
                if old_path != new_path:
                    raise StagedPatchError("Unified diff renames are not supported.")
                paths.append(old_path)
                index += 2
                continue
            index += 1
        if not paths or len({path.casefold() for path in paths}) != len(paths):
            raise StagedPatchError("Unified diff has no files or contains duplicate paths.")
        return tuple(paths)

    @staticmethod
    def _diff_section(unified_diff: str, path: str) -> str:
        lines = unified_diff.splitlines(keepends=True)
        start = None
        for index in range(len(lines) - 1):
            if lines[index] == f"--- a/{path}\n" and lines[index + 1] == f"+++ b/{path}\n":
                start = index
                break
        if start is None:
            raise StagedPatchError(f"Manifest path is absent from unified diff: {path}")
        end = len(lines)
        for index in range(start + 2, len(lines) - 1):
            if lines[index].startswith("--- a/") and lines[index + 1].startswith("+++ b/"):
                end = index
                break
        return "".join(lines[start:end])
