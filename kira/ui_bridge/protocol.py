"""Versioned, transport-neutral message contracts for the Kira UI bridge.

Transport adapters validate envelopes here before dispatching to application services.
"""
from __future__ import annotations

from dataclasses import dataclass, field
from datetime import datetime, timezone
from typing import Any, Mapping
from uuid import uuid4

from .generated import EVENT_TYPES, PROTOCOL_VERSION
_SECRET_KEYS = frozenset({
    "api_key", "apikey", "authorization", "access_token", "refresh_token",
    "password", "secret", "token", "credential", "private_key",
})


class BridgeProtocolError(ValueError):
    """An incoming bridge message violates the versioned protocol."""


def _identifier(value: Any, name: str, *, required: bool = True) -> str | None:
    if value is None and not required:
        return None
    if not isinstance(value, str) or not value.strip():
        raise BridgeProtocolError(f"{name} must be a non-empty string")
    if len(value) > 256:
        raise BridgeProtocolError(f"{name} exceeds 256 characters")
    return value.strip()


def _json_value(value: Any, *, depth: int = 0) -> Any:
    if depth > 32:
        raise BridgeProtocolError("payload nesting exceeds 32 levels")
    if value is None or isinstance(value, (str, bool, int)):
        return value
    if isinstance(value, float):
        if value != value or value in (float("inf"), float("-inf")):
            raise BridgeProtocolError("non-finite numbers are not valid JSON")
        return value
    if isinstance(value, (list, tuple)):
        return [_json_value(item, depth=depth + 1) for item in value]
    if isinstance(value, Mapping):
        result: dict[str, Any] = {}
        for key, item in value.items():
            if not isinstance(key, str):
                raise BridgeProtocolError("payload object keys must be strings")
            result[key] = _json_value(item, depth=depth + 1)
        return result
    raise BridgeProtocolError(f"unsupported JSON value: {type(value).__name__}")


def _is_secret_key(key: Any) -> bool:
    normalized = "".join(char for char in str(key).casefold() if char.isalnum())
    return (
        normalized in {"apikey", "providerapikey", "tavilyapikey", "authorization",
                       "accesstoken", "refreshtoken", "password", "passwd",
                       "secret", "token", "credential", "credentials", "privatekey"}
        or normalized.endswith(("apikey", "accesstoken", "refreshtoken",
                                "clientsecret", "password", "credential"))
    )


def redact_secrets(value: Any) -> Any:
    """Return a JSON-safe copy with credential-like mapping values masked."""
    if isinstance(value, Mapping):
        return {
            str(key): ("[REDACTED]" if _is_secret_key(key) else redact_secrets(item))
            for key, item in value.items()
        }
    if isinstance(value, (list, tuple)):
        return [redact_secrets(item) for item in value]
    return value


@dataclass(frozen=True, slots=True)
class BridgeError:
    code: str
    message: str
    recoverable: bool = False
    details: Mapping[str, Any] = field(default_factory=dict)

    def __post_init__(self) -> None:
        _identifier(self.code, "error.code")
        _identifier(self.message, "error.message")
        if not isinstance(self.details, Mapping):
            raise BridgeProtocolError("error.details must be an object")
        object.__setattr__(self, "details", _json_value(redact_secrets(self.details)))


@dataclass(frozen=True, slots=True)
class CommandRequest:
    command: str
    payload: Mapping[str, Any] = field(default_factory=dict)
    request_id: str = field(default_factory=lambda: str(uuid4()))
    protocol_version: int = PROTOCOL_VERSION
    character_id: str | None = None

    def __post_init__(self) -> None:
        _identifier(self.command, "command")
        _identifier(self.request_id, "request_id")
        _identifier(self.character_id, "character_id", required=False)
        if isinstance(self.protocol_version, bool) or self.protocol_version != PROTOCOL_VERSION:
            raise BridgeProtocolError("unsupported protocol version")
        if not isinstance(self.payload, Mapping):
            raise BridgeProtocolError("request payload must be an object")
        # Requests may carry user-entered secrets to Core; responses and events redact them.
        object.__setattr__(self, "payload", _json_value(self.payload))


@dataclass(frozen=True, slots=True)
class CommandResponse:
    request_id: str
    ok: bool
    payload: Mapping[str, Any] = field(default_factory=dict)
    error: BridgeError | None = None
    protocol_version: int = PROTOCOL_VERSION

    def __post_init__(self) -> None:
        _identifier(self.request_id, "request_id")
        if isinstance(self.protocol_version, bool) or self.protocol_version != PROTOCOL_VERSION:
            raise BridgeProtocolError("unsupported protocol version")
        if not isinstance(self.payload, Mapping):
            raise BridgeProtocolError("response payload must be an object")
        if not isinstance(self.ok, bool):
            raise BridgeProtocolError("response ok must be a boolean")
        if self.ok and self.error is not None:
            raise BridgeProtocolError("successful response cannot contain an error")
        if not self.ok and self.error is None:
            raise BridgeProtocolError("failed response must contain an error")
        object.__setattr__(self, "payload", _json_value(redact_secrets(self.payload)))


@dataclass(frozen=True, slots=True)
class EventEnvelope:
    event_type: str
    payload: Mapping[str, Any] = field(default_factory=dict)
    event_id: str = field(default_factory=lambda: str(uuid4()))
    timestamp: str = field(default_factory=lambda: datetime.now(timezone.utc).isoformat())
    character_id: str | None = None
    session_id: str | None = None
    request_id: str | None = None
    protocol_version: int = PROTOCOL_VERSION

    def __post_init__(self) -> None:
        _identifier(self.event_type, "event_type")
        _identifier(self.event_id, "event_id")
        _identifier(self.character_id, "character_id", required=False)
        _identifier(self.session_id, "session_id", required=False)
        _identifier(self.request_id, "request_id", required=False)
        if isinstance(self.protocol_version, bool) or self.protocol_version != PROTOCOL_VERSION:
            raise BridgeProtocolError("unsupported protocol version")
        if not isinstance(self.payload, Mapping):
            raise BridgeProtocolError("event payload must be an object")
        if not isinstance(self.timestamp, str):
            raise BridgeProtocolError("event timestamp must be ISO-8601")
        try:
            parsed = datetime.fromisoformat(self.timestamp.replace("Z", "+00:00"))
        except (TypeError, ValueError) as exc:
            raise BridgeProtocolError("event timestamp must be ISO-8601") from exc
        if parsed.tzinfo is None or parsed.utcoffset() is None:
            raise BridgeProtocolError("event timestamp must include a timezone")
        object.__setattr__(self, "payload", _json_value(redact_secrets(self.payload)))


@dataclass(frozen=True, slots=True)
class StreamChunk:
    stream_id: str
    sequence: int
    chunk: str
    done: bool = False
    request_id: str | None = None
    protocol_version: int = PROTOCOL_VERSION

    def __post_init__(self) -> None:
        _identifier(self.stream_id, "stream_id")
        _identifier(self.request_id, "request_id", required=False)
        if isinstance(self.protocol_version, bool) or self.protocol_version != PROTOCOL_VERSION:
            raise BridgeProtocolError("unsupported protocol version")
        if not isinstance(self.done, bool):
            raise BridgeProtocolError("stream done must be a boolean")
        if not isinstance(self.sequence, int) or isinstance(self.sequence, bool) or self.sequence < 0:
            raise BridgeProtocolError("stream sequence must be a non-negative integer")
        if not isinstance(self.chunk, str):
            raise BridgeProtocolError("stream chunk must be a string")
