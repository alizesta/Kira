"""Allowlisted command dispatcher over existing Kira application services.

The dispatcher is transport-neutral. It never imports Qt, opens devices, reads
arbitrary files, or invokes MCP tools. Optional domains remain unavailable until
their real application service is injected.
"""
from __future__ import annotations

import json
import logging
from urllib.parse import urlsplit, urlunsplit
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable, Mapping

from .. import routes as route_model
from .generated import COMMAND_NAMES, EVENT_TYPES
from .protocol import (
    PROTOCOL_VERSION,
    BridgeError,
    BridgeProtocolError,
    CommandRequest,
    CommandResponse,
    redact_secrets,
)

_LOGGER = logging.getLogger(__name__)
_SCHEMA_PATH = Path(__file__).with_name("ui-bridge-v1.schema.json")
_SENSITIVE_SETTING_KEYS = frozenset({
    "api_key", "provider_api_key", "tavily_api_key", "authorization",
    "access_token", "refresh_token", "password", "secret", "token",
})


def _schema() -> dict[str, Any]:
    value = json.loads(_SCHEMA_PATH.read_text(encoding="utf-8"))
    if value.get("$defs", {}).get("version", {}).get("const") != PROTOCOL_VERSION:
        raise RuntimeError("UI bridge schema version does not match protocol.py")
    return value


def _validate(schema: Mapping[str, Any], value: Any, path: str = "payload") -> None:
    expected = schema.get("type")
    if expected == "object":
        if not isinstance(value, Mapping):
            raise BridgeProtocolError(path + " must be an object")
        props = schema.get("properties") or {}
        for key in schema.get("required") or ():
            if key not in value:
                raise BridgeProtocolError(path + "." + key + " is required")
        for key, item in value.items():
            child = props.get(key)
            if child is None:
                if schema.get("additionalProperties") is False:
                    raise BridgeProtocolError(path + "." + str(key) + " is not allowed")
                continue
            _validate(child, item, path + "." + str(key))
    elif expected == "array":
        if not isinstance(value, (list, tuple)):
            raise BridgeProtocolError(path + " must be an array")
        if len(value) < schema.get("minItems", 0) or len(value) > schema.get("maxItems", 100000):
            raise BridgeProtocolError(path + " has an invalid number of items")
        for index, item in enumerate(value):
            _validate(schema.get("items") or {}, item, path + "[" + str(index) + "]")
    elif expected == "string":
        if not isinstance(value, str):
            raise BridgeProtocolError(path + " must be a string")
        if len(value) < schema.get("minLength", 0) or len(value) > schema.get("maxLength", 1000000):
            raise BridgeProtocolError(path + " has an invalid length")
        if "\x00" in value:
            raise BridgeProtocolError(path + " contains a null character")
    elif expected == "boolean":
        if not isinstance(value, bool):
            raise BridgeProtocolError(path + " must be a boolean")
    elif expected == "integer":
        if isinstance(value, bool) or not isinstance(value, int):
            raise BridgeProtocolError(path + " must be an integer")
    elif expected == "number":
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise BridgeProtocolError(path + " must be a number")
    if "enum" in schema and value not in schema["enum"]:
        raise BridgeProtocolError(path + " has an unsupported value")
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        if "minimum" in schema and value < schema["minimum"]:
            raise BridgeProtocolError(path + " is below its minimum")
        if "maximum" in schema and value > schema["maximum"]:
            raise BridgeProtocolError(path + " exceeds its maximum")


class BridgeDispatcher:
    """Validate, dispatch and serialize commands through an explicit allowlist."""

    def __init__(
        self,
        handlers: Mapping[str, Callable[[Mapping[str, Any], CommandRequest], Any]] | None = None,
        *,
        schema: Mapping[str, Any] | None = None,
    ) -> None:
        self._schema = dict(schema or _schema())
        self._command_schemas = self._schema.get("x-kira-commands") or {}
        if not isinstance(self._command_schemas, Mapping):
            raise RuntimeError("UI bridge command registry is malformed")
        if set(self._command_schemas) != COMMAND_NAMES or set(self._schema.get("x-kira-events") or ()) != EVENT_TYPES:
            raise RuntimeError("Generated UI bridge models are stale; run python -m kira.ui_bridge.codegen")
        self._handlers: dict[str, Callable[[Mapping[str, Any], CommandRequest], Any]] = {}
        self._closed = False
        for name, handler in dict(handlers or {}).items():
            self.register(name, handler)

    @property
    def commands(self) -> frozenset[str]:
        return frozenset(self._command_schemas)

    def register(
        self, command: str, handler: Callable[[Mapping[str, Any], CommandRequest], Any]
    ) -> None:
        if command not in self._command_schemas:
            raise ValueError("command is not in the UI bridge schema: " + str(command))
        if not callable(handler):
            raise TypeError("command handler must be callable")
        if self._closed:
            raise RuntimeError("bridge dispatcher is closed")
        self._handlers[command] = handler

    def unregister(self, command: str) -> None:
        self._handlers.pop(command, None)

    def dispatch(self, message: Mapping[str, Any]) -> dict[str, Any]:
        request_id = str(message.get("request_id") or "")[:256] if isinstance(message, Mapping) else ""
        try:
            request = self._parse(message)
            handler = self._handlers.get(request.command)
            if handler is None:
                raise _Unavailable("feature_unavailable", "This Core feature is not connected.")
            result = handler(request.payload, request)
            response = CommandResponse(
                request.request_id, ok=True,
                payload={"result": _json_safe(redact_secrets(result))},
            )
            return _response_dict(response)
        except BridgeProtocolError as exc:
            return _response_dict(CommandResponse(
                request_id or "invalid-request", ok=False,
                error=BridgeError("invalid_request", str(exc), False),
            ))
        except _Unavailable as exc:
            return _response_dict(CommandResponse(
                request_id or "invalid-request", ok=False,
                error=BridgeError(exc.code, str(exc), True),
            ))
        except (TypeError, ValueError, KeyError) as exc:
            return _response_dict(CommandResponse(
                request_id or "invalid-request", ok=False,
                error=BridgeError("invalid_argument", "The supplied arguments are not valid.", False),
            ))
        except Exception:
            command = str(message.get("command") or "") if isinstance(message, Mapping) else ""
            _LOGGER.exception("UI bridge command failed: %s", command)
            return _response_dict(CommandResponse(
                request_id or "invalid-request", ok=False,
                error=BridgeError("internal_error", "Core could not complete this command.", True),
            ))

    def _parse(self, message: Mapping[str, Any]) -> CommandRequest:
        if self._closed:
            raise _Unavailable("bridge_closed", "The UI bridge is shutting down.")
        if not isinstance(message, Mapping):
            raise BridgeProtocolError("request must be an object")
        allowed = {"protocol_version", "request_id", "command", "character_id", "payload"}
        if set(message) - allowed:
            raise BridgeProtocolError("request contains unsupported fields")
        if message.get("protocol_version") != PROTOCOL_VERSION:
            raise BridgeProtocolError("unsupported protocol version")
        command = message.get("command")
        if not isinstance(command, str) or command not in self._command_schemas:
            raise BridgeProtocolError("unknown command")
        payload = message.get("payload")
        if not isinstance(payload, Mapping):
            raise BridgeProtocolError("payload must be an object")
        _validate(self._command_schemas[command], payload)
        request_id = message.get("request_id")
        if not isinstance(request_id, str) or not request_id.strip() or len(request_id) > 256:
            raise BridgeProtocolError("request_id must be a non-empty string")
        character_id = message.get("character_id")
        if character_id is not None and (not isinstance(character_id, str) or not character_id.strip() or len(character_id) > 128):
            raise BridgeProtocolError("character_id is invalid")
        return CommandRequest(
            command=command, payload=payload, request_id=request_id,
            protocol_version=PROTOCOL_VERSION, character_id=character_id,
        )

    def close(self) -> None:
        self._closed = True
        self._handlers.clear()


class _Unavailable(Exception):
    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code


def _json_safe(value: Any) -> Any:
    """Reject non-JSON values and all raw filesystem paths at the boundary."""
    if value is None or isinstance(value, (str, bool, int)):
        return value
    if isinstance(value, float):
        import math
        if not math.isfinite(value):
            raise TypeError("non-finite numbers are not valid bridge responses")
        return value
    if isinstance(value, Path):
        return "[LOCAL_PATH]"
    if isinstance(value, datetime):
        if value.tzinfo is None or value.utcoffset() is None:
            raise TypeError("naive datetimes are not valid bridge responses")
        return value.astimezone(timezone.utc).isoformat()
    if hasattr(value, "to_dict") and callable(value.to_dict):
        return _json_safe(value.to_dict())
    if hasattr(value, "__dataclass_fields__"):
        from dataclasses import asdict
        return _json_safe(asdict(value))
    if isinstance(value, Mapping):
        return {str(key): _json_safe(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [_json_safe(item) for item in value]
    if hasattr(value, "value") and isinstance(value.value, (str, int, float, bool)):
        return value.value
    raise TypeError("unsupported Core response type: " + type(value).__name__)


def _response_dict(response: CommandResponse) -> dict[str, Any]:
    result = {
        "protocol_version": response.protocol_version,
        "request_id": response.request_id,
        "ok": response.ok,
        "payload": dict(response.payload),
    }
    if response.error is not None:
        result["error"] = {
            "code": response.error.code,
            "message": response.error.message,
            "recoverable": response.error.recoverable,
            "details": dict(response.error.details),
        }
    return result


def build_service_handlers(services: Mapping[str, Any]) -> dict[str, Callable]:
    """Bind the existing application services without exposing raw tool execution.

    The composition root supplies concrete services. Missing optional domains are
    intentionally omitted and report feature_unavailable instead of faking data.
    """
    handlers: dict[str, Callable] = {}

    def service(name: str):
        return services.get(name)

    def method(domain: str, name: str, *, transform=None):
        target = service(domain)
        callback = getattr(target, name, None) if target is not None else None
        if not callable(callback):
            return None
        def invoke(payload, request):
            values = dict(payload)
            if transform is not None:
                return transform(callback, values, request)
            return callback(**values)
        return invoke

    def add(command, domain, name, transform=None):
        callback = method(domain, name, transform=transform)
        if callback is not None:
            handlers[command] = callback

    def persist_settings_after_mutation():
        settings_service = services.get("settings_application_service")
        persist = getattr(settings_service, "persist_external_mutation", None)
        if callable(persist):
            persist()

    def add_mutation(command, domain, name, transform=None):
        callback = method(domain, name, transform=transform)
        if callback is None:
            return

        def invoke(payload, request):
            result = callback(payload, request)
            persist_settings_after_mutation()
            return result

        handlers[command] = invoke

    # Chat and durable conversation history.
    add("chat.submit_message", "chat", "submit_message",
        lambda fn, p, r: fn(
            p["session_id"], p["text"], p.get("attachments"), p.get("voice", False),
            conversation_id=p.get("conversation_id"),
            character_id=p.get("character_id") or r.character_id,
            metadata=p.get("metadata"),
        ))
    add("chat.cancel_request", "chat", "cancel_request")
    add("chat.list_conversations", "chat", "list_conversations")
    add("chat.get_messages", "chat", "get_messages")
    add("chat.get_turn_attachments", "chat", "get_turn_attachments",
        lambda fn, p, r: fn(
            p["session_id"],
            character_id=p["character_id"],
            conversation_id=p["conversation_id"],
            turn_id=p["turn_id"],
        ))
    add("chat.activity_snapshot", "code_activity", "snapshot")
    add("chat.delete_turn_messages", "chat", "delete_turn_messages",
        lambda fn, p, r: fn(
            p["session_id"],
            character_id=p["character_id"],
            conversation_id=p["conversation_id"],
            turn_id=p["turn_id"],
            roles=p["roles"],
        ))
    add("chat.create_conversation", "chat", "create_conversation")
    def owned_conversation_record(payload, statuses):
        chat = service("chat")
        if chat is None:
            return None
        records = chat.list_conversations(
            character_id=payload["character_id"], statuses=statuses
        )
        return next((
            item for item in records
            if isinstance(item, Mapping)
            and str(item.get("id") or item.get("conversation_id") or "") == str(payload["conversation_id"])
            and str(item.get("character_id") or "") == str(payload["character_id"])
        ), None)

    def conversation_is_owned(payload, statuses):
        return owned_conversation_record(payload, statuses) is not None

    def update_conversation(payload, _request):
        record = owned_conversation_record(payload, ("active", "closed"))
        if record is None:
            return False
        changes = {}
        if "title" in payload:
            title = " ".join(str(payload["title"] or "").split())
            if not title or len(title) > 120:
                return False
            changes["title"] = title
        if "pinned" in payload:
            metadata = record.get("metadata")
            metadata = dict(metadata) if isinstance(metadata, Mapping) else {}
            metadata["_ui_pinned"] = bool(payload["pinned"])
            changes["metadata"] = metadata
        if not changes:
            return False
        return bool(service("chat").update_conversation(payload["conversation_id"], **changes))

    def export_transcript(payload, _request):
        record = owned_conversation_record(payload, ("active", "closed"))
        if record is None:
            return False
        chat = service("chat")
        count = int(chat.message_count(payload["character_id"], payload["conversation_id"]))
        messages = chat.get_messages(
            max(1, count),
            character_id=payload["character_id"],
            conversation_id=payload["conversation_id"],
        ) if count else []
        return {
            "title": str(record.get("title") or ""),
            "messages": [
                {"role": str(item.get("role") or ""), "content": str(item.get("content") or "")}
                for item in messages
                if isinstance(item, Mapping) and str(item.get("role") or "") in ("user", "assistant")
            ],
            "message_count": count,
        }

    def archive_conversation(payload, _request):
        if not conversation_is_owned(payload, ("active", "closed")):
            return False
        return service("chat").archive_conversation(payload["conversation_id"])

    def restore_conversation(payload, _request):
        if not conversation_is_owned(payload, ("archived",)):
            return False
        return service("chat").restore_conversation(payload["conversation_id"])

    def trash_conversation(payload, _request):
        if not conversation_is_owned(payload, ("active", "closed", "archived")):
            return False
        return service("chat").trash_conversation(payload["conversation_id"])

    if service("chat") is not None:
        handlers["chat.update_conversation"] = update_conversation
        handlers["chat.export_transcript"] = export_transcript
        handlers["chat.archive_conversation"] = archive_conversation
        handlers["chat.restore_conversation"] = restore_conversation
        handlers["chat.trash_conversation"] = trash_conversation

    # Session lifecycle and character profiles.
    def session_dto(session):
        return {
            "session_id": str(getattr(session, "session_id", "")),
            "character_id": str(getattr(session, "cid", "")),
            "conversation_id": getattr(session, "conversation_id", None),
            "status": str(getattr(getattr(session, "status", ""), "value", getattr(session, "status", ""))),
            "updated_at": getattr(session, "updated_at", None),
        }
    if service("sessions") is not None:
        handlers["session.list"] = lambda p, r: [
            session_dto(item) for item in service("sessions").list_sessions()
        ]
        handlers["session.create"] = lambda p, r: session_dto(
            service("sessions").create_active_session(p["character_id"])
        )
    def activate_session(payload, request):
        manager = service("sessions")
        target = next(
            (item for item in manager.list_sessions()
             if getattr(item, "session_id", None) == payload["session_id"]),
            None,
        )
        if target is None or getattr(target, "cid", None) != payload["character_id"]:
            return False
        if not manager.activate_session(payload["session_id"]):
            return False
        conversation_id = payload.get("conversation_id")
        if conversation_id:
            chat = service("chat")
            if chat is None:
                return False
            conversations = chat.list_conversations(character_id=payload["character_id"], statuses=("active", "closed"))
            valid_ids = {
                str(item.get("id") or item.get("conversation_id") or "")
                for item in conversations if isinstance(item, Mapping)
            }
            if str(conversation_id) not in valid_ids:
                return False
            target.conversation_id = str(conversation_id)
        return True
    if service("sessions") is not None:
        handlers["session.activate"] = activate_session
    def close_session(payload, request):
        manager = service("sessions")
        target = next(
            (item for item in manager.list_sessions()
             if getattr(item, "session_id", None) == payload["session_id"]),
            None,
        )
        if target is None or getattr(target, "cid", None) != payload["character_id"]:
            return False
        return manager.close_session(target)
    if service("sessions") is not None:
        handlers["session.close"] = close_session
    add("character.list", "characters", "all_profiles",
        lambda fn, p, r: fn(services.get("settings", {})))
    add("character.get", "characters", "all_profiles", lambda fn, p, r: fn(services.get("settings", {})).get(p["character_id"]))
    add_mutation("character.create", "characters", "create_profile",
        lambda fn, p, r: fn(services.get("settings", {}), p["name"], p.get("description", ""), p.get("prompt", "")))
    add_mutation("character.update", "characters", "update_profile",
        lambda fn, p, r: fn(services.get("settings", {}), p["character_id"], name=p["name"], description=p.get("description", ""), prompt=p.get("prompt", "")))
    add_mutation("character.delete", "characters", "delete_profile",
        lambda fn, p, r: fn(services.get("settings", {}), p["character_id"]))
    add_mutation("character.set_active", "characters", "set_active",
        lambda fn, p, r: fn(services.get("settings", {}), p["character_id"]))

    # Character-scoped emotion state.
    add("emotion.current", "mood", "current",
        lambda fn, p, r: fn(character_id=p["character_id"], query=p.get("query")))
    add("emotion.user_message", "mood", "on_user_message")
    add("emotion.model_user_states", "mood", "on_model_user_states")
    add("emotion.set_traits", "mood", "set_character_traits")
    add("emotion.activate_character", "mood", "set_active_character")

    # Long-term memory.
    add("memory.list", "memory", "list_items")
    add("memory.add_note", "memory", "add_note")
    add("memory.update_item", "memory", "update_item")
    add("memory.delete_item", "memory", "delete_item")
    add("memory.forget_all", "memory", "forget_all")
    add("memory.forget_conversation", "memory", "forget_conversation")

    # Provider routing. Bridge DTO names are mapped to the Core route model names.
    def route_changes(values):
        changes = dict(values)
        aliases = {
            "timeout_seconds": "timeout",
            "cooldown_seconds": "cooldown",
            "context_length": "num_ctx",
            "max_tokens": "num_predict",
            "predict": "num_predict",
        }
        for external_name, core_name in aliases.items():
            if external_name in changes:
                changes[core_name] = changes.pop(external_name)
        return changes

    def provider_routes_snapshot(payload, request):
        provider_service = service("providers")
        if provider_service is None:
            raise _Unavailable("feature_unavailable", "Provider routing is not connected.")
        settings = services.get("settings", {})
        routes = provider_service.get_routes(settings)
        raw_providers = settings.get("providers", {}) if isinstance(settings, Mapping) else {}
        builtin_ids = set(route_model.BUILTIN)
        providers = []
        if isinstance(raw_providers, Mapping):
            for provider_id, raw_config in raw_providers.items():
                if not isinstance(raw_config, Mapping):
                    continue
                config = dict(raw_config)
                raw_url = str(config.get("base_url") or "").strip()
                safe_url = ""
                if raw_url:
                    try:
                        parts = urlsplit(raw_url)
                        hostname = parts.hostname or ""
                        if ":" in hostname and not hostname.startswith("["):
                            hostname = "[" + hostname + "]"
                        port = parts.port
                        authority = hostname + ((":" + str(port)) if port else "")
                        if parts.scheme in {"http", "https"} and authority:
                            safe_url = urlunsplit((parts.scheme, authority, parts.path, "", ""))
                    except ValueError:
                        safe_url = ""
                label = route_model.provider_label(str(provider_id), config)
                kind = route_model.provider_kind(str(provider_id), config)
                providers.append({
                    "provider_id": str(provider_id),
                    "label": str(label),
                    "kind": str(kind),
                    "type": route_model.provider_type(str(provider_id), config),
                    "base_url": safe_url,
                    "enabled": bool(config.get("enabled", True)),
                    "local": bool(config.get("local", False)),
                    "is_builtin": str(provider_id) in builtin_ids,
                    "has_api_key": bool(str(config.get("api_key") or "").strip()),
                })
        return {
            "routes": routes,
            "providers": providers,
            "default_route_id": str(settings.get("default_route_id") or ""),
            "manual_route_id": str(settings.get("manual_route_id") or ""),
            "failover_enabled": bool(settings.get("failover_enabled", True)),
        }

    handlers["providers.get_routes"] = provider_routes_snapshot
    for command, name in (
        ("providers.set_default_route", "set_default_route"),
        ("providers.set_manual_route", "set_manual_route"),
        ("providers.set_failover", "set_failover"),
    ):
        add_mutation(command, "providers", name,
            lambda fn, p, r: fn(services.get("settings", {}), **p))

    add_mutation("providers.update_route", "providers", "update_route",
        lambda fn, p, r: fn(
            services.get("settings", {}), p["route_id"], **route_changes(p["changes"])
        ))
    add_mutation("providers.update_provider", "providers", "update_provider",
        lambda fn, p, r: fn(
            services.get("settings", {}), p["provider_id"], **p["changes"]
        ))

    add_mutation("providers.add_provider", "providers", "add_provider",
        lambda fn, p, r: fn(
            services.get("settings", {}),
            p["label"],
            p["base_url"],
            api_key="",
            local=p.get("local", False),
            first_model=p.get("first_model", ""),
        ))
    add_mutation("providers.remove_provider", "providers", "remove_provider",
        lambda fn, p, r: fn(services.get("settings", {}), p["provider_id"]))
    add_mutation("providers.add_route", "providers", "add_route",
        lambda fn, p, r: fn(
            services.get("settings", {}),
            p["provider_id"],
            p["model"],
            enabled=p.get("enabled", True),
        ))
    add_mutation("providers.remove_route", "providers", "remove_route",
        lambda fn, p, r: fn(services.get("settings", {}), p["route_id"]))

    # Voice facade. UI receives typed status/events, never backend internals.
    voice_service = service("voice")
    voice = getattr(voice_service, "backend", voice_service)
    if voice is not None:
        handlers["voice.status"] = lambda p, r: {
            "route": _json_safe(voice.route_state()),
            "engines": _json_safe(voice.engine_catalog()),
            "diagnostics": redact_secrets(voice.diagnostics()),
        }
        def voice_command(payload, request):
            operation = payload["operation"]
            actions = {
                "start": getattr(voice_service, "start", None),
                "stop": getattr(voice_service, "stop", None),
                "start_capture": getattr(voice_service, "start_recording", None),
                "stop_capture": getattr(voice_service, "stop_recording", None),
                "release_output_for_live_route": getattr(voice_service, "release_output_for_live_route", None),
                "interrupt": getattr(voice_service, "stop_speaking", None),
                "start_mic_test": getattr(voice, "start_mic_test", None),
                "stop_mic_test": getattr(voice, "stop_mic_test", None),
            }
            action = actions.get(operation)
            if not callable(action):
                raise _Unavailable("feature_unavailable", "This voice operation is not supported.")
            return action()
        handlers["voice.command"] = voice_command
        handlers["voice.settings_snapshot"] = lambda p, r: voice.settings_snapshot()
        handlers["voice.update_settings"] = lambda p, r: voice.update_settings(p["values"])
        def voice_speak(payload, request):
            character_id = payload.get("character_id") or request.character_id
            if payload.get("test"):
                return voice.speak_test(payload["text"], character_id=character_id)
            return voice_service.speak(payload["text"], character_id=character_id)
        handlers["voice.speak"] = voice_speak

    # Vision and game-mode policy. Snapshot is a policy request, not raw capture.
    add("vision.get_state", "vision_adapter", "snapshot")
    add("vision.set_eye_enabled", "vision_adapter", "set_eye_enabled")
    add("vision.set_profile", "vision_adapter", "set_profile")
    add("vision.set_mode", "vision_adapter", "set_mode")
    add("vision.set_monitor", "vision_adapter", "set_monitor")
    add("vision.set_budget", "vision_adapter", "set_budget")
    add("vision.allow_window", "vision_adapter", "allow_window")
    add("vision.capture_attachment", "vision_adapter", "capture_attachment")
    add("vision.snapshot", "vision", "snapshot", lambda fn, p, r: fn(session_id=p.get("session_id")))
    add("vision.cancel_session", "vision", "cancel_frame_session")
    add("game_mode.permissions", "game_mode", "permissions")

    # Skills own their persistence; the Bridge passes only their application-level arguments.
    skills_service = service("skills")
    if skills_service is not None:
        handlers["skills.list"] = lambda p, r: skills_service.list_installed()
        handlers["skills.is_enabled"] = lambda p, r: skills_service.is_enabled(
            p["skill_id"], p.get("character_id") or r.character_id
        )

        def set_skill_enabled(payload, request):
            skills_service.set_enabled(
                payload["skill_id"],
                payload["enabled"],
                character_id=payload.get("character_id") or request.character_id,
            )
            return True

        def uninstall_skill(payload, request):
            return skills_service.uninstall(payload["skill_id"])

        handlers["skills.set_enabled"] = set_skill_enabled
        handlers["skills.uninstall"] = uninstall_skill
    add("mcp.list", "mcp_registry", "snapshot")

    # News refresh is explicit; listing never performs network access.
    add("news.list", "news", "list_posts")
    add("news.refresh", "news", "refresh_character_async")

    settings_service = services.get("settings_application_service")
    if settings_service is not None:
        handlers["settings.catalog"] = lambda p, r: settings_service.catalog()
        handlers["settings.search"] = lambda p, r: settings_service.search(
            p["query"], limit=p.get("limit", 50)
        )
        handlers["settings.reset"] = lambda p, r: settings_service.reset(
            key=p.get("key"),
            group=p.get("group"),
            character_id=p.get("character_id") or r.character_id,
        )
        handlers["settings.export"] = lambda p, r: settings_service.export()

    # Settings/diagnostics require dedicated safe adapters.
    allowed_settings = frozenset(str(key) for key in (services.get("settings_keys") or ()))
    settings_reader = services.get("settings_reader")
    if callable(settings_reader) and allowed_settings:
        def read_settings(payload, request):
            keys = payload["keys"]
            if any(key not in allowed_settings for key in keys):
                raise ValueError("One or more settings are not exposed to the UI.")
            return redact_secrets(settings_reader(keys, request.character_id))
        handlers["settings.get"] = read_settings
    settings_writer = services.get("settings_writer")
    if callable(settings_writer) and allowed_settings:
        def write_setting(payload, request):
            key = payload["key"]
            if key not in allowed_settings or key.casefold() in _SENSITIVE_SETTING_KEYS:
                raise ValueError("This setting is not writable through the UI bridge.")
            return settings_writer(key, payload["value"], request.character_id)
        handlers["settings.set"] = write_setting
    secret_writer = services.get("secret_writer")
    if callable(secret_writer):
        handlers["settings.set_secret"] = lambda p, r: secret_writer(
            p["secret_key"], p.get("provider_id"), p["value"]
        )
    diagnostics = services.get("diagnostics")
    if callable(diagnostics):
        handlers["diagnostics.snapshot"] = lambda p, r: redact_secrets(diagnostics())
    console_log_capture = services.get("console_log_capture")
    console_snapshot = getattr(console_log_capture, "snapshot", None)
    if callable(console_snapshot):
        handlers["console.snapshot"] = lambda p, r: console_snapshot(**p)
    console_clear = getattr(console_log_capture, "clear_visible", None)
    if callable(console_clear):
        handlers["console.clear"] = lambda p, r: console_clear()

    def stop_kode(payload, request):
        character_id = str(payload.get("character_id") or request.character_id or "")
        if character_id != "kira":
            return False
        manager = service("session_manager")
        coding_agent = service("coding_agent")
        code_chat = service("code_chat")
        if manager is None or coding_agent is None or code_chat is None:
            return False
        session = manager.get_session(str(payload["session_id"]))
        if session is None or str(getattr(session, "cid", "")) != "kira":
            return False
        stop = getattr(coding_agent, "stop_session", None)
        return bool(stop(code_chat, session)) if callable(stop) else False

    if all(service(name) is not None for name in ("session_manager", "coding_agent", "code_chat")):
        handlers["coding.stop"] = stop_kode
    return handlers
