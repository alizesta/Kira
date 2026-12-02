"""Regression coverage for the Eye Vision action in the chat composer."""
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def test_eye_vision_replaces_the_composer_attachment_button():
    source = read("kira/ui/components/chat_composer.py")
    eye_button = source.index("self.game_mode_btn = QToolButton()")
    search_button = source.index("self.search_btn = QToolButton()")

    assert eye_button < search_button
    assert "bar.addWidget(self.game_mode_btn)" in source
    assert "self.attach_btn" not in source
    assert "owner.pick_attachments" not in source
    assert 'self.game_mode_btn.setAccessibleName("Eye Vision")' in source
    assert "self.game_mode_btn.toggled.connect(owner.set_game_mode)" in source


def test_eye_mode_active_state_has_neon_feedback_and_clear_status():
    theme = read("kira/theme.py")
    composer = read("kira/ui/components/chat_composer.py")
    controller = read("kira/ui/main_window_attachments_vision.py")

    assert "QToolButton#gameModeBtn:checked" in theme
    assert "rgba(38,207,230,0.36)" in theme
    assert "self.game_mode_btn.setCheckable(True)" in composer
    assert "Eye Vision · Eye Mode خاموش است" in composer
    assert "Eye Vision · Eye Mode روشن است" in controller


def test_file_attachment_drag_drop_and_paste_remain_available():
    composer = read("kira/ui/components/chat_composer.py")
    attachment_controller = read("kira/ui/controllers/chat_attachments.py")

    assert "self.input.filesDropped.connect(owner.add_attachment_paths)" in composer
    assert "self.input.imagePasted.connect(owner.add_pasted_image)" in composer
    assert "def add_paths(self, paths):" in attachment_controller
    assert "def add_image(self, image):" in attachment_controller
