"""Architectural regression checks for the reference-style desktop settings workspace."""
import ast
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
COMPOSITION = ROOT / "kira" / "ui" / "main_window_composition.py"
PAGE_HELPER = ROOT / "kira" / "ui" / "pages" / "_responsive_page_helper.py"


class SettingsWorkspaceContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.composition = COMPOSITION.read_text(encoding="utf-8")
        cls.helper = PAGE_HELPER.read_text(encoding="utf-8")
        cls.tree = ast.parse(cls.composition)

    def test_existing_lazy_tab_stack_is_kept_inside_the_settings_workspace(self):
        self.assertIn("workspace_layout.addWidget(settings_nav, 0)", self.composition)
        self.assertIn("workspace_layout.addWidget(self.views.tabs, 1)", self.composition)
        self.assertIn("self.views.tabs.currentChanged.connect(_ensure_settings_tab)", self.composition)

    def test_category_navigation_targets_real_existing_settings_tabs(self):
        for key in (
            "tab_general",
            "tab_char",
            "tab_ai",
            "tab_voice",
            "tab_eye",
            "tab_appearance",
        ):
            self.assertIn(f'("{key}"', self.composition)
            self.assertIn(f'self.views.tab_keys.index(tab_key)', self.composition)

    def test_back_to_chat_and_sticky_save_use_existing_handlers(self):
        self.assertIn('self.views.tabs.setCurrentIndex(0)', self.composition)
        self.assertIn("self.views.save_btn.setParent(settings_nav)", self.composition)
        self.assertIn("nav_layout.addWidget(self.views.save_btn)", self.composition)
        self.assertIn("self.views.save_btn.clicked.connect(self.controllers.require(\"lifecycle\").apply_settings)",
                      self.composition)

    def test_legacy_hamburger_toolbar_cannot_overlay_the_new_workspace(self):
        self.assertIn("toolbar_frame.hide()", self.composition)
        self.assertIn("self.views.menu_btn.hide()", self.composition)

    def test_scroll_area_viewport_expands_but_its_content_can_overflow(self):
        self.assertIn("page_widget.setVerticalScrollBarPolicy(Qt.ScrollBarAsNeeded)", self.helper)
        self.assertIn("QSizePolicy.Policy.Expanding", self.helper)
        self.assertIn("configure_fluid_layout_on_widget(content)", self.helper)


if __name__ == "__main__":
    unittest.main()
