"""Qt transports for the same transport-neutral UI bridge dispatcher.

QWebChannel is the phase-one in-process transport. The optional loopback
WebSocket server is intended for a future Tauri shell and binds only localhost.
"""
from __future__ import annotations

import json
import secrets
from typing import Any, Callable

from .dispatcher import BridgeDispatcher
from .events import BridgeEventHub

try:
    from PySide6.QtCore import QObject, QUrl, QUrlQuery, Signal, Slot
    from PySide6.QtNetwork import QHostAddress
    from PySide6.QtWebChannel import QWebChannel
except ImportError:  # Core and protocol remain usable without Qt installed.
    QObject = object  # type: ignore[assignment,misc]
    QUrl = QUrlQuery = Signal = Slot = QHostAddress = QWebChannel = None

try:
    from PySide6.QtWebSockets import QWebSocketServer
except ImportError:
    QWebSocketServer = None

QWEBCHANNEL_AVAILABLE = QWebChannel is not None
WEBSOCKET_AVAILABLE = QWebSocketServer is not None
QT_TRANSPORTS_AVAILABLE = QWEBCHANNEL_AVAILABLE or WEBSOCKET_AVAILABLE


if QWEBCHANNEL_AVAILABLE:
    class QWebChannelBridge(QObject):
        """QObject exported to the bundled web UI as window.kiraBridge."""

        eventReceived = Signal(str)

        def __init__(
            self,
            dispatcher: BridgeDispatcher,
            events: BridgeEventHub,
            parent: QObject | None = None,
        ) -> None:
            super().__init__(parent)
            self._dispatcher = dispatcher
            self._events = events
            self._unsubscribe = events.subscribe(self._forward_event)
            self._closed = False

        @Slot(str, result=str)
        def dispatch(self, raw_request: str) -> str:
            if self._closed:
                return json.dumps({
                    "protocol_version": 1, "request_id": "closed", "ok": False,
                    "payload": {}, "error": {
                        "code": "bridge_closed", "message": "Bridge is closed.",
                        "recoverable": True, "details": {},
                    },
                })
            try:
                request = json.loads(raw_request)
            except (TypeError, json.JSONDecodeError):
                request = None
            return json.dumps(
                self._dispatcher.dispatch(request),
                ensure_ascii=False, separators=(",", ":"), allow_nan=False,
            )

        def _forward_event(self, message: dict[str, Any]) -> None:
            self.eventReceived.emit(json.dumps(
                message, ensure_ascii=False, separators=(",", ":"), allow_nan=False
            ))

        def close(self) -> None:
            if self._closed:
                return
            self._closed = True
            self._unsubscribe()


if WEBSOCKET_AVAILABLE:
    class LoopbackWebSocketBridge(QObject):
        """Authenticated localhost WebSocket endpoint for a future external shell.

        The token is generated for each launch and supplied out-of-band to the
        shell. The server rejects non-loopback binds and unauthenticated sockets.
        """

        def __init__(
            self,
            dispatcher: BridgeDispatcher,
            events: BridgeEventHub,
            parent: QObject | None = None,
        ) -> None:
            super().__init__(parent)
            self._dispatcher = dispatcher
            self._events = events
            self._token = secrets.token_urlsafe(32)
            self._server = QWebSocketServer(
                "Kira UI Bridge", QWebSocketServer.SslMode.NonSecureMode, self
            )
            self._clients: set[Any] = set()
            self._unsubscribe = events.subscribe(self._broadcast)
            self._server.newConnection.connect(self._accept_pending)

        @property
        def token(self) -> str:
            """Return the one-launch token to the trusted native shell only."""
            return self._token

        @property
        def port(self) -> int:
            return self._server.serverPort()

        @property
        def url(self) -> str:
            return "ws://127.0.0.1:" + str(self.port) + "/kira"

        def listen(self, port: int = 0) -> bool:
            return bool(self._server.listen(QHostAddress(QHostAddress.SpecialAddress.LocalHost), port))

        def _accept_pending(self) -> None:
            while self._server.hasPendingConnections():
                socket = self._server.nextPendingConnection()
                query = QUrlQuery(socket.requestUrl())
                supplied = query.queryItemValue("token")
                origin = str(socket.origin() or "")
                if origin:
                    origin_url = QUrl(origin)
                    if (
                        origin_url.host().casefold() not in {"127.0.0.1", "localhost", "tauri.localhost"}
                        or origin_url.scheme().casefold() not in {"http", "https", "tauri"}
                    ):
                        socket.close()
                        socket.deleteLater()
                        continue
                if not secrets.compare_digest(str(supplied), self._token):
                    socket.close()
                    socket.deleteLater()
                    continue
                self._clients.add(socket)
                socket.textMessageReceived.connect(
                    lambda raw, client=socket: self._on_message(client, raw)
                )
                socket.disconnected.connect(
                    lambda client=socket: self._drop_client(client)
                )

        def _on_message(self, socket: Any, raw: str) -> None:
            if socket not in self._clients:
                return
            try:
                message = json.loads(raw)
                response = self._dispatcher.dispatch(message)
            except (TypeError, json.JSONDecodeError):
                response = {
                    "protocol_version": 1, "request_id": "invalid-request",
                    "ok": False, "payload": {}, "error": {
                        "code": "invalid_json", "message": "Request is not valid JSON.",
                        "recoverable": False, "details": {},
                    },
                }
            socket.sendTextMessage(json.dumps(
                response, ensure_ascii=False, separators=(",", ":"), allow_nan=False
            ))

        def _broadcast(self, message: dict[str, Any]) -> None:
            raw = json.dumps(message, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
            for socket in tuple(self._clients):
                try:
                    socket.sendTextMessage(raw)
                except RuntimeError:
                    self._drop_client(socket)

        def _drop_client(self, socket: Any) -> None:
            self._clients.discard(socket)
            socket.deleteLater()

        def close(self) -> None:
            self._unsubscribe()
            for socket in tuple(self._clients):
                socket.close()
            self._clients.clear()
            self._server.close()
if not QWEBCHANNEL_AVAILABLE:
    class QWebChannelBridge:
        def __init__(self, *args, **kwargs) -> None:
            raise RuntimeError("PySide6 QtWebChannel is not installed")


if not WEBSOCKET_AVAILABLE:
    class LoopbackWebSocketBridge:
        def __init__(self, *args, **kwargs) -> None:
            raise RuntimeError("PySide6 QtWebSockets is not installed")
