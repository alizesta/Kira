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


def remove_session(session_dir, work=None) -> bool:
    """Delete a mission's session directory, but only when it is a real directory that contains the work copy
    (never a filesystem root, the home folder, or a path the mission did not create)."""
    d = Path(session_dir).resolve()
    if d == Path(d.anchor) or d == Path.home().resolve() or len(d.parts) < 3 or not d.is_dir():
        return False
    if work is not None:
        try:
            Path(work).resolve().relative_to(d)
        except (ValueError, OSError):
            return False
    shutil.rmtree(d, ignore_errors=True)
    return True


def cleanup_stale_sessions(sessions_root, max_age_days: int = 14, now=None) -> list:
    """Remove abandoned Kode session folders (crash or Stop never resumed) older than the limit. Only direct children named
    like a session key (20 hex chars) of the given root are ever touched; the root itself and everything else stay."""
    import re
    import time
    root, removed = Path(sessions_root), []
    if not root.is_dir() or root.parent == root or root.resolve() == Path.home().resolve():
        return removed
    limit = (time.time() if now is None else now) - max_age_days * 86400
    for child in root.iterdir():
        try:
            if (re.fullmatch(r"[0-9a-f]{20}", child.name) and child.is_dir() and not child.is_symlink()
                    and child.stat().st_mtime < limit):
                shutil.rmtree(child, ignore_errors=True)
                removed.append(child.name)
        except OSError:
            continue
    return removed
