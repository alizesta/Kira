"""Persistent budgets, checkpoints, idempotency and single-writer fencing for KSE-10.2."""
from __future__ import annotations

import contextlib
import hashlib
import os
import re
import sqlite3
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterator, Mapping, Protocol
from uuid import uuid4

from .workflow_lifecycle import AuditJournal, WorkflowLifecycleError


_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA256_RE = re.compile(r"^[a-f0-9]{64}$")
_REVISION_RE = re.compile(r"^[a-fA-F0-9]{7,64}$")


class CoordinationError(RuntimeError):
    """A lease, budget or checkpoint operation was rejected."""


class BudgetExceeded(CoordinationError):
    """A task exceeded a configured execution budget."""


class LeaseConflict(CoordinationError):
    """Another non-expired writer owns the repository/worktree lease."""


class StaleWorker(CoordinationError):
    """The supplied lease fencing token is no longer current."""


class ReconciliationRequired(CoordinationError):
    """A previous side effect has an uncertain outcome and must be reconciled."""


@dataclass(frozen=True)
class BudgetLimits:
    wall_time_seconds: int = 3600
    model_tokens: int = 100_000
    model_cost_micros: int = 5_000_000
    process_count: int = 8
    disk_bytes: int = 2 * 1024 * 1024 * 1024
    retries: int = 5
    concurrency: int = 2

    def __post_init__(self) -> None:
        for name in (
            "wall_time_seconds", "model_tokens", "model_cost_micros",
            "process_count", "disk_bytes", "retries", "concurrency",
        ):
            value = getattr(self, name)
            if isinstance(value, bool) or not isinstance(value, int) or value < 0:
                raise ValueError(f"{name} budget must be a non-negative integer.")
        if self.wall_time_seconds < 1 or self.concurrency < 1:
            raise ValueError("Wall-time and concurrency budgets must be positive.")


@dataclass(frozen=True)
class Lease:
    worktree_key: str
    worktree_path: str
    task_id: str
    owner_id: str
    fencing_token: int
    expires_at: float


@dataclass(frozen=True)
class Checkpoint:
    task_id: str
    step_id: str
    idempotency_key: str
    status: str
    side_effect_started: bool
    fencing_token: int
    result_sha256: str | None


@dataclass(frozen=True)
class BudgetSnapshot:
    task_id: str
    elapsed_seconds: float
    tokens_used: int
    cost_micros_used: int
    processes_used: int
    disk_bytes_used: int
    retries_used: int
    concurrency_used: int
    cancelled: bool


class MaintenanceReconciliationVerifier(Protocol):
    def verify_and_consume(self, approval: Mapping[str, Any], *, task_id: str, step_id: str, idempotency_key: str, outcome: str, evidence_sha256: str) -> bool:
        """Authenticate owner reconciliation and consume its approval exactly once."""


class MaintenanceCoordinator:
    """SQLite-transactional coordinator; fencing protects against stale workers.

    The database is coordination state, not an authorization boundary. A caller
    must still hold the repository's OS-level permissions and KSE capability
    grants. AuditJournal is mandatory and records all durable control changes.
    """

    def __init__(
        self,
        database_path: Path,
        *,
        audit_journal: AuditJournal,
        source_revision: str,
        correlation_id: str,
        lease_ttl_seconds: int = 60,
        sqlite_timeout_seconds: float = 10.0,
        reconciliation_verifier: MaintenanceReconciliationVerifier | None = None,
    ) -> None:
        if not _REVISION_RE.fullmatch(source_revision or "") or not _ID_RE.fullmatch(correlation_id or ""):
            raise CoordinationError("Coordinator revision or correlation ID is invalid.")
        if isinstance(lease_ttl_seconds, bool) or not isinstance(lease_ttl_seconds, int) or not 5 <= lease_ttl_seconds <= 3600:
            raise ValueError("Lease TTL must be between 5 and 3600 seconds.")
        self.database_path = Path(database_path).expanduser()
        self.audit_journal = audit_journal
        self.source_revision = source_revision
        self.correlation_id = correlation_id
        self.lease_ttl_seconds = lease_ttl_seconds
        self.sqlite_timeout_seconds = sqlite_timeout_seconds
        self.reconciliation_verifier = reconciliation_verifier
        self._lock = threading.RLock()
        self._initialize()

    def _connect(self) -> sqlite3.Connection:
        connection = sqlite3.connect(
            self.database_path, timeout=self.sqlite_timeout_seconds,
            isolation_level=None,
        )
        connection.row_factory = sqlite3.Row
        connection.execute("PRAGMA foreign_keys=ON")
        connection.execute("PRAGMA synchronous=FULL")
        return connection

    @contextlib.contextmanager
    def _db(self) -> Iterator[sqlite3.Connection]:
        db = self._connect()
        try:
            yield db
            if db.in_transaction:
                db.commit()
        except Exception:
            if db.in_transaction:
                db.rollback()
            raise
        finally:
            db.close()

    @staticmethod
    def _has_reparse_ancestor(path: Path) -> bool:
        current = Path(path.anchor)
        for part in path.parts[1:]:
            current = current / part
            if current.is_symlink():
                return True
            is_junction = getattr(current, "is_junction", None)
            if callable(is_junction) and is_junction():
                return True
        return False

    def _initialize(self) -> None:
        parent = self.database_path.parent
        parent.mkdir(parents=True, exist_ok=True)
        if self._has_reparse_ancestor(self.database_path.absolute()):
            raise CoordinationError("Coordinator database path must not traverse symlinks or junctions.")
        with self._db() as db:
            db.execute("PRAGMA journal_mode=WAL")
            db.executescript("""
                CREATE TABLE IF NOT EXISTS task_budgets (
                    task_id TEXT PRIMARY KEY,
                    started_at REAL NOT NULL,
                    wall_limit INTEGER NOT NULL,
                    token_limit INTEGER NOT NULL,
                    token_used INTEGER NOT NULL DEFAULT 0,
                    cost_limit INTEGER NOT NULL,
                    cost_used INTEGER NOT NULL DEFAULT 0,
                    process_limit INTEGER NOT NULL,
                    processes_used INTEGER NOT NULL DEFAULT 0,
                    disk_limit INTEGER NOT NULL,
                    disk_used INTEGER NOT NULL DEFAULT 0,
                    retry_limit INTEGER NOT NULL,
                    retries_used INTEGER NOT NULL DEFAULT 0,
                    concurrency_limit INTEGER NOT NULL,
                    concurrency_used INTEGER NOT NULL DEFAULT 0,
                    cancelled INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE IF NOT EXISTS lease_fences (
                    worktree_key TEXT PRIMARY KEY,
                    last_token INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS worktree_leases (
                    worktree_key TEXT PRIMARY KEY,
                    worktree_path TEXT NOT NULL,
                    task_id TEXT NOT NULL,
                    owner_id TEXT NOT NULL,
                    fencing_token INTEGER NOT NULL,
                    expires_at REAL NOT NULL
                );
                CREATE TABLE IF NOT EXISTS checkpoints (
                    task_id TEXT NOT NULL,
                    step_id TEXT NOT NULL,
                    idempotency_key TEXT NOT NULL,
                    status TEXT NOT NULL,
                    side_effect INTEGER NOT NULL DEFAULT 0,
                    side_effect_started INTEGER NOT NULL DEFAULT 0,
                    fencing_token INTEGER NOT NULL,
                    result_sha256 TEXT,
                    updated_at REAL NOT NULL,
                    PRIMARY KEY (task_id, step_id),
                    UNIQUE (task_id, idempotency_key)
                );
            """)

    def _audit(self, event_type: str, task_id: str, details: Mapping[str, object]) -> None:
        try:
            self.audit_journal.append(
                event_type=event_type,
                correlation_id=self.correlation_id,
                source_revision=self.source_revision,
                details={"task_id": task_id, **dict(details)},
            )
        except (OSError, WorkflowLifecycleError, ValueError) as exc:
            raise CoordinationError("Durable audit append failed; coordinator operation was not committed.") from exc

    def configure_task(self, task_id: str, limits: BudgetLimits) -> None:
        self._validate_id(task_id, "task ID")
        if not isinstance(limits, BudgetLimits):
            raise CoordinationError("Typed BudgetLimits are required.")
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            if db.execute("SELECT 1 FROM task_budgets WHERE task_id=?", (task_id,)).fetchone():
                raise CoordinationError("Task budget already exists and cannot be silently reset.")
            self._audit("COORDINATOR_BUDGET_CONFIGURED", task_id, {
                "wall_time_seconds": limits.wall_time_seconds,
                "model_tokens": limits.model_tokens,
                "model_cost_micros": limits.model_cost_micros,
                "process_count": limits.process_count,
                "disk_bytes": limits.disk_bytes,
                "retries": limits.retries,
                "concurrency": limits.concurrency,
            })
            db.execute(
                """INSERT INTO task_budgets
                (task_id,started_at,wall_limit,token_limit,cost_limit,process_limit,
                 disk_limit,retry_limit,concurrency_limit)
                VALUES (?,?,?,?,?,?,?,?,?)""",
                (task_id,time.time(),limits.wall_time_seconds,limits.model_tokens,
                 limits.model_cost_micros,limits.process_count,limits.disk_bytes,
                 limits.retries,limits.concurrency),
            )

    def consume(self, task_id: str, dimension: str, amount: int) -> BudgetSnapshot:
        columns = {
            "tokens": ("token_used", "token_limit"),
            "cost_micros": ("cost_used", "cost_limit"),
            "disk_bytes": ("disk_used", "disk_limit"),
            "retries": ("retries_used", "retry_limit"),
        }
        if dimension not in columns:
            raise CoordinationError("Unsupported budget dimension.")
        if isinstance(amount, bool) or not isinstance(amount, int) or amount < 0:
            raise CoordinationError("Budget consumption must be a non-negative integer.")
        used_column, limit_column = columns[dimension]
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            row = self._task_row(db, task_id)
            self._assert_task_active(row)
            if time.time() - row["started_at"] > row["wall_limit"]:
                raise BudgetExceeded("Wall-time budget exhausted.")
            new_value = row[used_column] + amount
            if new_value > row[limit_column]:
                raise BudgetExceeded(f"{dimension} budget exhausted.")
            self._audit("COORDINATOR_BUDGET_CONSUMED", task_id, {
                "dimension": dimension, "amount": amount, "total": new_value,
            })
            db.execute(
                f"UPDATE task_budgets SET {used_column}=? WHERE task_id=?",
                (new_value, task_id),
            )
        return self.snapshot(task_id)

    def reserve_disk(self, task_id: str, amount: int) -> BudgetSnapshot:
        return self.consume(task_id, "disk_bytes", amount)

    def release_disk(self, task_id: str, amount: int) -> BudgetSnapshot:
        if isinstance(amount, bool) or not isinstance(amount, int) or amount < 0:
            raise CoordinationError("Disk release must be a non-negative integer.")
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            row = self._task_row(db, task_id)
            if row["disk_used"] < amount:
                raise CoordinationError("Disk reservation release exceeds the recorded reservation.")
            new_value = row["disk_used"] - amount
            self._audit("COORDINATOR_DISK_RESERVATION_RELEASED", task_id, {
                "amount": amount, "total": new_value,
            })
            db.execute("UPDATE task_budgets SET disk_used=? WHERE task_id=?", (new_value, task_id))
        return self.snapshot(task_id)

    def reserve_process(self, task_id: str) -> None:
        self._change_process_slots(task_id, 1)

    def release_process(self, task_id: str) -> None:
        self._change_process_slots(task_id, -1)

    @contextlib.contextmanager
    def process_slot(self, task_id: str) -> Iterator[None]:
        self.reserve_process(task_id)
        try:
            yield
        finally:
            self.release_process(task_id)

    def _change_process_slots(self, task_id: str, delta: int) -> None:
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            row = self._task_row(db, task_id)
            if delta > 0:
                self._assert_task_active(row)
            processes = row["processes_used"] + delta
            concurrency = row["concurrency_used"] + delta
            if processes < 0 or concurrency < 0:
                raise CoordinationError("Process slot release is unbalanced.")
            if delta > 0 and (
                processes > row["process_limit"] or concurrency > row["concurrency_limit"]
            ):
                raise BudgetExceeded("Process/concurrency budget exhausted.")
            self._audit(
                "COORDINATOR_PROCESS_SLOT_ACQUIRED" if delta > 0 else "COORDINATOR_PROCESS_SLOT_RELEASED",
                task_id, {"processes_used": processes, "concurrency_used": concurrency},
            )
            db.execute(
                "UPDATE task_budgets SET processes_used=?,concurrency_used=? WHERE task_id=?",
                (processes, concurrency, task_id),
            )

    def snapshot(self, task_id: str) -> BudgetSnapshot:
        with self._db() as db:
            row = self._task_row(db, task_id)
            return BudgetSnapshot(
                task_id=task_id,
                elapsed_seconds=max(0.0, time.time() - row["started_at"]),
                tokens_used=row["token_used"],
                cost_micros_used=row["cost_used"],
                processes_used=row["processes_used"],
                disk_bytes_used=row["disk_used"],
                retries_used=row["retries_used"],
                concurrency_used=row["concurrency_used"],
                cancelled=bool(row["cancelled"]),
            )

    def cancel_task(self, task_id: str, *, reason_code: str) -> None:
        self._validate_id(reason_code, "cancellation reason")
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            row = self._task_row(db, task_id)
            if row["cancelled"]:
                return
            self._audit("COORDINATOR_TASK_CANCELLED", task_id, {"reason_code": reason_code})
            db.execute("UPDATE task_budgets SET cancelled=1 WHERE task_id=?", (task_id,))

    def acquire_lease(
        self, *, worktree: Path, task_id: str, owner_id: str, ttl_seconds: int | None = None,
    ) -> Lease:
        self._validate_id(task_id, "task ID")
        self._validate_id(owner_id, "lease owner ID")
        requested_root = Path(worktree).expanduser().absolute()
        if self._has_reparse_ancestor(requested_root):
            raise CoordinationError("Writer lease path must not traverse symlinks or junctions.")
        root = requested_root.resolve(strict=True)
        if not root.is_dir():
            raise CoordinationError("Writer lease requires an existing canonical worktree directory.")
        key = hashlib.sha256(os.path.normcase(str(root)).encode("utf-8")).hexdigest()
        ttl = ttl_seconds or self.lease_ttl_seconds
        if isinstance(ttl, bool) or not isinstance(ttl, int) or not 5 <= ttl <= 3600:
            raise CoordinationError("Lease TTL is outside the supported bounds.")
        now = time.time()
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            self._assert_task_active(self._task_row(db, task_id))
            current = db.execute(
                "SELECT * FROM worktree_leases WHERE worktree_key=?", (key,)
            ).fetchone()
            if current is not None and current["expires_at"] > now:
                raise LeaseConflict(
                    f"Worktree is leased by task {current['task_id']} until {current['expires_at']:.3f}."
                )
            fence = db.execute(
                "SELECT last_token FROM lease_fences WHERE worktree_key=?", (key,)
            ).fetchone()
            token = (fence["last_token"] if fence else 0) + 1
            expires = now + ttl
            self._audit("COORDINATOR_WRITER_LEASE_ACQUIRED", task_id, {
                "worktree_key": key, "owner_id": owner_id,
                "fencing_token": token, "expires_at_unix": int(expires),
                "reclaimed_expired_lease": current is not None,
            })
            db.execute(
                """INSERT INTO lease_fences(worktree_key,last_token) VALUES(?,?)
                ON CONFLICT(worktree_key) DO UPDATE SET last_token=excluded.last_token""",
                (key, token),
            )
            db.execute(
                """INSERT INTO worktree_leases
                (worktree_key,worktree_path,task_id,owner_id,fencing_token,expires_at)
                VALUES(?,?,?,?,?,?)
                ON CONFLICT(worktree_key) DO UPDATE SET
                worktree_path=excluded.worktree_path,task_id=excluded.task_id,
                owner_id=excluded.owner_id,fencing_token=excluded.fencing_token,
                expires_at=excluded.expires_at""",
                (key,str(root),task_id,owner_id,token,expires),
            )
        return Lease(key, str(root), task_id, owner_id, token, expires)

    def assert_current_lease(self, lease: Lease) -> None:
        """Fail if the caller's fencing token is expired or superseded."""
        with self._db() as db:
            self._assert_lease(db, lease)

    def renew_lease(self, lease: Lease, *, ttl_seconds: int | None = None) -> Lease:
        ttl = ttl_seconds or self.lease_ttl_seconds
        if isinstance(ttl, bool) or not isinstance(ttl, int) or not 5 <= ttl <= 3600:
            raise CoordinationError("Lease TTL is outside the supported bounds.")
        now = time.time()
        expires = now + ttl
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            cursor = db.execute(
                """UPDATE worktree_leases SET expires_at=?
                WHERE worktree_key=? AND task_id=? AND owner_id=? AND fencing_token=? AND expires_at>?""",
                (expires,lease.worktree_key,lease.task_id,lease.owner_id,lease.fencing_token,now),
            )
            if cursor.rowcount != 1:
                raise StaleWorker("Lease expired or fencing token was superseded.")
            self._audit("COORDINATOR_WRITER_LEASE_RENEWED", lease.task_id, {
                "worktree_key": lease.worktree_key, "fencing_token": lease.fencing_token,
                "expires_at_unix": int(expires),
            })
        return Lease(
            lease.worktree_key, lease.worktree_path, lease.task_id,
            lease.owner_id, lease.fencing_token, expires,
        )

    def release_lease(self, lease: Lease) -> None:
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            cursor = db.execute(
                """DELETE FROM worktree_leases
                WHERE worktree_key=? AND task_id=? AND owner_id=? AND fencing_token=?""",
                (lease.worktree_key,lease.task_id,lease.owner_id,lease.fencing_token),
            )
            if cursor.rowcount != 1:
                raise StaleWorker("Cannot release a lease owned by a newer worker.")
            self._audit("COORDINATOR_WRITER_LEASE_RELEASED", lease.task_id, {
                "worktree_key": lease.worktree_key, "fencing_token": lease.fencing_token,
            })

    def prepare_step(
        self, *, lease: Lease, step_id: str, idempotency_key: str,
        side_effect: bool,
    ) -> Checkpoint:
        self._validate_id(step_id, "step ID")
        self._validate_id(idempotency_key, "idempotency key")
        if not isinstance(side_effect, bool):
            raise CoordinationError("Side-effect classification must be an explicit boolean.")
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            self._assert_lease(db, lease)
            self._assert_task_active(self._task_row(db, lease.task_id))
            row = db.execute(
                "SELECT * FROM checkpoints WHERE task_id=? AND step_id=?",
                (lease.task_id,step_id),
            ).fetchone()
            if row is not None:
                if row["idempotency_key"] != idempotency_key:
                    raise CoordinationError("Step already exists with a different idempotency key.")
                if bool(row["side_effect"]) != side_effect:
                    raise CoordinationError("Step side-effect classification cannot change across retries.")
                if row["status"] == "COMMITTED":
                    return self._checkpoint(row)
                if row["status"] == "UNKNOWN":
                    raise ReconciliationRequired("Step outcome is unknown; reconcile before retry.")
                if row["status"] == "PREPARED" and row["side_effect_started"]:
                    raise ReconciliationRequired("Step may have performed a side effect; reconcile before retry.")
                if row["status"] not in {"PREPARED", "FAILED"}:
                    raise CoordinationError("Checkpoint is not eligible for execution.")
                self._audit("COORDINATOR_STEP_RESUMED", lease.task_id, {
                    "step_id": step_id, "idempotency_key": idempotency_key,
                    "fencing_token": lease.fencing_token,
                })
                db.execute(
                    """UPDATE checkpoints SET status='PREPARED',side_effect_started=0,
                    fencing_token=?,updated_at=? WHERE task_id=? AND step_id=?""",
                    (lease.fencing_token,time.time(),lease.task_id,step_id),
                )
                row = db.execute(
                    "SELECT * FROM checkpoints WHERE task_id=? AND step_id=?",
                    (lease.task_id,step_id),
                ).fetchone()
                return self._checkpoint(row)
            self._audit("COORDINATOR_STEP_PREPARED", lease.task_id, {
                "step_id": step_id, "idempotency_key": idempotency_key,
                "side_effect": side_effect, "fencing_token": lease.fencing_token,
            })
            db.execute(
                """INSERT INTO checkpoints
                (task_id,step_id,idempotency_key,status,side_effect,side_effect_started,fencing_token,updated_at)
                VALUES(?,?,?,'PREPARED',?,0,?,?)""",
                (lease.task_id,step_id,idempotency_key,int(side_effect),lease.fencing_token,time.time()),
            )
            row = db.execute(
                "SELECT * FROM checkpoints WHERE task_id=? AND step_id=?",
                (lease.task_id,step_id),
            ).fetchone()
            return self._checkpoint(row)

    def mark_side_effect_started(self, *, lease: Lease, step_id: str) -> Checkpoint:
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            self._assert_lease(db, lease)
            self._assert_task_active(self._task_row(db, lease.task_id))
            row = self._checkpoint_row(db, lease.task_id, step_id)
            if row["status"] != "PREPARED" or not row["side_effect"]:
                raise CoordinationError("Only a prepared side-effect step can begin its side effect.")
            self._audit("COORDINATOR_SIDE_EFFECT_STARTED", lease.task_id, {
                "step_id": step_id, "idempotency_key": row["idempotency_key"],
                "fencing_token": lease.fencing_token,
            })
            db.execute(
                """UPDATE checkpoints SET side_effect_started=1,fencing_token=?,updated_at=?
                WHERE task_id=? AND step_id=?""",
                (lease.fencing_token,time.time(),lease.task_id,step_id),
            )
            return self._checkpoint(self._checkpoint_row(db, lease.task_id, step_id))

    def commit_step(
        self, *, lease: Lease, step_id: str, result_sha256: str,
    ) -> Checkpoint:
        if not isinstance(result_sha256, str) or not _SHA256_RE.fullmatch(result_sha256):
            raise CoordinationError("Checkpoint result SHA-256 is invalid.")
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            self._assert_lease(db, lease)
            row = self._checkpoint_row(db, lease.task_id, step_id)
            if row["status"] == "COMMITTED":
                if row["result_sha256"] != result_sha256:
                    raise CoordinationError("Committed idempotency key has a different result digest.")
                return self._checkpoint(row)
            if row["status"] != "PREPARED":
                raise ReconciliationRequired("Only a prepared step can be committed.")
            if row["side_effect"] and not row["side_effect_started"]:
                raise CoordinationError("Side-effect step must be marked started before it can be committed.")
            self._audit("COORDINATOR_STEP_COMMITTED", lease.task_id, {
                "step_id": step_id, "idempotency_key": row["idempotency_key"],
                "result_sha256": result_sha256, "fencing_token": lease.fencing_token,
            })
            db.execute(
                """UPDATE checkpoints SET status='COMMITTED',result_sha256=?,updated_at=?
                WHERE task_id=? AND step_id=?""",
                (result_sha256,time.time(),lease.task_id,step_id),
            )
            return self._checkpoint(self._checkpoint_row(db, lease.task_id, step_id))

    def fail_step(self, *, lease: Lease, step_id: str, reason_code: str) -> Checkpoint:
        self._validate_id(reason_code, "failure reason")
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            self._assert_lease(db, lease)
            row = self._checkpoint_row(db, lease.task_id, step_id)
            status = "UNKNOWN" if row["side_effect_started"] else "FAILED"
            self._audit("COORDINATOR_STEP_FAILED", lease.task_id, {
                "step_id": step_id, "status": status, "reason_code": reason_code,
                "fencing_token": lease.fencing_token,
            })
            db.execute(
                "UPDATE checkpoints SET status=?,updated_at=? WHERE task_id=? AND step_id=?",
                (status,time.time(),lease.task_id,step_id),
            )
            return self._checkpoint(self._checkpoint_row(db, lease.task_id, step_id))

    def reconcile_step(
        self, *, lease: Lease, step_id: str, outcome: str,
        evidence_sha256: str, approval: Mapping[str, Any],
    ) -> Checkpoint:
        if outcome not in {"APPLIED", "NOT_APPLIED"}:
            raise CoordinationError("Reconciliation outcome must be APPLIED or NOT_APPLIED.")
        if not isinstance(evidence_sha256, str) or not _SHA256_RE.fullmatch(evidence_sha256):
            raise CoordinationError("Reconciliation evidence SHA-256 is invalid.")
        if self.reconciliation_verifier is None:
            raise CoordinationError("Trusted owner reconciliation verifier is unavailable.")
        if not isinstance(approval, Mapping):
            raise CoordinationError("Typed owner reconciliation approval is required.")
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            self._assert_lease(db, lease)
            row = self._checkpoint_row(db, lease.task_id, step_id)
            if row["status"] != "UNKNOWN":
                raise CoordinationError("Only an unknown side-effect outcome can be reconciled.")
            if not self.reconciliation_verifier.verify_and_consume(
                approval, task_id=lease.task_id, step_id=step_id,
                idempotency_key=row["idempotency_key"], outcome=outcome,
                evidence_sha256=evidence_sha256,
            ):
                raise CoordinationError("Owner reconciliation approval was rejected or already consumed.")
            status = "COMMITTED" if outcome == "APPLIED" else "FAILED"
            self._audit("COORDINATOR_STEP_RECONCILED", lease.task_id, {
                "step_id": step_id, "outcome": outcome, "status": status,
                "evidence_sha256": evidence_sha256, "fencing_token": lease.fencing_token,
            })
            db.execute(
                """UPDATE checkpoints SET status=?,result_sha256=?,updated_at=?
                WHERE task_id=? AND step_id=?""",
                (status,evidence_sha256 if outcome == "APPLIED" else None,
                 time.time(),lease.task_id,step_id),
            )
            return self._checkpoint(self._checkpoint_row(db, lease.task_id, step_id))

    def recover_interrupted_steps(self, *, task_id: str) -> tuple[str, ...]:
        """Fence side effects whose worker died after announcing their start."""
        with self._db() as db:
            db.execute("BEGIN IMMEDIATE")
            self._task_row(db, task_id)
            rows = db.execute(
                """SELECT step_id FROM checkpoints
                WHERE task_id=? AND status='PREPARED' AND side_effect_started=1""",
                (task_id,),
            ).fetchall()
            for row in rows:
                self._audit("COORDINATOR_STEP_OUTCOME_UNKNOWN", task_id, {
                    "step_id": row["step_id"], "reason_code": "WORKER_INTERRUPTED",
                })
                db.execute(
                    "UPDATE checkpoints SET status='UNKNOWN',updated_at=? WHERE task_id=? AND step_id=?",
                    (time.time(),task_id,row["step_id"]),
                )
            return tuple(row["step_id"] for row in rows)

    def checkpoint(self, task_id: str, step_id: str) -> Checkpoint | None:
        with self._db() as db:
            row = db.execute(
                "SELECT * FROM checkpoints WHERE task_id=? AND step_id=?",
                (task_id,step_id),
            ).fetchone()
            return self._checkpoint(row) if row else None

    def _assert_lease(self, db: sqlite3.Connection, lease: Lease) -> None:
        row = db.execute(
            "SELECT * FROM worktree_leases WHERE worktree_key=?",
            (lease.worktree_key,),
        ).fetchone()
        if (
            row is None or row["task_id"] != lease.task_id
            or row["owner_id"] != lease.owner_id
            or row["fencing_token"] != lease.fencing_token
            or row["expires_at"] <= time.time()
        ):
            raise StaleWorker("Lease is expired or fenced by a newer writer.")

    @staticmethod
    def _checkpoint_row(db: sqlite3.Connection, task_id: str, step_id: str):
        row = db.execute(
            "SELECT * FROM checkpoints WHERE task_id=? AND step_id=?",
            (task_id,step_id),
        ).fetchone()
        if row is None:
            raise CoordinationError("Checkpoint does not exist.")
        return row

    @staticmethod
    def _checkpoint(row: sqlite3.Row) -> Checkpoint:
        return Checkpoint(
            task_id=row["task_id"], step_id=row["step_id"],
            idempotency_key=row["idempotency_key"], status=row["status"],
            side_effect_started=bool(row["side_effect_started"]),
            fencing_token=row["fencing_token"], result_sha256=row["result_sha256"],
        )

    @staticmethod
    def _task_row(db: sqlite3.Connection, task_id: str):
        row = db.execute(
            "SELECT * FROM task_budgets WHERE task_id=?", (task_id,)
        ).fetchone()
        if row is None:
            raise CoordinationError("Task budget is not configured.")
        return row

    @staticmethod
    def _assert_task_active(row: sqlite3.Row) -> None:
        if row["cancelled"]:
            raise CoordinationError("Task is cancelled.")
        if time.time() - row["started_at"] > row["wall_limit"]:
            raise BudgetExceeded("Wall-time budget exhausted.")

    @staticmethod
    def _validate_id(value: str, label: str) -> None:
        if not isinstance(value, str) or not _ID_RE.fullmatch(value):
            raise CoordinationError(f"{label} is invalid.")
