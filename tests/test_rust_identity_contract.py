"""Regression tests for Rust/Python character identity contract parity."""
from __future__ import annotations

import tempfile
import unittest

from kira.emotion.rust_persistence import RustCharacterStatePersistence


class RustIdentityContractTests(unittest.TestCase):
    def test_sidecar_accepts_python_registry_id_contract(self):
        valid_ids = ("Kira", "ren_2", "custom-profile", "a" * 80)
        with tempfile.TemporaryDirectory() as directory:
            for character_id in valid_ids:
                with self.subTest(character_id=character_id):
                    persistence = RustCharacterStatePersistence(directory, character_id)
                    self.assertEqual(persistence.character_id, character_id)
                    self.assertEqual(persistence.path.name, f"{character_id}.snapshot.json")

    def test_sidecar_rejects_invalid_or_overlong_ids(self):
        invalid_ids = ("", "a" * 81, "../kira", "a/b", "a\\b", "id with space", "é")
        with tempfile.TemporaryDirectory() as directory:
            for character_id in invalid_ids:
                with self.subTest(character_id=character_id):
                    with self.assertRaises(ValueError):
                        RustCharacterStatePersistence(directory, character_id)

    def test_profile_display_name_validation_uses_unicode_codepoints(self):
        from kira.emotion.rust_persistence import _valid_character_profile_payload

        profile = {
            "id": "kira",
            "display_name": "کیرا" * 20,
            "identity_version": 1,
            "baseline_traits": {},
        }
        self.assertTrue(_valid_character_profile_payload(profile, "kira"))
        profile["display_name"] = "ک" * 80
        self.assertTrue(_valid_character_profile_payload(profile, "kira"))
        profile["display_name"] = "ک" * 81
        self.assertFalse(_valid_character_profile_payload(profile, "kira"))
        profile["display_name"] = " "
        self.assertFalse(_valid_character_profile_payload(profile, "kira"))


if __name__ == "__main__":
    unittest.main()
