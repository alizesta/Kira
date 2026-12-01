import unittest

from kira.app.dependency_container import DependencyContainer
from kira.app.event_bus import EventBus


class ChatApplicationServiceArchitectureTests(unittest.TestCase):
    def test_main_window_uses_application_service_not_chat_internals(self):
        from pathlib import Path

        ui_root = Path(__file__).resolve().parents[1] / "kira" / "ui"
        source = "\n".join(
            path.read_text(encoding="utf-8")
            for path in sorted(ui_root.glob("main_window*.py"))
        )
        self.assertNotIn("from .chat.coordinator import", source)
        self.assertNotIn("from .chat.context_builder import", source)
        self.assertNotIn("from .chat.response_handler import", source)
        self.assertNotIn("self.chat_history_service.", source)
        feature_modules = (Path(__file__).resolve().parents[1] / "kira" / "app" / "feature_modules.py").read_text(encoding="utf-8")
        self.assertIn('persistence=container.resolve("chat_history_service")', feature_modules)
        self.assertIn('"chat_application_service_factory": selected(', feature_modules)
        self.assertIn('"chat_application_service_factory", create_chat_factory', feature_modules)
        self.assertNotIn("persistence=self.chat_history_service", source)
        self.assertIn("self.context.services.chat_application_service.submit_message", source)
        self.assertIn("self.context.services.chat_application_service.start_provider_request", source)
        self.assertIn("self.context.services.chat_application_service.persist_message", source)


class EventBusTests(unittest.TestCase):
    def test_publish_notifies_subscribers(self):
        bus = EventBus()
        received = []
        bus.subscribe("chat.message.completed", lambda **event: received.append(event["text"]))
        bus.publish("chat.message.completed", text="hello")
        self.assertEqual(received, ["hello"])

    def test_unsubscribe_stops_notifications(self):
        bus = EventBus()
        received = []
        unsubscribe = bus.subscribe("voice.transcript", lambda **event: received.append(event["text"]))
        unsubscribe()
        bus.publish("voice.transcript", text="ignored")
        self.assertEqual(received, [])

    def test_publish_uses_snapshot_when_subscriber_changes_subscriptions(self):
        bus = EventBus()
        received = []
        unsubscribe = None

        def first(**_event):
            received.append("first")
            unsubscribe()

        unsubscribe = bus.subscribe("event", first)
        bus.subscribe("event", lambda **_event: received.append("second"))
        bus.publish("event")
        self.assertEqual(received, ["first", "second"])
        bus.publish("event")
        self.assertEqual(received, ["first", "second", "second"])


class DependencyContainerTests(unittest.TestCase):
    def test_factory_is_created_once_and_cached(self):
        container = DependencyContainer()
        calls = []
        container.register_factory("voice", lambda: calls.append("created") or object())
        first = container.resolve("voice")
        second = container.resolve("voice")
        self.assertIs(first, second)
        self.assertEqual(calls, ["created"])

    def test_instance_registration_replaces_factory(self):
        container = DependencyContainer()
        original = object()
        replacement = object()
        container.register_factory("chat", lambda: original)
        container.register_instance("chat", replacement)
        self.assertIs(container.resolve("chat"), replacement)

    def test_missing_dependency_raises_clear_error(self):
        with self.assertRaisesRegex(KeyError, "not registered"):
            DependencyContainer().resolve("missing")


class ChatHistoryServiceBoundaryTests(unittest.TestCase):
    def test_history_service_delegates_character_scoped_reads(self):
        from unittest.mock import patch

        from kira.services.chat_history_service import SqliteChatHistoryService

        expected = [{"role": "user", "content": "hello"}]
        service = SqliteChatHistoryService()
        with patch(
            "kira.services.chat_history_service.chat_store.chat_persistence.recent_messages",
            return_value=expected,
        ) as recent:
            self.assertEqual(service.recent_messages(8, "mika"), expected)

        recent.assert_called_once_with(8, "mika", None)

    def test_history_service_translates_storage_errors_to_core_exception(self):
        from unittest.mock import patch

        from kira.core.exceptions import ChatHistoryError
        from kira.memory import ChatStoreError
        from kira.services.chat_history_service import SqliteChatHistoryService

        service = SqliteChatHistoryService()
        with patch(
            "kira.services.chat_history_service.chat_store.chat_persistence.clear_memory",
            side_effect=ChatStoreError("snapshot unavailable"),
        ):
            with self.assertRaisesRegex(ChatHistoryError, "snapshot unavailable"):
                service.clear_memory("ren")

    def test_history_service_exposes_store_error_state(self):
        from unittest.mock import patch

        from kira.services.chat_history_service import SqliteChatHistoryService

        service = SqliteChatHistoryService()
        service.set_last_error("disk unavailable")
        self.assertEqual(service.last_error, "disk unavailable")


class CharacterServiceBoundaryTests(unittest.TestCase):
    def test_profile_service_delegates_active_profile_operations(self):
        from unittest.mock import patch

        from kira.services.character_service import CharacterProfileService

        settings = {"active_character_id": "ren"}
        profiles = {"kira": {"id": "kira"}, "ren": {"id": "ren"}}
        service = CharacterProfileService()
        with patch(
            "kira.services.character_service.characters.active_id",
            return_value="ren",
        ) as active_id, patch(
            "kira.services.character_service.characters.all_profiles",
            return_value=profiles,
        ) as all_profiles:
            self.assertEqual(service.active_id(settings), "ren")
            self.assertEqual(service.all_profiles(settings), profiles)

        active_id.assert_called_once_with(settings)
        all_profiles.assert_called_once_with(settings)

    def test_profile_service_identifies_builtin_character_ids(self):
        from kira.services.character_service import CharacterProfileService

        service = CharacterProfileService()
        self.assertTrue(service.is_builtin("kira"))
        self.assertTrue(service.is_builtin("mika"))
        self.assertTrue(service.is_builtin("ren"))
        self.assertFalse(service.is_builtin("custom-profile"))


class ModuleManagerTests(unittest.TestCase):
    class FakeModule:
        def __init__(self, name, events, fail_start=False):
            self.name = name
            self.events = events
            self.fail_start = fail_start

        def register(self, container, event_bus):
            self.events.append(("register", self.name))
            self.container = container
            self.event_bus = event_bus

        def start(self):
            self.events.append(("start", self.name))
            if self.fail_start:
                raise RuntimeError("intentional start failure")

        def stop(self):
            self.events.append(("stop", self.name))

        def dispose(self):
            self.events.append(("dispose", self.name))

    def test_dependencies_start_before_dependent_and_receive_shared_services(self):
        from kira.app.module_manager import ModuleManager, ModuleState

        events = []
        manager = ModuleManager()
        manager.register("memory", lambda: self.FakeModule("memory", events))
        manager.register(
            "chat",
            lambda: self.FakeModule("chat", events),
            dependencies=("memory",),
        )

        manager.start("chat")

        self.assertEqual(manager.state("memory"), ModuleState.STARTED)
        self.assertEqual(manager.state("chat"), ModuleState.STARTED)
        self.assertEqual(
            events,
            [
                ("register", "memory"),
                ("start", "memory"),
                ("register", "chat"),
                ("start", "chat"),
            ],
        )

    def test_active_dependents_prevent_unsafe_disable(self):
        from kira.app.module_manager import ModuleManager, ModuleManagerError

        events = []
        manager = ModuleManager()
        manager.register("memory", lambda: self.FakeModule("memory", events))
        manager.register(
            "chat",
            lambda: self.FakeModule("chat", events),
            dependencies=("memory",),
        )
        manager.start("chat")

        with self.assertRaisesRegex(ModuleManagerError, "dependent modules first"):
            manager.disable("memory")

    def test_disable_disposes_and_enable_recreates_module(self):
        from kira.app.module_manager import ModuleManager, ModuleState

        events = []
        created = []
        def factory():
            instance = self.FakeModule(f"feature-{len(created) + 1}", events)
            created.append(instance)
            return instance

        manager = ModuleManager()
        manager.register("feature", factory)
        manager.start("feature")
        manager.disable("feature")
        self.assertEqual(manager.state("feature"), ModuleState.DISABLED)
        manager.enable("feature")

        self.assertEqual(len(created), 2)
        self.assertEqual(manager.state("feature"), ModuleState.STARTED)
        self.assertIn(("dispose", "feature-1"), events)
        self.assertIn(("start", "feature-2"), events)

    def test_shutdown_disposes_a_module_that_was_stopped_earlier(self):
        from kira.app.module_manager import ModuleManager, ModuleState

        events = []
        manager = ModuleManager()
        manager.register("feature", lambda: self.FakeModule("feature", events))
        manager.start("feature")
        manager.stop("feature")

        errors = manager.shutdown()

        self.assertEqual(errors, {})
        self.assertEqual(events.count(("stop", "feature")), 1)
        self.assertEqual(events.count(("dispose", "feature")), 1)
        self.assertEqual(manager.state("feature"), ModuleState.DISPOSED)

    def test_optional_failure_does_not_block_independent_modules(self):
        from kira.app.module_manager import ModuleManager, ModuleState

        events = []
        manager = ModuleManager()
        manager.register(
            "broken",
            lambda: self.FakeModule("broken", events, fail_start=True),
            optional=True,
        )
        manager.register("healthy", lambda: self.FakeModule("healthy", events))

        states = manager.start_all()

        self.assertEqual(states["broken"], ModuleState.FAILED)
        self.assertEqual(states["healthy"], ModuleState.STARTED)
        self.assertIn("intentional start failure", manager.error("broken"))

    def test_enabled_dependents_prevent_disabling_a_registered_dependency(self):
        from kira.app.module_manager import ModuleManager, ModuleManagerError

        manager = ModuleManager()
        manager.register("base", lambda: self.FakeModule("base", []), optional=True)
        manager.register(
            "dependent",
            lambda: self.FakeModule("dependent", []),
            dependencies=("base",),
            optional=True,
        )

        with self.assertRaisesRegex(ModuleManagerError, "Disable dependent"):
            manager.disable("base")

    def test_shutdown_does_not_stop_a_module_twice_after_explicit_stop(self):
        from kira.app.module_manager import ModuleManager

        events = []
        manager = ModuleManager()
        manager.register("feature", lambda: self.FakeModule("feature", events))
        manager.start("feature")
        manager.stop("feature")

        self.assertEqual(manager.shutdown(), {})
        self.assertEqual(events.count(("stop", "feature")), 1)
        self.assertEqual(events.count(("dispose", "feature")), 1)

    def test_dependency_cycles_fail_without_starting_modules(self):
        from kira.app.module_manager import ModuleManager, ModuleManagerError, ModuleState

        events = []
        manager = ModuleManager()
        manager.register("a", lambda: self.FakeModule("a", events), dependencies=("b",))
        manager.register("b", lambda: self.FakeModule("b", events), dependencies=("a",))

        with self.assertRaisesRegex(ModuleManagerError, "cycle"):
            manager.start("a")

        self.assertEqual(manager.state("a"), ModuleState.FAILED)
        self.assertEqual(manager.state("b"), ModuleState.FAILED)
        self.assertEqual(events, [])


class ApplicationServiceBoundaryTests(unittest.TestCase):
    def test_memory_service_routes_observation_to_the_requested_character_engine(self):
        from unittest.mock import Mock, patch

        from kira.services.memory_service import MemoryServiceAdapter

        service = MemoryServiceAdapter()
        engine = Mock()
        with patch("kira.memory.message_id_for", return_value=42), patch.object(
            service, "_engine", return_value=engine
        ) as engine_for_character, patch.object(
            service, "_schedule_vector_worker"
        ) as schedule:
            service.observe("mika", "user", "hello")

        engine_for_character.assert_called_once_with("mika")
        engine.enqueue_observation.assert_called_once()
        schedule.assert_called_once_with("mika")

    def test_memory_service_builds_prompt_with_character_scoped_native_engine(self):
        from unittest.mock import Mock, patch

        from kira.services.memory_service import MemoryServiceAdapter

        older = [{"role": "user", "content": "hello"}]
        service = MemoryServiceAdapter()
        engine = Mock()
        engine.build_block.return_value = "isolated memory"
        with patch.object(service, "is_ready", return_value=True), patch.object(
            service, "_embedding_config", return_value=(None, {})
        ), patch.object(service, "_engine", return_value=engine) as engine_for_character, patch.object(
            service, "_now", return_value=1234
        ):
            result = service.build_block(
                "ren", older, voice_samples=False, query="current question", budget=900
            )

        self.assertEqual(result, "isolated memory")
        engine_for_character.assert_called_once_with("ren")
        engine.build_block.assert_called_once_with(
            '[{"role":"user","content":"hello"}]',
            False,
            1234,
            "current question",
            900,
            None,
            None,
            1,
            6,
        )

    def test_memory_service_lists_items_with_the_requested_character_and_timestamp(self):
        import json
        from unittest.mock import Mock, patch

        from kira.services.memory_service import MemoryServiceAdapter

        expected_items = [{"id": "ren-1", "group": "fact", "text": "prefers concise answers"}]
        service = MemoryServiceAdapter()
        engine = Mock()
        engine.list_items.return_value = json.dumps(expected_items)
        with patch.object(service, "_engine", return_value=engine) as engine_for_character:
            self.assertEqual(service.list_items("ren", now=1234.5), expected_items)

        engine_for_character.assert_called_once_with("ren")
        engine.list_items.assert_called_once_with(True, 10_000, 1234)

    def test_mood_service_delegates_current_and_reset(self):
        from unittest.mock import patch

        from kira.services.mood_service import MoodStateService

        current = {"emotion": "calm", "intensity": 20}
        service = MoodStateService()
        with patch("kira.services.mood_service.mood.current", return_value=current) as read:
            self.assertEqual(service.current(), current)
        with patch("kira.services.mood_service.mood.reset") as reset:
            service.reset()

        read.assert_called_once_with(now=None, query=None)
        reset.assert_called_once_with()


class ExtractedUiComponentTests(unittest.TestCase):
    def test_model_combo_is_exported_from_ui_components(self):
        from kira.ui.components import ModelCombo

        self.assertEqual(ModelCombo.__module__, "kira.ui.components.model_combo")

    def test_characters_page_is_owned_by_ui_pages_package(self):
        from PySide6.QtWidgets import QScrollArea

        from kira.ui.pages import CharactersPage

        self.assertEqual(CharactersPage.__module__, "kira.ui.pages.characters_page")
        self.assertTrue(issubclass(CharactersPage, QScrollArea))

    def test_appearance_page_is_owned_by_ui_pages_package(self):
        from PySide6.QtWidgets import QScrollArea

        from kira.ui.pages import AppearancePage

        self.assertEqual(AppearancePage.__module__, "kira.ui.pages.appearance_page")
        self.assertTrue(issubclass(AppearancePage, QScrollArea))

    def test_voice_page_is_owned_by_ui_pages_package(self):
        from PySide6.QtWidgets import QScrollArea

        from kira.ui.pages import VoicePage

        self.assertEqual(VoicePage.__module__, "kira.ui.pages.voice_page")
        self.assertTrue(issubclass(VoicePage, QScrollArea))

    def test_help_page_is_owned_by_ui_pages_package(self):
        from kira.ui.pages import HelpPage

        self.assertEqual(HelpPage.__module__, "kira.ui.pages.help_page")

    def test_dialogs_are_exported_without_importing_main_window(self):
        from kira.ui.dialogs import MemoryDialog, ModelPickerDialog

        self.assertEqual(MemoryDialog.__module__, "kira.ui.dialogs.memory")
        self.assertEqual(ModelPickerDialog.__module__, "kira.ui.dialogs.model_picker")


class ExtractedWorkerTests(unittest.TestCase):
    def test_background_workers_are_owned_by_ui_worker_module(self):
        from kira.ui.workers import (
            AttachWorker,
            BenchWorker,
            OllamaTaskWorker,
            ProviderTestWorker,
            SearchWorker,
            StreamWorker,
            TaskWorker,
            VisionAnalysisWorker,
        )

        worker_types = (
            AttachWorker,
            BenchWorker,
            OllamaTaskWorker,
            ProviderTestWorker,
            SearchWorker,
            StreamWorker,
            TaskWorker,
            VisionAnalysisWorker,
        )
        self.assertTrue(all(worker.__module__ == "kira.ui.workers" for worker in worker_types))


if __name__ == "__main__":
    unittest.main()
