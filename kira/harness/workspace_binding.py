"""Run-bound workspace (HNS-107): reuses auto_agent_workspace copy/snapshot; adds identity, revision and safe cleanup."""
from __future__ import annotations

import hashlib
import shutil
from dataclasses import dataclass
from pathlib import Path

from ..auto_agent_workspace import copy_project, snapshot


def revision_of(snap: dict) -> str:
    """Stable id of a file snapshot (path->hash)."""
    h = hashlib.sha256()
    for path in sorted(snap):
        h.update(f"{path}\0{snap[path]}\n".encode())
    return h.hexdigest()


@dataclass(frozen=True)
class WorkspaceBinding:
    run_id: str
    source: Path
    root: Path
    base_revision: str

    def current_revision(self) -> str:
        return revision_of(snapshot(self.root))

    def changed(self) -> bool:
        return self.current_revision() != self.base_revision

    def owns(self, path) -> bool:
        try:
            Path(path).resolve().relative_to(self.root.resolve())
            return True
        except (ValueError, OSError):
            return False


def open_workspace(run_id: str, source, parent) -> WorkspaceBinding:
    if not run_id:
        raise ValueError("run_id لازم است.")
    root = Path(parent) / f"run-{run_id}"
    if root.exists():
        raise ValueError("فضای کار این Run از قبل وجود دارد.")
    try:
        copy_project(Path(source), root)
    except BaseException:
        shutil.rmtree(root, ignore_errors=True)
        raise
    return WorkspaceBinding(run_id, Path(source).resolve(), root, revision_of(snapshot(root)))


def close_workspace(binding: WorkspaceBinding, parent) -> bool:
    """Delete only a directory this binding owns inside `parent`."""
    root, base = binding.root.resolve(), Path(parent).resolve()
    if root.parent != base or root.name != f"run-{binding.run_id}":
        return False
    shutil.rmtree(root, ignore_errors=True)
    return not root.exists()
