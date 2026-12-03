"""Typed event fan-out from Core publishers to UI bridge subscribers."""
from __future__ import annotations

import logging
import threading
from collections.abc import Callable, Mapping
from datetime import datetime, timezone
from typing import Any
from uuid import uuid4

from .protocol import EventEnvelope, StreamChunk, redact_secrets

_LOGGER = logging.getLogger(__name__)


class BridgeEventHub:
    """Adapt application event publishers and deliver versioned event/stream envelopes."""

    def __init__(self) -> None:
        self._lock = threading.RLock()
        self._listeners: dict[str, Callable[[dict[str, Any]], Any]] = {}
        self._source_unsubscribes: list[Callable[[], Any]] = []
        self._stream_sequences: dict[tuple[str, str], int] = {}
        self._closed = False

    def subscribe(self, callback: Callable[[dict[str, Any]], Any]) -> Callable[[], None]:
        if not callable(callback):
            raise TypeError("event callback must be callable")
        token = uuid4().hex
        with self._lock:
            if self._closed:
                raise RuntimeError("event hub is closed")
            self._listeners[token] = callback

        def unsubscribe() -> None:
            with self._lock:
                self._listeners.pop(token, None)
        return unsubscribe

    def publish(
        self,
        event_type: str,
        payload: Mapping[str, Any] | None = None,
        *,
        character_id: str | None = None,
        session_id: str | None = None,
        request_id: str | None = None,
    ) -> EventEnvelope:
        event = EventEnvelope(
            event_type=event_type,
            payload=redact_secrets(dict(payload or {})),
            character_id=character_id,
            session_id=session_id,
            request_id=request_id,
        )
        self._deliver({"kind": "event", "event": _event_dict(event)})
        return event

    def publish_stream(
        self,
        stream_id: str,
        chunk: str,
        *,
        request_id: str | None = None,
        character_id: str | None = None,
        done: bool = False,
    ) -> StreamChunk:
        key = (str(stream_id), str(request_id or ""))
        with self._lock:
            sequence = self._stream_sequences.get(key, 0)
            sequence += 1
            if done:
                self._stream_sequences.pop(key, None)
            else:
                self._stream_sequences[key] = sequence
        stream = StreamChunk(
            stream_id=stream_id, sequence=sequence, chunk=chunk,
            done=done, request_id=request_id,
        )
        self._deliver({
            "kind": "stream",
            "stream": {
                "protocol_version": stream.protocol_version,
                "stream_id": stream.stream_id,
                "sequence": stream.sequence,
                "chunk": stream.chunk,
                "done": stream.done,
                "request_id": stream.request_id,
                "character_id": character_id,
            },
        })
        return stream

    def attach_signal(self, source: Any, signal_name: str, callback: Callable[[], Any]) -> Callable[[], None]:
        """Attach a Qt-style signal to the event hub with deterministic teardown."""
        signal = getattr(source, signal_name, None)
        connect = getattr(signal, "connect", None)
        disconnect = getattr(signal, "disconnect", None)
        if not callable(connect) or not callable(disconnect):
            raise TypeError("signal source must expose connect/disconnect")
        connect(callback)

        def detach() -> None:
            try:
                disconnect(callback)
            except (RuntimeError, TypeError):
                _LOGGER.debug("Could not detach UI bridge signal listener")
            with self._lock:
                self._source_unsubscribes = [
                    item for item in self._source_unsubscribes if item is not detach
                ]

        with self._lock:
            closed = self._closed
            if not closed:
                self._source_unsubscribes.append(detach)
        if closed:
            detach()
            raise RuntimeError("event hub is closed")
        return detach

    def attach(self, source: Any, event_types: tuple[str, ...] | None = None) -> Callable[[], None]:
        subscribe = getattr(source, "subscribe", None)
        if not callable(subscribe):
            raise TypeError("event source must expose subscribe(event_type, callback)")
        types = event_types or (
            "request_submitted", "request_started", "request_completed",
            "request_failed", "request_cancelled", "stream_started",
            "stream_chunk_received", "stream_completed", "stream_interrupted",
            "message_saved", "history_loaded", "persistence_failed",
            "conversation_archived", "conversation_restored", "conversation_trashed",
        )
        created = []
        for event_type in types:
            try:
                unsubscribe = subscribe(event_type, self._on_source_event)
                if callable(unsubscribe):
                    created.append(unsubscribe)
            except (TypeError, ValueError, RuntimeError):
                continue
        with self._lock:
            if self._closed:
                for unsubscribe in reversed(created):
                    unsubscribe()
                raise RuntimeError("event hub is closed")
            self._source_unsubscribes.extend(created)

        def detach() -> None:
            for unsubscribe in reversed(created):
                try:
                    unsubscribe()
                except Exception:
                    _LOGGER.debug("Could not detach UI bridge event listener")
            with self._lock:
                self._source_unsubscribes = [
                    item for item in self._source_unsubscribes if item not in created
                ]
        return detach

    def _on_source_event(self, event: Any) -> None:
        if event is None:
            return
        event_type = getattr(event, "event_type", None)
        event_type = getattr(event_type, "value", event_type)
        payload = getattr(event, "payload", {})
        if not event_type or not isinstance(payload, Mapping):
            return
        session_id = getattr(event, "session_id", None)
        request_id = getattr(event, "request_id", None)
        character_id = payload.get("character_id")
        if event_type == "stream_chunk_received":
            chunk = payload.get("chunk", payload.get("text", payload.get("content")))
            if isinstance(chunk, str):
                self.publish_stream(
                    str(session_id or "default"), chunk,
                    request_id=request_id, character_id=character_id,
                )
                return
        if event_type in {"stream_completed", "stream_interrupted"}:
            self.publish_stream(
                str(session_id or "default"), "", request_id=request_id,
                character_id=character_id, done=True,
            )
        self.publish(
            str(event_type), payload, session_id=session_id,
            request_id=request_id, character_id=character_id,
        )

    def _deliver(self, message: dict[str, Any]) -> None:
        with self._lock:
            listeners = tuple(self._listeners.values())
        for callback in listeners:
            try:
                callback(message)
            except Exception:
                _LOGGER.debug("UI bridge event subscriber failed")

    def close(self) -> None:
        with self._lock:
            if self._closed:
                return
            self._closed = True
            unsubscribes, self._source_unsubscribes = self._source_unsubscribes, []
            self._listeners.clear()
            self._stream_sequences.clear()
        for unsubscribe in reversed(unsubscribes):
            try:
                unsubscribe()
            except Exception:
                _LOGGER.debug("Could not detach UI bridge source")


def _event_dict(event: EventEnvelope) -> dict[str, Any]:
    result = {
        "protocol_version": event.protocol_version,
        "event_id": event.event_id,
        "event_type": event.event_type,
        "timestamp": event.timestamp,
        "payload": dict(event.payload),
    }
    for key in ("character_id", "session_id", "request_id"):
        value = getattr(event, key)
        if value is not None:
            result[key] = value
    return result
