import json
import tempfile
import unittest
from pathlib import Path

from kira.emotion.rust_runtime_integration import RustMoodShadowIntegration

from kira.emotion.rust_authority import RustAuthorityError, RustAuthorityGate


class RustAuthorityGateTests(unittest.TestCase):
    def setUp(self):
        self.gate = RustAuthorityGate()
        self.acceptance = {name: True for name in self.gate.required_gates()}

    def test_authority_defaults_off_and_is_character_scoped(self):
        self.assertFalse(self.gate.is_enabled("kira"))
        self.assertFalse(self.gate.is_enabled("ren"))
        self.gate.set_enabled("kira", True, self.acceptance)
        self.assertTrue(self.gate.is_enabled("kira"))
        self.assertFalse(self.gate.is_enabled("ren"))

    def test_authority_requires_every_explicit_acceptance_gate(self):
        with self.assertRaises(RustAuthorityError):
            self.gate.set_enabled("kira", True)
        incomplete = dict(self.acceptance)
        incomplete["windows_native_build"] = False
        with self.assertRaises(RustAuthorityError):
            self.gate.set_enabled("kira", True, incomplete)
        self.assertFalse(self.gate.is_enabled("kira"))

    def test_owner_approved_unverified_cutover_does_not_fabricate_gate_evidence(self):
        self.gate.set_enabled(
            "kira", True, owner_approved_unverified=True,
        )
        self.assertTrue(self.gate.is_enabled("kira"))
        with self.assertRaises(RustAuthorityError):
            self.gate.set_enabled(
                "ren", True, self.acceptance,
                owner_approved_unverified=True,
            )
        self.assertFalse(self.gate.is_enabled("ren"))

    def test_authority_can_always_be_disabled_and_is_not_persisted(self):
        self.gate.set_enabled("kira", True, self.acceptance)
        self.gate.set_enabled("kira", False)
        self.assertFalse(self.gate.is_enabled("kira"))
        restarted = RustAuthorityGate()
        self.assertFalse(restarted.is_enabled("kira"))

    def test_integration_requires_active_parity_mirrors_before_authority(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            with self.assertRaises(RustAuthorityError):
                integration.set_authority_enabled("kira", True, self.acceptance)
            integration.set_enabled("kira", True)
            state = {
                "emotions": {"happy": 20.0}, "behaviors": {}, "energy": 75.0,
                "relationship": {}, "last_interaction": 0.0,
                "last_user_signals": [], "recent_events": [],
            }
            encoded = json.dumps(state)

            class EmotionShadow:
                memory_source = staticmethod(lambda: [])

                def snapshot(self, now):
                    return {}

                def export_state(self):
                    return {"emotional_state_json": encoded}

            class Aggregate:
                def view(self, character_id, now):
                    return {"emotional_state_json": encoded}

                def compare_memories(self, character_id, memories, now):
                    return {"equal": True, "differences": []}

            integration._shadows["kira"] = EmotionShadow()
            integration._feedback_shadows["kira"] = Aggregate()
            with self.assertRaises(RustAuthorityError):
                integration.set_authority_enabled("kira", True, self.acceptance)
            self.assertFalse(integration.is_authoritative("kira"))

    def test_python_emotion_runtime_rejects_mutations_after_rust_cutover(self):
        from kira.emotion.runtime import EmotionalRuntime
        from kira.emotion.rust_runtime_integration import integration

        manager = integration()
        manager._authority.set_enabled("kira", False)
        runtime = EmotionalRuntime()
        runtime.character_id = "kira"
        manager._authority.set_enabled("kira", True, owner_approved_unverified=True)
        try:
            with self.assertRaises(RuntimeError):
                runtime.on_user_message("hello", now=100.0)
        finally:
            manager._authority.set_enabled("kira", False)

    def test_invalid_character_scope_is_rejected(self):
        with self.assertRaises(ValueError):
            self.gate.set_enabled("../kira", True, self.acceptance)


if __name__ == "__main__":
    unittest.main()
