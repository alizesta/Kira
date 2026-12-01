"""Application-facing adapter for the Rust-owned long-term memory engine."""
from __future__ import annotations

import json
import logging
import queue
import threading
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from ..config import DATA_DIR
from ..memory_migration import migrate_character

_log = logging.getLogger(__name__)
_VALID_CHARACTERS = frozenset({"kira", "ren", "mika"})


class MemoryServiceAdapter:
    """Application adapter; Rust exclusively owns long-term memory policy and persistence."""

    def __init__(self) -> None:
        self._engines: dict[str, Any] = {}
        self._settings: dict[str, dict[str, Any]] = {}
        self._usage_hooks: dict[str, Any] = {}
        self._cooldowns: dict[str, float] = {}
        self._lock = threading.RLock()
        self._vector_workers: set[str] = set()
        self._vector_requested: set[str] = set()
        self._backfill_workers: set[str] = set()
        self._backfill_requested: set[str] = set()
        self._observation_queues: dict[str, queue.Queue] = {}
        self._observation_workers: set[str] = set()
        self._warmup_workers: set[str] = set()
        self._query_embedding_workers: set[str] = set()
        self._stopping = False
        self._stopped = False

    def start(self) -> None:
        """Re-enable worker scheduling when the application module restarts."""
        with self._lock:
            self._stopping = False
            self._stopped = False

    def _is_stopping(self) -> bool:
        with self._lock:
            return self._stopping

    def stop(self) -> None:
        """Drain in-flight memory workers, then checkpoint and back up every opened character store."""
        with self._lock:
            if self._stopped:
                return
            self._stopping = True

        deadline = time.monotonic() + 15.0
        worker_sets = (
            self._warmup_workers,
            self._observation_workers,
            self._backfill_workers,
            self._vector_workers,
            self._query_embedding_workers,
        )
        while True:
            with self._lock:
                active = any(worker_set for worker_set in worker_sets)
                pending = sum(items.qsize() for items in self._observation_queues.values())
                engines = tuple(self._engines.items())
            if not active:
                if pending:
                    _log.warning(
                        "%d queued memory observations will be recovered from durable chat history on next startup",
                        pending,
                    )
                break
            if time.monotonic() >= deadline:
                raise RuntimeError(
                    "Memory shutdown timed out before all workers drained; no checkpoint was attempted"
                )
            time.sleep(0.05)

        failures = []
        for character_id, engine in engines:
            try:
                backup_path = engine.checkpoint_and_backup()
                _log.info("Native memory checkpoint and verified backup completed for %s: %s", character_id, backup_path)
            except Exception as exc:
                failures.append(f"{character_id}: {type(exc).__name__}: {exc}")
                _log.exception("Native memory checkpoint/backup failed for %s", character_id)
        if failures:
            raise RuntimeError("Memory shutdown could not verify all character backups: " + "; ".join(failures))
        with self._lock:
            self._stopped = True

    def dispose(self) -> None:
        """Release native engine handles after the shutdown checkpoint has completed."""
        self.stop()
        with self._lock:
            self._engines.clear()
            self._settings.clear()
            self._usage_hooks.clear()
            self._cooldowns.clear()
            self._observation_queues.clear()

    @staticmethod
    def _character(character_id: str) -> str:
        value = str(character_id or "").strip().lower()
        if value not in _VALID_CHARACTERS:
            raise ValueError(f"Unsupported memory character: {value!r}")
        return value

    def _engine(self, character_id: str):
        character_id = self._character(character_id)
        with self._lock:
            if self._stopping:
                raise RuntimeError("Memory service is stopping")
            engine = self._engines.get(character_id)
            if engine is not None:
                return engine
            try:
                import kira_memory_engine
            except ImportError as exc:
                raise RuntimeError(
                    "The native Kira memory engine is not installed. Run scripts/build_rust_extension.bat; "
                    "Python memory fallback is intentionally disabled."
                ) from exc
            engine = kira_memory_engine.MemoryEngine(str(DATA_DIR), character_id, timeout_ms=250)
            migrate_character(engine, Path(DATA_DIR), character_id)
            self._engines[character_id] = engine
            self._schedule_backfill_worker(character_id)
            return engine

    def is_ready(self, character_id: str) -> bool:
        character_id = self._character(character_id)
        with self._lock:
            return character_id in self._engines

    def warm_up(self, character_id: str) -> None:
        character_id = self._character(character_id)
        with self._lock:
            if self._stopping or character_id in self._engines or character_id in self._warmup_workers:
                return
            self._warmup_workers.add(character_id)

        def worker() -> None:
            try:
                self._engine(character_id)
            except Exception:
                _log.warning("Native memory initialization failed for %s", character_id, exc_info=True)
            finally:
                with self._lock:
                    self._warmup_workers.discard(character_id)

        try:
            threading.Thread(target=worker, name=f"kira-memory-init-{character_id}", daemon=True).start()
        except RuntimeError:
            with self._lock:
                self._warmup_workers.discard(character_id)
            _log.warning("Could not start native memory initialization for %s", character_id, exc_info=True)
    @staticmethod
    def _now(now: float | None = None) -> int:
        return max(0, int(time.time() if now is None else now))

    def list_items(self, character_id: str, now: float | None = None) -> list[dict[str, Any]]:
        engine = self._engine(character_id)
        raw = engine.list_items(True, 10_000, self._now(now))
        items = json.loads(raw)
        if not isinstance(items, list):
            raise RuntimeError("Native memory engine returned an invalid item list")
        return items

    def initiative_candidates(self, character_id: str, now: float | None = None) -> list[dict[str, Any]]:
        """Return versioned, character-scoped event/promise DTOs from the Rust memory engine."""
        character_id = self._character(character_id)
        if not self.is_ready(character_id):
            self.warm_up(character_id)
            return []
        raw = self._engine(character_id).initiative_candidates_json(self._now(now))
        values = json.loads(raw)
        if not isinstance(values, list):
            raise RuntimeError("Native memory engine returned an invalid Initiative candidate list")
        from ..core.contracts import MemoryCandidate
        candidates = []
        for value in values:
            if not isinstance(value, dict):
                raise RuntimeError("Native memory engine returned an invalid Initiative candidate")
            candidate = MemoryCandidate.from_mapping(value)
            if candidate.character_id != character_id:
                raise RuntimeError("Native memory engine returned a cross-character Initiative candidate")
            candidates.append(candidate.to_mapping())
        return candidates

    def add_note(self, character_id: str, text: str) -> bool:
        self._engine(character_id).add_note(str(text or ""), self._now())
        return True

    def update_item(self, character_id: str, item_id: str, text: str) -> bool:
        return bool(self._engine(character_id).update_item(str(item_id), str(text or ""), self._now()))

    def delete_item(self, character_id: str, item_id: str) -> bool:
        return bool(self._engine(character_id).delete_item(str(item_id)))

    def forget_all(self, character_id: str) -> None:
        watermark = self._chat_max_message_id(character_id)
        self._engine(character_id).forget_all(str(watermark))

    def forget_conversation(self, character_id: str) -> None:
        self._engine(character_id).forget_conversation()

    @staticmethod
    def _chat_max_message_id(character_id: str) -> int:
        from .. import memory as chat_memory
        return max(0, int(chat_memory.max_message_id_strict(character_id)))

    def observe(self, character_id: str, role: str, content: str) -> None:
        """Queue a saved chat message; native migration/extraction never blocks the chat/UI thread."""
        try:
            from .. import memory as chat_memory
            from ..style_probe import classify

            character_id = self._character(character_id)
            role = str(role or "").strip().lower()
            if role not in {"user", "assistant", "system", "tool"}:
                return
            content = str(content or "")
            message_id = chat_memory.message_id_for(role, content, character_id)
            if message_id is None:
                # Never persist an unwatermarked transient ID. The durable chat
                # history backfill will pick this message up once it is committed.
                self._schedule_backfill_worker(character_id)
                return
            local_now = datetime.now().astimezone()
            item = (str(message_id), role, content, int(local_now.timestamp()), local_now.date().isoformat(),
                    local_now.hour, role != "assistant" or not classify(content, mode="chat"))
            with self._lock:
                if self._stopping:
                    return
                pending = self._observation_queues.setdefault(character_id, queue.Queue(maxsize=5_000))
                pending.put_nowait(item)
            self._schedule_observation_worker(character_id)
        except queue.Full:
            _log.warning("Native memory observation queue is full for %s; history backfill will recover the message", character_id)
            self._schedule_backfill_worker(character_id)
        except Exception:
            _log.warning("Could not queue native memory observation for %s", character_id, exc_info=True)
            try:
                self._schedule_backfill_worker(self._character(character_id))
            except Exception:
                _log.debug("History recovery could not be scheduled", exc_info=True)

    def _schedule_observation_worker(self, character_id: str) -> None:
        with self._lock:
            pending = self._observation_queues.get(character_id)
            if self._stopping or pending is None or pending.empty() or character_id in self._observation_workers:
                return
            self._observation_workers.add(character_id)

        def worker() -> None:
            try:
                while True:
                    try:
                        message_id, role, content, timestamp, local_date, local_hour, style_ok = pending.get(timeout=0.25)
                    except queue.Empty:
                        break
                    try:
                        self._engine(character_id).observe_message(
                            str(message_id), role, content, timestamp, local_date, local_hour, bool(style_ok),
                        )
                        self._schedule_vector_worker(character_id)
                    except Exception:
                        _log.warning("Native memory observation failed for %s", character_id, exc_info=True)
                        self._schedule_backfill_worker(character_id)
                    finally:
                        pending.task_done()
            finally:
                with self._lock:
                    self._observation_workers.discard(character_id)
                    restart = not pending.empty()
                if restart:
                    self._schedule_observation_worker(character_id)

        try:
            threading.Thread(target=worker, name=f"kira-memory-observe-{character_id}", daemon=True).start()
        except RuntimeError:
            with self._lock:
                self._observation_workers.discard(character_id)
            _log.warning("Could not start native observation worker for %s", character_id, exc_info=True)
            self._schedule_backfill_worker(character_id)
    def _query_embedding_bounded(self, character_id: str, query: str, config: dict, settings: dict):
        result_queue: queue.Queue = queue.Queue(maxsize=1)
        with self._lock:
            if self._stopping or character_id in self._query_embedding_workers:
                return None
            self._query_embedding_workers.add(character_id)
            cooldown = self._cooldowns.get(character_id, 0.0)

        def set_cooldown(value: float) -> None:
            with self._lock:
                self._cooldowns[character_id] = float(value)

        def worker() -> None:
            try:
                from ..evidence_memory_embeddings import EmbeddingService
                vectors = EmbeddingService().embed(
                    [str(query)], config=config, settings=settings, query=True,
                    cooldown_until=cooldown, set_cooldown=set_cooldown,
                    usage_hook=self._usage_hooks.get(character_id),
                )
                result_queue.put_nowait(vectors)
            except Exception:
                _log.debug("Bounded memory query embedding failed for %s", character_id, exc_info=True)
                try:
                    result_queue.put_nowait(None)
                except queue.Full:
                    pass
            finally:
                with self._lock:
                    self._query_embedding_workers.discard(character_id)

        try:
            threading.Thread(target=worker, name=f"kira-memory-query-vector-{character_id}", daemon=True).start()
        except RuntimeError:
            with self._lock:
                self._query_embedding_workers.discard(character_id)
            return None
        try:
            vectors = result_queue.get(timeout=0.12)
        except queue.Empty:
            _log.warning("Memory query embedding exceeded its 120 ms chat budget for %s; using lexical retrieval", character_id)
            return None
        return vectors[0] if vectors else None
    def build_block(
        self,
        character_id: str,
        older: list[dict[str, Any]] | None = None,
        *,
        voice_samples: bool = True,
        query: str | None = None,
        budget: int | None = None,
    ) -> str:
        try:
            character_id = self._character(character_id)
            if not self.is_ready(character_id):
                self.warm_up(character_id)
                _log.warning("Native memory for %s is still initializing; omitting memory block for this turn", character_id)
                return ""
            payload = json.dumps(older or [], ensure_ascii=False, separators=(",", ":"))
            config, settings = self._embedding_config(character_id)
            query_vector_json = None
            if query and config is not None:
                vector = self._query_embedding_bounded(character_id, query, config, settings)
                if vector:
                    query_vector_json = json.dumps(vector, separators=(",", ":"))
            return self._engine(character_id).build_block(
                payload, bool(voice_samples), self._now(), query,
                max(0, int(budget if budget is not None else 4200)),
                query_vector_json, config["tag"] if config else None,
                int(config["index_version"]) if config else 1,
                max(1, min(int(settings.get("memory_top_k", 6)), 50)),
            )
        except TimeoutError:
            _log.warning("Native memory read exceeded its turn budget for %s; continuing without memory", character_id)
            return ""
        except Exception:
            _log.warning("Native memory block unavailable for %s; continuing without memory", character_id, exc_info=True)
            return ""

    def query_from_context(self, context: list[dict[str, Any]] | None, character_id: str = "kira") -> str:
        import kira_memory_engine
        payload = json.dumps(context or [], ensure_ascii=False, separators=(",", ":"))
        return kira_memory_engine.query_from_context(payload)

    @staticmethod
    def budget_for(settings: dict[str, Any], router=None) -> int:
        """Keep route-dependent prompt budgeting in Python; memory content policy stays in Rust."""
        default_budget = 4200
        try:
            info = router.preview_route() if router is not None else None
            if info and info.get("kind") == "local":
                config = (settings.get("providers") or {}).get("ollama") or {}
                route = next((item for item in (settings.get("routes") or [])
                              if item.get("id") == info.get("route_id")), {})
                num_ctx = int(route.get("num_ctx") or config.get("num_ctx") or 4096)
                try:
                    from ..ollama_client import CHARS_PER_TOKEN
                except ImportError:
                    CHARS_PER_TOKEN = 3.2
                return max(800, min(default_budget, int(num_ctx * float(CHARS_PER_TOKEN) * 0.10)))
        except Exception:
            _log.debug("Could not calculate route-specific native memory budget", exc_info=True)
        return default_budget

    def needs_summary(self, character_id: str, total: int, window: int) -> bool:
        if not self.is_ready(character_id):
            self.warm_up(character_id)
            return False
        return bool(self._engine(character_id).needs_summary(max(0, int(total)), max(0, int(window))))

    def maintain(self, character_id: str, rows: list[dict[str, Any]], window: int) -> bool:
        character_id = self._character(character_id)
        if not self.is_ready(character_id):
            self.warm_up(character_id)
            return False
        normalized_rows = []
        from ..core.contracts import MessageAffect
        for row in rows or []:
            if not isinstance(row, dict):
                raise ValueError("summary history rows must be objects")
            normalized = dict(row)
            raw_affect = normalized.get("affect")
            if raw_affect is not None:
                if not isinstance(raw_affect, dict):
                    raise ValueError("message affect must be an object")
                affect = MessageAffect.from_mapping(raw_affect)
                if affect.character_id != character_id or affect.message_id != str(normalized.get("id") or ""):
                    raise ValueError("message affect scope or message ID does not match its history row")
                normalized["affect"] = affect.to_mapping()
            normalized_rows.append(normalized)
        payload = json.dumps(normalized_rows, ensure_ascii=False, separators=(",", ":"))
        return bool(self._engine(character_id).maintain(payload, max(0, int(window)), self._now()))

    def writer_cursor(self, character_id: str = "kira") -> int:
        if not self.is_ready(character_id):
            self.warm_up(character_id)
            return 0
        value = self._engine(character_id).get_cursor("writer_cursor")
        return max(0, int(value or 0))

    def set_writer_cursor(self, character_id: str, message_id: int) -> None:
        value = max(0, int(message_id))
        self._engine(character_id).set_cursor("writer_cursor", str(value))

    def ingest_model_facts(
        self, character_id: str, raw: str | dict[str, Any], events: list[dict[str, Any]],
        now: float | None = None, batch_id: str | None = None,
    ) -> tuple[int, list[str]]:
        raw_json = raw if isinstance(raw, str) else json.dumps(raw, ensure_ascii=False)
        sources_json = json.dumps(events or [], ensure_ascii=False)
        identity = batch_id or f"writer:{uuid.uuid4().hex}"
        result = self._engine(character_id).ingest_model_facts(
            identity, raw_json, sources_json, self._now(now),
        )
        if result is None:
            return 0, []
        report = json.loads(result)
        return int(report.get("accepted", 0)), list(report.get("rejected", []))

    def configure(self, settings: dict[str, Any], character_id: str = "kira", usage_hook=None) -> None:
        """Map RuntimeSettings to the Python-owned embedding provider; Rust receives vectors only."""
        character_id = self._character(character_id)
        with self._lock:
            if self._stopping:
                raise RuntimeError("Memory service is stopping")
            self._settings[character_id] = dict(settings or {})
            self._usage_hooks[character_id] = usage_hook
        self.warm_up(character_id)
        self._schedule_vector_worker(character_id)

    def _embedding_config(self, character_id: str):
        from ..evidence_memory_embeddings import build_embedding_config
        with self._lock:
            settings = dict(self._settings.get(character_id, {}))
        return build_embedding_config(settings), settings

    def process_vector_batch(self, character_id: str, limit: int = 16) -> int:
        character_id = self._character(character_id)
        if self._is_stopping():
            return 0
        config, settings = self._embedding_config(character_id)
        if config is None:
            return 0
        from ..evidence_memory_embeddings import EmbeddingService

        engine = self._engine(character_id)
        batch = json.loads(engine.pending_vector_batch(max(1, min(int(limit), 64))))
        if not batch:
            return 0
        texts = [str(item.get("text") or "") for item in batch]
        cooldown = self._cooldowns.get(character_id, 0.0)
        service = EmbeddingService()
        vectors = service.embed(
            texts, config=config, settings=settings, query=False,
            cooldown_until=cooldown,
            set_cooldown=lambda value: self._cooldowns.__setitem__(character_id, float(value)),
            usage_hook=self._usage_hooks.get(character_id),
        )
        if vectors is None:
            return 0
        saved = 0
        for item, vector in zip(batch, vectors):
            engine.save_vector(
                str(item["fact_id"]), config["tag"], int(config["index_version"]),
                json.dumps(vector, separators=(",", ":")), self._now(),
            )
            saved += 1
        return saved

    def _schedule_vector_worker(self, character_id: str) -> None:
        with self._lock:
            if self._stopping or character_id not in self._settings:
                return
            if character_id in self._vector_workers:
                self._vector_requested.add(character_id)
                return
            self._vector_workers.add(character_id)

        def worker() -> None:
            try:
                while not self._is_stopping() and self.process_vector_batch(character_id, 16):
                    pass
            except Exception:
                _log.warning("Native vector indexing failed for %s", character_id, exc_info=True)
            finally:
                with self._lock:
                    self._vector_workers.discard(character_id)
                    retry = character_id in self._vector_requested
                    self._vector_requested.discard(character_id)
                if retry:
                    self._schedule_vector_worker(character_id)

        try:
            threading.Thread(target=worker, name=f"kira-memory-vectors-{character_id}", daemon=True).start()
        except RuntimeError:
            with self._lock:
                self._vector_workers.discard(character_id)
            _log.warning("Could not start native vector worker for %s", character_id, exc_info=True)

    def retrieve(
        self, character_id: str, query: str, limit: int = 6, now: float | None = None,
    ) -> list[dict[str, Any]]:
        character_id = self._character(character_id)
        if not self.is_ready(character_id):
            self.warm_up(character_id)
            return []
        config, settings = self._embedding_config(character_id)
        vector_json = None
        if config is not None:
            from ..evidence_memory_embeddings import EmbeddingService
            service = EmbeddingService()
            result = service.embed(
                [str(query)], config=config, settings=settings, query=True,
                cooldown_until=self._cooldowns.get(character_id, 0.0),
                set_cooldown=lambda value: self._cooldowns.__setitem__(character_id, float(value)),
                usage_hook=self._usage_hooks.get(character_id),
            )
            if result:
                vector_json = json.dumps(result[0], separators=(",", ":"))
        raw = self._engine(character_id).retrieve(
            str(query), vector_json, config["tag"] if config else None,
            int(config["index_version"]) if config else 1,
            max(1, min(int(limit), 100)), self._now(now),
        )
        values = json.loads(raw)
        return values if isinstance(values, list) else []

    def backfill_history_batch(
        self, character_id: str, rows: list[tuple], now: float | None = None,
    ) -> dict[str, Any]:
        from ..style_probe import classify

        payload = []
        for message_id, role, content, created in rows[:500]:
            try:
                parsed = datetime.fromisoformat(str(created).replace("Z", "+00:00"))
                if parsed.tzinfo is None:
                    # Legacy chat timestamps were written with gmtime() as naive UTC.
                    parsed = parsed.replace(tzinfo=timezone.utc)
                stamp = parsed.astimezone()
            except (TypeError, ValueError):
                stamp = datetime.now().astimezone()
            payload.append({
                "id": str(message_id), "role": str(role), "content": str(content),
                "local_date": stamp.date().isoformat(), "local_hour": stamp.hour,
                "timestamp": max(0, int(stamp.timestamp())),
                "assistant_style_ok": str(role) != "assistant" or not classify(str(content), mode="chat"),
            })
        raw = self._engine(character_id).backfill_history_batch(
            json.dumps(payload, ensure_ascii=False, separators=(",", ":")), self._now(now),
        )
        return json.loads(raw)

    def _schedule_backfill_worker(self, character_id: str) -> None:
        with self._lock:
            if self._stopping:
                return
            if character_id in self._backfill_workers:
                self._backfill_requested.add(character_id)
                return
            self._backfill_workers.add(character_id)

        def worker() -> None:
            try:
                while not self._is_stopping():
                    report = self.backfill_history(character_id, 500)
                    if int(report.get("processed", 0)) < 500:
                        break
            except Exception:
                _log.warning("Native memory history backfill failed for %s", character_id, exc_info=True)
            finally:
                with self._lock:
                    self._backfill_workers.discard(character_id)
                    retry = character_id in self._backfill_requested
                    self._backfill_requested.discard(character_id)
                if retry:
                    self._schedule_backfill_worker(character_id)

        try:
            threading.Thread(target=worker, name=f"kira-memory-backfill-{character_id}", daemon=True).start()
        except RuntimeError:
            with self._lock:
                self._backfill_workers.discard(character_id)
            _log.warning("Could not start native history backfill for %s", character_id, exc_info=True)

    def backfill_history(self, character_id: str, limit: int = 3000) -> dict[str, Any]:
        from .. import memory as chat_memory

        engine = self._engine(character_id)
        cursor = int(engine.get_cursor("history_watermark") or 0)
        rows = chat_memory.rows_with_ids(limit=max(1, min(int(limit), 500)), after_id=cursor, character_id=character_id)
        return self.backfill_history_batch(character_id, rows)

    def current_value(self, character_id: str, predicate: str, subject: str = "user") -> str | None:
        if not self.is_ready(character_id):
            self.warm_up(character_id)
            return None
        return self._engine(character_id).current_value(str(predicate), str(subject), self._now())

    @staticmethod
    def normalize(character_id: str, value: str) -> str:
        import kira_memory_engine
        return kira_memory_engine.normalize_text(str(value or ""))

    def stats(self, character_id: str = "kira") -> dict[str, Any]:
        return json.loads(self._engine(character_id).stats_json())


# Backwards-compatible service name used by the application composition root.
MemoryService = MemoryServiceAdapter


_DEFAULT_MEMORY_SERVICE = None
_DEFAULT_MEMORY_SERVICE_LOCK = threading.Lock()


def get_default_memory_service() -> MemoryServiceAdapter:
    """Return the one application-owned memory service shared by DI and background brain jobs."""
    global _DEFAULT_MEMORY_SERVICE
    with _DEFAULT_MEMORY_SERVICE_LOCK:
        if _DEFAULT_MEMORY_SERVICE is None:
            _DEFAULT_MEMORY_SERVICE = MemoryServiceAdapter()
        return _DEFAULT_MEMORY_SERVICE
