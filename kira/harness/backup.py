"""Backup, rollback and integrity check of the Run store file (HNS-102). Uses SQLite's online backup, never copies a live file."""
from __future__ import annotations

import os
import sqlite3
import time
from pathlib import Path

KEEP = 5


def backup(db_path, backup_dir) -> Path:
    src = Path(db_path)
    if not src.is_file():
        raise FileNotFoundError(str(src))
    out = Path(backup_dir)
    out.mkdir(parents=True, exist_ok=True)
    target = out / f"{src.stem}-{time.strftime('%Y%m%d-%H%M%S')}-{time.monotonic_ns() % 1_000_000}.bak"
    with sqlite3.connect(f"file:{src}?mode=ro", uri=True) as source, sqlite3.connect(target) as dest:
        source.backup(dest)
    dest.close()
    source.close()
    for old in sorted(out.glob(f"{src.stem}-*.bak"))[:-KEEP]:
        old.unlink()
    return target


def verify(path) -> bool:
    try:
        with sqlite3.connect(f"file:{path}?mode=ro", uri=True) as conn:
            ok = conn.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
        conn.close()
        return ok
    except sqlite3.DatabaseError:
        return False


def restore(backup_path, db_path) -> None:
    """Rollback: only a verified backup replaces the store; the damaged file is kept beside it."""
    if not verify(backup_path):
        raise ValueError("backup failed its integrity check; nothing was restored")
    dst = Path(db_path)
    if dst.exists():
        os.replace(dst, dst.with_suffix(dst.suffix + ".damaged"))
    tmp = dst.with_suffix(dst.suffix + ".restore")
    with sqlite3.connect(f"file:{backup_path}?mode=ro", uri=True) as source, sqlite3.connect(tmp) as dest:
        source.backup(dest)
    dest.close()
    source.close()
    os.replace(tmp, dst)
