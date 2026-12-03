from __future__ import annotations

import unittest
from kira.voice_backend.rust import RustVoiceBackend

class Flag:
    def __init__(self, available=True, enabled=False, effective=False, source="settings", reason=""):
        self.available, self.enabled, self.effective, self.source, self.reason = available, enabled, effective, source, reason
        self.environment_key = "KIRA_VOICE_LOCAL_RUST"

class Resolver:
    def __init__(self, available=True, environment=None):
        self.available, self.environment = available, environment
    def resolve(self, component, settings):
        enabled = bool(settings.get("voice_native_components", {}).get("local_voice", False))
        source = "settings"
        if self.environment is not None:
            enabled, source = self.environment, "environment"
        return Flag(self.available, enabled, self.available and enabled, source, "" if self.available else "extension missing")

class Backend:
    def __init__(self, settings, available=True, environment=None):
        self.settings, self.native_flags, self.updated = settings, Resolver(available, environment), []
    def update_settings(self, values):
        self.settings.update(values)
        self.updated.append(dict(values))

class Service:
    def __init__(self, settings, ready=True, available=True, environment=None):
        self.backend, self.listener, self.stopping_listener = Backend(settings, available, environment), None, None
        self._ready, self.asr_manager = ready, self
    def is_speaking(self):
        return False
    def select(self, settings):
        return "shenava", settings.get("local_voice_asr_model") or "model-fa"
    def discover(self, settings):
        return {"ready": self._ready}
    def _native_local_voice_enabled(self):
        return bool(self.backend.settings.get("voice_native_components", {}).get("local_voice", False))

class RustVoiceBackendTests(unittest.TestCase):
    def make_manager(self, ready=True, available=True, environment=None):
        settings = {
            "voice_native_components": {"asr": True}, "local_voice_tts": True,
            "local_voice_asr_backend": "shenava", "local_voice_asr_model": "model-fa",
            "stt_language": "fa", "default_tts_backend": "piper", "character_tts_profiles": {},
        }
        service = Service(settings, ready, available, environment)
        writes = []
        def write(key, value, character_id):
            writes.append((key, value, character_id))
            settings[key] = value
        return RustVoiceBackend(service, settings=settings, settings_writer=write), service, writes

    def test_enables_rust_only_when_native_and_models_are_ready(self):
        manager, service, writes = self.make_manager()
        result = manager.set_mode("rust")
        self.assertTrue(result["effective"])
        self.assertTrue(service.backend.settings["voice_native_components"]["local_voice"])
        self.assertEqual(writes[0][0], "voice_native_components")

    def test_refuses_missing_native_extension_without_mutation(self):
        manager, service, writes = self.make_manager(available=False)
        with self.assertRaises(RuntimeError): manager.set_mode("rust")
        self.assertFalse(service.backend.settings["voice_native_components"].get("local_voice", False))
        self.assertEqual(writes, [])

    def test_refuses_unready_asr_model_without_mutation(self):
        manager, service, writes = self.make_manager(ready=False)
        with self.assertRaises(RuntimeError): manager.set_mode("rust")
        self.assertFalse(service.backend.settings["voice_native_components"].get("local_voice", False))
        self.assertEqual(writes, [])

    def test_environment_override_is_authoritative(self):
        manager, service, writes = self.make_manager(environment=False)
        with self.assertRaises(RuntimeError): manager.set_mode("rust")
        self.assertFalse(service.backend.settings["voice_native_components"].get("local_voice", False))
        self.assertEqual(writes, [])

    def test_backend_switch_is_blocked_while_listener_is_running(self):
        manager, service, _writes = self.make_manager()
        class Running:
            def is_running(self):
                return True
        service.listener = Running()
        with self.assertRaises(RuntimeError): manager.set_mode("python")

    def test_voice_facade_operations_delegate_to_the_shared_backend(self):
        manager, service, _writes = self.make_manager()
        service.backend.list_devices = lambda direction=None: [{"direction": direction}]
        self.assertEqual(manager.list_devices("input"), [{"direction": "input"}])

    def test_voice_lifecycle_stays_owned_by_voice_application_service(self):
        manager, service, _writes = self.make_manager()
        service.start = lambda: "started-by-service"
        service.stop = lambda: "stopped-by-service"
        self.assertEqual(manager.start(), "started-by-service")
        self.assertEqual(manager.stop(), "stopped-by-service")

    def test_voice_event_publisher_is_delegated_to_shared_facade(self):
        manager, service, _writes = self.make_manager()
        service.backend.publish_event = lambda event_type, **details: (event_type, details)
        self.assertEqual(manager.publish_event("Probe", count=2), ("Probe", {"count": 2}))

if __name__ == "__main__":
    unittest.main()
