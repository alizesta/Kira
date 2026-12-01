"""Integration tests for lifecycle-managed Chat application service registration."""
from __future__ import annotations

import unittest
from pathlib import Path

from kira.app.dependency_container import DependencyContainer
from kira.app.event_bus import EventBus
from kira.app.feature_modules import (
    APPLICATION_FEATURE_DEPENDENCIES,
    DEFERRED_REQUIRED_APPLICATION_MODULES,
    LAZY_APPLICATION_MODULES,
    OPTIONAL_APPLICATION_MODULES,
    REQUIRED_APPLICATION_MODULES,
    register_application_modules,
)
from kira.app.module_manager import ModuleManager, ModuleState
from kira.app.organization_application import ChatOrganizationService
from kira.app.chat_search_application import ChatSearchService
from kira.app.chat_transfer_application import ChatTransfer
from kira.core.interfaces.application_ports import ChatApplicationPorts
from kira.chat.application_service import ChatApplicationService
from kira.chat.conversation_lifecycle import ConversationLifecycleService


class MemoryChatHistory:
    """One persistence test double implementing the shared Chat History capabilities."""

    def __init__(self):
        self.records = {
            "conversation-1": {
                "id": "conversation-1",
                "character_id": "kira",
                "title": "First conversation",
                "metadata": {},
                "status": "active",
                "created_at": "2026-11-18T10:00:00Z",
                "updated_at": "2026-11-18T10:00:00Z",
            }
        }
        self.messages = [
            {
                "id": 1,
                "role": "user",
                "content": "hello search",
                "created_at": "2026-11-18T10:01:00Z",
                "character_id": "kira",
                "conversation_id": "conversation-1",
                "metadata": {"session_id": "session-1"},
                "status": "complete",
            }
        ]
        self.lifecycle = []

    def start(self):
        self.lifecycle.append("start")

    def stop(self):
        self.lifecycle.append("stop")

    def get_conversation(self, conversation_id):
        return self.records.get(conversation_id)

    def list_conversations(self, character_id=None):
        rows = list(self.records.values())
        return [
            dict(row)
            for row in rows
            if character_id is None or row["character_id"] == character_id
        ]

    def mutate_conversations(self, mutations):
        updated = {}
        for conversation_id, mutation in mutations:
            record = self.records[conversation_id]
            updated[conversation_id] = mutation(record)
        return updated

    def mutate_all_conversations(self, character_id, mutator):
        updated = {}
        for conversation_id, record in self.records.items():
            if character_id is None or record["character_id"] == character_id:
                updated[conversation_id] = mutator(record)
        return updated

    def messages_after(self, after_id=0, limit=500):
        return [row for row in self.messages if row["id"] > after_id][:limit]

    def get_transfer_messages(
        self, conversation_id, character_id, after_created_at="", after_id=0, limit=1000
    ):
        rows = [
            row for row in self.messages
            if row["conversation_id"] == conversation_id
            and row["character_id"] == character_id
            and (row["created_at"], row["id"]) > (after_created_at, after_id)
        ]
        return rows[:limit]

    def import_transfer_records(self, conversations, messages):
        return {
            "imported_conversations": len(conversations),
            "imported_messages": len(messages),
            "skipped_duplicates": 0,
            "remapped_conversations": 0,
            "remapped_messages": 0,
            "conversation_id_map": {
                item["id"]: item["id"] for item in conversations
            },
        }

    def update_conversation_lifecycle(self, changes):
        for change in changes:
            record = self.records.get(change["id"])
            if record is None:
                return False
            record["status"] = change["status"]
            record["metadata"] = change["metadata"]
        return True

    def delete_conversation(self, conversation_id, *, expected_status=None):
        record = self.records.get(conversation_id)
        if record is None:
            return 0
        if expected_status is not None and record["status"] != expected_status:
            return 0
        del self.records[conversation_id]
        return 1


class EventPublisher:
    def __init__(self):
        self.events = []

    def publish(self, event_type, **kwargs):
        self.events.append((event_type, kwargs))


class MemoryTransferFilePort:
    def __init__(self):
        self.files = {}

    def read_bytes(self, source: Path, *, max_bytes: int):
        content = self.files[Path(source)]
        if len(content) > max_bytes:
            raise ValueError("file exceeds configured import size")
        return content

    def write_bytes_atomically(self, directory: Path, filename: str, content: bytes):
        path = Path(directory) / filename
        self.files[path] = bytes(content)
        return path


class FeatureModuleRegistrationTests(unittest.TestCase):
    def setUp(self):
        self.container = DependencyContainer()
        self.event_bus = EventBus()
        self.manager = ModuleManager(self.container, self.event_bus)
        self.repository = MemoryChatHistory()
        self.publisher = EventPublisher()
        self.file_port = MemoryTransferFilePort()

        self.module_ids = register_application_modules(
            self.manager,
            self.container,
            settings={},
            event_publisher=self.publisher,
            service_factories={
                "chat_history_service": lambda: self.repository,
            },
            transfer_file_port=self.file_port,
        )

    def tearDown(self):
        self.manager.shutdown()
        self.event_bus.close()

    def test_required_vision_and_context_services_remain_cold_until_first_use(self):
        created = []

        class DeferredService:
            def __init__(self, name):
                self.name = name

            def start(self):
                pass

            def stop(self):
                pass

            def close(self):
                pass

            def ping(self):
                return self.name

        def factory(name):
            def create():
                created.append(name)
                return DeferredService(name)
            return create

        manager = ModuleManager()
        container = manager.container
        register_application_modules(
            manager,
            container,
            settings={},
            event_publisher=EventPublisher(),
            service_factories={
                "desktop_capture_application_service": factory("desktop_capture"),
                "desktop_context_application_service": factory("desktop_context"),
                "vision_application_service": factory("vision"),
            },
        )
        try:
            targets = ("desktop_capture", "desktop_context", "vision")
            self.assertTrue(set(targets).issubset(DEFERRED_REQUIRED_APPLICATION_MODULES))
            self.assertTrue(set(targets).issubset(LAZY_APPLICATION_MODULES))
            self.assertTrue(set(targets).issubset(REQUIRED_APPLICATION_MODULES))
            self.assertFalse(set(targets) & OPTIONAL_APPLICATION_MODULES)
            self.assertTrue(all(not manager._modules[key].optional for key in targets))

            for key in targets:
                manager.start(key)

            self.assertEqual(created, [])
            self.assertEqual(
                container.resolve("desktop_capture_application_service").ping(),
                "desktop_capture",
            )
            self.assertEqual(created, ["desktop_capture"])
            self.assertEqual(
                container.resolve("desktop_context_application_service").ping(),
                "desktop_context",
            )
            self.assertEqual(
                container.resolve("vision_application_service").ping(),
                "vision",
            )
            self.assertEqual(created, ["desktop_capture", "desktop_context", "vision"])
        finally:
            manager.shutdown()
            manager.event_bus.close()

    def test_optional_modules_are_separate_and_disablable(self):
        self.assertTrue({
            "conversation_organization", "chat_search", "chat_transfer",
            "web_search", "shared_skills", "coding_agent",
            "brain_application", "reflection_application",
        }.issubset(OPTIONAL_APPLICATION_MODULES))
        self.assertFalse(OPTIONAL_APPLICATION_MODULES & REQUIRED_APPLICATION_MODULES)
        self.assertIn("chat_history", REQUIRED_APPLICATION_MODULES)
        self.assertIn("provider", REQUIRED_APPLICATION_MODULES)
        self.assertTrue(self.manager._modules["web_search"].optional)
        self.assertFalse(self.manager._modules["chat_history"].optional)
        self.manager.disable("web_search")
        with self.assertRaisesRegex(Exception, "Required module cannot be disabled"):
            self.manager.disable("chat_history")

    def test_optional_factory_is_deferred_until_capability_use(self):
        created = []

        def broken_web_search():
            created.append("called")
            raise RuntimeError("web search is unavailable")

        manager = ModuleManager()
        container = manager.container
        register_application_modules(
            manager,
            container,
            settings={},
            event_publisher=EventPublisher(),
            service_factories={"web_search_service": broken_web_search},
        )
        try:
            manager.start("web_search")
            self.assertEqual(manager.state("web_search"), ModuleState.STARTED)
            self.assertEqual(created, [])
            proxy = container.resolve("web_search_service")
            with self.assertRaisesRegex(RuntimeError, "web search is unavailable"):
                proxy.search("test")
            self.assertEqual(created, ["called"])
        finally:
            manager.shutdown()
            manager.event_bus.close()

    def test_new_use_cases_are_registered_with_chat_history_dependencies(self):
        expected = {
            "conversation_lifecycle",
            "conversation_organization",
            "chat_search",
            "chat_transfer",
        }
        self.assertTrue(expected.issubset(set(self.module_ids)))
        for module_id in expected:
            self.assertEqual(
                APPLICATION_FEATURE_DEPENDENCIES[module_id],
                ("chat_history",),
            )
        self.assertEqual(
            APPLICATION_FEATURE_DEPENDENCIES["chat_application"],
            ("chat_history", "conversation_lifecycle"),
        )
        self.assertIn("initiative_application", self.module_ids)
        self.assertEqual(
            APPLICATION_FEATURE_DEPENDENCIES["initiative_application"],
            ("memory", "mood"),
        )

    def test_each_use_case_resolves_the_same_lifecycle_managed_repository(self):
        self.manager.start("conversation_organization")
        self.manager.start("chat_search")
        self.manager.start("chat_transfer")

        organization = self.container.resolve(
            "conversation_organization_application_service"
        ).activate()
        search = self.container.resolve("chat_search_application_service").activate()
        transfer = self.container.resolve("chat_transfer_application_service").activate()

        self.assertIsInstance(organization, ChatOrganizationService)
        self.assertIsInstance(search, ChatSearchService)
        self.assertIsInstance(transfer, ChatTransfer)
        self.assertIs(organization._repository, self.repository)
        self.assertIs(search._repository, self.repository)
        self.assertIs(search._conversation_reader, self.repository)
        self.assertIs(transfer._repository, self.repository)
        self.assertIs(transfer._file_port, self.file_port)
        self.assertEqual(self.repository.lifecycle, ["start"])

    def test_initiative_factory_is_lifecycle_registered_after_memory_and_mood(self):
        self.manager.start("initiative_application")
        factory = self.container.resolve("initiative_application_service_factory")
        self.assertTrue(callable(factory))
        self.assertEqual(self.manager.state("memory"), ModuleState.STARTED)
        self.assertEqual(self.manager.state("mood"), ModuleState.STARTED)

    def test_registered_lifecycle_service_commits_and_publishes_transitions(self):
        self.manager.start("conversation_lifecycle")
        lifecycle = self.container.resolve("conversation_lifecycle_service")

        result = lifecycle.archive("conversation-1")

        self.assertTrue(result.success)
        self.assertEqual(result.new_status, "archived")
        self.assertEqual(
            self.repository.records["conversation-1"]["status"], "archived"
        )
        self.assertTrue(
            any(name == "conversation_archived" for name, _ in self.publisher.events)
        )

    def test_registered_services_execute_against_the_shared_history_adapter(self):
        self.manager.start("conversation_organization")
        self.manager.start("chat_search")
        self.manager.start("chat_transfer")

        organization = self.container.resolve(
            "conversation_organization_application_service"
        )
        search = self.container.resolve("chat_search_application_service")
        transfer = self.container.resolve("chat_transfer_application_service")

        changed = organization.add_tag("conversation-1", "work")
        self.assertTrue(changed.success)
        self.assertEqual(
            self.repository.records["conversation-1"]["metadata"]["organization"]["tags"],
            ["work"],
        )
        self.assertTrue(
            any(
                name == "conversation_metadata_updated"
                for name, _ in self.publisher.events
            )
        )

        results = search.search("hello")
        self.assertEqual([item.message_id for item in results.results], [1])

        destination = transfer.write_export(
            Path("memory-export"), filename="conversation.json"
        )
        self.assertIn(destination, self.file_port.files)
        preview = transfer.preview_import(destination)
        self.assertTrue(preview.valid, preview.errors)
        self.assertEqual(preview.conversation_count, 1)

    def test_chat_application_factory_receives_the_shared_lifecycle_service(self):
        self.manager.start("chat_application")
        lifecycle = self.container.resolve("conversation_lifecycle_service")
        factory = self.container.resolve("chat_application_service_factory")

        self.assertIsInstance(lifecycle, ConversationLifecycleService)
        ports = ChatApplicationPorts(
            prompt_enricher=lambda prompt: prompt,
            worker_factory=lambda **kwargs: None,
            on_dispatch=lambda request: None,
            on_event=lambda event: None,
            schedule=lambda callback: callback(),
            cancel_provider=lambda request, worker: None,
        )
        first_window_service = factory(ports)
        second_window_service = factory(ports)
        try:
            self.assertIsInstance(first_window_service, ChatApplicationService)
            self.assertIsInstance(second_window_service, ChatApplicationService)
            self.assertIsNot(first_window_service, second_window_service)
            self.assertIs(first_window_service._conversation_lifecycle, lifecycle)
            self.assertIs(second_window_service._conversation_lifecycle, lifecycle)
        finally:
            first_window_service.dispose()
            second_window_service.dispose()

    def test_starting_a_dependent_service_starts_persistence_first(self):
        self.manager.start("chat_transfer")
        self.assertEqual(self.repository.lifecycle, ["start"])
        self.assertEqual(self.manager.state("chat_history"), ModuleState.STARTED)
        self.assertEqual(self.manager.state("chat_transfer"), ModuleState.STARTED)

    def test_shutdown_stops_the_shared_persistence_module_after_dependents(self):
        self.manager.start("conversation_organization")
        self.manager.start("chat_search")
        self.manager.start("chat_transfer")

        errors = self.manager.shutdown()

        self.assertEqual(errors, {})
        self.assertEqual(self.repository.lifecycle, ["start", "stop"])
        self.assertEqual(self.manager.state("chat_history"), ModuleState.DISPOSED)
        self.assertEqual(self.manager.state("chat_transfer"), ModuleState.DISPOSED)

    def test_failed_persistence_dependency_prevents_dependent_service_creation(self):
        class BrokenHistory:
            def start(self):
                raise RuntimeError("database unavailable")

        manager = ModuleManager(DependencyContainer(), EventBus())
        container = manager.container
        publisher = EventPublisher()
        register_application_modules(
            manager,
            container,
            settings={},
            event_publisher=publisher,
            service_factories={"chat_history_service": BrokenHistory},
        )
        try:
            with self.assertRaises(Exception):
                manager.start("chat_search")
            self.assertEqual(manager.state("chat_history"), ModuleState.FAILED)
            self.assertEqual(manager.state("chat_search"), ModuleState.FAILED)
            with self.assertRaises(KeyError):
                container.resolve("chat_search_application_service")
        finally:
            manager.shutdown()
            manager.event_bus.close()


if __name__ == "__main__":
    unittest.main()
