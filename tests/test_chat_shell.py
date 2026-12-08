import os
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtGui import QColor, QPixmap
from PySide6.QtWidgets import (
    QApplication, QBoxLayout, QFrame, QHBoxLayout, QLabel, QListWidget, QListWidgetItem, QPushButton, QScrollArea,
    QProgressBar, QToolButton, QVBoxLayout, QWidget,
)

from kira.ui import chat_shell

_APP = QApplication.instance() or QApplication([])


def build(lang="en"):
    """The widget structure VoiceSettingsController.build_chat_tab() creates, reduced to what the skin touches."""
    page = QWidget()
    outer = QVBoxLayout(page)
    tabs = QFrame()
    tabs_row = QHBoxLayout(tabs)
    outer.addWidget(tabs)
    body = QHBoxLayout()
    outer.addLayout(body, 1)
    avatar_card = QFrame()
    QVBoxLayout(avatar_card)
    body.addWidget(avatar_card)
    area = QWidget(page)
    area_layout = QHBoxLayout(area)
    body.addWidget(area, 1)
    sidebar = QFrame(area)
    sidebar.setFixedWidth(154)
    sidebar_layout = QVBoxLayout(sidebar)
    new_chat_btn = QPushButton("＋ New Chat", sidebar)
    new_chat_btn.setObjectName("newChatButton")
    sidebar_layout.addWidget(new_chat_btn)
    conversation_list = QListWidget(sidebar)
    sidebar_layout.addWidget(conversation_list, 1)
    chat_card = QFrame(area)
    area_layout.addWidget(sidebar)
    area_layout.addWidget(chat_card, 1)

    calls = SimpleNamespace(tabs=[], memory=[], quit=[], about=[], mood={"emotion": "calm", "behavior": "relaxed"})

    def refresh_conversation_list():
        """Like SessionController.refresh_conversation_list: rebuilds one active row with an options button."""
        conversation_list.clear()
        item = QListWidgetItem()
        item.setToolTip("Last activity: 2026-11-27 16:32:10")
        conversation_list.addItem(item)
        row = QWidget(conversation_list)
        row.setProperty("active", True)
        row_layout = QHBoxLayout(row)
        row_layout.addWidget(QPushButton("chat", row), 1)
        row_layout.addWidget(QToolButton(row), 0)
        conversation_list.setItemWidget(item, row)

    session = SimpleNamespace(
        go_tab=calls.tabs.append,
        apply_chat_theme=lambda: page.setStyleSheet("THEME { color: red; }"),
        refresh_conversation_list=refresh_conversation_list,
        refresh_tab_buttons=lambda: None,
        update_mood_indicator=lambda: None,
        open_memory_dialog=lambda: calls.memory.append(True),
    )

    def missing_avatar(profile, root):
        raise FileNotFoundError

    character_service = SimpleNamespace(
        all_profiles=lambda settings: {}, display_name=lambda settings: "Kira", avatar_file=missing_avatar,
    )
    status = QLabel()
    views = SimpleNamespace(
        chat_page=page, avatar_card=avatar_card, char_tabs_row=tabs_row, conversation_list=conversation_list,
        char_tab_buttons={"kira": QPushButton("Kira")}, new_chat_btn=new_chat_btn,
        status=status, tab_keys=["tab_chat", "tab_general", "tab_voice", "tab_char", "tab_appearance", "tab_ai", "tab_eye"],
    )
    context = SimpleNamespace(
        views=views,
        state=SimpleNamespace(cur=SimpleNamespace(cid="kira")),
        services=SimpleNamespace(
            settings={"ui_lang": lang}, character_service=character_service,
            mood_service=SimpleNamespace(current=lambda character_id="": dict(calls.mood)),
        ),
        controllers=SimpleNamespace(require=lambda name: session if name == "session" else SimpleNamespace(quit_app=lambda: calls.quit.append(True))),
    )
    return context, SimpleNamespace(
        page=page, tabs=tabs, tabs_row=tabs_row, body=body, avatar_card=avatar_card, area=area, area_layout=area_layout,
        sidebar=sidebar, chat_card=chat_card, session=session, list=conversation_list,
        new_chat_btn=new_chat_btn, status=status, calls=calls,
    )


def texts(widget):
    return [label.text() for label in widget.findChildren(QLabel)]


class _FeedPanel(QFrame):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.opened_for = []

    def open_for_character(self, character_id):
        self.opened_for.append(character_id)


class ChatShellTests(unittest.TestCase):
    def test_missing_chat_page_is_a_no_op(self):
        context = SimpleNamespace(views=SimpleNamespace(), services=SimpleNamespace(settings={}), controllers=None)
        self.assertFalse(chat_shell.apply_chat_shell(context))

    def test_three_columns_are_built_from_the_existing_widgets(self):
        context, p = build()
        self.assertTrue(chat_shell.apply_chat_shell(context))
        left = p.area.findChild(QScrollArea, "dashLeftScroll")
        center = p.area.findChild(QWidget, "dashCenter")
        self.assertIsNotNone(left)
        self.assertEqual(p.area_layout.count(), 2)
        self.assertTrue(left.isAncestorOf(p.tabs))             # Quick People = the character tabs
        self.assertTrue(left.isAncestorOf(p.sidebar))          # conversations stay reachable
        self.assertIs(p.chat_card.parentWidget(), center)
        self.assertEqual(p.tabs_row.direction(), QBoxLayout.Direction.TopToBottom)
        self.assertEqual(p.sidebar.maximumWidth(), 16777215)

    def test_english_layout_puts_the_character_panel_on_the_right(self):
        context, p = build("en")
        chat_shell.apply_chat_shell(context)
        self.assertIs(p.body.itemAt(p.body.count() - 1).widget(), p.avatar_card)

    def test_persian_layout_keeps_shell_ltr_and_character_panel_on_the_right(self):
        context, p = build("fa")
        chat_shell.apply_chat_shell(context)
        self.assertIs(p.body.itemAt(p.body.count() - 1).widget(), p.avatar_card)
        self.assertEqual(p.area_layout.direction(), QBoxLayout.Direction.LeftToRight)

    def test_launcher_sidebar_matches_reference_actions_and_uses_real_handlers(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)
        buttons = {b.text().strip(): b for b in p.page.findChildren(QPushButton, "navItem")}
        self.assertEqual(set(buttons), {"Settings", "Tools", "Memory", "About", "⏻   Exit"})
        buttons["Settings"].click()
        self.assertEqual(p.calls.tabs, [1])
        buttons["Memory"].click()
        self.assertEqual(p.calls.memory, [True])
        with patch.object(chat_shell.QMessageBox, "about") as about:
            buttons["About"].click()
        about.assert_called_once()
        buttons["⏻   Exit"].click()
        self.assertEqual(p.calls.quit, [True])

    def test_tools_menu_contains_real_settings_destinations(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)
        buttons = {b.text().strip(): b for b in p.page.findChildren(QPushButton, "navItem")}
        with patch("kira.ui.chat_shell.QMenu") as menu_type:
            fake_menu = menu_type.return_value
            fake_action = SimpleNamespace(triggered=SimpleNamespace(connect=lambda _callback: None))
            fake_menu.addAction.return_value = fake_action
            buttons["Tools"].click()
        menu_type.assert_called_once()
        labels = [call.args[0] for call in menu_type.return_value.addAction.call_args_list]
        self.assertIn("Skills & Tools", labels)
        self.assertIn("Voice & Conversation", labels)
        self.assertIn("Eye Vision", labels)

    def test_latest_news_is_visible_on_the_home_dashboard(self):
        context, p = build()
        panel = _FeedPanel(p.avatar_card)
        p.avatar_card.layout().addWidget(panel)
        context.views.news_feed_panel = panel
        chat_shell.apply_chat_shell(context)
        self.assertEqual(panel.opened_for, ["kira"])
        self.assertFalse(panel.isHidden())
        center = p.area.findChild(QWidget, "dashCenter")
        self.assertIs(panel.parentWidget(), center)
        self.assertFalse(p.chat_card.isHidden())

    def test_new_chat_button_and_character_cards_are_visible_in_left_launcher(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)
        left = p.page.findChild(QScrollArea, "dashLeftScroll")
        self.assertTrue(left.isAncestorOf(p.tabs))
        self.assertTrue(left.isAncestorOf(p.new_chat_btn))
        self.assertFalse(p.new_chat_btn.isHidden())
        self.assertEqual(p.tabs_row.direction(), QBoxLayout.Direction.TopToBottom)

    def test_display_only_widgets_say_coming_soon(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)
        for name in ("dashAction",):
            p.status.clear()
            p.page.findChildren(QPushButton, name)[0].click()
            self.assertEqual(p.status.text(), "Coming soon", name)

    def test_greeting_follows_the_time_of_day(self):
        self.assertEqual(chat_shell.greeting_text("en", 8), "Good morning, darling")
        self.assertEqual(chat_shell.greeting_text("en", 19), "Good evening, darling")
        self.assertEqual(chat_shell.greeting_text("en", 2), "Good night, darling")
        self.assertEqual(chat_shell.greeting_text("fa", 19), "عصر بخیر، عزیزم")

    def test_skin_survives_the_theme_replacing_the_stylesheet(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)
        p.session.apply_chat_theme()
        sheet = p.page.styleSheet()
        self.assertLess(sheet.index("THEME"), sheet.index("navItem"))      # the skin is last, so it wins

    def test_active_row_gets_time_and_dot_after_every_rebuild(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)
        for _ in range(2):
            p.session.refresh_conversation_list()
            row = p.list.itemWidget(p.list.item(0))
            self.assertEqual(row.findChild(QLabel, "conversationTime").text(), "16:32")
            self.assertEqual(len(row.findChildren(QLabel, "conversationDot")), 1)

    def test_mood_card_follows_the_real_mood(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)
        p.calls.mood = {
            "emotion": "happy",
            "intensity": 70,
            "behavior": "energetic",
            "energy": 85,
            "energy_label": "active",
        }
        p.session.update_mood_indicator()
        self.assertIn("Happy", texts(p.avatar_card))
        self.assertIn("Energetic", texts(p.avatar_card))
        mood_bar = p.avatar_card.findChild(QProgressBar, "moodIntensityBar")
        energy_bar = p.avatar_card.findChild(QProgressBar, "moodEnergyBar")
        self.assertIsNotNone(mood_bar)
        self.assertIsNotNone(energy_bar)
        self.assertEqual(mood_bar.value(), 70)
        self.assertEqual(energy_bar.value(), 85)

    def test_character_mood_face_uses_the_current_session_character(self):
        context, _ = build()
        rendered = []
        face = SimpleNamespace(setPixmap=rendered.append)
        context.views.mood_emotion_icon = face
        context.state.cur.cid = "ren"
        # A stale/global selection must not override the currently active Session.
        context.services.character_service.active_id = lambda _settings: "kira"
        icon = SimpleNamespace(pixmap=lambda *_size: "ren-bull")
        with patch("kira.ui.chat_shell.make_icon", return_value=icon) as make_icon:
            chat_shell._paint_mood_face(context)

        make_icon.assert_called_once_with("bull", normal="#ff5964", hover="#ffffff")
        self.assertEqual(rendered, ["ren-bull"])

    def test_kira_uses_one_large_static_portrait_and_other_characters_keep_avatar(self):
        context, p = build("en")
        original_avatar = QWidget(p.avatar_card)
        p.avatar_card.layout().addWidget(original_avatar)
        context.views.avatar = original_avatar
        context.services.character_service.active_id = lambda _settings: "kira"

        stale_portrait = QLabel("previous extra portrait", p.avatar_card)
        stale_portrait.setObjectName("kiraPortrait")
        legacy_portrait_type = type("_Portrait", (QLabel,), {})
        legacy_portrait = legacy_portrait_type("legacy portrait", p.avatar_card)
        p.avatar_card.layout().insertWidget(0, stale_portrait)
        p.avatar_card.layout().insertWidget(1, legacy_portrait)

        with tempfile.TemporaryDirectory() as temp:
            image_path = Path(temp) / "kira.png"
            image = QPixmap(64, 96)
            image.fill(QColor("#ff00ff"))
            self.assertTrue(image.save(str(image_path)))
            with patch.object(chat_shell, "KIRA_PORTRAIT", image_path):
                chat_shell._build_right(p.avatar_card, context, "fa")
                portraits = p.avatar_card.findChildren(QWidget, "kiraPortrait")
                self.assertEqual(len(portraits), 1)
                portrait = portraits[0]
                self.assertIsInstance(portrait, chat_shell._Portrait)
                self.assertFalse(portrait.isHidden())
                self.assertTrue(original_avatar.isHidden())

                # Character switching must reveal the original animated AvatarView,
                # not create another large Kira portrait.
                context.services.character_service.active_id = lambda _settings: "ren"
                chat_shell._sync_portrait(context)                 # Ren has his own picture in the same single card
                self.assertFalse(portrait.isHidden())
                self.assertTrue(original_avatar.isHidden())
                context.services.character_service.active_id = lambda _settings: "nobody-with-a-picture"
                chat_shell._sync_portrait(context)
                self.assertTrue(portrait.isHidden())
                self.assertFalse(original_avatar.isHidden())
                self.assertEqual(
                    p.avatar_card.findChildren(QWidget, "kiraPortrait"), [portrait]
                )

        self.assertIsNone(stale_portrait.parent())
        self.assertIsNone(legacy_portrait.parent())

    def test_chat_shell_reflows_columns_when_window_is_not_maximized(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)

        chat_shell.resize_chat_shell(context, 820)
        self.assertTrue(p.avatar_card.isHidden())
        self.assertEqual(p.avatar_card.width(), 0)
        left = p.page.findChild(QScrollArea, "dashLeftScroll")
        history_panel = p.list.parentWidget()
        self.assertIsNotNone(left)
        self.assertLess(left.maximumWidth(), 250)
        self.assertGreaterEqual(history_panel.minimumWidth(), 90)
        self.assertLessEqual(history_panel.maximumWidth(), left.maximumWidth())

        chat_shell.resize_chat_shell(context, 1100)
        self.assertFalse(p.avatar_card.isHidden())
        self.assertEqual(p.avatar_card.minimumWidth(), 250)
        self.assertEqual(p.avatar_card.maximumWidth(), 250)
        self.assertEqual(left.maximumWidth(), 250)
        self.assertEqual(history_panel.minimumWidth(), 234)
        self.assertEqual(history_panel.maximumWidth(), 234)

    def test_character_chat_background_loads_and_tracks_character_switches(self):
        context, p = build()
        profiles = {"mika": {"chat_background": "mika_chat_background.jpg"}}
        context.services.character_service.active_id = lambda _settings: "mika"
        context.services.character_service.all_profiles = lambda _settings: profiles

        with tempfile.TemporaryDirectory() as temp:
            image_path = Path(temp) / "mika_chat_background.jpg"
            image = QPixmap(96, 64)
            image.fill(QColor("#ff66bb"))
            self.assertTrue(image.save(str(image_path)))
            context.services.character_service.chat_background_file = (
                lambda profile, _root: image_path if profile.get("chat_background") else None
            )

            with patch.object(chat_shell, "ROOT", Path(temp)):
                chat_shell.apply_chat_shell(context)
                background = getattr(p.page, "_character_chat_background", None)
                self.assertIsNotNone(background)
                self.assertFalse(background.isHidden())
                self.assertFalse(background._pixmap.isNull())
                self.assertEqual(background.geometry(), p.page.rect())

                p.page.resize(900, 700)
                _APP.processEvents()
                self.assertEqual(background.geometry(), p.page.rect())

                context.services.character_service.active_id = lambda _settings: "kira"
                profiles.clear()
                chat_shell._sync_chat_background(context)
                self.assertTrue(background.isHidden())
                self.assertTrue(background._pixmap.isNull())

    def test_applying_twice_changes_nothing(self):
        context, p = build()
        chat_shell.apply_chat_shell(context)
        chat_shell.apply_chat_shell(context)
        self.assertEqual(len(p.area.findChildren(QScrollArea, "dashLeftScroll")), 1)
        self.assertEqual(p.area_layout.count(), 2)


if __name__ == "__main__":
    unittest.main()
