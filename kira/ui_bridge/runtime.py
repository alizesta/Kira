"""Composition root for the UI bridge Core and its optional Qt transports."""
from __future__ import annotations

from typing import Any, Mapping

from .dispatcher import BridgeDispatcher, build_service_handlers
from .events import BridgeEventHub
from .transports import (
    LoopbackWebSocketBridge,
    QWebChannelBridge,
    WEBSOCKET_AVAILABLE,
    QWEBCHANNEL_AVAILABLE,
)


class UIBridgeRuntime:
    """Own one dispatcher/event hub and attach injected application publishers."""

    def __init__(
        self,
        services: Mapping[str, Any],
        *,
        event_sources: tuple[Any, ...] = (),
    ) -> None:
        self.events = BridgeEventHub()
        self.dispatcher = BridgeDispatcher(build_service_handlers(services))
        self._transports: list[Any] = []
        self._closed = False
        for source in event_sources:
            self.events.attach(source)

    def create_qwebchannel_object(self, parent=None) -> QWebChannelBridge:
        if self._closed:
            raise RuntimeError("UI bridge runtime is closed")
        if not QWEBCHANNEL_AVAILABLE:
            raise RuntimeError("PySide6 QtWebChannel is not installed")
        transport = QWebChannelBridge(self.dispatcher, self.events, parent)
        self._transports.append(transport)
        return transport

    def start_loopback_websocket(self, *, port: int = 0, parent=None) -> LoopbackWebSocketBridge:
        if self._closed:
            raise RuntimeError("UI bridge runtime is closed")
        if not WEBSOCKET_AVAILABLE:
            raise RuntimeError("PySide6 QtWebSockets is not installed")
        transport = LoopbackWebSocketBridge(self.dispatcher, self.events, parent)
        if not transport.listen(port):
            transport.close()
            raise OSError("Could not bind the Kira UI bridge to localhost")
        self._transports.append(transport)
        return transport

    def close(self) -> None:
        if self._closed:
            return
        self._closed = True
        for transport in reversed(self._transports):
            try:
                transport.close()
            except Exception:
                pass
        self._transports.clear()
        self.events.close()
        self.dispatcher.close()
