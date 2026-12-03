from __future__ import annotations

import pytest

from kira.ui_bridge import (
    PROTOCOL_VERSION,
    BridgeError,
    BridgeProtocolError,
    CommandRequest,
    CommandResponse,
    EventEnvelope,
    StreamChunk,
)


def test_command_request_has_version_character_scope_and_secret_input() -> None:
    request = CommandRequest("chat.send", {"text": "hello"}, character_id="mika")
    assert request.protocol_version == PROTOCOL_VERSION
    assert request.character_id == "mika"
    assert request.request_id
    protected = CommandRequest("provider.update", {"api_key": "must-not-cross"})
    assert protected.payload["api_key"] == "must-not-cross"


def test_protocol_rejects_unknown_versions_and_non_json_values() -> None:
    with pytest.raises(BridgeProtocolError):
        CommandRequest("chat.send", protocol_version=99)
    with pytest.raises(BridgeProtocolError):
        CommandRequest("chat.send", {"payload": object()})


def test_response_requires_error_for_failure_and_disallows_error_on_success() -> None:
    with pytest.raises(BridgeProtocolError):
        CommandResponse("request-1", ok=False)
    with pytest.raises(BridgeProtocolError):
        CommandResponse("request-1", ok=True, error=BridgeError("bad", "failed"))


def test_response_and_event_payloads_redact_credentials() -> None:
    response = CommandResponse(
        "request-1", ok=True, payload={"nested": {"provider_api_key": "do-not-leak"}}
    )
    event = EventEnvelope(
        "provider.updated", {"authorization": "Bearer secret", "ready": True}
    )
    assert response.payload["nested"]["provider_api_key"] == "[REDACTED]"
    assert event.payload["authorization"] == "[REDACTED]"
    assert event.payload["ready"] is True


def test_stream_chunks_require_non_negative_integer_sequence() -> None:
    assert StreamChunk("stream-1", 0, "hello").sequence == 0
    with pytest.raises(BridgeProtocolError):
        StreamChunk("stream-1", -1, "hello")
    with pytest.raises(BridgeProtocolError):
        StreamChunk("stream-1", 1, 123)  # type: ignore[arg-type]
