"""The shared character map gives identities without crossing private chat boundaries."""
import unittest

from kira.personas import prompt_for
from kira.services.character_service import CharacterProfileService


class OtherCharacterPromptTests(unittest.TestCase):
    def test_each_character_knows_the_other_roles_but_not_private_conversations(self):
        settings = {}
        profiles = CharacterProfileService().all_profiles(settings)
        roles = {
            "kira": "بازی",
            "ren": "اقتصاد و فناوری",
            "mika": "سلامت",
        }
        for active_id in ("kira", "ren", "mika"):
            with self.subTest(active_id=active_id):
                settings["active_character_id"] = active_id
                prompt = prompt_for(settings)
                start = prompt.index("[OTHER CHARACTERS]")
                end = prompt.index("[CHARACTER TEMPERAMENT", start)
                block = prompt[start:end]

                self.assertLess(len(block), 400)
                self.assertIn("private chats", block)
                for character_id, role in roles.items():
                    if character_id == active_id:
                        continue
                    profile = profiles[character_id]
                    name = profile.get("name_fa") or profile.get("name")
                    self.assertIn(name, block)
                    self.assertIn(role, block)
                own_name = profiles[active_id].get("name_fa") or profiles[active_id].get("name")
                self.assertNotIn(own_name, block)


if __name__ == "__main__":
    unittest.main()
