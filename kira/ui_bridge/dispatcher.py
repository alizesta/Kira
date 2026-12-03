"""Allowlisted command dispatcher over existing Kira application services.

The dispatcher is transport-neutral. It never imports Qt, opens devices, reads
arbitrary files, or invokes MCP tools. Optional domains remain unavailable until
their real application service is injected.
"""
from __future__ import annotations

import base64
import binascii
import json
import logging
import os
import tempfile
import threading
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
    voice = services.get("voice_backend") or getattr(voice_service, "backend", voice_service)
    if voice is not None:
        voice_route_controller = services.get("voice_route_controller")
        voice_runtime_manager = services.get("voice_runtime_manager")
        settings_writer = services.get("settings_writer")
        allowed_settings = frozenset(str(key) for key in (services.get("settings_keys") or ()))
        voice_task_lock = threading.Lock()
        voice_task_state: dict[str, Any] = {"kind": "", "cancel_event": None}

        def voice_status(payload, request):
            listener = getattr(voice_service, "listener", None)
            is_running = getattr(voice_service, "_is_running", None)
            capture_active = bool(is_running(listener)) if callable(is_running) else False
            session_active = bool(getattr(voice_route_controller, "_voice_session_requested", False))
            mode = str(getattr(voice_route_controller, "_voice_mode", "idle") or "idle")
            mic_test_listener = getattr(voice, "_mic_test_listener", None)
            mic_test_running = getattr(mic_test_listener, "isRunning", None)
            if not callable(mic_test_running):
                mic_test_running = getattr(mic_test_listener, "is_running", None)
            try:
                mic_test_active = bool(mic_test_running()) if callable(mic_test_running) else mic_test_listener is not None
            except RuntimeError:
                mic_test_active = True
            speaking_method = getattr(voice_service, "is_speaking", None)
            return {
                "route": _json_safe(voice.route_state()),
                "engines": _json_safe(voice.engine_catalog()),
                "diagnostics": redact_secrets(voice.diagnostics()),
                "capture_active": capture_active,
                "voice_session_active": session_active,
                "mic_test_active": mic_test_active,
                "mode": mode,
                "speaker_active": bool(speaking_method()) if callable(speaking_method) else False,
                "character_id": str(services.get("settings", {}).get("active_character_id") or "kira"),
                "backend": _json_safe(voice_runtime_manager.status()) if voice_runtime_manager is not None else {
                    "selected": "python", "available": False, "effective": False,
                    "active": False, "reason": "Native backend selector is unavailable."
                },
            }
        handlers["voice.status"] = voice_status
        handlers["voice.devices"] = lambda p, r: _json_safe(voice.list_devices(p.get("direction")))
        handlers["voice.levels"] = lambda p, r: _json_safe(voice.poll_levels())
        handlers["voice.events"] = lambda p, r: _json_safe(voice.drain_events(p.get("limit", 32)))
        handlers["voice.settings_snapshot"] = lambda p, r: voice.settings_snapshot()

        def update_voice_settings(payload, request):
            values = payload["values"]
            if not isinstance(values, Mapping) or not values:
                raise ValueError("Voice settings update must contain at least one key.")
            if "character_tts_profiles" in values:
                raise ValueError("Character TTS profiles must use their dedicated character settings flow.")
            if not callable(settings_writer):
                raise _Unavailable("settings_unavailable", "The persistent Settings service is unavailable.")
            if any(key not in allowed_settings for key in values):
                raise ValueError("One or more Voice settings are not registered for the UI.")
            written = []
            for key, value in values.items():
                settings_writer(str(key), value, None)
                written.append(str(key))
            voice.update_settings(dict(values))
            return {"written": written, "snapshot": _json_safe(voice.settings_snapshot())}
        handlers["voice.update_settings"] = update_voice_settings

        def voice_model_catalog(payload, request):
            manager = getattr(voice_service, "asr_manager", None)
            if manager is None:
                raise _Unavailable("asr_unavailable", "The ASR model manager is unavailable.")
            return [
                {
                    "id": str(item.get("id") or ""),
                    "label": str(item.get("label") or item.get("name") or item.get("id") or ""),
                    "default_model": str(item.get("default_model") or ""),
                    "capabilities": [str(value) for value in item.get("capabilities") or ()],
                    "models": [
                        {"id": str(model.get("id") or ""),
                         "label": str(model.get("label") or model.get("id") or ""),
                         "size_mb": model.get("size_mb")}
                        for model in item.get("models") or () if isinstance(model, Mapping)
                    ],
                }
                for item in manager.catalog(services.get("settings", {}))
                if isinstance(item, Mapping)
            ]
        handlers["voice.model_catalog"] = voice_model_catalog

        def start_voice_model_install(payload, request):
            manager = getattr(voice_service, "asr_manager", None)
            if manager is None or not callable(getattr(manager, "install_selected", None)):
                raise _Unavailable("asr_unavailable", "The ASR model manager is unavailable.")
            if not callable(settings_writer):
                raise _Unavailable("settings_unavailable", "The persistent Settings service is unavailable.")
            if bool(getattr(voice_route_controller, "_voice_session_requested", False)):
                raise ValueError("Stop the active voice session before installing an ASR model.")
            speaking_method = getattr(voice_service, "is_speaking", None)
            if callable(speaking_method) and speaking_method():
                raise ValueError("Wait until speech playback has finished before installing an ASR model.")
            engine_id = str(payload["engine_id"]).strip().casefold()
            model_id = str(payload["model_id"]).strip()
            catalog = manager.catalog(services.get("settings", {}))
            entry = next((item for item in catalog if str(item.get("id") or "").casefold() == engine_id), None)
            if entry is None:
                raise ValueError("The selected ASR engine is not registered.")
            models = entry.get("models") or []
            model_ids = {str(item.get("id") or "") for item in models if isinstance(item, Mapping)}
            default_model = str(entry.get("default_model") or "")
            if model_ids and model_id not in model_ids:
                raise ValueError("The selected ASR model is not available for this engine.")
            if not model_id or (not model_ids and model_id != default_model):
                raise ValueError("The selected ASR model is invalid.")
            with voice_task_lock:
                if voice_task_state["kind"]:
                    raise _Unavailable("voice_task_busy", "Another Voice file/model task is already running.")
                cancel_event = threading.Event()
                voice_task_state["kind"] = "install"
                voice_task_state["cancel_event"] = cancel_event
            try:
                settings_writer("local_voice_asr_backend", engine_id, None)
                settings_writer("local_voice_asr_model", model_id, None)
                voice.update_settings({"local_voice_asr_backend": engine_id, "local_voice_asr_model": model_id})
            except Exception:
                with voice_task_lock:
                    voice_task_state["kind"] = ""
                    voice_task_state["cancel_event"] = None
                raise
            voice.publish_event("ModelInstallStarted", engine_id=engine_id, model_id=model_id)
            def install_worker():
                try:
                    manager.install_selected(services.get("settings", {}), cancel_event=cancel_event)
                    state = manager.discover(services.get("settings", {}))
                    voice.publish_event("ModelInstallCompleted", engine_id=engine_id, model_id=model_id,
                                        ready=bool(state.get("ready")), cancelled=cancel_event.is_set())
                except Exception as exc:
                    voice.publish_event("ModelInstallFailed", engine_id=engine_id, model_id=model_id,
                                        cancelled=cancel_event.is_set(),
                                        error_code=str(getattr(exc, "code", "") or "model_install_failed"),
                                        message="ASR model installation failed (" + type(exc).__name__ + ").")
                finally:
                    with voice_task_lock:
                        voice_task_state["kind"] = ""
                        voice_task_state["cancel_event"] = None
            threading.Thread(target=install_worker, name="KiraVoiceModelInstall", daemon=True).start()
            return {"accepted": True, "engine_id": engine_id, "model_id": model_id}
        handlers["voice.install_model"] = start_voice_model_install

        def cancel_voice_model_install(payload, request):
            with voice_task_lock:
                if voice_task_state["kind"] != "install" or voice_task_state["cancel_event"] is None:
                    return {"cancelled": False}
                voice_task_state["cancel_event"].set()
            return {"cancelled": True}
        handlers["voice.cancel_model_install"] = cancel_voice_model_install

        def transcribe_voice_file(payload, request):
            filename = Path(str(payload["filename"])).name
            if not filename or not filename.casefold().endswith(".wav"):
                raise ValueError("Only WAV files are supported.")
            encoded = payload["audio_b64"]
            if len(encoded) > 14_000_000:
                raise ValueError("WAV file exceeds the 10 MiB limit.")
            try:
                audio = base64.b64decode(encoded, validate=True)
            except (binascii.Error, ValueError) as exc:
                raise ValueError("WAV upload encoding is invalid.") from exc
            if len(audio) > 10 * 1024 * 1024 or len(audio) < 44 or audio[:4] != b"RIFF" or audio[8:12] != b"WAVE":
                raise ValueError("Uploaded audio is not a valid WAV file within the 10 MiB limit.")
            with voice_task_lock:
                if voice_task_state["kind"]:
                    raise _Unavailable("voice_task_busy", "Another Voice file/model task is already running.")
                voice_task_state["kind"] = "transcribe"
                voice_task_state["cancel_event"] = None
            def transcribe_worker():
                temporary_path = None
                try:
                    with tempfile.NamedTemporaryFile(prefix="kira-voice-", suffix=".wav", delete=False) as handle:
                        temporary_path = handle.name
                        handle.write(audio)
                    transcript = str(voice.transcribe_file(temporary_path) or "")
                    voice.publish_event("FileTranscriptionCompleted", filename=filename, transcript=transcript[:12000])
                except Exception as exc:
                    voice.publish_event("FileTranscriptionFailed", filename=filename,
                                        error_code=str(getattr(exc, "code", "") or "transcription_failed"),
                                        message="WAV transcription failed (" + type(exc).__name__ + ").")
                finally:
                    if temporary_path:
                        try:
                            os.unlink(temporary_path)
                        except OSError:
                            pass
                    with voice_task_lock:
                        voice_task_state["kind"] = ""
                        voice_task_state["cancel_event"] = None
            threading.Thread(target=transcribe_worker, name="KiraVoiceFileTranscription", daemon=True).start()
            return {"accepted": True, "filename": filename, "size_bytes": len(audio)}
        handlers["voice.transcribe_file"] = transcribe_voice_file

        def voice_command(payload, request):
            operation = payload["operation"]
            if operation == "set_route":
                route = str(payload.get("route") or "").strip().casefold()
                if route not in {"local", "gemini_live"}:
                    raise ValueError("A valid Local or Gemini Live route is required.")
                controller = voice_route_controller
                if controller is None or not callable(getattr(controller, "set_voice_route", None)):
                    raise _Unavailable("voice_route_unavailable", "The desktop voice route controller is unavailable.")
                state = voice.set_route(route, str(payload.get("reason") or "selected from Web Voice page"))
                if callable(settings_writer):
                    settings_writer("voice_engine", str(state.route), None)
                return _json_safe(state)
            if operation == "stop_primary":
                controller = voice_route_controller
                if controller is None or not callable(getattr(controller, "stop_voice_route", None)):
                    raise _Unavailable("voice_route_unavailable", "The desktop voice route controller is unavailable.")
                return controller.stop_voice_route()
            if operation == "select_devices":
                input_device, output_device = payload.get("input_device"), payload.get("output_device")
                if input_device is None and output_device is None:
                    raise ValueError("Select at least one audio endpoint.")
                devices = voice.select_devices(input_device=input_device, output_device=output_device)
                if callable(settings_writer):
                    if input_device is not None:
                        settings_writer("mic_device", str(voice.settings.get("mic_device") or ""), None)
                    if output_device is not None:
                        settings_writer("output_device", str(voice.settings.get("output_device") or ""), None)
                return _json_safe(devices)
            if operation == "set_backend":
                if voice_runtime_manager is None:
                    raise _Unavailable("voice_backend_unavailable", "The native Voice backend selector is unavailable.")
                return voice_runtime_manager.set_mode(payload.get("backend"))
            actions = {
                "start": getattr(voice_service, "start", None),
                "stop": getattr(voice_service, "stop", None),
                "start_capture": getattr(voice, "start_capture", None),
                "stop_capture": getattr(voice, "stop_capture", None),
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
