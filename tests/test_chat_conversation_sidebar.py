"""Regression contracts for the durable conversation history sidebar.

These checks are deliberately Qt-free: they protect the persistence and UI wiring
without requiring a desktop display to be available in CI.
"""
import ast
from pathlib import Path
import unittest

from kira.chat_sessions import ChatSession


ROOT = Path(__file__).resolve().parents[1]


def _method_source(path, class_name, method_name):
    source = (ROOT / path).read_text(encoding="utf-8")
    tree = ast.parse(source)
    owner = next(
        node for node in tree.body
        if isinstance(node, ast.ClassDef) and node.name == class_name
    )
    method = next(
        node for node in owner.body
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
        and node.name == method_name
    )
    return ast.get_source_segment(source, method)


class ConversationSidebarTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.new_chat = _method_source(
            "kira/ui/main_window_session.py", "SessionController", "new_chat"
        )
        cls.refresh = _method_source(
            "kira/ui/main_window_session.py", "SessionController", "refresh_conversation_list"
        )
        cls.switch = _method_source(
            "kira/ui/main_window_session.py", "SessionController", "switch_conversation"
        )
        cls.delete = _method_source(
            "kira/ui/main_window_session.py", "SessionController", "delete_conversation"
        )
        cls.make_session_view = _method_source(
            "kira/ui/main_window_session.py", "SessionController", "make_session_view"
        )
        cls.chat_actions = _method_source(
            "kira/ui/main_window_session.py", "SessionController", "chat_actions_html"
        )
        cls.builder = _method_source(
            "kira/ui/main_window_voice_settings.py",
            "VoiceSettingsController",
            "build_chat_tab",
        )
        cls.context = (
            ROOT / "kira" / "ui" / "window_presentation_context.py"
        ).read_text(encoding="utf-8")
        cls.chat_input_source = (ROOT / "kira" / "ui_widgets.py").read_text(encoding="utf-8")
        cls.composer_source = (ROOT / "kira" / "ui" / "components" / "chat_composer.py").read_text(encoding="utf-8")
        cls.chat_header_source = (ROOT / "kira" / "ui" / "components" / "chat_header.py").read_text(encoding="utf-8")
        cls.context_source = (ROOT / "kira" / "ui" / "window_presentation_context.py").read_text(encoding="utf-8")

    def test_new_chat_creates_a_new_record_without_deleting_old_history(self):
        self.assertIn("service.create_conversation(session.cid)", self.new_chat)
        self.assertIn("session.conversation_id = str(conversation_id)", self.new_chat)
        self.assertIn("self.refresh_conversation_list()", self.new_chat)
        for destructive_operation in (
            "delete_conversation(",
            "permanently_delete_conversation(",
            "clear_history(",
            "clear_memory(",
        ):
            self.assertNotIn(destructive_operation, self.new_chat)

    def test_sidebar_lists_durable_conversations_for_the_active_character(self):
        self.assertIn('service.list_conversations(', self.refresh)
        self.assertIn('statuses=("active", "closed")', self.refresh)
        self.assertIn('status not in ("active", "closed")', self.refresh)
        self.assertIn("service.recent_messages(", self.refresh)
        self.assertIn("conversation_id=conversation_id", self.refresh)
        self.assertIn("item.setData(Qt.UserRole, conversation_id)", self.refresh)

    def test_reopening_checks_ownership_and_reads_only_that_conversation(self):
        self.assertIn("service.get_conversation(target_id)", self.switch)
        service = (ROOT / "kira" / "chat" / "application_service.py").read_text(encoding="utf-8")
        facade = (ROOT / "kira" / "chat" / "history_facade.py").read_text(encoding="utf-8")
        lifecycle = (ROOT / "kira" / "chat" / "conversation_lifecycle.py").read_text(encoding="utf-8")
        self.assertIn("return self._history.get_conversation(conversation_id)", service)
        self.assertIn("return self._require_conversation_lifecycle().get_conversation(conversation_id)", facade)
        self.assertIn("return self._repository.get_conversation(conv_id)", lifecycle)
        self.assertIn('record.get("character_id")', self.switch)
        self.assertIn('record.get("status")', self.switch)
        self.assertIn('not in ("active", "closed")', self.switch)
        self.assertIn("service.message_count(session.cid, target_id)", self.switch)
        self.assertIn("service.get_messages(", self.switch)
        self.assertIn("conversation_id=target_id", self.switch)
        self.assertIn("session.conversation_id = target_id", self.switch)
        self.assertIn("service.pending_count(session.session_id)", self.switch)
        self.assertNotIn("delete_conversation(", self.switch)

    def test_chat_page_contains_a_vertical_clickable_history_list(self):
        self.assertIn("QVBoxLayout(conversation_sidebar)", self.builder)
        self.assertIn("QListWidget(conversation_sidebar)", self.builder)
        self.assertIn("chat_area_widget.setLayoutDirection(Qt.LeftToRight)", self.builder)
        self.assertLess(
            self.builder.index('lang = self.context.services.settings.get("ui_lang", "en")'),
            self.builder.index("conversation_sidebar.setLayoutDirection("),
        )
        self.assertIn("chat_area.setDirection(QHBoxLayout.LeftToRight)", self.builder)
        self.assertIn("chat_area.setSpacing(0)", self.builder)
        self.assertIn("conversation_sidebar.setFixedWidth(154)", self.builder)
        self.assertIn("chat_area.addWidget(conversation_sidebar", self.builder)
        self.assertIn("chat_area.addWidget(chat_card", self.builder)
        self.assertIn('label = title or preview or ("گفتگوی جدید" if lang == "fa" else "New chat")', self.refresh)
        self.assertIn('record.get("updated_at") or record.get("created_at")', self.refresh)
        self.assertIn("date_tooltip = (", self.refresh)
        self.assertIn("items.sort(key=lambda item: item[0], reverse=True)", self.refresh)
        self.assertIn('row_widget.setProperty("active", conversation_id == current_id)', self.refresh)
        self.assertIn("open_button.setFixedHeight(32)", self.refresh)
        self.assertIn("item.setSizeHint(QSize(0, 36))", self.refresh)
        self.assertIn("display_label = label if len(label) <= 19", self.refresh)
        self.assertIn('pin_button.setObjectName("conversationPinIndicator")', self.refresh)
        self.assertIn('more_button.setFixedSize(26, 26)', self.refresh)
        self.assertTrue((ROOT / "assets" / "icons" / "pin.svg").is_file())
        theme = (ROOT / "kira" / "theme.py").read_text(encoding="utf-8")
        self.assertIn("QFrame#chatCard, QFrame#conversationSidebar", theme)
        self.assertIn("background: transparent; border: none; border-radius: 0px;", theme)
        self.assertIn("sidebar_layout.setContentsMargins(0, 0, 0, 0)", self.builder)
        self.assertIn("sidebar_layout.setSpacing(2)", self.builder)
        self.assertIn("self.context.views.conversation_list.setSpacing(0)", self.builder)
        self.assertIn("QListWidget#conversationList", theme)
        self.assertIn("QPushButton#conversationOpenButton", theme)
        self.assertIn('QWidget#conversationRow[active="true"]', theme)
        self.assertIn("background: rgba(255,255,255,0.10)", theme)
        self.assertIn("QWidget#conversationRow[active=\"true\"] QToolButton#conversationMenuButton", theme)
        self.assertIn("QToolButton#conversationMenuButton:hover", theme)
        self.assertIn("QToolButton#conversationPinIndicator", theme)
        self.assertIn("cv.addWidget(self.context.views.chat_stack, 1)", self.builder)
        self.assertIn("open_button.clicked.connect", self.refresh)
        self.assertIn("switch_conversation(cid)", self.refresh)
        self.assertIn('more_button.setText("⋯")', self.refresh)
        self.assertIn("rename_action.triggered.connect", self.refresh)
        self.assertIn("share_action.triggered.connect", self.refresh)
        self.assertIn("pin_action.triggered.connect", self.refresh)
        self.assertIn("delete_action.triggered.connect", self.refresh)
        self.assertIn("rename_conversation(cid)", self.refresh)
        self.assertIn("share_conversation(cid)", self.refresh)
        self.assertIn("pin_conversation(cid)", self.refresh)
        self.assertIn("delete_conversation(cid)", self.refresh)

    def test_energy_badge_is_removed_from_the_chat_sidebar(self):
        self.assertIn(
            "self.context.views.mood_emotion_icon.setParent(conversation_sidebar)",
            self.builder,
        )
        self.assertIn(
            "self.context.views.mood_indicator.setParent(self.chat_header)",
            self.builder,
        )
        self.assertIn("self.context.views.mood_indicator.hide()", self.builder)
        self.assertIn("self.context.views.mood_indicator.setToolTip(\"\")", self.builder)
        self.assertNotIn(
            "mood_row.addWidget(self.context.views.mood_indicator",
            self.builder,
        )

    def test_message_action_icons_use_equal_centered_cells(self):
        self.assertIn('width="16" height="16" align="middle"', self.chat_actions)
        self.assertIn('width="30" height="28" align="center" valign="middle"', self.chat_actions)
        self.assertIn('cellspacing="4" cellpadding="0"', self.chat_actions)
        self.assertNotIn("&nbsp;", self.chat_actions)
        self.assertIn('kira-action://{action}/{key}', self.chat_actions)

    def test_chat_input_has_hidden_scrollbars_and_an_expand_control(self):
        self.assertIn("EXPANDED_MAX_LINES = 16", self.chat_input_source)
        self.assertIn("setVerticalScrollBarPolicy(Qt.ScrollBarAlwaysOff)", self.chat_input_source)
        self.assertIn("setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)", self.chat_input_source)
        self.assertIn("def set_expanded(self, expanded):", self.chat_input_source)
        self.assertIn("self._expanded = bool(expanded)", self.chat_input_source)
        self.assertIn("if self._expanded:", self.chat_input_source)
        self.assertIn("lines = self.EXPANDED_MAX_LINES", self.chat_input_source)
        self.assertIn("math.ceil(required_height / line_spacing)", self.chat_input_source)
        self.assertIn("self.setFixedHeight(lines * line_spacing + 28)", self.chat_input_source)
        self.assertIn("QPalette.PlaceholderText", self.chat_input_source)
        self.assertIn("self.document().setDocumentMargin(0)", self.chat_input_source)
        self.assertNotIn("self.setDocumentMargin(0)", self.chat_input_source)
        self.assertIn('self.expand_btn.setObjectName("expandInputBtn")', self.composer_source)
        self.assertIn('self.expand_btn.setProperty("kiraIconName", "expand")', self.composer_source)
        self.assertIn('self.expand_btn.setAccessibleName("Expand message editor")', self.composer_source)
        self.assertIn('"Collapse message editor" if expanded else "Expand message editor"', self.composer_source)
        self.assertTrue((ROOT / "assets" / "icons" / "expand.svg").is_file())
        self.assertTrue((ROOT / "assets" / "icons" / "collapse.svg").is_file())
        self.assertIn('make_icon("expand")', self.composer_source)
        self.assertIn('make_icon("collapse")', self.composer_source)
        self.assertIn("self.expand_btn.toggled.connect(self._set_input_expanded)", self.composer_source)
        self.assertIn("input_tools_row.addWidget(self.expand_btn)", self.composer_source)
        self.assertNotIn('self.expand_btn.setText("EXPAND")', self.composer_source)
        self.assertIn('icon_name = "collapse" if expanded else "expand"', self.composer_source)

    def test_chat_header_does_not_show_unwired_new_or_settings_buttons(self):
        self.assertNotIn("self.new_chat_btn", self.chat_header_source)
        self.assertNotIn("self.settings_btn", self.chat_header_source)
        self.assertNotIn("QPushButton", self.chat_header_source)

    def test_expand_control_is_pinned_to_physical_right_in_rtl(self):
        self.assertIn('input_tools_host.setLayoutDirection(Qt.LeftToRight)', self.composer_source)
        self.assertIn("input_tools_host.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)", self.composer_source)
        self.assertIn("input_tools_host.setFixedHeight(26)", self.composer_source)
        row = self.composer_source.split("input_tools_row = QHBoxLayout(input_tools_host)", 1)[1].split("input_surface_layout.addWidget(input_tools_host)", 1)[0]
        self.assertIn("input_tools_row.setDirection(QHBoxLayout.LeftToRight)", row)
        self.assertLess(row.index("input_tools_row.addStretch(1)"), row.index("input_tools_row.addWidget(self.expand_btn"))
        self.assertIn("Qt.AlignRight | Qt.AlignVCenter", row)

    def test_collapse_icon_is_the_same_two_arrows_pointing_inward(self):
        expand = (ROOT / "assets" / "icons" / "expand.svg").read_text(encoding="utf-8")
        collapse = (ROOT / "assets" / "icons" / "collapse.svg").read_text(encoding="utf-8")
        self.assertIn('<line x1="21" y1="3" x2="14" y2="10"/>', expand)
        self.assertIn('<line x1="3" y1="21" x2="10" y2="14"/>', expand)
        self.assertIn('<line x1="14" y1="10" x2="21" y2="3"/>', collapse)
        self.assertIn('<line x1="3" y1="21" x2="10" y2="14"/>', collapse)
        self.assertEqual(expand.count("<polyline "), 2)
        self.assertEqual(collapse.count("<polyline "), 2)
        self.assertEqual(expand.count("<line "), 2)
        self.assertEqual(collapse.count("<line "), 2)

    def test_expanded_composer_reflows_history_instead_of_covering_it(self):
        self.assertIn("parent.updateGeometry()", self.chat_input_source)
        self.assertIn("layout.invalidate()", self.chat_input_source)
        self.assertIn("layout.activate()", self.chat_input_source)
        self.assertIn("self.context.views.chat_stack.setMinimumHeight(0)", self.builder)
        self.assertIn("QSizePolicy.Expanding, QSizePolicy.Ignored", self.builder)
        self.assertIn("cv.setStretch(1, 1)", self.builder)
        self.assertIn("cv.setStretch(2, 0)", self.builder)
        self.assertIn("view.setMinimumHeight(0)", self.make_session_view)
        self.assertIn("QSizePolicy.Expanding, QSizePolicy.Ignored", self.make_session_view)

    def test_new_chat_button_is_above_the_history_list_and_uses_session_controller(self):
        button_add = self.builder.index("sidebar_layout.addWidget(self.context.views.new_chat_btn)")
        list_add = self.builder.index("sidebar_layout.addWidget(self.context.views.conversation_list, 1)")
        self.assertLess(button_add, list_add)
        self.assertIn('self.context.views.new_chat_btn.setObjectName("newChatButton")', self.builder)
        self.assertIn("＋ چت جدید", self.builder)
        self.assertIn("Start a new conversation; previous chats stay in the list", self.builder)
        self.assertIn('self.context.views.new_chat_btn.clicked.connect(', self.builder)
        self.assertIn('self.feature_controller("session").new_chat()', self.builder)
        self.assertIn('"new_chat_btn"', self.context_source.split('"voice_settings": {', 1)[1].split('"peers":', 1)[0])
        self.assertIn("QPushButton#newChatButton", (ROOT / "kira" / "theme.py").read_text(encoding="utf-8"))

    def test_expand_and_collapse_icons_match_the_reference_pair_without_neon_bloom(self):
        expand = (ROOT / "assets" / "icons" / "expand.svg").read_text(encoding="utf-8")
        collapse = (ROOT / "assets" / "icons" / "collapse.svg").read_text(encoding="utf-8")
        self.assertIn('<polyline points="15 3 21 3 21 9"/>', expand)
        self.assertIn('<polyline points="9 21 3 21 3 15"/>', expand)
        self.assertIn('<polyline points="4 14 10 14 10 20"/>', collapse)
        self.assertIn('<polyline points="20 10 14 10 14 4"/>', collapse)
        self.assertEqual(expand.count("<polyline "), collapse.count("<polyline "))
        self.assertEqual(expand.count("<line "), collapse.count("<line "))
        self.assertIn("def _plain_reference_icon(name):", self.composer_source)
        self.assertIn("QSvgRenderer(QByteArray(source.encode(\"utf-8\")))", self.composer_source)
        self.assertIn("'stroke=\"currentColor\"', 'stroke=\"#D4D4D4\"'", self.composer_source)
        self.assertIn('self._expand_icon = _plain_reference_icon("expand")', self.composer_source)
        self.assertIn('self._collapse_icon = _plain_reference_icon("collapse")', self.composer_source)
        self.assertIn("self.expand_btn.setIconSize(QSize(20, 20))", self.composer_source)

    def test_composer_input_surface_is_narrower_and_centered(self):
        self.assertIn("self.input_surface.setFixedWidth(560)", self.composer_source)
        self.assertIn("self.input_surface_host.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)", self.composer_source)
        self.assertIn("surface_host_layout.addStretch(1)", self.composer_source)
        self.assertIn("surface_host_layout.addWidget(self.input_surface, 0, Qt.AlignHCenter)", self.composer_source)
        self.assertIn("co.addWidget(self.input_surface_host)", self.composer_source)

    def test_chat_input_has_a_distinct_character_tinted_surface(self):
        theme_source = (ROOT / "kira" / "theme.py").read_text(encoding="utf-8")
        start = theme_source.index("def character_style(")
        style = theme_source[start:]
        input_start = style.index("QPlainTextEdit#chatInput {{")
        input_end = style.index("QToolButton#expandInputBtn {{", input_start)
        input_style = style[input_start:input_end]
        surface_start = style.index("QFrame#chatInputSurface {{")
        surface_end = style.index("QToolButton#expandInputBtn {{", surface_start)
        surface_style = style[surface_start:surface_end]
        self.assertIn("background: rgba({min(r + 16, 255)},{min(g + 16, 255)},{min(b + 20, 255)},{min(0.98, a_card + 0.10):.2f});", surface_style)
        self.assertIn("border: 1px solid rgba({mr},{mg},{mb},0.30);", surface_style)
        self.assertIn("QFrame#chatInputSurface:hover {{", surface_style)
        self.assertIn("QFrame#chatInputSurface:focus-within {{", surface_style)
        self.assertIn("QPlainTextEdit#chatInput {{", surface_style)
        self.assertIn("background: transparent;", surface_style)
        composer_start = self.composer_source.index("self.input_surface = QFrame(self)")
        composer_end = self.composer_source.index("for name in self._OWNER_ALIASES", composer_start)
        composer = self.composer_source[composer_start:composer_end]
        self.assertLess(composer.index("input_surface_layout.addWidget(self.input, 1)"), composer.index("input_surface_layout.addLayout(bar)"))
        self.assertIn("input_surface_layout.addLayout(input_tools_row)", composer)
        self.assertIn("input_surface_layout.addLayout(bar)", composer)
        self.assertIn("co.addWidget(self.input_surface)", composer)

    def test_chat_surfaces_share_the_avatar_background_without_frames(self):
        self.assertIn('page.setObjectName("chatPage")', self.builder)
        self.assertIn("body.setSpacing(0)", self.builder)
        theme_source = (ROOT / "kira" / "theme.py").read_text(encoding="utf-8")
        self.assertIn("QWidget#chatPage {{", theme_source)
        self.assertIn("background: rgba({r},{g},{b},{a_card});", theme_source)
        self.assertIn("QFrame#avatarCard, QFrame#chatCard, QFrame#conversationSidebar, QFrame#composer {{", theme_source)
        self.assertIn("background: transparent;", theme_source)
        self.assertIn('QWidget#conversationRow[active="true"]', theme_source)
        self.assertIn('QWidget#conversationRow[active="true"] QToolButton#conversationMenuButton', theme_source)
        self.assertIn("QToolButton#conversationPinIndicator", theme_source)
        self.assertIn("border: none;", theme_source)
        self.assertIn("border-radius: 0px;", theme_source)
        self.assertIn("self.context.views.glow_effects = []", self.builder)

    def test_rename_share_and_pin_actions_have_real_handlers(self):
        rename = _method_source("kira/ui/main_window_session.py", "SessionController", "rename_conversation")
        share = _method_source("kira/ui/main_window_session.py", "SessionController", "share_conversation")
        pin = _method_source("kira/ui/main_window_session.py", "SessionController", "pin_conversation")
        self.assertIn("QInputDialog.getText(", rename)
        self.assertIn("service.update_conversation(str(conversation_id), title=title)", rename)
        self.assertIn("service.get_messages(", share)
        self.assertIn("QApplication.clipboard().setText(transcript)", share)
        self.assertIn('metadata["_ui_pinned"] = pinned', pin)
        self.assertIn("service.update_conversation(str(conversation_id), metadata=metadata)", pin)
        service = (ROOT / "kira" / "chat" / "application_service.py").read_text(encoding="utf-8")
        facade = (ROOT / "kira" / "chat" / "history_facade.py").read_text(encoding="utf-8")
        self.assertIn("return self._history.update_conversation(conversation_id, **changes)", service)
        self.assertIn("return updater(conversation_id, **changes)", facade)

    def test_delete_button_uses_owned_conversation_trash_lifecycle(self):
        self.assertIn("service.get_conversation(target_id)", self.delete)
        self.assertIn('record.get("character_id")', self.delete)
        self.assertIn('record.get("status")', self.delete)
        self.assertIn("QMessageBox.question(", self.delete)
        self.assertIn("service.trash_conversation(target_id)", self.delete)
        self.assertIn('getattr(result, "success", False)', self.delete)
        self.assertNotIn("permanently_delete_conversation(", self.delete)

    def test_qt_sidebar_widgets_are_reexported_into_their_feature_controllers(self):
        voice_controller = (
            ROOT / "kira" / "ui" / "main_window_voice_settings.py"
        ).read_text(encoding="utf-8")
        voice_support = (
            ROOT / "kira" / "ui" / "main_window_voice_settings_support.py"
        ).read_text(encoding="utf-8")
        session_controller = (
            ROOT / "kira" / "ui" / "main_window_session.py"
        ).read_text(encoding="utf-8")
        session_support = (
            ROOT / "kira" / "ui" / "main_window_session_support.py"
        ).read_text(encoding="utf-8")

        self.assertIn("    QListWidget,", voice_controller)
        self.assertIn("QGraphicsDropShadowEffect, QListWidget", voice_support)
        self.assertIn("    QListWidgetItem,", session_controller)
        self.assertIn("QSizePolicy, QListWidgetItem", session_support)
        self.assertIn("    QInputDialog,", session_controller)
        self.assertIn("    QMenu,", session_controller)
        self.assertIn("QMessageBox, QInputDialog, QMenu", session_support)

    def test_sidebar_views_are_declared_and_granted_to_both_owners(self):
        self.assertIn('"conversation_list"', self.context)
        self.assertIn('"conversation_list_title"', self.context)
        session_access = self.context.split('"session": {', 1)[1].split('"lifecycle": {', 1)[0]
        voice_access = self.context.split('"voice_settings": {', 1)[1].split('\n }', 1)[0]
        self.assertIn('"conversation_list"', session_access)
        self.assertIn('"conversation_list_title"', session_access)
        self.assertIn('"conversation_list"', voice_access)
        self.assertIn('"conversation_list_title"', voice_access)

    def test_conversation_drafts_are_isolated_per_character_session(self):
        kira = ChatSession("kira")
        ren = ChatSession("ren")
        kira._conversation_drafts["conversation-a"] = "unsent draft"
        self.assertEqual(kira._conversation_drafts["conversation-a"], "unsent draft")
        self.assertEqual(ren._conversation_drafts, {})


if __name__ == "__main__":
    unittest.main()
