"""Kira UI bridge contracts, dispatch, events and optional Qt transports."""

from .generated import COMMAND_NAMES, EVENT_TYPES, COMMAND_PAYLOAD_MODELS, CommandName, EventName
from .protocol import (
    PROTOCOL_VERSION, BridgeError, BridgeProtocolError, CommandRequest,
    CommandResponse, EventEnvelope, StreamChunk, redact_secrets,
)
from .dispatcher import BridgeDispatcher, build_service_handlers
from .events import BridgeEventHub
from .fake_core import FakeCore
from .runtime import UIBridgeRuntime
from .transports import (
    QT_TRANSPORTS_AVAILABLE, QWEBCHANNEL_AVAILABLE, WEBSOCKET_AVAILABLE,
    LoopbackWebSocketBridge, QWebChannelBridge,
)

__all__ = [
    "PROTOCOL_VERSION", "COMMAND_NAMES", "EVENT_TYPES", "COMMAND_PAYLOAD_MODELS", "CommandName", "EventName", "BridgeError", "BridgeProtocolError", "CommandRequest",
    "CommandResponse", "EventEnvelope", "StreamChunk", "redact_secrets",
    "BridgeDispatcher", "build_service_handlers", "BridgeEventHub", "FakeCore", "UIBridgeRuntime",
    "QT_TRANSPORTS_AVAILABLE", "QWEBCHANNEL_AVAILABLE", "WEBSOCKET_AVAILABLE",
    "LoopbackWebSocketBridge", "QWebChannelBridge",
]
