"""Hardware-free Core fixture for UI development and contract verification."""
from __future__ import annotations

from typing import Any, Mapping

from .dispatcher import BridgeDispatcher
from .events import BridgeEventHub


class FakeCore:
    """A deterministic bridge fixture; it does not pretend to implement real services."""

    def __init__(self) -> None:
        self.events = BridgeEventHub()
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.dispatcher = BridgeDispatcher({
            "chat.list_conversations": self._handle("chat.list_conversations", []),
            "chat.get_messages": self._handle("chat.get_messages", []),
            "chat.create_conversation": self._handle("chat.create_conversation", {"id": "fake-conversation"}),
            "chat.submit_message": self._handle("chat.submit_message", {"accepted": True, "request_id": "fake-request"}),
            "session.list": self._handle("session.list", []),
            "character.list": self._handle("character.list", [
                {"id": "kira", "name": "Kira"}, {"id": "ren", "name": "Ren"},
                {"id": "mika", "name": "Mika"},
            ]),
            "emotion.current": self._handle("emotion.current", {"mood": "neutral", "intensity": 0}),
            "memory.list": self._handle("memory.list", []),
            "providers.get_routes": self._handle("providers.get_routes", []),
            "voice.status": self._handle("voice.status", {"ready": False, "reason": "fake backend"}),
            "vision.snapshot": self._handle("vision.snapshot", {"available": False, "reason": "fake backend"}),
            "game_mode.permissions": self._handle("game_mode.permissions", {"capture": False, "tools": []}),
            "skills.list": self._handle("skills.list", []),
            "news.list": self._handle("news.list", []),
            "settings.get": self._handle("settings.get", {"values": {}}),
            "diagnostics.snapshot": self._handle("diagnostics.snapshot", {"status": "fake"}),
            "mcp.list": self._handle("mcp.list", []),
        })

    def _handle(self, command: str, result: Any):
        def handle(payload: Mapping[str, Any], request):
            self.calls.append((command, dict(payload)))
            return result
        return handle

    def dispatch(self, request: Mapping[str, Any]) -> dict[str, Any]:
        return self.dispatcher.dispatch(request)

    def close(self) -> None:
        self.dispatcher.close()
        self.events.close()
