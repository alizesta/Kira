"""Composition root for the UI bridge Core and its optional Qt transports."""
from __future__ import annotations

from typing import Any, Mapping

from .dispatcher import BridgeDispatcher, build_service_handlers
from .events import BridgeEventHub
from .vision_adapter import VisionBridgeAdapter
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
        self._service_unsubscribes: list[Any] = []
        self._closed = False
        for source in event_sources:
            self.events.attach(source)
        settings_service = services.get("settings_application_service")
        subscribe_changes = getattr(settings_service, "subscribe_changes", None)
        if callable(subscribe_changes):
            unsubscribe = subscribe_changes(
                lambda key, character_id, apply_mode: self.events.publish(
                    "settings_changed",
                    {"key": key, "apply_mode": apply_mode},
                    character_id=character_id,
                )
            )
            self._service_unsubscribes.append(unsubscribe)

    @classmethod
    def from_application_context(cls, context: Any) -> "UIBridgeRuntime":
        """Build the real service map from MainWindow's existing Core composition.

        This does not start a transport; the WebShell owns transport lifetime.
        Optional services/adapters remain unavailable until the application
        composition explicitly provides them.
        """
        services = getattr(context, "services", None)
        if services is None:
            raise TypeError("application context must expose services")
        controllers = getattr(context, "controllers", None)
        vision_adapter = (
            VisionBridgeAdapter(context)
            if callable(getattr(controllers, "require", None))
            else None
        )
        bindings = {
            "chat": getattr(services, "chat_application_service", None),
            "sessions": getattr(services, "session_application_service", None),
            "characters": getattr(services, "character_service", None),
            "mood": getattr(services, "mood_service", None),
            "memory": getattr(services, "memory_service", None),
            "providers": getattr(services, "provider_application_service", None),
            "voice": getattr(services, "voice_application_service", None),
            "vision": getattr(services, "vision_application_service", None),
            "vision_adapter": vision_adapter,
            "game_mode": getattr(services, "game_mode_application_service", None),
            "skills": getattr(services, "shared_skills_application_service", None),
            "news": getattr(services, "news_feed_service", None),
            "mcp_registry": getattr(services, "mcp_registry", None),
            "settings": getattr(services, "settings", {}),
            "coding_agent": getattr(services, "coding_agent_application_service", None),
            "code_chat": getattr(getattr(context, "views", None), "code_chat", None),
            "session_manager": getattr(services, "session_manager", None),
            "tool_agent": getattr(services, "tool_agent", None),
            "console_log_capture": getattr(services, "console_log_capture", None),
            "code_activity": getattr(getattr(context, "views", None), "kode_activity", None),
        }
        for optional in (
            "settings_keys", "settings_reader", "settings_writer",
            "secret_writer", "diagnostics",
        ):
            value = getattr(services, optional, None)
            if value is not None:
                bindings[optional] = value

        settings_service = getattr(services, "settings_application_service", None)
        if settings_service is not None:
            bindings["settings_application_service"] = settings_service
            bindings.update({
                "settings_keys": settings_service.settings_keys,
                "settings_reader": settings_service.read,
                "settings_writer": settings_service.write,
                "secret_writer": settings_service.write_secret,
            })
        # Reuse the already-composed RuntimeController for Local/Gemini Live
        # handoff; the Bridge never opens a second microphone or playback stream.
        voice_service = bindings.get("voice")
        runtime_controller = None
        if callable(getattr(controllers, "require", None)):
            try:
                runtime_controller = controllers.require("runtime")
            except (KeyError, AttributeError, RuntimeError):
                runtime_controller = None
        if runtime_controller is not None:
            bindings["voice_route_controller"] = runtime_controller
            voice_backend = getattr(voice_service, "backend", None)
            if voice_backend is not None and not callable(getattr(voice_backend, "route_setter", None)):
                route_setter = getattr(runtime_controller, "set_voice_route", None)
                if callable(route_setter):
                    voice_backend.route_setter = route_setter
        if voice_service is not None and getattr(voice_service, "backend", None) is not None:
            from ..voice_backend.rust import RustVoiceBackend
            bindings["voice_runtime_manager"] = RustVoiceBackend(
                voice_service,
                settings=bindings.get("settings", {}),
                settings_writer=getattr(settings_service, "write", None),
                route_controller=runtime_controller,
            )
            bindings["voice_backend"] = bindings["voice_runtime_manager"]
        publisher = getattr(services, "chat_event_publisher", None)
        sources = (publisher,) if publisher is not None else ()
        runtime = cls(bindings, event_sources=sources)
        if vision_adapter is not None:
            vision_adapter.bind_event_hub(runtime.events)
        code_activity = getattr(getattr(context, "views", None), "kode_activity", None)
        if code_activity is not None and callable(getattr(code_activity, "items", None)):
            def publish_code_activity() -> None:
                state = getattr(context, "state", None)
                sessions = getattr(state, "sessions", {}) if state is not None else {}
                kira_session = sessions.get("kira") if isinstance(sessions, Mapping) else None
                runtime.events.publish(
                    "chat.activity",
                    code_activity.snapshot(),
                    character_id="kira",
                    session_id=getattr(kira_session, "session_id", None),
                )

            runtime.events.attach_signal(code_activity, "changed", publish_code_activity)
            publish_code_activity()

        code_chat = getattr(getattr(context, "views", None), "code_chat", None)
        code_chat_host = getattr(code_chat, "win", None)
        if code_chat_host is not None and hasattr(code_chat_host, "web_output"):
            def publish_code_output(role: str, output_text: str) -> None:
                sessions = getattr(getattr(context, "state", None), "sessions", {})
                kira_session = sessions.get("kira") if isinstance(sessions, Mapping) else None
                runtime.events.publish(
                    "chat.code_output",
                    {"role": str(role), "text": str(output_text)[:12000]},
                    character_id="kira",
                    session_id=getattr(kira_session, "session_id", None),
                )

            runtime.events.attach_signal(code_chat_host, "web_output", publish_code_output)

        return runtime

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
        for unsubscribe in reversed(self._service_unsubscribes):
            try:
                unsubscribe()
            except Exception:
                pass
        self._service_unsubscribes.clear()
        self.events.close()
        self.dispatcher.close()
