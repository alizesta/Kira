"""Hardware-free Core fixture for UI development and contract verification."""
from __future__ import annotations

import base64
from datetime import datetime, timezone
from typing import Any, Mapping

from .dispatcher import BridgeDispatcher
from .events import BridgeEventHub


class FakeCore:
    """A deterministic in-memory Core fixture; never used by production startup."""

    def __init__(self) -> None:
        self.events = BridgeEventHub()
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.settings: dict[str, Any] = {"active_character_id": "kira"}
        self.sessions: dict[str, dict[str, Any]] = {}
        self.conversations: dict[str, dict[str, Any]] = {}
        self.messages: dict[str, list[dict[str, Any]]] = {}
        self.turn_attachments: dict[tuple[str, str, str], list[dict[str, Any]]] = {}
        self._sequence = 0
        self._active_character_id = "kira"
        self.dispatcher = BridgeDispatcher({
            "chat.list_conversations": self._handle("chat.list_conversations", self._list_conversations),
            "chat.get_messages": self._handle("chat.get_messages", self._get_messages),
            "chat.get_turn_attachments": self._handle("chat.get_turn_attachments", self._get_turn_attachments),
            "chat.create_conversation": self._handle("chat.create_conversation", self._create_conversation),
            "chat.submit_message": self._handle("chat.submit_message", self._submit_message),
            "chat.cancel_request": self._handle("chat.cancel_request", lambda _p, _r: {"cancelled": True}),
            "chat.archive_conversation": self._handle("chat.archive_conversation", self._archive_conversation),
            "chat.delete_turn_messages": self._handle("chat.delete_turn_messages", self._delete_turn_messages),
            "session.list": self._handle("session.list", lambda _p, _r: list(self.sessions.values())),
            "session.create": self._handle("session.create", self._create_session),
            "session.activate": self._handle("session.activate", self._activate_session),
            "session.close": self._handle("session.close", self._close_session),
            "character.list": self._handle("character.list", lambda _p, _r: [
                {"id": "kira", "name": "Kira"}, {"id": "ren", "name": "Ren"},
                {"id": "mika", "name": "Mika"},
            ]),
            "character.set_active": self._handle("character.set_active", self._set_active_character),
            "emotion.current": self._handle("emotion.current", lambda p, _r: {
                "character_id": p["character_id"], "mood": "neutral", "intensity": 0
            }),
            "memory.list": self._handle("memory.list", []),
            "providers.get_routes": self._handle("providers.get_routes", []),
            "voice.status": self._handle("voice.status", {"ready": False, "reason": "fake backend"}),
            "voice.speak": self._handle("voice.speak", {"accepted": True}),
            "vision.snapshot": self._handle("vision.snapshot", {"available": False, "reason": "fake backend"}),
            "game_mode.permissions": self._handle("game_mode.permissions", {"capture": False, "tools": []}),
            "skills.list": self._handle("skills.list", []),
            "news.list": self._handle("news.list", []),
            "settings.get": self._handle("settings.get", self._get_settings),
            "settings.set": self._handle("settings.set", self._set_setting),
            "diagnostics.snapshot": self._handle("diagnostics.snapshot", {"status": "fake"}),
            "mcp.list": self._handle("mcp.list", []),
        })

    def _handle(self, command: str, result: Any):
        def handle(payload: Mapping[str, Any], request):
            self.calls.append((command, dict(payload)))
            return result(payload, request) if callable(result) else result
        return handle

    def _new_id(self, prefix: str) -> str:
        self._sequence += 1
        return prefix + "-" + str(self._sequence)

    def _list_conversations(self, payload, _request):
        character_id = str(payload["character_id"])
        statuses = set(payload.get("statuses") or ("active",))
        return [
            item for item in self.conversations.values()
            if item["character_id"] == character_id and item.get("status") in statuses
        ]

    def _get_messages(self, payload, _request):
        return list(self.messages.get(str(payload["conversation_id"]), ()))

    def _create_conversation(self, payload, _request):
        conversation_id = self._new_id("fake-conversation")
        item = {
            "id": conversation_id,
            "conversation_id": conversation_id,
            "character_id": str(payload["character_id"]),
            "title": str(payload.get("title") or "New conversation"),
            "status": "active",
            "updated_at": datetime.now(timezone.utc).isoformat(),
        }
        self.conversations[conversation_id] = item
        self.messages[conversation_id] = []
        return item

    def _submit_message(self, payload, _request):
        conversation_id = str(payload.get("conversation_id") or "")
        if not conversation_id:
            raise ValueError("conversation_id is required by FakeCore")
        session_id = str(payload.get("session_id") or "")
        character_id = str(payload.get("character_id") or "")
        session = self.sessions.get(session_id)
        conversation = self.conversations.get(conversation_id)
        if (
            session is None or session.get("character_id") != character_id
            or conversation is None or conversation.get("character_id") != character_id
        ):
            raise ValueError("FakeCore rejected a conversation/session ownership mismatch")
        metadata = payload.get("metadata") if isinstance(payload.get("metadata"), Mapping) else {}
        turn_id = str(metadata.get("turn_id") or self._new_id("fake-turn"))
        attachments = [
            dict(item) for item in (payload.get("attachments") or ())
            if isinstance(item, Mapping)
        ]
        safe_attachments = [
            {"name": str(item.get("name") or "attachment"), "kind": str(item.get("kind") or "file")}
            for item in attachments
        ]
        self.turn_attachments[(session_id, conversation_id, turn_id)] = attachments
        self.messages.setdefault(conversation_id, []).append({
            "id": self._new_id("fake-message"),
            "role": "user",
            "content": str(payload.get("text") or ""),
            "created_at": datetime.now(timezone.utc).isoformat(),
            "attachments": safe_attachments,
            "metadata": {
                "turn_id": turn_id,
                "request_id": turn_id,
                "session_id": session_id,
                "character_id": character_id,
                "original_text": str(payload.get("text") or ""),
                "attachments": safe_attachments,
                "attachment_count": len(attachments),
            },
        })
        return {"accepted": True}

    def _get_turn_attachments(self, payload, _request):
        session_id = str(payload["session_id"])
        character_id = str(payload["character_id"])
        conversation_id = str(payload["conversation_id"])
        turn_id = str(payload["turn_id"])
        session = self.sessions.get(session_id)
        conversation = self.conversations.get(conversation_id)
        if (
            session is None or session.get("character_id") != character_id
            or session.get("conversation_id") != conversation_id
            or conversation is None or conversation.get("character_id") != character_id
        ):
            raise ValueError("The selected turn is not owned by this FakeCore session.")
        latest_user = next(
            (
                item for item in reversed(self.messages.get(conversation_id, []))
                if item.get("role") == "user"
            ),
            None,
        )
        latest_metadata = latest_user.get("metadata", {}) if isinstance(latest_user, Mapping) else {}
        if str(latest_metadata.get("turn_id") or "") != turn_id:
            raise ValueError("Only the latest user turn can be edited or regenerated.")
        restored = []
        for raw in self.turn_attachments.get((session_id, conversation_id, turn_id), []):
            item = dict(raw)
            kind = str(item.get("kind") or "")
            if kind in ("image", "file"):
                encoded = str(item.get("b64") or "")
                item["size"] = len(base64.b64decode(encoded, validate=True)) if encoded else 0
                suffix = str(item.get("name") or "").rsplit(".", 1)[-1].lower()
                item["mime"] = (
                    "image/png" if suffix == "png" else
                    "image/jpeg" if suffix in ("jpg", "jpeg") else
                    "image/webp" if suffix == "webp" else
                    "image/gif" if suffix == "gif" else
                    "application/octet-stream"
                )
            elif kind == "text":
                item["size"] = len(str(item.get("text") or "").encode("utf-8"))
                item["mime"] = "text/plain"
            restored.append(item)
        return restored

    def _archive_conversation(self, payload, _request):
        item = self.conversations.get(str(payload["conversation_id"]))
        if item is None or item["character_id"] != str(payload["character_id"]):
            return {"archived": False}
        item["status"] = "archived"
        return {"archived": True}

    def _delete_turn_messages(self, payload, _request):
        conversation_id = str(payload["conversation_id"])
        roles = set(payload["roles"])
        turn_id = str(payload["turn_id"])
        rows = self.messages.get(conversation_id, [])
        before = len(rows)
        self.messages[conversation_id] = [
            item for item in rows
            if not (
                item.get("role") in roles
                and str((item.get("metadata") or {}).get("turn_id") or "") == turn_id
            )
        ]
        if "user" in roles:
            for key in tuple(self.turn_attachments):
                if key[1] == conversation_id and key[2] == turn_id:
                    self.turn_attachments.pop(key, None)
        return before - len(self.messages[conversation_id])

    def _create_session(self, payload, _request):
        character_id = str(payload["character_id"])
        session_id = self._new_id("fake-session")
        session = {
            "session_id": session_id,
            "character_id": character_id,
            "conversation_id": None,
            "status": "active",
        }
        self.sessions[session_id] = session
        self._active_character_id = character_id
        return session

    def _activate_session(self, payload, _request):
        session = self.sessions.get(str(payload["session_id"]))
        if session is None or session["character_id"] != str(payload["character_id"]):
            return False
        conversation_id = payload.get("conversation_id")
        if conversation_id:
            conversation = self.conversations.get(str(conversation_id))
            if conversation is None or conversation["character_id"] != session["character_id"]:
                return False
            session["conversation_id"] = str(conversation_id)
        session["status"] = "active"
        self._active_character_id = session["character_id"]
        return True

    def _close_session(self, payload, _request):
        session = self.sessions.get(str(payload["session_id"]))
        if session is None or session["character_id"] != str(payload["character_id"]):
            return {"closed": False}
        session["status"] = "closed"
        return {"closed": True}

    def _set_active_character(self, payload, _request):
        self._active_character_id = str(payload["character_id"])
        self.settings["active_character_id"] = self._active_character_id
        return {"active_character_id": self._active_character_id}

    def _get_settings(self, payload, _request):
        return {"values": {key: self.settings.get(key) for key in payload.get("keys", [])}}

    def _set_setting(self, payload, _request):
        self.settings[str(payload["key"])] = payload["value"]
        return {"key": payload["key"], "value": payload["value"], "apply_mode": "live"}

    def dispatch(self, request: Mapping[str, Any]) -> dict[str, Any]:
        return self.dispatcher.dispatch(request)

    def close(self) -> None:
        self.dispatcher.close()
        self.events.close()
