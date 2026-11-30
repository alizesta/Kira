"""Regression coverage for the retired Python relationship-engine import path."""
import importlib
import unittest


class CharacterPackageImportTests(unittest.TestCase):
    def test_character_package_imports_without_legacy_relationship_module(self):
        character = importlib.import_module("kira.character")
        self.assertTrue(callable(character.decide))
        self.assertTrue(hasattr(character, "DecisionEngine"))
        self.assertFalse(hasattr(character, "RelationshipEngine"))

    def test_retired_python_relationship_module_is_not_required(self):
        character = importlib.import_module("kira.character")
        self.assertNotIn("RelationshipEngine", character.__all__)


if __name__ == "__main__":
    unittest.main()
