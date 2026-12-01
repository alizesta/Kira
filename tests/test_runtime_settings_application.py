"""Qt-free tests for shared runtime settings application."""
import unittest
from unittest.mock import Mock, call, patch

from kira import usage as usage_module
from kira.app.runtime_settings_application import RuntimeSettingsApplicationService


class RuntimeSettingsApplicationServiceTests(unittest.TestCase):
    def test_configure_initializes_memory_and_usage_for_each_character(self):
        settings = {"active_character_id": "ren"}
        memory_service = Mock()
        service = RuntimeSettingsApplicationService(memory_service)
        with patch("kira.app.runtime_settings_application.usage.install") as install:
            service.configure(settings)

        install.assert_called_once_with(settings)
        self.assertEqual(
            memory_service.configure.call_args_list,
            [
                call(settings, character_id="kira", usage_hook=usage_module.record),
                call(settings, character_id="ren", usage_hook=usage_module.record),
                call(settings, character_id="mika", usage_hook=usage_module.record),
            ],
        )

    def test_apply_updates_tool_agent_and_shared_consumers(self):
        settings = {"active_character_id": "mika"}
        tool_agent = Mock()
        memory_service = Mock()
        service = RuntimeSettingsApplicationService(memory_service)
        with patch("kira.app.runtime_settings_application.usage.install") as install:
            service.apply(settings, tool_agent=tool_agent)

        tool_agent.set_settings.assert_called_once_with(settings)
        install.assert_called_once_with(settings)
        self.assertEqual(memory_service.configure.call_count, 3)

    def test_apply_without_tool_agent_is_supported(self):
        settings = {}
        memory_service = Mock()
        service = RuntimeSettingsApplicationService(memory_service)
        with patch("kira.app.runtime_settings_application.usage.install") as install:
            service.apply(settings)

        install.assert_called_once_with(settings)
        self.assertEqual(memory_service.configure.call_count, 3)


if __name__ == "__main__":
    unittest.main()
