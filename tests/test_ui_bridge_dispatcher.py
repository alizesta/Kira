from __future__ import annotations

from types import SimpleNamespace

from kira.ui_bridge.dispatcher import BridgeDispatcher, build_service_handlers
from kira.ui_bridge.events import BridgeEventHub
from kira.ui_bridge.runtime import UIBridgeRuntime
from kira.ui_bridge.fake_core import FakeCore
from kira.ui_bridge.protocol import PROTOCOL_VERSION


def request(command, payload, **extra):
    return {
        "protocol_version": PROTOCOL_VERSION,
        "request_id": "test-request",
        "command": command,
        "payload": payload,
        **extra,
    }


def test_fake_core_drives_chat_without_hardware() -> None:
    core = FakeCore()
    session = core.dispatch(request("session.create", {"character_id": "kira"}))["payload"]["result"]
    conversation = core.dispatch(request(
        "chat.create_conversation", {"character_id": "kira"},
    ))["payload"]["result"]
    submitted = {"session_id": session["session_id"], "conversation_id": conversation["id"],
                 "character_id": "kira", "text": "hello"}
    core.calls.clear()
    response = core.dispatch(request("chat.submit_message", submitted))
    assert response["ok"] is True
    assert response["payload"]["result"]["accepted"] is True
    assert core.calls == [("chat.submit_message", submitted)]
    core.close()


def test_dispatcher_rejects_unknown_commands_and_invalid_payloads() -> None:
    dispatcher = BridgeDispatcher()
    unknown = dispatcher.dispatch(request("filesystem.read", {}))
    invalid = dispatcher.dispatch(request("chat.submit_message", {"text": "missing session"}))
    assert unknown["error"]["code"] == "invalid_request"
    assert invalid["error"]["code"] == "invalid_request"


def test_dispatcher_never_echoes_credentials() -> None:
    dispatcher = BridgeDispatcher({
        "settings.set_secret": lambda payload, _request: {
            "saved": True, "provider_api_key": payload["value"]
        }
    })
    response = dispatcher.dispatch(request(
        "settings.set_secret",
        {"secret_key": "provider_api_key", "value": "secret-value"},
    ))
    assert response["ok"] is True
    assert response["payload"]["result"]["provider_api_key"] == "[REDACTED]"


def test_dispatcher_reports_missing_service_as_recoverable() -> None:
    dispatcher = BridgeDispatcher()
    response = dispatcher.dispatch(request("memory.list", {"character_id": "mika"}))
    assert response["ok"] is False
    assert response["error"]["code"] == "feature_unavailable"
    assert response["error"]["recoverable"] is True


def test_event_hub_forwards_events_and_sequenced_streams() -> None:
    hub = BridgeEventHub()
    received = []
    hub.subscribe(received.append)
    event = hub.publish("request_started", {"api_key": "never-echo"})
    first = hub.publish_stream("s1", "hello", request_id="r1")
    second = hub.publish_stream("s1", " world", request_id="r1")
    final = hub.publish_stream("s1", "", request_id="r1", done=True)
    assert event.payload["api_key"] == "[REDACTED]"
    streams = [item["stream"] for item in received if item["kind"] == "stream"]
    assert [item["sequence"] for item in streams] == [1, 2, 3]
    assert streams[-1]["done"] is True
    assert first.sequence == 1 and second.sequence == 2 and final.sequence == 3
    hub.close()


def test_event_hub_detaches_source_subscriptions() -> None:
    class Source:
        def __init__(self):
            self.callbacks = {}
        def subscribe(self, event_type, callback):
            self.callbacks[event_type] = callback
            return lambda: self.callbacks.pop(event_type, None)

    source = Source()
    hub = BridgeEventHub()
    hub.attach(source, ("request_started",))
    assert "request_started" in source.callbacks
    hub.close()
    assert source.callbacks == {}


def test_custom_character_ids_are_supported_by_the_schema() -> None:
    dispatcher = BridgeDispatcher({
        "emotion.current": lambda payload, _request: {"character_id": payload["character_id"]}
    })
    response = dispatcher.dispatch(request(
        "emotion.current", {"character_id": "custom_123456"},
        character_id="custom_123456",
    ))
    assert response["ok"] is True
    assert response["payload"]["result"]["character_id"] == "custom_123456"


def test_runtime_maps_production_context_and_detaches_chat_events() -> None:
    class Publisher:
        def __init__(self):
            self.callbacks = {}
        def subscribe(self, event_type, callback):
            self.callbacks[event_type] = callback
            return lambda: self.callbacks.pop(event_type, None)

    publisher = Publisher()
    services = SimpleNamespace(
        chat_application_service=object(),
        session_application_service=object(),
        character_service=object(),
        mood_service=object(),
        memory_service=object(),
        provider_application_service=object(),
        voice_application_service=object(),
        vision_application_service=object(),
        game_mode_application_service=object(),
        shared_skills_application_service=object(),
        chat_event_publisher=publisher,
        settings={},
    )
    runtime = UIBridgeRuntime.from_application_context(SimpleNamespace(services=services))
    assert runtime.dispatcher.commands
    assert runtime.dispatcher._handlers.get("session.create") is not None
    assert runtime.dispatcher._handlers.get("session.list") is not None
    assert publisher.callbacks
    runtime.close()
    assert publisher.callbacks == {}


def test_provider_route_adapter_injects_settings_mapping() -> None:
    class ProviderService:
        def get_routes(self, settings):
            return settings["routes"]

    settings = {"routes": [{"id": "route-a"}]}
    handlers = build_service_handlers({"providers": ProviderService(), "settings": settings})
    result = handlers["providers.get_routes"]({}, SimpleNamespace(character_id=None))
    assert result["routes"] == {"routes": [{"id": "route-a"}]}["routes"]


def test_qt_transports_are_optional_without_qt_imports() -> None:
    from kira.ui_bridge.transports import QT_TRANSPORTS_AVAILABLE
    assert isinstance(QT_TRANSPORTS_AVAILABLE, bool)



def test_settings_service_commands_catalog_search_reset_and_safe_export() -> None:
    from copy import deepcopy

    from kira.app.settings_application import SettingsApplicationService
    from kira.settings_schema import DEFAULTS

    settings = deepcopy(DEFAULTS)
    service = SettingsApplicationService(settings)
    service.write("appearance.glow", 17)
    service.write_secret("provider_api_key", "groq", "bridge-secret")

    runtime = UIBridgeRuntime({
        "settings_application_service": service,
        "settings_keys": service.settings_keys,
        "settings_reader": service.read,
        "settings_writer": service.write,
        "secret_writer": service.write_secret,
    })
    catalog = runtime.dispatcher.dispatch(request("settings.catalog", {}))
    assert catalog["ok"] is True
    assert any(
        item["key"] == "appearance.glow"
        for item in catalog["payload"]["result"]
    )

    search = runtime.dispatcher.dispatch(request(
        "settings.search", {"query": "appearance.glow", "limit": 10}
    ))
    assert search["ok"] is True
    assert any(
        item["key"] == "appearance.glow"
        for item in search["payload"]["result"]
    )

    read = runtime.dispatcher.dispatch(request(
        "settings.get", {"keys": ["appearance.glow"]}
    ))
    assert read["ok"] is True
    assert read["payload"]["result"]["appearance.glow"] == 17

    write = runtime.dispatcher.dispatch(request(
        "settings.set", {"key": "appearance.glow", "value": 61}
    ))
    assert write["ok"] is True
    assert settings["appearance"]["glow"] == 61

    reset = runtime.dispatcher.dispatch(request(
        "settings.reset", {"group": "appearance"}
    ))
    assert reset["ok"] is True
    assert settings["appearance"]["glow"] == DEFAULTS["appearance"]["glow"]

    exported = runtime.dispatcher.dispatch(request("settings.export", {}))
    assert exported["ok"] is True
    assert "bridge-secret" not in str(exported["payload"]["result"])
    runtime.close()



def test_settings_write_emits_metadata_only_change_event_and_detaches() -> None:
    from copy import deepcopy

    from kira.app.settings_application import SettingsApplicationService
    from kira.settings_schema import DEFAULTS

    service = SettingsApplicationService(deepcopy(DEFAULTS))
    runtime = UIBridgeRuntime({
        "settings_application_service": service,
        "settings_keys": service.settings_keys,
        "settings_reader": service.read,
        "settings_writer": service.write,
        "secret_writer": service.write_secret,
    })
    messages = []
    runtime.events.subscribe(messages.append)

    response = runtime.dispatcher.dispatch(request(
        "settings.set", {"key": "appearance.glow", "value": 42}
    ))
    assert response["ok"] is True
    event = messages[-1]["event"]
    assert event["event_type"] == "settings_changed"
    assert event["payload"] == {"key": "appearance.glow", "apply_mode": "live"}
    assert "value" not in event["payload"]

    runtime.close()
    service.write_secret("provider_api_key", "groq", "never-in-event")
    assert len(messages) == 1


def test_chat_turn_delete_adapter_uses_scoped_turn_arguments() -> None:
    class ChatService:
        def delete_turn_messages(self, session_id, *, character_id, conversation_id, turn_id, roles):
            return {
                "session_id": session_id,
                "character_id": character_id,
                "conversation_id": conversation_id,
                "turn_id": turn_id,
                "roles": list(roles),
                "deleted": len(roles),
            }

    handlers = build_service_handlers({"chat": ChatService()})
    dispatcher = BridgeDispatcher(handlers)
    response = dispatcher.dispatch(request(
        "chat.delete_turn_messages",
        {
            "session_id": "session-1",
            "character_id": "kira",
            "conversation_id": "conversation-1",
            "turn_id": "turn-1",
            "roles": ["assistant"],
        },
        character_id="kira",
    ))
    assert response["ok"] is True
    assert response["payload"]["result"]["deleted"] == 1
    assert response["payload"]["result"]["turn_id"] == "turn-1"


def test_fake_core_drives_chat_workspace_session_and_history_flow() -> None:
    core = FakeCore()
    settings = core.dispatch(request("settings.get", {"keys": ["active_character_id"]}))
    characters = core.dispatch(request("character.list", {}))
    sessions = core.dispatch(request("session.list", {}))
    assert settings["payload"]["result"]["values"]["active_character_id"] == "kira"
    assert characters["payload"]["result"][0]["id"] == "kira"
    assert sessions["payload"]["result"] == []

    session = core.dispatch(request("session.create", {"character_id": "kira"}))
    session_id = session["payload"]["result"]["session_id"]
    conversation = core.dispatch(request("chat.create_conversation", {"character_id": "kira"}))
    conversation_id = conversation["payload"]["result"]["id"]
    activated = core.dispatch(request("session.activate", {
        "session_id": session_id, "character_id": "kira", "conversation_id": conversation_id
    }))
    assert activated["payload"]["result"] is True
    assert core.sessions[session_id]["conversation_id"] == conversation_id
    submitted = core.dispatch(request("chat.submit_message", {
        "session_id": session_id,
        "character_id": "kira",
        "conversation_id": conversation_id,
        "text": "hello from the UI",
        "attachments": [{"kind": "file", "name": "notes.txt", "b64": "c2FmZQ=="}],
    }))
    history = core.dispatch(request("chat.get_messages", {
        "character_id": "kira", "conversation_id": conversation_id, "limit": 100
    }))
    assert submitted["ok"] is True
    assert history["payload"]["result"][0]["content"] == "hello from the UI"
    assert history["payload"]["result"][0]["metadata"]["attachment_count"] == 1
    assert history["payload"]["result"][0]["attachments"][0]["name"] == "notes.txt"
    turn_id = history["payload"]["result"][0]["metadata"]["turn_id"]
    restored = core.dispatch(request("chat.get_turn_attachments", {
        "session_id": session_id,
        "character_id": "kira",
        "conversation_id": conversation_id,
        "turn_id": turn_id,
    }, character_id="kira"))
    assert restored["ok"] is True
    assert restored["payload"]["result"][0]["b64"] == "c2FmZQ=="

    attachment_only = core.dispatch(request("chat.submit_message", {
        "session_id": session_id,
        "character_id": "kira",
        "conversation_id": conversation_id,
        "text": "",
        "attachments": [{"kind": "text", "name": "empty-prompt.txt", "text": "read this"}],
    }, character_id="kira"))
    assert attachment_only["ok"] is True
    assert attachment_only["payload"]["result"]["accepted"] is True
    core.close()


def test_session_activation_binds_only_a_character_owned_conversation() -> None:
    session = SimpleNamespace(session_id="session-1", cid="kira", conversation_id=None)

    class SessionService:
        def list_sessions(self):
            return (session,)
        def activate_session(self, session_id):
            return session_id == session.session_id

    class ChatService:
        def list_conversations(self, *, character_id, statuses=None):
            if character_id == "kira":
                return [{"id": "conversation-kira"}]
            return [{"id": "conversation-other"}]

    dispatcher = BridgeDispatcher(build_service_handlers({
        "sessions": SessionService(), "chat": ChatService()
    }))
    accepted = dispatcher.dispatch(request("session.activate", {
        "session_id": "session-1", "character_id": "kira",
        "conversation_id": "conversation-kira"
    }))
    rejected = dispatcher.dispatch(request("session.activate", {
        "session_id": "session-1", "character_id": "kira",
        "conversation_id": "conversation-other"
    }))
    assert accepted["payload"]["result"] is True
    assert session.conversation_id == "conversation-kira"
    assert rejected["payload"]["result"] is False
    assert session.conversation_id == "conversation-kira"


def test_conversation_archive_is_character_scoped_and_calls_core_signature() -> None:
    class ChatService:
        archived = []
        def list_conversations(self, character_id=None, *, statuses=None):
            if character_id == "kira":
                return [{"id": "conversation-kira", "character_id": "kira", "status": "active"}]
            return []
        def archive_conversation(self, conversation_id):
            self.archived.append(conversation_id)
            return {"success": True}

    chat = ChatService()
    dispatcher = BridgeDispatcher(build_service_handlers({"chat": chat}))
    accepted = dispatcher.dispatch(request("chat.archive_conversation", {
        "character_id": "kira", "conversation_id": "conversation-kira"
    }))
    rejected = dispatcher.dispatch(request("chat.archive_conversation", {
        "character_id": "mika", "conversation_id": "conversation-kira"
    }))
    assert accepted["payload"]["result"]["success"] is True
    assert rejected["payload"]["result"] is False
    assert chat.archived == ["conversation-kira"]


def test_provider_api_key_is_rejected_by_general_provider_update_command() -> None:
    dispatcher = BridgeDispatcher({})
    response = dispatcher.dispatch(request("providers.update_provider", {
        "provider_id": "groq",
        "changes": {"api_key": "must-not-cross-general-update"},
    }))
    assert response["ok"] is False
    assert response["error"]["code"] == "invalid_request"


def test_code_activity_snapshot_is_exposed_as_a_read_only_bridge_command() -> None:
    class Activity:
        def snapshot(self):
            return {
                "active": True,
                "status": "Running a tool",
                "items": [{"text": "Tool call", "state": "active"}],
                "visible_rows": [{"text": "Tool call", "state": "active"}],
            }

    dispatcher = BridgeDispatcher(build_service_handlers({"code_activity": Activity()}))
    response = dispatcher.dispatch(request("chat.activity_snapshot", {}))
    assert response["ok"] is True
    assert response["payload"]["result"]["active"] is True
    assert response["payload"]["result"]["items"][0]["text"] == "Tool call"


def test_console_snapshot_command_uses_bounded_console_service() -> None:
    class Console:
        def snapshot(self, *, limit=500, query="", level="all"):
            return {"lines": ["[ERROR] matching line"], "limit": limit, "query": query, "level": level}

    dispatcher = BridgeDispatcher(build_service_handlers({"console_log_capture": Console()}))
    response = dispatcher.dispatch(request("console.snapshot", {
        "limit": 50, "query": "matching", "level": "error"
    }))
    assert response["ok"] is True
    assert response["payload"]["result"]["limit"] == 50
    assert response["payload"]["result"]["lines"] == ["[ERROR] matching line"]


def test_coding_stop_uses_only_the_kira_owned_session() -> None:
    session = SimpleNamespace(session_id="session-kira", cid="kira")
    stopped = []

    class SessionManager:
        def get_session(self, session_id):
            return session if session_id == session.session_id else None

    class CodingAgent:
        def stop_session(self, code_chat, target_session):
            stopped.append((code_chat, target_session))
            return True

    code_chat = object()
    dispatcher = BridgeDispatcher(build_service_handlers({
        "session_manager": SessionManager(),
        "coding_agent": CodingAgent(),
        "code_chat": code_chat,
    }))
    response = dispatcher.dispatch(request(
        "coding.stop",
        {"session_id": "session-kira", "character_id": "kira"},
        character_id="kira",
    ))
    assert response["ok"] is True
    assert response["payload"]["result"] is True
    assert stopped == [(code_chat, session)]

    wrong_character = dispatcher.dispatch(request(
        "coding.stop",
        {"session_id": "session-kira", "character_id": "mika"},
        character_id="mika",
    ))
    assert wrong_character["ok"] is True
    assert wrong_character["payload"]["result"] is False
    assert stopped == [(code_chat, session)]


def test_conversation_update_is_character_scoped_and_merges_only_pin_metadata() -> None:
    records = [{
        "id": "conversation-kira",
        "character_id": "kira",
        "status": "active",
        "title": "Original",
        "metadata": {"_ui_pinned": False, "custom": "keep"},
    }]

    class ChatService:
        updates = []
        def list_conversations(self, character_id=None, *, statuses=None):
            return [
                item for item in records
                if item["character_id"] == character_id
                and (statuses is None or item["status"] in statuses)
            ]
        def update_conversation(self, conversation_id, **changes):
            self.updates.append((conversation_id, changes))
            record = next(item for item in records if item["id"] == conversation_id)
            record.update(changes)
            return True

    chat = ChatService()
    dispatcher = BridgeDispatcher(build_service_handlers({"chat": chat}))
    pinned = dispatcher.dispatch(request("chat.update_conversation", {
        "character_id": "kira", "conversation_id": "conversation-kira", "pinned": True
    }))
    assert pinned["ok"] is True
    assert pinned["payload"]["result"] is True
    assert records[0]["metadata"] == {"_ui_pinned": True, "custom": "keep"}

    renamed = dispatcher.dispatch(request("chat.update_conversation", {
        "character_id": "kira", "conversation_id": "conversation-kira", "title": "Renamed"
    }))
    assert renamed["ok"] is True
    assert records[0]["title"] == "Renamed"

    rejected = dispatcher.dispatch(request("chat.update_conversation", {
        "character_id": "mika", "conversation_id": "conversation-kira", "pinned": False
    }))
    assert rejected["ok"] is True
    assert rejected["payload"]["result"] is False
    assert records[0]["metadata"]["_ui_pinned"] is True
    assert len(chat.updates) == 2


def test_conversation_update_rejects_empty_titles_and_unowned_conversations() -> None:
    class ChatService:
        def list_conversations(self, character_id=None, *, statuses=None):
            return [{
                "id": "conversation-kira", "character_id": "kira",
                "status": "active", "title": "Original", "metadata": {}
            }]
        def update_conversation(self, conversation_id, **changes):
            raise AssertionError("invalid updates must not reach persistence")

    dispatcher = BridgeDispatcher(build_service_handlers({"chat": ChatService()}))
    empty_title = dispatcher.dispatch(request("chat.update_conversation", {
        "character_id": "kira", "conversation_id": "conversation-kira", "title": "   "
    }))
    missing = dispatcher.dispatch(request("chat.update_conversation", {
        "character_id": "kira", "conversation_id": "missing", "pinned": True
    }))
    assert empty_title["payload"]["result"] is False
    assert missing["payload"]["result"] is False


def test_conversation_transcript_export_returns_only_owned_user_and_assistant_messages() -> None:
    records = [{
        "id": "conversation-kira",
        "character_id": "kira",
        "status": "active",
        "title": "Project notes",
        "metadata": {},
    }]

    class ChatService:
        def list_conversations(self, character_id=None, *, statuses=None):
            return [item for item in records if item["character_id"] == character_id]
        def message_count(self, character_id, conversation_id):
            assert character_id == "kira"
            assert conversation_id == "conversation-kira"
            return 3
        def get_messages(self, limit, *, character_id, conversation_id):
            assert limit == 3
            return [
                {"role": "user", "content": "Hello", "metadata": {"secret": "not exported"}},
                {"role": "system", "content": "internal event"},
                {"role": "assistant", "content": "World"},
            ]

    dispatcher = BridgeDispatcher(build_service_handlers({"chat": ChatService()}))
    response = dispatcher.dispatch(request("chat.export_transcript", {
        "character_id": "kira", "conversation_id": "conversation-kira"
    }))
    assert response["ok"] is True
    exported = response["payload"]["result"]
    assert exported["title"] == "Project notes"
    assert exported["message_count"] == 3
    assert exported["messages"] == [
        {"role": "user", "content": "Hello"},
        {"role": "assistant", "content": "World"},
    ]
    denied = dispatcher.dispatch(request("chat.export_transcript", {
        "character_id": "mika", "conversation_id": "conversation-kira"
    }))
    assert denied["payload"]["result"] is False
