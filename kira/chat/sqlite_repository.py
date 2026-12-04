"""Qt-free chat persistence and history.

The repository owns message and conversation SQL. Connection policy, schema
migration, snapshots, crash recovery and pending replay are composed services.
"""
from __future__ import annotations

import contextlib
import json
import sqlite3
import threading
import time
import uuid
from pathlib import Path
from typing import Any, Callable

from ..config import DB_PATH
from .sqlite_schema import SqliteSchemaManager
from .repository_contracts import ChatRepository
from .sqlite_connection import SQLITE_BUSY_TIMEOUT_SECONDS, SqliteConnectionManager  # noqa: F401
from .sqlite_recovery import SqliteRecoveryManager
from .sqlite_pending_queue import SqlitePendingMessageQueue
from .sqlite_snapshot import SqliteSnapshotManager
from .sqlite_conversation_repository import SqliteConversationRepository

DB_NAME = "kira_memory.sqlite3"
DEFAULT_CHARACTER = "kira"
SCHEMA_VERSION = 2
SNAPSHOTS_KEEP = 5
MAX_PENDING_MESSAGES = 500
MAX_PENDING_MEMORY_BYTES = 16 * 1024 * 1024
MAX_PENDING_SPOOL_BYTES = 16 * 1024 * 1024
# Connection timeout policy is owned by sqlite_connection.SqliteConnectionManager.


class PersistenceError(RuntimeError):
    """A persistence operation failed without silently discarding saved data."""


ChatStoreError = PersistenceError


def _character_id(value: str | None) -> str:
    return str(value or "").strip().lower() or DEFAULT_CHARACTER


def _legacy_conversation_id(character_id: str) -> str:
    # Stable across restarts and data-folder moves; legacy versions had one history per character.
    return str(uuid.uuid5(uuid.NAMESPACE_URL, f"kira:legacy-conversation:{_character_id(character_id)}"))


def _now() -> str:
    return time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime())


def _json_object(value: Any) -> dict[str, Any]:
    if isinstance(value, dict):
        return value
    if isinstance(value, str):
        try:
            parsed = json.loads(value)
            return parsed if isinstance(parsed, dict) else {}
        except (TypeError, ValueError):
            return {}
    return {}


class SqliteChatRepository:
    """Thread-safe SQLite repository retaining compatibility with Kira's legacy DB.

    db_path may be a path or a zero-argument provider. The default path is
    resolved at operation time so existing deployments/tests can override it.
    """

    def __init__(self, db_path=None):
        self._db_path = db_path if callable(db_path) else (lambda: Path(db_path or DB_PATH))
        self._connections = SqliteConnectionManager(self._db_path)
        self._lock = threading.RLock()
        self._pending: list[tuple] = []
        self._active_conversations: dict[str, str] = {}
        self.last_error: str | None = None
        self.startup_notes: list[str] = []
        self._snapshots = SqliteSnapshotManager(
            self._db_path, self._connections, db_name=DB_NAME, keep=SNAPSHOTS_KEEP,
        )
        self._recovery = SqliteRecoveryManager(
            db_path_provider=self._db_path,
            connection_manager=self._connections,
            read_rows=self._read_rows_full,
            read_conversations=self._read_conversations,
            merge_rows=self._merge,
            write_recovery_state=self._write_recovery_state,
            db_name=DB_NAME,
            persistence_error=PersistenceError,
        )
        self._pending_queue = SqlitePendingMessageQueue(
            db_path_provider=self._db_path,
            pending_getter=lambda: self._pending,
            pending_clearer=self._pending.clear,
            # Resolve the transaction boundary dynamically so instrumentation can replace _db.
            unit_of_work=lambda path=None: self._db(path),
            migrate_schema=self._migrate_schema,
            ensure_conversation_row=self._ensure_conversation_row,
            set_error=lambda message: setattr(self, "last_error", message),
            note_error=self._note_error,
            max_pending=MAX_PENDING_MESSAGES,
            max_pending_bytes=MAX_PENDING_MEMORY_BYTES,
            max_spool_bytes=MAX_PENDING_SPOOL_BYTES,
            persistence_error=PersistenceError,
        )
        self._schema_manager = SqliteSchemaManager(
            has_table=self._has_table,
            columns=self._columns,
            ensure_conversation_row=self._ensure_conversation_row,
            snapshot=self._snapshot,
            schema_version=SCHEMA_VERSION,
            persistence_error=PersistenceError,
            character_id=_character_id,
            legacy_conversation_id=_legacy_conversation_id,
            now=_now,
        )

        self._conversations = SqliteConversationRepository(
            db=self._db,
            lock=self._lock,
            migrate_schema=self._migrate_schema,
            ensure_conversation_row=self._ensure_conversation_row,
            note_error=self._note_error,
            flush_pending_locked=self._flush_pending_locked,
            snapshot=self._snapshot,
            pending=self._pending,
            active_conversations=self._active_conversations,
            character_id=_character_id,
            now=_now,
            json_object=_json_object,
            persistence_error=PersistenceError,
        )

    @property
    def db_path(self) -> Path:
        return Path(self._db_path())

    @contextlib.contextmanager
    def _db(self, path=None):
        with self._connections.unit_of_work(path) as con:
            yield con

    @staticmethod
    def _has_table(con, name: str) -> bool:
        return con.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (name,)).fetchone() is not None

    @staticmethod
    def _columns(con, table: str) -> set[str]:
        return {str(row[1]) for row in con.execute(f"PRAGMA table_info({table})")}

    def _healthy(self, path: Path) -> bool:
        return self._recovery.healthy(path)

    def _snapshot(self, kind: str) -> Path:
        return self._snapshots.create(kind)

    def _read_rows_full(self, path) -> list[tuple]:
        """Read legacy/current DB rows, including metadata and stream state; salvage readable rows."""
        path = Path(path)
        if not path.is_file():
            return []
        try:
            con = self._connections.connect_readonly(path, timeout_seconds=5)
        except sqlite3.Error:
            return []
        rows = []
        try:
            if not self._has_table(con, "messages"):
                return []
            cols = self._columns(con, "messages")
            cid_expr = "COALESCE(character_id, 'kira')" if "character_id" in cols else "'kira'"
            conv_expr = "conversation_id" if "conversation_id" in cols else "NULL"
            meta_expr = "metadata" if "metadata" in cols else "'{}'"
            status_expr = "status" if "status" in cols else "'complete'"
            ts_expr = "COALESCE(created_at, '')" if "created_at" in cols else "''"
            cur = con.execute(
                f"SELECT id, role, content, {ts_expr}, {cid_expr}, {conv_expr}, {meta_expr}, {status_expr} "
                "FROM messages ORDER BY id"
            )
            while True:
                try:
                    batch = cur.fetchmany(200)
                except sqlite3.Error:
                    break
                if not batch:
                    break
                for row in batch:
                    role, body = row[1], row[2]
                    if role not in ("user", "assistant", "system") or not str(body or "").strip():
                        continue
                    cid = _character_id(row[4])
                    rows.append((int(row[0]), str(role), str(body), str(row[3] or ""), cid,
                                 str(row[5]) if row[5] else _legacy_conversation_id(cid),
                                 json.dumps(_json_object(row[6]), ensure_ascii=False), str(row[7] or "complete")))
        except sqlite3.Error:
            pass
        finally:
            con.close()
        return rows

    def _read_conversations(self, path) -> list[dict[str, Any]]:
        path = Path(path)
        if not path.is_file():
            return []
        try:
            con = self._connections.connect_readonly(path, timeout_seconds=5)
        except sqlite3.Error:
            return []
        try:
            if not self._has_table(con, "conversations"):
                return []
            cols = self._columns(con, "conversations")
            if not {"id", "character_id"} <= cols:
                return []
            title = "title" if "title" in cols else "''"
            metadata = "metadata" if "metadata" in cols else "'{}'"
            status = "status" if "status" in cols else "'active'"
            created = "created_at" if "created_at" in cols else "''"
            updated = "updated_at" if "updated_at" in cols else created
            rows = con.execute(
                f"SELECT id, character_id, {title}, {metadata}, {status}, {created}, {updated} FROM conversations"
            ).fetchall()
            return [{
                "id": str(row[0]), "character_id": _character_id(row[1]), "title": str(row[2] or ""),
                "metadata": _json_object(row[3]), "status": str(row[4] or "active"),
                "created_at": str(row[5] or _now()), "updated_at": str(row[6] or row[5] or _now()),
            } for row in rows]
        except sqlite3.Error:
            return []
        finally:
            con.close()

    def _restore_conversation_metadata(self, conversations):
        if not conversations:
            return
        with self._db() as con:
            self._migrate_schema(con)
            for row in conversations:
                existing = con.execute(
                    "SELECT character_id FROM conversations WHERE id=?", (row["id"],)
                ).fetchone()
                if existing is not None and _character_id(existing["character_id"]) != _character_id(row["character_id"]):
                    raise PersistenceError("شناسه گفتگو در فایل پشتیبان به شخصیت دیگری تعلق دارد.")
                con.execute(
                    "INSERT INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) "
                    "VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET "
                    "title=excluded.title, metadata=excluded.metadata, status=excluded.status, "
                    "created_at=excluded.created_at, updated_at=excluded.updated_at",
                    (row["id"], row["character_id"], row["title"],
                     json.dumps(_json_object(row.get("metadata")), ensure_ascii=False),
                     row["status"], row["created_at"], row["updated_at"]),
                )

    def read_rows(self, path) -> list[tuple[str, str, str]]:
        return [(row[1], row[2], row[3]) for row in self._read_rows_full(path)]

    def read_rows_full(self, path):
        return self._read_rows_full(path)

    @staticmethod
    def _message_fields(row):
        """Normalize durable, merged and legacy tuple shapes to one message record."""
        if len(row) >= 8:
            message_id, role, body, stamp, cid, conv_id, metadata, status = row[:8]
        else:
            message_id = None
            role, body = row[0], row[1]
            stamp = row[2] if len(row) > 2 else ""
            cid = row[3] if len(row) > 3 else None
            conv_id = row[4] if len(row) > 4 else None
            metadata = row[5] if len(row) > 5 else "{}"
            status = row[6] if len(row) > 6 else "complete"
        cid = _character_id(cid)
        conv_id = str(conv_id) if conv_id else _legacy_conversation_id(cid)
        return (
            int(message_id) if message_id is not None else None,
            str(role), str(body), str(stamp or ""), cid, conv_id,
            json.dumps(_json_object(metadata), ensure_ascii=False), str(status or "complete"),
        )

    @staticmethod
    def _message_key(row):
        normalized = SqliteChatRepository._message_fields(row)
        return normalized[1], normalized[2], normalized[3], normalized[4], normalized[5]

    @staticmethod
    def _merge(*sources):
        """Stable union preserving existing IDs when they do not collide."""
        seen_keys, used_ids, output = set(), set(), []
        for source_order, rows in enumerate(sources):
            for index, raw_row in enumerate(rows):
                message_id, role, body, stamp, cid, conv_id, metadata, status = (
                    SqliteChatRepository._message_fields(raw_row)
                )
                key = (role, body, stamp, cid, conv_id)
                if key in seen_keys:
                    continue
                seen_keys.add(key)
                if message_id is not None and message_id in used_ids:
                    message_id = None
                if message_id is not None:
                    used_ids.add(message_id)
                output.append((
                    stamp, source_order, index, message_id, role, body, cid,
                    conv_id, metadata, status,
                ))
        output.sort(key=lambda item: (item[0], item[1], item[2]))
        next_id = max(used_ids, default=0) + 1
        merged = []
        for stamp, _, _, message_id, role, body, cid, conv_id, metadata, status in output:
            if message_id is None:
                message_id = next_id
                next_id += 1
            merged.append((message_id, role, body, stamp, cid, conv_id, metadata, status))
        return merged

    def _ensure_conversation_row(self, con, conversation_id: str, character_id: str, created_at=None):
        cid = _character_id(character_id)
        stamp = created_at or _now()
        con.execute(
            "INSERT OR IGNORE INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) "
            "VALUES (?, ?, '', '{}', 'active', ?, ?)",
            (conversation_id, cid, stamp, stamp),
        )
        row = con.execute("SELECT character_id FROM conversations WHERE id=?", (str(conversation_id),)).fetchone()
        if row is None or _character_id(row["character_id"]) != cid:
            raise PersistenceError("شناسه گفتگو به شخصیت دیگری تعلق دارد.")

    def _create_schema(self, con):
        """Compatibility entry point delegated to the schema manager."""
        return self._schema_manager.create_schema(con)

    def _migrate_schema(self, con):
        """Compatibility entry point delegated to the schema manager."""
        return self._schema_manager.migrate(con)

    def _write_all(self, rows):
        """Transactional message rewrite preserving non-conflicting IDs."""
        self._write_recovery_state(rows, ())

    def _write_recovery_state(self, rows, conversations):
        """Atomically restore message rows and their conversation metadata."""
        with self._db() as con:
            self._migrate_schema(con)
            con.execute("DELETE FROM messages")
            for raw_row in rows:
                message_id, role, body, stamp, cid, conv_id, metadata, status = self._message_fields(raw_row)
                self._ensure_conversation_row(con, conv_id, cid, stamp or None)
                fields = (role, body, stamp or "", cid, conv_id, metadata or "{}", status or "complete")
                if message_id is None:
                    con.execute(
                        "INSERT INTO messages(role, content, created_at, character_id, conversation_id, metadata, status) "
                        "VALUES (?, ?, NULLIF(?, ''), ?, ?, ?, ?)",
                        fields,
                    )
                else:
                    con.execute(
                        "INSERT INTO messages(id, role, content, created_at, character_id, conversation_id, metadata, status) "
                        "VALUES (?, ?, ?, NULLIF(?, ''), ?, ?, ?, ?)",
                        (message_id, *fields),
                    )
            for row in conversations:
                existing = con.execute(
                    "SELECT character_id FROM conversations WHERE id=?", (row["id"],)
                ).fetchone()
                if existing is not None and _character_id(existing["character_id"]) != _character_id(row["character_id"]):
                    raise PersistenceError("شناسه گفتگو در فایل پشتیبان به شخصیت دیگری تعلق دارد.")
                con.execute(
                    "INSERT INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) "
                    "VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET "
                    "title=excluded.title, metadata=excluded.metadata, status=excluded.status, "
                    "created_at=excluded.created_at, updated_at=excluded.updated_at",
                    (row["id"], row["character_id"], row["title"],
                     json.dumps(_json_object(row.get("metadata")), ensure_ascii=False),
                     row["status"], row["created_at"], row["updated_at"]),
                )

    def _backup_dirs(self):
        return self._recovery.backup_dirs()

    def _latest_backup_rows(self):
        return self._recovery.latest_backup_rows()

    def _recover(self, reason: str) -> str:
        return self._recovery.recover(reason)

    def _note_error(self, exc):
        self.last_error = f"{type(exc).__name__}: {exc}"

    def init_db(self) -> list[str]:
        notes: list[str] = []
        with self._lock:
            try:
                self.db_path.parent.mkdir(parents=True, exist_ok=True)
                if not self._healthy(self.db_path):
                    notes.append(self._recover("بررسی سلامت فایل ناموفق بود"))
                self._connections.configure_database(self.db_path)
                with self._db() as con:
                    self._migrate_schema(con)
                    active_rows = con.execute(
                        "SELECT id, character_id FROM conversations WHERE status='active' "
                        "ORDER BY updated_at DESC, rowid DESC"
                    ).fetchall()
                    self._active_conversations.clear()
                    for row in active_rows:
                        self._active_conversations.setdefault(_character_id(row["character_id"]), str(row["id"]))
                self.last_error = None
            except (sqlite3.Error, OSError, PersistenceError) as exc:
                self._note_error(exc)
                notes.append(f"دیتابیس گفتگو باز نشد ({exc}). گفتگو فعلاً فقط در حافظه نگه داشته می‌شود.")
        self.startup_notes[:] = notes
        return notes

    def _pending_spool_path(self):
        return self._pending_queue.spool_path()

    def _pending_rows_locked(self):
        return self._pending_queue.rows_locked()

    def _queue_pending_locked(self, row):
        return self._pending_queue.enqueue_locked(row)

    def _flush_pending_locked(self):
        return self._pending_queue.flush_locked()

    def flush_pending(self) -> int:
        """Persist the in-memory and disk-spooled messages before application shutdown."""
        with self._lock:
            try:
                pending_count = len(self._pending_rows_locked())
                if not pending_count:
                    return 0
                self._flush_pending_locked()
            except (sqlite3.Error, OSError, PersistenceError) as exc:
                self._note_error(exc)
                raise PersistenceError(
                    f"Could not flush {pending_count if 'pending_count' in locals() else 'unknown'} "
                    f"pending chat messages: {exc}"
                ) from exc
            self.last_error = None
            return pending_count

    @staticmethod
    def _conversation_record(row):
        record = dict(row)
        record["metadata"] = _json_object(record.get("metadata"))
        return record

    def create_conversation(self, character_id=None, title="", metadata=None, conversation_id=None) -> dict[str, Any]:
        return self._conversations.create_conversation(character_id, title, metadata, conversation_id)

    def get_or_create_conversation(self, character_id=None) -> dict[str, Any]:
        return self._conversations.get_or_create_conversation(character_id)

    def get_conversation(self, conversation_id: str) -> dict[str, Any] | None:
        return self._conversations.get_conversation(conversation_id)

    def list_conversations(self, character_id=None) -> list[dict[str, Any]]:
        return self._conversations.list_conversations(character_id)

    def update_conversation(self, conversation_id: str, *, title=None, metadata=None, status=None) -> bool:
        return self._conversations.update_conversation(
            conversation_id, title=title, metadata=metadata, status=status
        )

    def update_conversation_lifecycle(self, changes: list[dict[str, Any]]) -> bool:
        return self._conversations.update_conversation_lifecycle(changes)

    def mutate_conversations(
        self,
        mutations: list[tuple[str, Callable[[dict[str, Any]], dict[str, Any]]]],
    ) -> dict[str, dict[str, Any]]:
        return self._conversations.mutate_conversations(mutations)

    def mutate_all_conversations(
        self,
        character_id: str | None,
        mutator: Callable[[dict[str, Any]], dict[str, Any]],
    ) -> dict[str, dict[str, Any]]:
        return self._conversations.mutate_all_conversations(character_id, mutator)

    def close_conversation(self, conversation_id: str) -> bool:
        return self._conversations.close_conversation(conversation_id)

    def delete_conversation(self, conversation_id: str, *, expected_status: str | None = None) -> int:
        return self._conversations.delete_conversation(
            conversation_id, expected_status=expected_status
        )

    def add_message(self, role, content, character_id=None, *, conversation_id=None, metadata=None,
                    status="complete", message_id=None) -> bool:
        """Append idempotently; preserve queued writes and report overflow without evicting older messages."""
        cid = _character_id(character_id)
        role, body = str(role), str(content)
        if role not in ("user", "assistant", "system"):
            raise ValueError("role must be user, assistant or system")
        if status not in ("streaming", "complete", "interrupted", "failed", "cancelled"):
            raise ValueError("invalid message status")
        meta_json = json.dumps(_json_object(metadata), ensure_ascii=False, separators=(",", ":"))
        resolved_conv_id = str(conversation_id) if conversation_id else None
        fallback_conv_id = resolved_conv_id or self._active_conversations.get(cid)
        with self._lock:
            for attempt in (1, 2):
                try:
                    self._flush_pending_locked()
                    with self._db() as con:
                        self._migrate_schema(con)
                        if resolved_conv_id is None:
                            row = con.execute(
                                "SELECT id FROM conversations WHERE character_id=? AND status='active' ORDER BY updated_at DESC, rowid DESC LIMIT 1",
                                (cid,),
                            ).fetchone()
                            resolved_conv_id = str(row["id"]) if row else str(uuid.uuid4())
                            self._active_conversations[cid] = resolved_conv_id
                        row = con.execute("SELECT character_id FROM conversations WHERE id=?", (resolved_conv_id,)).fetchone()
                        if row is None:
                            self._ensure_conversation_row(con, resolved_conv_id, cid)
                        elif row["character_id"] != cid:
                            raise PersistenceError("شناسه گفتگو متعلق به شخصیت دیگری است.")
                        if message_id is not None:
                            existing_message = con.execute(
                                "SELECT character_id, conversation_id FROM messages WHERE id=?", (int(message_id),)
                            ).fetchone()
                            if existing_message and (
                                existing_message["character_id"] != cid or
                                existing_message["conversation_id"] != resolved_conv_id
                            ):
                                raise PersistenceError("شناسه پیام متعلق به گفتگوی دیگری است.")
                        if message_id is None:
                            con.execute(
                                "INSERT INTO messages(role, content, character_id, conversation_id, metadata, status) "
                                "VALUES (?, ?, ?, ?, ?, ?)",
                                (role, body, cid, resolved_conv_id, meta_json, status),
                            )
                        else:
                            con.execute(
                                "INSERT INTO messages(id, role, content, character_id, conversation_id, metadata, status) "
                                "VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET content=excluded.content, "
                                "metadata=excluded.metadata, status=excluded.status",
                                (int(message_id), role, body, cid, resolved_conv_id, meta_json, status),
                            )
                        con.execute("UPDATE conversations SET updated_at=? WHERE id=?", (_now(), resolved_conv_id))
                    self._active_conversations[cid] = resolved_conv_id
                    self.last_error = None
                    return True
                except PersistenceError:
                    raise
                except (sqlite3.Error, OSError) as exc:
                    self._note_error(exc)
                    if attempt == 1 and self._is_corruption(exc):
                        try:
                            self.startup_notes.append(self._recover(str(exc)))
                            continue
                        except (sqlite3.Error, OSError, PersistenceError) as recovery:
                            self._note_error(recovery)
                    break
            pending_conv = resolved_conv_id or fallback_conv_id or _legacy_conversation_id(cid)
            pending_row = (role, body, cid, pending_conv, meta_json, status, uuid.uuid4().hex)
            self._queue_pending_locked(pending_row)
            return False

    def delete_turn_messages(self, turn_id, *, character_id, conversation_id, roles):
        """Delete selected messages from the latest request-scoped turn atomically."""
        turn = str(turn_id or "").strip()
        conv_id = str(conversation_id or "").strip()
        cid = _character_id(character_id)
        allowed_roles = {str(role).strip() for role in (roles or ())}
        allowed_roles.intersection_update({"user", "assistant"})
        if not turn or not conv_id or not allowed_roles:
            raise ValueError("turn_id, conversation_id and at least one valid role are required")

        with self._lock:
            try:
                # Pending writes must be committed before deletion or they could reappear.
                self._flush_pending_locked()
                with self._db() as con:
                    self._migrate_schema(con)
                    conversation = con.execute(
                        "SELECT character_id, created_at FROM conversations WHERE id=?",
                        (conv_id,),
                    ).fetchone()
                    if conversation is None or _character_id(conversation["character_id"]) != cid:
                        raise PersistenceError("گفتگوی انتخاب‌شده متعلق به این شخصیت نیست.")

                    latest_user = con.execute(
                        "SELECT metadata FROM messages WHERE character_id=? AND conversation_id=? "
                        "AND role='user' ORDER BY COALESCE(created_at, '') DESC, id DESC LIMIT 1",
                        (cid, conv_id),
                    ).fetchone()
                    latest_metadata = _json_object(latest_user["metadata"]) if latest_user else {}
                    latest_turn = str(
                        latest_metadata.get("turn_id") or latest_metadata.get("request_id") or ""
                    )
                    if latest_turn != turn:
                        raise PersistenceError("فقط آخرین نوبت گفتگو قابل ویرایش یا تولید دوباره است.")

                    candidates = con.execute(
                        "SELECT id, role, metadata FROM messages "
                        "WHERE character_id=? AND conversation_id=? ORDER BY id",
                        (cid, conv_id),
                    ).fetchall()
                    message_ids = [
                        int(row["id"])
                        for row in candidates
                        if row["role"] in allowed_roles
                        and str(
                            (_json_object(row["metadata"]).get("turn_id")
                             or _json_object(row["metadata"]).get("request_id") or "")
                        ) == turn
                    ]
                    if not message_ids:
                        raise PersistenceError("پیام‌های نوبت انتخاب‌شده در تاریخچه پیدا نشدند.")

                    placeholders = ",".join("?" for _ in message_ids)
                    deleted = con.execute(
                        f"DELETE FROM messages WHERE character_id=? AND conversation_id=? "
                        f"AND id IN ({placeholders})",
                        (cid, conv_id, *message_ids),
                    ).rowcount
                    latest_stamp = con.execute(
                        "SELECT MAX(COALESCE(created_at, '')) FROM messages "
                        "WHERE character_id=? AND conversation_id=?",
                        (cid, conv_id),
                    ).fetchone()[0]
                    updated_at = str(latest_stamp or conversation["created_at"] or _now())
                    con.execute(
                        "UPDATE conversations SET updated_at=? WHERE id=? AND character_id=?",
                        (updated_at, conv_id, cid),
                    )
                return int(deleted or 0)
            except PersistenceError:
                raise
            except (sqlite3.Error, OSError) as exc:
                self._note_error(exc)
                raise PersistenceError(f"Could not replace chat turn: {exc}") from exc

    @staticmethod
    def _is_corruption(exc) -> bool:
        if isinstance(exc, sqlite3.DatabaseError) and not isinstance(exc, (sqlite3.OperationalError, sqlite3.IntegrityError)):
            return True
        message = str(exc).lower()
        return any(token in message for token in ("malformed", "not a database", "disk image", "corrupt", "file is encrypted"))

    def update_stream_message(self, message_id: int, content: str, *, character_id=None,
                              conversation_id=None, metadata=None, status="streaming") -> bool:
        """Persist a stream snapshot under one stable message id (no duplicate rows per chunk)."""
        cid = _character_id(character_id)
        if status not in ("streaming", "complete", "interrupted", "failed", "cancelled"):
            raise ValueError("invalid message status")
        if conversation_id is None:
            conversation_id = self.get_or_create_conversation(cid)["id"]
        meta_json = json.dumps(_json_object(metadata), ensure_ascii=False, separators=(",", ":"))
        with self._lock, self._db() as con:
            self._migrate_schema(con)
            row = con.execute("SELECT character_id FROM conversations WHERE id=?", (str(conversation_id),)).fetchone()
            if row is not None and row["character_id"] != cid:
                raise PersistenceError("شناسه گفتگو متعلق به شخصیت دیگری است.")
            self._ensure_conversation_row(con, str(conversation_id), cid)
            existing_message = con.execute(
                "SELECT character_id, conversation_id FROM messages WHERE id=?", (int(message_id),)
            ).fetchone()
            if existing_message and (
                existing_message["character_id"] != cid or
                existing_message["conversation_id"] != str(conversation_id)
            ):
                raise PersistenceError("شناسه پیام متعلق به گفتگوی دیگری است.")
            con.execute(
                "INSERT INTO messages(id, role, content, character_id, conversation_id, metadata, status) "
                "VALUES (?, 'assistant', ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET content=excluded.content, "
                "metadata=excluded.metadata, status=excluded.status",
                (int(message_id), str(content), cid, str(conversation_id), meta_json, status),
            )
            con.execute("UPDATE conversations SET updated_at=? WHERE id=?", (_now(), str(conversation_id)))
        return True

    def recent_messages(self, limit=12, character_id=None, conversation_id=None):
        limit = max(0, int(limit))
        if limit == 0:
            return []
        with self._lock:
            try:
                self._flush_pending_locked()
                with self._db() as con:
                    where, args = [], []
                    if character_id is not None:
                        where.append("character_id=?"); args.append(_character_id(character_id))
                    if conversation_id is not None:
                        where.append("conversation_id=?"); args.append(str(conversation_id))
                    clause = " WHERE " + " AND ".join(where) if where else ""
                    rows = con.execute(
                        f"SELECT role, content FROM messages{clause} ORDER BY COALESCE(created_at, '') DESC, id DESC LIMIT ?", (*args, limit)
                    ).fetchall()
                return [{"role": row[0], "content": row[1]} for row in reversed(rows)]
            except (sqlite3.Error, OSError) as exc:
                self._note_error(exc)
                try:
                    pending_rows = self._pending_rows_locked()
                except PersistenceError:
                    pending_rows = list(self._pending)
                kept = [row for row in pending_rows if
                        (character_id is None or row[2] == _character_id(character_id)) and
                        (conversation_id is None or row[3] == str(conversation_id))]
                return [{"role": row[0], "content": row[1]} for row in kept[-limit:]]

    def recent_message_records(self, limit=2000, character_id=None, conversation_id=None):
        """Return recent persisted records with metadata for crash-safe recovery policies."""
        try:
            page_size = max(0, min(int(limit), 5000))
        except (TypeError, ValueError, OverflowError):
            page_size = 0
        if page_size == 0:
            return []
        with self._lock:
            try:
                self._flush_pending_locked()
                with self._db() as con:
                    where, args = [], []
                    if character_id is not None:
                        where.append("character_id=?")
                        args.append(_character_id(character_id))
                    if conversation_id is not None:
                        where.append("conversation_id=?")
                        args.append(str(conversation_id))
                    clause = " WHERE " + " AND ".join(where) if where else ""
                    rows = con.execute(
                        "SELECT id, role, content, created_at, character_id, conversation_id, metadata, status "
                        f"FROM messages{clause} ORDER BY COALESCE(created_at, '') DESC, id DESC LIMIT ?",
                        (*args, page_size),
                    ).fetchall()
                return [{
                    "id": int(row["id"]), "role": str(row["role"]), "content": str(row["content"]),
                    "created_at": str(row["created_at"] or ""), "character_id": str(row["character_id"] or ""),
                    "conversation_id": str(row["conversation_id"] or ""),
                    "metadata": _json_object(row["metadata"]), "status": str(row["status"] or ""),
                } for row in reversed(rows)]
            except (sqlite3.Error, OSError) as exc:
                self._note_error(exc)
                raise PersistenceError(f"Could not inspect persisted chat message records: {exc}") from exc

    def get_messages(self, limit=1000, character_id=None, conversation_id=None, after_id=0):
        with self._lock:
            self._flush_pending_locked()
            with self._db() as con:
                where, args = ["id > ?"], [int(after_id)]
                if character_id is not None:
                    where.append("character_id=?"); args.append(_character_id(character_id))
                if conversation_id is not None:
                    where.append("conversation_id=?"); args.append(str(conversation_id))
                args.append(max(0, int(limit)))
                rows = con.execute(
                    "SELECT id, role, content, created_at, character_id, conversation_id, metadata, status "
                    f"FROM messages WHERE {' AND '.join(where)} ORDER BY COALESCE(created_at, '') ASC, id ASC LIMIT ?", args
                ).fetchall()
            return [{
                "id": int(row["id"]), "role": row["role"], "content": row["content"],
                "created_at": str(row["created_at"] or ""), "character_id": row["character_id"],
                "conversation_id": row["conversation_id"], "metadata": _json_object(row["metadata"]),
                "status": row["status"],
            } for row in rows]

    def messages_after(self, after_id=0, limit=500):
        """Return a stable ID-ordered page for consumers that apply their own filters.

        This cursor is monotonic by message ID, so imported messages with older
        timestamps cannot be skipped while paging.
        """
        try:
            cursor = max(0, int(after_id))
            page_size = max(1, min(int(limit), 5000))
        except (TypeError, ValueError, OverflowError) as exc:
            raise ValueError("after_id and limit must be integers") from exc
        with self._lock:
            self._flush_pending_locked()
            with self._db() as con:
                rows = con.execute(
                    "SELECT id, role, content, created_at, character_id, conversation_id, metadata, status "
                    "FROM messages WHERE id > ? ORDER BY id ASC LIMIT ?",
                    (cursor, page_size),
                ).fetchall()
        return [{
            "id": int(row["id"]), "role": str(row["role"]), "content": str(row["content"] or ""),
            "created_at": str(row["created_at"] or ""), "character_id": str(row["character_id"] or ""),
            "conversation_id": str(row["conversation_id"] or ""),
            "metadata": _json_object(row["metadata"]), "status": str(row["status"] or "complete"),
        } for row in rows]

    def get_transfer_messages(self, conversation_id, character_id, after_created_at="", after_id=0, limit=1000):
        """Read an ordered bounded page for portable export using a stable keyset cursor."""
        with self._lock:
            self._flush_pending_locked()
            with self._db() as con:
                rows = con.execute(
                    "SELECT id, role, content, created_at, character_id, conversation_id, metadata, status "
                    "FROM messages WHERE conversation_id=? AND character_id=? AND "
                    "(COALESCE(created_at, '') > ? OR (COALESCE(created_at, '') = ? AND id > ?)) "
                    "ORDER BY COALESCE(created_at, '') ASC, id ASC LIMIT ?",
                    (str(conversation_id), _character_id(character_id), str(after_created_at),
                     str(after_created_at), int(after_id), max(1, min(int(limit), 5000))),
                ).fetchall()
            return [{
                "id": int(row["id"]), "role": row["role"], "content": row["content"],
                "created_at": str(row["created_at"] or ""), "character_id": row["character_id"],
                "conversation_id": row["conversation_id"], "metadata": _json_object(row["metadata"]),
                "status": row["status"],
            } for row in rows]

    def message_id_for(self, role, content, character_id=None):
        with self._db() as con:
            if character_id is None:
                row = con.execute("SELECT id FROM messages WHERE role=? AND content=? AND (role='user' OR status='complete') ORDER BY COALESCE(created_at, '') DESC, id DESC LIMIT 1",
                                  (str(role), str(content))).fetchone()
            else:
                row = con.execute("SELECT id FROM messages WHERE role=? AND content=? AND character_id=? AND (role='user' OR status='complete') ORDER BY COALESCE(created_at, '') DESC, id DESC LIMIT 1",
                                  (str(role), str(content), _character_id(character_id))).fetchone()
        return int(row[0]) if row else None

    def rows_with_ids(self, limit=3000, after_id=0, character_id=None):
        """Evidence-memory cursor API: rows must advance monotonically by message ID."""
        try:
            with self._lock:
                self._flush_pending_locked()
                with self._db() as con:
                    if character_id is None:
                        rows = con.execute(
                            "SELECT id, role, content, created_at FROM messages "
                            "WHERE id > ? AND role IN ('user','assistant') "
                            "AND (role='user' OR status='complete') ORDER BY id ASC LIMIT ?",
                            (int(after_id), max(0, int(limit))),
                        ).fetchall()
                    else:
                        rows = con.execute(
                            "SELECT id, role, content, created_at FROM messages "
                            "WHERE id > ? AND character_id=? AND role IN ('user','assistant') "
                            "AND (role='user' OR status='complete') ORDER BY id ASC LIMIT ?",
                            (int(after_id), _character_id(character_id), max(0, int(limit))),
                        ).fetchall()
            return [(int(row[0]), str(row[1]), str(row[2]), str(row[3] or "")) for row in rows]
        except (sqlite3.Error, OSError) as exc:
            self._note_error(exc)
            return []

    def max_message_id(self, character_id=None):
        try:
            with self._db() as con:
                if character_id is None:
                    row = con.execute("SELECT COALESCE(MAX(id), 0) FROM messages").fetchone()
                else:
                    row = con.execute(
                        "SELECT COALESCE(MAX(id), 0) FROM messages WHERE character_id=?",
                        (_character_id(character_id),),
                    ).fetchone()
                return int(row[0])
        except (sqlite3.Error, OSError):
            return 0

    def max_message_id_strict(self, character_id=None):
        """Return the watermark or raise; forget-all must never reset it after a read failure."""
        try:
            with self._lock, self._db() as con:
                if character_id is None:
                    row = con.execute("SELECT COALESCE(MAX(id), 0) FROM messages").fetchone()
                else:
                    row = con.execute(
                        "SELECT COALESCE(MAX(id), 0) FROM messages WHERE character_id=?",
                        (_character_id(character_id),),
                    ).fetchone()
                return int(row[0])
        except (sqlite3.Error, OSError) as exc:
            self._note_error(exc)
            raise PersistenceError(f"Could not read the chat history watermark: {exc}") from exc

    def message_count(self, character_id=None, conversation_id=None):
        try:
            with self._lock, self._db() as con:
                where, args = [], []
                if character_id is not None:
                    where.append("character_id=?"); args.append(_character_id(character_id))
                if conversation_id is not None:
                    where.append("conversation_id=?"); args.append(str(conversation_id))
                clause = " WHERE " + " AND ".join(where) if where else ""
                return int(con.execute(f"SELECT COUNT(*) FROM messages{clause}", args).fetchone()[0])
        except (sqlite3.Error, OSError) as exc:
            self._note_error(exc)
            raise PersistenceError(f"Could not count chat messages: {exc}") from exc

    def pending_count(self):
        with self._lock:
            try:
                return len(self._pending_rows_locked())
            except (OSError, PersistenceError) as exc:
                self._note_error(exc)
                return len(self._pending)

    def list_snapshots(self, kind="cleared"):
        return self._snapshots.list(kind)

    def clear_memory(self, character_id=None):
        """Snapshot first, then delete only the requested character's messages."""
        with self._lock:
            try:
                # Flush first so a disk-spooled message cannot reappear after a clear.
                self._flush_pending_locked()
                with self._db() as con:
                    self._migrate_schema(con)
                    if not con.in_transaction:
                        con.execute("BEGIN IMMEDIATE")
                    count = int(con.execute("SELECT COUNT(*) FROM messages").fetchone()[0])
                    if count:
                        # The same BEGIN IMMEDIATE transaction stays open through
                        # snapshot and deletion, preventing concurrent inserts.
                        self._snapshot("cleared")
                    if character_id is None:
                        con.execute("DELETE FROM messages")
                    else:
                        con.execute("DELETE FROM messages WHERE character_id=?", (_character_id(character_id),))
            except (sqlite3.Error, OSError, PersistenceError) as exc:
                raise PersistenceError(f"پاک‌سازی ناموفق بود؛ داده‌ها حذف نشدند یا Snapshot قبلی حفظ شد. ({exc})") from exc
            if character_id is None:
                self._pending.clear()
                self._pending_queue.reset_pending_bytes()
            else:
                self._pending[:] = [row for row in self._pending if row[2] != _character_id(character_id)]
                self._pending_queue.recalculate_pending_bytes()

    def import_messages(self, source) -> int:
        """Append missing messages while preserving all non-conflicting message IDs."""
        source = Path(source)
        if not source.is_file():
            raise PersistenceError("فایل انتخاب‌شده پیدا نشد.")
        incoming = self._read_rows_full(source)
        incoming_conversations = self._read_conversations(source)
        if not incoming and not incoming_conversations:
            return 0
        with self._lock:
            try:
                self._flush_pending_locked()
                current = self._read_rows_full(self.db_path)
                seen_keys = {self._message_key(row) for row in current}
                current_ids = {int(row[0]) for row in current}
                source_ids = {
                    fields[0] for fields in (self._message_fields(row) for row in incoming)
                    if fields[0] is not None
                }
                used_ids = set(current_ids)
                next_id = max({0, *current_ids, *source_ids}) + 1
                new_rows = []
                for index, raw_row in enumerate(incoming):
                    source_id, role, body, stamp, cid, conv_id, metadata, status = self._message_fields(raw_row)
                    key = (role, body, stamp, cid, conv_id)
                    if key in seen_keys:
                        continue
                    seen_keys.add(key)
                    # Keep the source ID if unused; collisions receive a fresh ID
                    # above every existing and source ID to avoid changing references.
                    if source_id is None or source_id in used_ids:
                        while next_id in used_ids:
                            next_id += 1
                        message_id = next_id
                        next_id += 1
                    else:
                        message_id = source_id
                    used_ids.add(message_id)
                    new_rows.append((stamp, index, message_id, role, body, cid, conv_id, metadata, status))
                new_rows.sort(key=lambda row: (row[0], row[1]))
                current_conversation_ids = {
                    row["id"] for row in self._read_conversations(self.db_path)
                }
                has_new_conversations = any(
                    row["id"] not in current_conversation_ids for row in incoming_conversations
                )
                if not new_rows and not has_new_conversations:
                    return 0
                if current or current_conversation_ids:
                    self._snapshot("before-import")
                with self._db() as con:
                    self._migrate_schema(con)
                    for conversation in incoming_conversations:
                        existing = con.execute(
                            "SELECT character_id FROM conversations WHERE id=?", (conversation["id"],)
                        ).fetchone()
                        if existing is not None and _character_id(existing["character_id"]) != _character_id(conversation["character_id"]):
                            raise PersistenceError("شناسه گفتگوی واردشده به شخصیت دیگری تعلق دارد.")
                        con.execute(
                            "INSERT OR IGNORE INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) "
                            "VALUES (?, ?, ?, ?, ?, ?, ?)",
                            (conversation["id"], conversation["character_id"], conversation["title"],
                             json.dumps(conversation["metadata"], ensure_ascii=False), conversation["status"],
                             conversation["created_at"], conversation["updated_at"]),
                        )
                    for stamp, _, message_id, role, body, cid, conv_id, metadata, status in new_rows:
                        self._ensure_conversation_row(con, conv_id, cid, stamp or None)
                        con.execute(
                            "INSERT INTO messages(id, role, content, created_at, character_id, conversation_id, metadata, status) "
                            "VALUES (?, ?, ?, NULLIF(?, ''), ?, ?, ?, ?)",
                            (message_id, role, body, stamp or "", cid, conv_id, metadata, status),
                        )
                return len(new_rows)
            except (sqlite3.Error, OSError, PersistenceError) as exc:
                raise PersistenceError(f"ورود چت ناموفق بود (چیزی تغییر نکرد): {exc}") from exc

    def import_transfer_records(self, conversations, messages):
        """Atomically append validated transfer records without overwriting existing data."""
        with self._lock:
            self._flush_pending_locked()
            try:
                with self._db() as con:
                    self._migrate_schema(con)
                    conversation_map = {}
                    imported_conversations = remapped_conversations = 0
                    for item in conversations:
                        source_id = str(item["id"])
                        character_id = _character_id(item["character_id"])
                        existing = con.execute("SELECT character_id FROM conversations WHERE id=?", (source_id,)).fetchone()
                        target_id = source_id
                        if existing is not None and _character_id(existing["character_id"]) != character_id:
                            target_id = str(uuid.uuid4())
                            remapped_conversations += 1
                        conversation_map[source_id] = target_id
                        if existing is None or target_id != source_id:
                            con.execute(
                                "INSERT INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                                (target_id, character_id, str(item.get("title", "")),
                                 json.dumps(_json_object(item.get("metadata")), ensure_ascii=False),
                                 str(item.get("status", "active")), str(item.get("created_at", "")),
                                 str(item.get("updated_at", item.get("created_at", "")))),
                            )
                            imported_conversations += 1
                    signatures = set()
                    for row in con.execute("SELECT role, content, created_at, character_id, conversation_id, metadata, status FROM messages"):
                        signatures.add((str(row[0]), str(row[1]), str(row[2] or ""), _character_id(row[3]),
                                        str(row[4] or ""), json.dumps(_json_object(row[5]), ensure_ascii=False, sort_keys=True),
                                        str(row[6] or "complete")))
                    used_ids = {int(row[0]) for row in con.execute("SELECT id FROM messages")}
                    # If any non-duplicate ID collision occurs in a conversation, allocate
                    # fresh IDs for that conversation's imported messages as a group. This
                    # keeps equal-timestamp message order stable under the repository's
                    # (created_at, id) ordering contract.
                    order_remap_conversations = set()
                    seen_source_ids = set()
                    for item in messages:
                        source_id = item.get("id")
                        conv_id = conversation_map[str(item["conversation_id"])]
                        cid = _character_id(item["character_id"])
                        metadata = _json_object(item.get("metadata"))
                        signature = (
                            str(item["role"]), str(item["content"]), str(item.get("created_at", "")),
                            cid, conv_id, json.dumps(metadata, ensure_ascii=False, sort_keys=True),
                            str(item.get("status", "complete")),
                        )
                        if signature not in signatures and source_id is not None and (
                            int(source_id) in used_ids or int(source_id) in seen_source_ids
                        ):
                            order_remap_conversations.add(conv_id)
                        if source_id is not None:
                            seen_source_ids.add(int(source_id))
                    imported_messages = skipped_duplicates = remapped_messages = 0
                    for item in messages:
                        cid = _character_id(item["character_id"])
                        conv_id = conversation_map[str(item["conversation_id"])]
                        role, body = str(item["role"]), str(item["content"])
                        stamp = str(item.get("created_at", ""))
                        metadata = _json_object(item.get("metadata"))
                        status = str(item.get("status", "complete"))
                        meta_json = json.dumps(metadata, ensure_ascii=False, separators=(",", ":"))
                        signature = (role, body, stamp, cid, conv_id,
                                     json.dumps(metadata, ensure_ascii=False, sort_keys=True), status)
                        if signature in signatures:
                            skipped_duplicates += 1
                            continue
                        source_id = item.get("id")
                        if source_id is not None and int(source_id) not in used_ids and conv_id not in order_remap_conversations:
                            con.execute(
                                "INSERT INTO messages(id, role, content, created_at, character_id, conversation_id, metadata, status) VALUES (?, ?, ?, NULLIF(?, ''), ?, ?, ?, ?)",
                                (int(source_id), role, body, stamp, cid, conv_id, meta_json, status),
                            )
                            used_ids.add(int(source_id))
                        else:
                            if source_id is not None:
                                remapped_messages += 1
                            con.execute(
                                "INSERT INTO messages(role, content, created_at, character_id, conversation_id, metadata, status) VALUES (?, ?, NULLIF(?, ''), ?, ?, ?, ?)",
                                (role, body, stamp, cid, conv_id, meta_json, status),
                            )
                            used_ids.add(int(con.execute("SELECT last_insert_rowid()").fetchone()[0]))
                        signatures.add(signature)
                        imported_messages += 1
                    return {
                        "imported_conversations": imported_conversations,
                        "imported_messages": imported_messages,
                        "skipped_duplicates": skipped_duplicates,
                        "remapped_conversations": remapped_conversations,
                        "remapped_messages": remapped_messages,
                        "conversation_id_map": conversation_map,
                    }
            except (sqlite3.Error, OSError, PersistenceError, ValueError, TypeError) as exc:
                raise PersistenceError(f"ورود مکالمات ناموفق بود؛ تراکنش بازگردانی شد: {exc}") from exc

    def _ensure_conversation_rows(self, con, rows):
        for raw_row in rows:
            _, role, body, stamp, cid, conv_id, metadata, status = self._message_fields(raw_row)
            self._ensure_conversation_row(con, conv_id, cid, stamp or None)

    def restore_last_cleared(self):
        for snapshot in self.list_snapshots("cleared"):
            candidate = snapshot / DB_NAME
            if candidate.is_file():
                return self.import_messages(candidate)
        raise PersistenceError("هیچ پاک‌سازی قبلی برای بازگردانی پیدا نشد.")

    def conversation_context(self, limit=12, max_chars=12000, character_id=None, conversation_id=None):
        messages = self.recent_messages(max(1, int(limit)), character_id, conversation_id)
        kept, used = [], 0
        for item in reversed(messages):
            role = item.get("role")
            content = str(item.get("content") or "").strip()
            if role not in ("user", "assistant") or not content:
                continue
            content = content[-4000:]
            cost = len(content)
            if kept and used + cost > max_chars:
                break
            kept.append({"role": role, "content": content})
            used += cost
        return list(reversed(kept))
