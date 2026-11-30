"""Atomic restore of a rolling backup, with auto-save paused and every in-memory cache reloaded (TASK-018).

Qt-free. The rolling backups are written by ``storage.backup_user_data`` (``<data>/backups/<stamp>/``).
``BackupManager.restore`` puts the per-character profile/memory stores of one or more characters back to what
a backup holds:

* persona memory, voice samples, emotional state and Rust authority/snapshot sidecars (files),
* the characters' chat rows (``conversations`` + ``messages`` of that ``character_id`` only),
* Kira's evidence-memory index (only when ``kira`` is restored; it is a Kira-only store).

Settings, API keys and other characters are never touched. Order of events:

1. Plan + validate the backup (JSON parses, SQLite integrity check). A bad backup stops here, nothing is paused.
2. Take every participant's lock (persona memory, per-character emotion/Rust locks, chat repository) so no
   read-modify-write cycle is half done, then pause the process-wide auto-save gate (``autosave_gate``): writers
   already inside a disk write finish, new ones wait.
3. Copy what will be replaced into ``<data>/restore_points/<stamp>/``, stage the backup's files next to their
   targets, swap them in with ``os.replace`` (one file at a time, rolled back from the restore point on any
   failure), restore the SQLite parts, and verify the files byte-for-byte.
4. Reload the in-memory caches (participants' ``reload``) while everything is still locked, then resume writers.
   Writers that waited therefore see the restored state instead of writing a pre-restore cache over it.

Nothing here claims Windows/Rust runtime verification; see TASK_HANDOFF.md.
"""
from __future__ import annotations

import json
import logging
import os
import shutil
import sqlite3
import threading
import time
from contextlib import ExitStack, contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Iterable, Sequence

from . import storage
from .autosave_gate import RestoreBusyError, autosave_gate

_log = logging.getLogger(__name__)

RESTORE_POINTS_DIR = "restore_points"
RESTORE_POINTS_KEEP = 3
STAGING_PREFIX = ".restore-"
_CID_EXPR = "LOWER(COALESCE(NULLIF({col}, ''), 'kira'))"


class RestoreError(RuntimeError):
    """The backup is unusable or the restore failed and was rolled back."""


@dataclass
class RestoreReport:
    backup: Path
    characters: tuple[str, ...]
    replaced: list[str] = field(default_factory=list)
    removed: list[str] = field(default_factory=list)
    chat_rows_restored: bool = False
    evidence_restored: bool = False
    restore_point: Path | None = None
    reloaded: list[str] = field(default_factory=list)
    skipped: dict[str, str] = field(default_factory=dict)
    reload_errors: dict[str, str] = field(default_factory=dict)

    @property
    def restart_recommended(self) -> bool:
        """True when a cache could not be reloaded: the files are restored, but a stale in-memory copy may remain."""
        return bool(self.reload_errors)


# --------------------------------------------------------------------------------------------------------------
# participants: stores that keep locks or in-memory caches of the data being replaced
# --------------------------------------------------------------------------------------------------------------
@contextmanager
def _acquire_all(locks: Sequence[Any], timeout: float):
    """Acquire locks in order within one overall timeout; release everything if one cannot be taken."""
    deadline = time.monotonic() + max(0.0, float(timeout))
    taken: list[Any] = []
    try:
        for lock in locks:
            if not lock.acquire(timeout=max(0.0, deadline - time.monotonic())):
                raise RestoreBusyError("a store lock did not become free in time; nothing was changed")
            taken.append(lock)
        yield
    finally:
        for lock in reversed(taken):
            lock.release()


class RestoreParticipant:
    """A store with locks/caches. ``available`` explains why it is skipped (e.g. a module cannot be imported here)."""
    name = "participant"

    def available(self) -> str | None:
        """None when usable, otherwise a short reason."""
        return None

    def locks(self, character_ids: Sequence[str]) -> list[Any]:
        return []

    def reload(self, character_ids: Sequence[str]) -> None:
        """Drop/reload in-memory copies of the restored data. Runs with ``locks`` held and the gate paused."""


class PersonaMemoryParticipant(RestoreParticipant):
    """Persona memory re-reads its JSON on every call; it only needs its module lock and the 'last reply' markers."""
    name = "persona_memory"

    def __init__(self, loader: Callable[[], Any] | None = None) -> None:
        self._loader = loader or self._default_loader

    @staticmethod
    def _default_loader():
        from . import persona_memory
        return persona_memory

    def available(self) -> str | None:
        try:
            self._loader()
        except Exception as error:
            return f"{type(error).__name__}: {error}"
        return None

    def locks(self, character_ids):
        return [self._loader()._lock]

    def reload(self, character_ids):
        module = self._loader()
        for cid in character_ids:
            module._last_reply[cid] = ""


class EmotionParticipant(RestoreParticipant):
    """Per-character mood runtime cache, migration flags and Rust shadows (``kira.mood`` + the Rust integration)."""
    name = "emotion"

    def __init__(self, loader: Callable[[], tuple[Any, Any]] | None = None) -> None:
        self._loader = loader or self._default_loader

    @staticmethod
    def _default_loader():
        from . import mood
        from .emotion.rust_runtime_integration import integration
        return mood, integration()

    def available(self) -> str | None:
        try:
            self._loader()
        except Exception as error:
            return f"{type(error).__name__}: {error}"
        return None

    def locks(self, character_ids):
        mood, integration = self._loader()
        result: list[Any] = []
        for cid in sorted(character_ids):                      # same order the mood transitions use: transition -> integration
            result.append(mood._runtime_transition_lock(cid))
            result.append(integration._lock_for(cid))
        return result

    def reload(self, character_ids):
        mood, integration = self._loader()
        for cid in character_ids:
            with mood._RUNTIME_CACHE_LOCK:
                mood._RUNTIME_CACHE.pop(cid, None)
                mood._RUNTIME_MIGRATED_IDS.discard(cid)
                mood._RUNTIME_RECOVERY_CHECKED.discard(cid)   # the next access recovers the latest durable Rust generation from disk
                mood._RUNTIME_INIT_FAILURES.discard(cid)
            integration._discard_character_shadows(cid)


class ChatRepositoryParticipant(RestoreParticipant):
    """The chat repository caches each character's active conversation id; ``init_db`` rebuilds it from disk."""
    name = "chat_repository"

    def __init__(self, loader: Callable[[], Any] | None = None) -> None:
        self._loader = loader or self._default_loader

    @staticmethod
    def _default_loader():
        from . import memory
        return memory.repository

    def available(self) -> str | None:
        try:
            self._loader()
        except Exception as error:
            return f"{type(error).__name__}: {error}"
        return None

    def locks(self, character_ids):
        return [self._loader()._lock]

    def reload(self, character_ids):
        self._loader().init_db()


def default_participants() -> list[RestoreParticipant]:
    return [PersonaMemoryParticipant(), EmotionParticipant(), ChatRepositoryParticipant()]


# --------------------------------------------------------------------------------------------------------------
# plan
# --------------------------------------------------------------------------------------------------------------
@dataclass
class _Plan:
    backup: Path
    characters: tuple[str, ...]
    copy: list[str]
    remove: list[str]
    chat_db: Path | None
    evidence_db: Path | None


def _read_only_uri(path: Path) -> str:
    return Path(path).resolve().as_uri() + "?mode=ro"


def _sqlite_ok(path: Path) -> bool:
    try:
        con = sqlite3.connect(_read_only_uri(path), uri=True, timeout=10.0)
        try:
            return con.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        finally:
            con.close()
    except sqlite3.Error:
        return False


def _tables(con: sqlite3.Connection, schema: str) -> set[str]:
    return {row[0] for row in con.execute(f"SELECT name FROM {schema}.sqlite_master WHERE type='table'")}


def _columns(con: sqlite3.Connection, schema: str, table: str) -> list[str]:
    return [row[1] for row in con.execute(f"PRAGMA {schema}.table_info({table})")]


def _chat_characters(db: Path) -> set[str]:
    try:
        con = sqlite3.connect(_read_only_uri(db), uri=True, timeout=10.0)
        try:
            if "messages" not in _tables(con, "main"):
                return set()
            if "character_id" not in _columns(con, "main", "messages"):
                return {"kira"} if con.execute("SELECT 1 FROM messages LIMIT 1").fetchone() else set()
            expr = _CID_EXPR.format(col="character_id")
            return {row[0] for row in con.execute(f"SELECT DISTINCT {expr} FROM messages") if row[0]}
        finally:
            con.close()
    except sqlite3.Error:
        return set()


class BackupManager:
    def __init__(self, data_dir: str | Path, participants: Iterable[RestoreParticipant] | None = None,
                 *, db_name: str = storage.DB_NAME) -> None:
        self.data_dir = Path(data_dir)
        self.participants = list(default_participants() if participants is None else participants)
        self.db_name = db_name

    # ---- discovery --------------------------------------------------------------------------------------
    @property
    def backups_dir(self) -> Path:
        return self.data_dir / "backups"

    def list_backups(self) -> list[Path]:
        try:
            return sorted(p for p in self.backups_dir.iterdir() if p.is_dir())
        except OSError:
            return []

    def latest_backup(self) -> Path | None:
        backups = self.list_backups()
        return backups[-1] if backups else None

    def _resolve_backup(self, backup: str | Path | None) -> Path:
        if backup is None:
            found = self.latest_backup()
            if found is None:
                raise RestoreError("no backup exists")
            return found
        path = Path(backup)
        if not path.is_absolute() and not path.exists():
            path = self.backups_dir / path
        if not path.is_dir():
            raise RestoreError(f"backup folder not found: {backup}")
        return path

    @staticmethod
    def _manifest(backup: Path) -> dict | None:
        try:
            value = json.loads((backup / storage.MANIFEST_NAME).read_text(encoding="utf-8"))
        except (OSError, ValueError, TypeError):
            return None
        return value if isinstance(value, dict) and int(value.get("format") or 0) >= 2 else None

    # ---- plan + validation (nothing is paused or changed here) ------------------------------------------
    def _plan(self, backup: Path, character_ids: Sequence[str] | None) -> _Plan:
        manifest = self._manifest(backup)
        chat_db = backup / self.db_name
        chat_db = chat_db if chat_db.is_file() else None
        evidence_db = backup / storage.EVIDENCE_DB_NAME
        evidence_db = evidence_db if evidence_db.is_file() else None

        available = set(storage.discover_character_ids(backup))
        if chat_db is not None:
            available |= _chat_characters(chat_db)
        if character_ids is None:
            targets = sorted(available)
        else:
            targets = []
            for raw in character_ids:
                cid = str(raw).strip().lower()
                if not storage.CHARACTER_ID_RX.fullmatch(cid):
                    raise RestoreError(f"invalid character id: {raw!r}")
                if cid not in targets:
                    targets.append(cid)
            missing = [cid for cid in targets if cid not in available]
            if missing:
                raise RestoreError("the backup holds nothing for: " + ", ".join(missing))
        if not targets:
            raise RestoreError("the backup holds no character data")

        copy: list[str] = []
        remove: list[str] = []
        for cid in targets:
            in_backup = storage.character_store_files(backup, cid)
            copy.extend(in_backup)
            if manifest is not None:                              # a format-2 backup lists everything that existed then
                remove.extend(rel for rel in storage.character_store_files(self.data_dir, cid) if rel not in in_backup)
        return _Plan(backup, tuple(targets), copy, remove, chat_db,
                     evidence_db if "kira" in targets else None)

    def _validate(self, plan: _Plan) -> None:
        root = plan.backup.resolve()
        for rel in plan.copy:
            source = plan.backup / rel
            if not source.resolve().is_relative_to(root) or source.is_symlink():
                raise RestoreError(f"unsafe path in backup: {rel}")
            try:
                value = json.loads(source.read_text(encoding="utf-8"))
            except (OSError, ValueError, TypeError, RecursionError) as error:
                raise RestoreError(f"backup file is unreadable: {rel}") from error
            if not isinstance(value, dict):
                raise RestoreError(f"backup file is not a JSON object: {rel}")
        for db in (plan.chat_db, plan.evidence_db):
            if db is not None and not _sqlite_ok(db):
                raise RestoreError(f"backup database failed its integrity check: {db.name}")

    # ---- restore ----------------------------------------------------------------------------------------
    def restore(self, backup: str | Path | None = None, *, character_ids: Sequence[str] | None = None,
                lock_timeout: float = 30.0) -> RestoreReport:
        """Replace the chosen characters' stores with the backup's version, atomically, with auto-save paused.

        ``backup``: a backup folder (or its name under ``backups/``); default is the newest one.
        ``character_ids``: which characters to restore; default is every character the backup holds.
        On any failure the files are rolled back from the restore point and ``RestoreError`` is raised.
        """
        source = self._resolve_backup(backup)
        plan = self._plan(source, character_ids)
        self._validate(plan)
        report = RestoreReport(backup=source, characters=plan.characters)

        active: list[RestoreParticipant] = []
        for participant in self.participants:
            reason = participant.available()
            if reason is None:
                active.append(participant)
            else:
                report.skipped[participant.name] = reason

        staged: list[tuple[Path, Path, str]] = []
        with ExitStack() as stack:
            deadline = time.monotonic() + max(0.0, float(lock_timeout))
            for participant in active:                            # store locks first, the gate last (writers hold a store lock, then the gate)
                locks = participant.locks(plan.characters)
                stack.enter_context(_acquire_all(locks, max(0.0, deadline - time.monotonic())))
            stack.enter_context(autosave_gate().exclusive(max(0.0, deadline - time.monotonic())))
            try:
                self._apply(plan, report, staged)
                for participant in active:
                    try:
                        participant.reload(plan.characters)
                        report.reloaded.append(participant.name)
                    except Exception as error:                    # the data is restored; report that a cache may be stale
                        _log.warning("reload after restore failed for %s", participant.name, exc_info=True)
                        report.reload_errors[participant.name] = f"{type(error).__name__}: {error}"
            finally:
                for temporary, _target, _rel in staged:
                    try:
                        temporary.unlink(missing_ok=True)
                    except OSError:
                        pass
        return report

    # ---- the critical section (locks held, gate paused) -------------------------------------------------
    def _apply(self, plan: _Plan, report: RestoreReport, staged: list) -> None:
        point = self._create_restore_point(plan)
        report.restore_point = point
        replaced: list[str] = []
        removed: list[str] = []
        evidence_swapped = False
        try:
            for rel in plan.copy:                                  # stage everything before the first live file changes
                target = self.data_dir / rel
                target.parent.mkdir(parents=True, exist_ok=True)
                temporary = target.with_name(f"{STAGING_PREFIX}{os.getpid()}-{threading.get_ident()}-{target.name}.tmp")
                shutil.copy2(plan.backup / rel, temporary)
                with temporary.open("rb") as stream:
                    os.fsync(stream.fileno())
                staged.append((temporary, target, rel))
            for temporary, target, rel in staged:
                os.replace(temporary, target)
                replaced.append(rel)
            for rel in plan.remove:
                (self.data_dir / rel).unlink(missing_ok=True)
                removed.append(rel)
            for rel in plan.copy:                                  # read back: what is on disk must be what the backup holds
                if (self.data_dir / rel).read_bytes() != (plan.backup / rel).read_bytes():
                    raise RestoreError(f"verification failed after restoring {rel}")
            if plan.evidence_db is not None:
                evidence_swapped = True
                self._copy_database(plan.evidence_db, self.data_dir / storage.EVIDENCE_DB_NAME)
                report.evidence_restored = True
            if plan.chat_db is not None:
                self._restore_chat_rows(plan.chat_db, self.data_dir / self.db_name, plan.characters)
                report.chat_rows_restored = True
        except BaseException as error:
            self._rollback(point, replaced, removed, evidence_swapped)
            report.replaced.clear()
            report.removed.clear()
            report.chat_rows_restored = False
            report.evidence_restored = False
            if isinstance(error, RestoreError):
                raise
            raise RestoreError(f"restore failed and was rolled back: {type(error).__name__}: {error}") from error
        report.replaced.extend(replaced)
        report.removed.extend(removed)
        self._prune_restore_points()

    # ---- restore point ----------------------------------------------------------------------------------
    def _create_restore_point(self, plan: _Plan) -> Path:
        root = self.data_dir / RESTORE_POINTS_DIR
        root.mkdir(parents=True, exist_ok=True)
        stamp = time.strftime("%Y%m%d-%H%M%S")
        point = root / stamp
        suffix = 1
        while point.exists():
            suffix += 1
            point = root / f"{stamp}-{suffix}"
        point.mkdir()
        try:
            for rel in [*plan.copy, *plan.remove]:
                live = self.data_dir / rel
                if live.is_file():
                    (point / rel).parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(live, point / rel)
            for name, wanted in ((self.db_name, plan.chat_db), (storage.EVIDENCE_DB_NAME, plan.evidence_db)):
                if wanted is not None and (self.data_dir / name).is_file():
                    self._copy_database(self.data_dir / name, point / name)
        except BaseException:
            shutil.rmtree(point, ignore_errors=True)
            raise
        return point

    def _prune_restore_points(self) -> None:
        root = self.data_dir / RESTORE_POINTS_DIR
        try:
            points = sorted(p for p in root.iterdir() if p.is_dir())
        except OSError:
            return
        for old in points[:-RESTORE_POINTS_KEEP]:
            shutil.rmtree(old, ignore_errors=True)

    def _rollback(self, point: Path, replaced: list[str], removed: list[str], evidence_swapped: bool) -> None:
        for rel in [*replaced, *removed]:
            target = self.data_dir / rel
            saved = point / rel
            try:
                if saved.is_file():
                    temporary = target.with_name(f"{STAGING_PREFIX}rollback-{target.name}.tmp")
                    shutil.copy2(saved, temporary)
                    os.replace(temporary, target)
                elif rel in replaced:
                    target.unlink(missing_ok=True)               # did not exist before the restore
            except OSError:
                _log.error("could not roll back %s; the original is kept in %s", rel, point, exc_info=True)
        if evidence_swapped and (point / storage.EVIDENCE_DB_NAME).is_file():
            try:
                self._copy_database(point / storage.EVIDENCE_DB_NAME, self.data_dir / storage.EVIDENCE_DB_NAME)
            except (sqlite3.Error, OSError):
                _log.error("could not roll back the evidence database; the original is kept in %s", point, exc_info=True)

    # ---- SQLite -----------------------------------------------------------------------------------------
    @staticmethod
    def _copy_database(source: Path, target: Path) -> None:
        """SQLite online-backup copy: the target changes in one transaction, even with other connections open."""
        target.parent.mkdir(parents=True, exist_ok=True)
        src = sqlite3.connect(_read_only_uri(source), uri=True, timeout=30.0)
        try:
            dst = sqlite3.connect(str(target), timeout=30.0)
            try:
                src.backup(dst)
            finally:
                dst.close()
        finally:
            src.close()

    @staticmethod
    def _restore_chat_rows(backup_db: Path, live_db: Path, characters: Sequence[str]) -> None:
        """Replace ONLY these characters' conversations/messages in the live chat DB, in one transaction."""
        fresh = not live_db.is_file()                              # no live chat DB yet: start from the backup's schema
        if fresh:
            BackupManager._copy_database(backup_db, live_db)
        con = sqlite3.connect(Path(live_db).resolve().as_uri() + "?mode=rw", uri=True, timeout=30.0, isolation_level=None)
        try:
            con.execute("ATTACH DATABASE ? AS bk", (_read_only_uri(backup_db),))
            live_tables, bk_tables = _tables(con, "main"), _tables(con, "bk")
            if "messages" not in live_tables or "messages" not in bk_tables:
                raise RestoreError("chat database has no messages table")
            marks = ",".join("?" for _ in characters)
            params = list(characters)

            def cid_expr(schema: str, table: str) -> str:
                return _CID_EXPR.format(col="character_id") if "character_id" in _columns(con, schema, table) else "'kira'"

            con.execute("BEGIN IMMEDIATE")
            try:
                if fresh:                                          # the copied file also holds other characters: they are not part of this restore
                    con.execute(f"DELETE FROM main.messages WHERE {cid_expr('main', 'messages')} NOT IN ({marks})", params)
                    if "conversations" in live_tables:
                        con.execute(f"DELETE FROM main.conversations WHERE {cid_expr('main', 'conversations')} NOT IN ({marks})", params)
                if "conversations" in live_tables and "conversations" in bk_tables:
                    live_cols = _columns(con, "main", "conversations")
                    shared = [c for c in live_cols if c in _columns(con, "bk", "conversations")]
                    cols = ", ".join(shared)
                    con.execute(
                        f"DELETE FROM main.messages WHERE {cid_expr('main', 'messages')} IN ({marks})", params)
                    con.execute(
                        f"DELETE FROM main.conversations WHERE {cid_expr('main', 'conversations')} IN ({marks}) "
                        f"OR id IN (SELECT id FROM bk.conversations WHERE {cid_expr('bk', 'conversations')} IN ({marks}))",
                        params + params)
                    con.execute(
                        f"INSERT INTO main.conversations({cols}) SELECT {cols} FROM bk.conversations "
                        f"WHERE {cid_expr('bk', 'conversations')} IN ({marks})", params)
                else:
                    con.execute(
                        f"DELETE FROM main.messages WHERE {cid_expr('main', 'messages')} IN ({marks})", params)
                live_cols = _columns(con, "main", "messages")
                bk_cols = _columns(con, "bk", "messages")
                shared = [c for c in live_cols if c in bk_cols and c != "id"]   # new ids: other characters' rows may already use the old ones
                cols = ", ".join(shared)
                con.execute(
                    f"INSERT INTO main.messages({cols}) SELECT {cols} FROM bk.messages "
                    f"WHERE {cid_expr('bk', 'messages')} IN ({marks}) ORDER BY id", params)
                con.execute("COMMIT")
            except BaseException:
                con.execute("ROLLBACK")
                raise
        finally:
            con.close()


# --------------------------------------------------------------------------------------------------------------
# command line:  python -m kira.backup_manager list | restore [--backup NAME] [--character ID ...]
# Run it only while Kira is closed: another process cannot pause this process's auto-save gate.
# --------------------------------------------------------------------------------------------------------------
def main(argv: Sequence[str] | None = None) -> int:
    import argparse
    from .config import DATA_DIR

    parser = argparse.ArgumentParser(description="List or restore Kira rolling backups (close Kira first).")
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("list")
    restore = sub.add_parser("restore")
    restore.add_argument("--backup", default=None, help="backup folder name or path (default: newest)")
    restore.add_argument("--character", action="append", default=None, help="character id; repeat for several (default: all in the backup)")
    args = parser.parse_args(argv)
    manager = BackupManager(DATA_DIR)
    if args.command == "list":
        for path in manager.list_backups():
            print(path.name)
        return 0
    try:
        report = manager.restore(args.backup, character_ids=args.character)
    except (RestoreError, RestoreBusyError) as error:
        print(f"Restore failed: {error}")
        return 1
    print(f"Restored {', '.join(report.characters)} from {report.backup.name}; previous state kept in {report.restore_point}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
