"""Regression checks for the live neon emotion indicator wiring."""
import ast
import json
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[1]


class NeonEmotionGlyphTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.icons = (ROOT / "kira" / "ui_icons.py").read_text(encoding="utf-8")
        cls.session = (ROOT / "kira" / "ui" / "main_window_session.py").read_text(encoding="utf-8")
        cls.header = (ROOT / "kira" / "ui" / "components" / "chat_header.py").read_text(encoding="utf-8")
        cls.update_method = cls.session.split(
            "    def update_mood_indicator(self):", 1
        )[1].split("    def _chat_action_icon_url", 1)[0]

    def test_svg_emotion_glyph_renderer_and_assets_exist(self):
        self.assertIn("QSvgRenderer", self.icons)
        self.assertIn("def _svg_pixmap(source, colour):", self.icons)
        self.assertIn('startswith("emotion_")', self.icons)
        self.assertTrue((ROOT / "assets" / "icons" / "emotion_happy.svg").is_file())
        self.assertTrue((ROOT / "assets" / "icons" / "emotion_neutral.svg").is_file())

    def test_every_rust_emotion_has_a_valid_face_svg_and_wave_family(self):
        library = json.loads(
            (ROOT / "emotion_library" / "emotions.json").read_text(encoding="utf-8")
        )
        emotion_ids = {str(item["id"]) for item in library["emotions"]}

        session_tree = ast.parse(self.session)
        controller = next(
            node for node in session_tree.body
            if isinstance(node, ast.ClassDef) and node.name == "SessionController"
        )
        update_method = next(
            node for node in controller.body
            if isinstance(node, ast.FunctionDef) and node.name == "update_mood_indicator"
        )
        face_assignment = next(
            node for node in ast.walk(update_method)
            if isinstance(node, ast.Assign)
            and any(isinstance(target, ast.Name) and target.id == "face_map" for target in node.targets)
        )
        face_map = ast.literal_eval(face_assignment.value)
        available_faces = {
            path.stem.removeprefix("emotion_")
            for path in (ROOT / "assets" / "icons").glob("emotion_*.svg")
        }

        for emotion_id in emotion_ids:
            self.assertIn(emotion_id, face_map, f"no face mapping for {emotion_id}")
            self.assertIn(face_map[emotion_id], available_faces, f"missing SVG for {emotion_id}")

        shell_tree = ast.parse(
            (ROOT / "kira" / "ui" / "chat_shell.py").read_text(encoding="utf-8")
        )
        wave_kinds_node = next(
            node.value for node in shell_tree.body
            if isinstance(node, ast.Assign)
            and any(isinstance(target, ast.Name) and target.id == "_WAVE_KINDS" for target in node.targets)
        )
        wave_kinds = ast.literal_eval(wave_kinds_node)
        mapped_wave_emotions = set().union(*wave_kinds.values())
        self.assertTrue(mapped_wave_emotions.issubset(emotion_ids))

        wave_shape_groups = {}
        for group_name in ("_INTENSE", "_ANXIOUS", "_SLOW"):
            group_node = next(
                node.value for node in shell_tree.body
                if isinstance(node, ast.Assign)
                and any(isinstance(target, ast.Name) and target.id == group_name for target in node.targets)
            )
            wave_shape_groups[group_name] = ast.literal_eval(group_node)
        self.assertTrue(
            set().union(*wave_shape_groups.values()).issubset(emotion_ids)
        )

        wave_value = next(
            node for node in shell_tree.body
            if isinstance(node, ast.FunctionDef) and node.name == "_wave_value"
        )
        wave_value_source = ast.get_source_segment(
            (ROOT / "kira" / "ui" / "chat_shell.py").read_text(encoding="utf-8"),
            wave_value,
        )
        supported_kinds = {
            kind for kind in ("droop", "sharp", "pulse", "flutter", "heartbeat", "square", "bored")
            if f'kind == "{kind}"' in wave_value_source
        }
        self.assertEqual(supported_kinds, set(wave_kinds))
        self.assertIn('return "sine", lines', (ROOT / "kira" / "ui" / "chat_shell.py").read_text(encoding="utf-8"))

    def test_header_object_names_match_the_neon_stylesheet_selectors(self):
        self.assertIn('setObjectName("moodEmotionIcon")', self.header)
        self.assertIn('setObjectName("moodIndicator")', self.header)
        self.assertIn('QLabel#moodEmotionIcon', self.session)
        self.assertIn('QLabel#moodIndicator', self.session)

    def test_hidden_header_face_is_explicitly_shown_by_live_mood_update(self):
        self.assertIn("self.mood_emotion_icon.hide()", self.header)
        self.assertIn('f"emotion_{icon_name}"', self.update_method)
        self.assertIn("face_label.setPixmap", self.update_method)
        self.assertIn("face_label.setVisible(True)", self.update_method)
        self.assertIn("emotion_colors", self.update_method)

    def test_energy_bolt_is_separate_from_the_emotion_face(self):
        self.assertIn('"energy_bolt"', self.update_method)
        self.assertIn("show_bolt =", self.update_method)
        self.assertIn("label.setVisible(False)", self.update_method)
        self.assertIn("face_label.setVisible(True)", self.update_method)


if __name__ == "__main__":
    unittest.main()
