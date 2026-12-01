"""Thread-safe in-process notification bus shared by application modules.

The legacy keyword-payload API remains supported. Typed feature notifications use
subscribe_event() / publish_event() with the Core PublishedEvent contract; no
feature-specific or parallel event bus is created.
"""
from __future__ import annotations

import logging
from collections import defaultdict, deque
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from threading import Condition, RLock
from typing import Any

from ..core.interfaces.application_module import PublishedEvent


MAX_PENDING_PUBLICATIONS = 256


class EventBusBackpressureError(RuntimeError):
    """A publication was rejected because the bounded dispatch queue is full."""


_LOGGER = logging.getLogger(__name__)


@dataclass(frozen=True, slots=True)
class SubscriberFailure:
    event_name: str
    callback: Callable[..., Any]
    error: Exception


@dataclass(frozen=True, slots=True)
class EventPublishReport:
    event_name: str
    sequence: int
    delivered: int
    failures: tuple[SubscriberFailure, ...] = ()
    queued: bool = False


@dataclass(eq=False, slots=True)
class _Subscriber:
    callback: Callable[..., Any]
    receives_event: bool = False


@dataclass(slots=True)
class _PendingPublication:
    event_name: str
    payload: dict[str, Any]
    sequence: int
    typed_event: Any | None = None
    report: EventPublishReport | None = None


class EventBus:
    """One ordered in-process notification channel for all application modules.

    Subscriber changes are protected by a lock and callbacks run outside that
    lock. Publications are serialized through a FIFO queue. A callback may
    publish another event: that event is queued until every subscriber has
    received the current event, avoiding re-entrant delivery and deadlocks.
    Concurrent and nested publishers enqueue without blocking and receive a
    queued=True report; the active dispatcher drains those publications in
    sequence after the current subscriber snapshot.
    """

    def __init__(self) -> None:
        self._subscribers: dict[str, list[_Subscriber]] = defaultdict(list)
        self._condition = Condition(RLock())
        self._pending: deque[_PendingPublication] = deque()
        self._sequence = 0
        self._dispatching = False
        self._closed = False

    @staticmethod
    def _event_name(event_name: Any) -> str:
        value = getattr(event_name, "value", event_name)
        name = str(value or "").strip()
        if not name:
            raise ValueError("event_name is required")
        return name

    @staticmethod
    def _same_callback(left: Callable[..., Any], right: Callable[..., Any]) -> bool:
        if left is right:
            return True
        try:
            return bool(left == right)
        except Exception:
            return False

    def subscribe(self, event_name: str, callback: Callable[..., Any]) -> Callable[[], None]:
        """Subscribe to legacy keyword-payload events."""
        return self._subscribe(event_name, callback, receives_event=False)

    def subscribe_event(self, event_type: Any, callback: Callable[[Any], Any]) -> Callable[[], None]:
        """Subscribe to typed feature events published through the Core event contract."""
        return self._subscribe(event_type, callback, receives_event=True)

    def _subscribe(
        self, event_name: Any, callback: Callable[..., Any], *, receives_event: bool
    ) -> Callable[[], None]:
        name = self._event_name(event_name)
        if not callable(callback):
            raise ValueError("a callable callback is required")
        with self._condition:
            if self._closed:
                raise RuntimeError("EventBus is closed")
            subscribers = self._subscribers[name]
            for existing in subscribers:
                if existing.receives_event == receives_event and self._same_callback(existing.callback, callback):
                    return self._unsubscribe_callback(name, existing)
            subscriber = _Subscriber(callback, receives_event)
            subscribers.append(subscriber)
            return self._unsubscribe_callback(name, subscriber)

    def _unsubscribe_callback(self, event_name: str, subscriber: _Subscriber) -> Callable[[], None]:
        removed = False

        def unsubscribe() -> None:
            nonlocal removed
            with self._condition:
                if removed:
                    return
                removed = True
                current = self._subscribers.get(event_name)
                if current is None:
                    return
                try:
                    current.remove(subscriber)
                except ValueError:
                    return
                if not current:
                    self._subscribers.pop(event_name, None)

        return unsubscribe

    def publish(self, event_name: str, **payload: Any) -> EventPublishReport:
        """Publish a legacy event with keyword payload (backward compatible)."""
        report = self._enqueue(event_name, dict(payload), typed_event=None)
        self._record_publication(report, typed=False, field_count=len(payload))
        return report

    def publish_event(self, event: PublishedEvent) -> EventPublishReport:
        """Publish an immutable typed event without depending on its feature package."""
        required = (
            "event_type", "event_id", "timestamp", "session_id",
            "request_id", "payload", "metadata",
        )
        if event is None or any(not hasattr(event, name) for name in required):
            raise TypeError("event must implement the PublishedEvent contract")

        event_name = self._event_name(event.event_type)
        event_id = str(event.event_id or "").strip()
        if not event_id:
            raise ValueError("event_id is required")
        if not isinstance(event.payload, Mapping) or not isinstance(event.metadata, Mapping):
            raise TypeError("event payload and metadata must be mappings")

        payload = {
            "event": event,
            "event_id": event_id,
            "event_type": event_name,
            "timestamp": event.timestamp,
            "session_id": event.session_id,
            "request_id": event.request_id,
            "payload": event.payload,
            "metadata": event.metadata,
        }
        report = self._enqueue(event_name, payload, typed_event=event)
        self._record_publication(report, typed=True, field_count=len(payload))
        return report

    @staticmethod
    def _record_publication(report: EventPublishReport, *, typed: bool, field_count: int) -> None:
        """Best-effort telemetry; never inspect or serialize event payload values."""
        try:
            from ..runtime_logging import peek_runtime_log_writer

            writer = peek_runtime_log_writer()
            if writer is not None:
                writer.record_event(
                    "event_bus",
                    "event_published",
                    status="queued" if report.queued else "delivered",
                    details={
                        "event_name": report.event_name,
                        "sequence": report.sequence,
                        "delivered": report.delivered,
                        "failure_count": len(report.failures),
                        "typed": typed,
                        "field_count": field_count,
                    },
                )
        except Exception:
            pass

    def _enqueue(
        self, event_name: Any, payload: dict[str, Any], *, typed_event: Any | None
    ) -> EventPublishReport:
        name = self._event_name(event_name)
        publication = None
        should_drain = False

        with self._condition:
            if self._closed:
                raise RuntimeError("EventBus is closed")
            if len(self._pending) >= MAX_PENDING_PUBLICATIONS:
                raise EventBusBackpressureError(
                    f"EventBus pending queue is full ({MAX_PENDING_PUBLICATIONS})"
                )
            self._sequence += 1
            publication = _PendingPublication(name, payload, self._sequence, typed_event)
            self._pending.append(publication)
            if not self._dispatching:
                self._dispatching = True
                should_drain = True
            else:
                # Nested and concurrent publications are delivered after the
                # current fan-out; callers never block on another thread's callback.
                return EventPublishReport(name, publication.sequence, 0, queued=True)

        if should_drain:
            self._drain()

        return publication.report or EventPublishReport(
            name, publication.sequence, 0, queued=True
        )

    def _drain(self) -> None:
        while True:
            with self._condition:
                if not self._pending:
                    self._dispatching = False
                    self._condition.notify_all()
                    return
                publication = self._pending.popleft()
                subscribers = tuple(self._subscribers.get(publication.event_name, ()))

            delivered = 0
            failures: list[SubscriberFailure] = []
            for subscriber in subscribers:
                try:
                    if subscriber.receives_event:
                        if publication.typed_event is None:
                            continue
                        subscriber.callback(publication.typed_event)
                    else:
                        subscriber.callback(**publication.payload)
                    delivered += 1
                except Exception as exc:
                    failures.append(
                        SubscriberFailure(publication.event_name, subscriber.callback, exc)
                    )
                    _LOGGER.exception(
                        "Event subscriber failed: event=%s callback=%r",
                        publication.event_name,
                        subscriber.callback,
                    )

            report = EventPublishReport(
                publication.event_name,
                publication.sequence,
                delivered,
                tuple(failures),
            )
            with self._condition:
                publication.report = report

    def subscriber_count(self, event_name: str | None = None) -> int:
        with self._condition:
            if event_name is None:
                return sum(len(items) for items in self._subscribers.values())
            return len(self._subscribers.get(self._event_name(event_name), ()))

    def clear(self, event_name: str | None = None) -> None:
        """Remove subscribers; current fan-out snapshots are allowed to finish."""
        with self._condition:
            if event_name is None:
                self._subscribers.clear()
            else:
                self._subscribers.pop(self._event_name(event_name), None)

    def close(self) -> None:
        """Release all subscriptions and reject future publications/subscriptions."""
        with self._condition:
            if self._closed:
                return
            self._closed = True
            self._subscribers.clear()
