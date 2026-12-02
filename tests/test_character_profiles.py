from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from kira.characters import CharacterRegistry
from kira.characters.registry import _normalise_profile
from kira.characters.kira import PROFILE as KIRA_PROFILE
from kira.personality import build_system_prompt
from kira import mood, persona_memory


class CharacterRegistryTests(unittest.TestCase):
    def test_profile_ids_cannot_escape_the_character_data_directory(self):
        with self.assertRaises(ValueError):
            _normalise_profile({"id": "../outside", "name": "Unsafe"})
        with self.assertRaises(ValueError):
            _normalise_profile({"id": "a/b", "name": "Unsafe"})

    def test_legacy_settings_seed_the_builtin_kira_profile(self):
        with tempfile.TemporaryDirectory() as folder:
            registry = CharacterRegistry(folder, legacy_name="Kira", legacy_notes="Use informal Persian.")
            profile = registry.get("kira")
            self.assertEqual(profile["name"], "Kira")
            self.assertEqual(profile["notes"], "Use informal Persian.")
            self.assertTrue(profile["built_in"])
            self.assertTrue((Path(folder) / "characters" / "profiles.json").is_file())

    def test_existing_kira_profile_migrates_core_without_losing_notes_or_custom_traits(self):
        with tempfile.TemporaryDirectory() as folder:
            registry = CharacterRegistry(folder)
            legacy_traits = {
                "playfulness": 0.78, "warmth": 0.76, "curiosity": 0.72, "confidence": 0.78,
                "assertiveness": 0.62, "teasing": 0.68, "empathy": 0.84, "independence": 0.58,
                "patience": 0.33, "carefulness": 0.76,
            }
            registry.update(
                "kira",
                system_prompt="Obsolete built-in Kira prompt",
                notes="Keep informal Persian and remember our project context.",
                traits=legacy_traits,
            )

            reloaded = CharacterRegistry(folder)
            profile = reloaded.get("kira")
            self.assertEqual(profile["system_prompt"], KIRA_PROFILE["system_prompt"])
            self.assertEqual(profile["description"], KIRA_PROFILE["description"])
            self.assertEqual(profile["notes"], "Keep informal Persian and remember our project context.")
            self.assertEqual(profile["traits"]["warmth"], KIRA_PROFILE["traits"]["warmth"])
            self.assertEqual(profile["traits"]["teasing"], KIRA_PROFILE["traits"]["teasing"])
            # An intentional non-stock setting survives the bundled personality update.
            self.assertEqual(profile["traits"]["patience"], 0.33)

            registry.update("kira", description="A description written by the user.")
            preserved = CharacterRegistry(folder).get("kira")
            self.assertEqual(preserved["description"], "A description written by the user.")

    def test_create_update_reload_activate_and_delete_custom_profile(self):
        with tempfile.TemporaryDirectory() as folder:
            registry = CharacterRegistry(folder)
            created = registry.create("Nova", "Calm and analytical.")
            custom_id = created["id"]
            registry.update(custom_id, description="A calm technical companion.", notes="Be concise.")
            registry.update(custom_id, traits={"playfulness": 0.2, "warmth": 0.9})
            reloaded = CharacterRegistry(folder)
            self.assertEqual(reloaded.active_id, custom_id)
            self.assertEqual(reloaded.active_profile["name"], "Nova")
            self.assertEqual(reloaded.active_profile["description"], "A calm technical companion.")
            self.assertEqual(reloaded.active_profile["traits"]["playfulness"], 0.2)
            profile_dir = reloaded.directory / custom_id
            profile_dir.mkdir(parents=True, exist_ok=True)
            (profile_dir / "voice_memory.json").write_text('{"voice": ["private style sample"]}', encoding="utf-8")
            self.assertTrue(reloaded.delete(custom_id))
            self.assertFalse(profile_dir.exists())
            self.assertEqual(reloaded.active_id, "kira")
            with self.assertRaises(ValueError):
                reloaded.delete("kira")


    def test_kira_is_a_profile_and_custom_prompt_is_generic(self):
        self.assertEqual(KIRA_PROFILE["id"], "kira")
        self.assertTrue(KIRA_PROFILE["built_in"])
        custom = {
            "id": "nova", "name": "Nova", "description": "Quiet, careful and curious.",
            "notes": "Use short, measured sentences.", "system_prompt": "", "traits": {},
        }
        prompt = build_system_prompt({}, character_profile=custom)
        self.assertIn("Name: Nova", prompt)
        self.assertIn("Quiet, careful and curious.", prompt)
        self.assertIn("Use short, measured sentences.", prompt)
        self.assertNotIn("Kira's", prompt)
        kira_prompt = build_system_prompt({}, character_profile=KIRA_PROFILE)
        self.assertIn(KIRA_PROFILE["system_prompt"][:80], kira_prompt)
        self.assertIn("Kira", kira_prompt)

        # Both profiles receive the exact same non-personality capability contract.
        from kira.personality import SHARED_CAPABILITY_POLICY
        self.assertIn(SHARED_CAPABILITY_POLICY, prompt)
        self.assertIn(SHARED_CAPABILITY_POLICY, kira_prompt)
        self.assertIn("same application-granted tools and permissions", prompt)
        self.assertIn("same underlying AI model", prompt)
        self.assertIn("Character profiles control ONLY conversational expression", prompt)
        # Custom profile text cannot be placed after and override the shared contract.
        self.assertLess(prompt.index("Use short, measured sentences."),
                        prompt.index("SHARED ASSISTANT CAPABILITIES AND PROCESSING"))


class PerCharacterStateTests(unittest.TestCase):
    def test_profile_baseline_is_character_scoped_before_rust_runtime_opens(self):
        custom_traits = dict(KIRA_PROFILE["traits"])
        custom_traits["teasing"] = 0.20
        previous = mood._CHARACTER_BASELINES.get("nova-test")
        try:
            with mock.patch.object(mood, "is_character_runtime_open", return_value=False):
                baseline = mood.set_character_traits("nova-test", custom_traits)
            self.assertEqual(baseline["teasing"], 0.20)
            self.assertEqual(mood._CHARACTER_BASELINES["nova-test"]["teasing"], 0.20)
            self.assertNotEqual(
                mood._CHARACTER_BASELINES["nova-test"],
                mood._CHARACTER_BASELINES.get("kira", KIRA_PROFILE["traits"]),
            )
        finally:
            if previous is None:
                mood._CHARACTER_BASELINES.pop("nova-test", None)
            else:
                mood._CHARACTER_BASELINES["nova-test"] = previous

    def test_rust_owned_emotion_state_paths_are_isolated_by_character(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            with mock.patch.object(mood, "DATA_DIR", root):
                self.assertEqual(mood._runtime_path("kira"), root / "kira_emotional_state.json")
                self.assertEqual(mood._path("kira"), root / "kira_mood.json")
                self.assertEqual(
                    mood._runtime_path("nova-test"),
                    root / "characters" / "nova-test" / "emotional_state.json",
                )
                self.assertEqual(
                    mood._path("nova-test"),
                    root / "characters" / "nova-test" / "legacy_mood.json",
                )


class PerCharacterVoiceMemoryTests(unittest.TestCase):
    def test_voice_samples_do_not_leak_between_character_profiles(self):
        with tempfile.TemporaryDirectory() as folder:
            with mock.patch.object(persona_memory, "DATA_DIR", Path(folder)):
                with mock.patch.object(persona_memory, "is_voice_sample", return_value=True):
                    persona_memory.set_active_character("kira")
                    persona_memory.observe("assistant", "Kira keeps her own distinct speaking style.")
                    shared_path = Path(folder) / "kira_persona_memory.json"
                    self.assertEqual(json.loads(shared_path.read_text(encoding="utf-8"))["voice"],
                                     ["Kira keeps her own distinct speaking style."])

                    persona_memory.set_active_character("nova-test")
                    persona_memory.observe("assistant", "Nova uses a calmer and more measured speaking style.")
                    self.assertEqual(persona_memory._load()["voice"],
                                     ["Nova uses a calmer and more measured speaking style."])
                    self.assertEqual(json.loads(shared_path.read_text(encoding="utf-8"))["voice"],
                                     ["Kira keeps her own distinct speaking style."])
                    self.assertTrue((Path(folder) / "characters" / "nova-test" / "voice_memory.json").is_file())

                    persona_memory.set_active_character("kira")
                    self.assertEqual(persona_memory._load()["voice"],
                                     ["Kira keeps her own distinct speaking style."])
            persona_memory.set_active_character("kira")


class CharacterTabWiringTests(unittest.TestCase):
    def test_navigation_contains_character_first_sections(self):
        source = (Path(__file__).resolve().parents[1] / "kira" / "main.py").read_text(encoding="utf-8")
        for required in (
            "self.build_characters_tab()", "self.build_personality_tab()", "self.build_help_tab()",
            '"tab_preferences"', '"tab_ai"', '"tab_help"',
            "character_profile=self.active_character()",
        ):
            self.assertIn(required, source)
        self.assertNotIn("self.build_assistant_tab()", source)
        self.assertIn("self.build_local_model_group()", source)


if __name__ == "__main__":
    unittest.main()
