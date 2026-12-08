import os
import tempfile
import unittest
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtGui import QPixmap
from PySide6.QtWidgets import (
    QApplication, QFrame, QHBoxLayout, QLabel, QLineEdit, QTextBrowser, QToolButton, QVBoxLayout, QWidget,
)

from kira.ui import dashboard_chat
from kira.ui.main_window_session import SessionController

_APP = QApplication.instance() or QApplication([])


class BubbleTests(unittest.TestCase):
    def test_edit_and_copy_actions_have_distinct_links(self):
        from PySide6.QtCore import QUrl

        context = SimpleNamespace(
            state=SimpleNamespace(_chat_action_seq=0, _chat_action_texts={}),
            session=SimpleNamespace(view=QTextBrowser()),
        )
        controller = object.__new__(SessionController)
        controller.context = context
        html = controller.chat_actions_html("user", "متن آزمایشی")
        self.assertIn("kira-action:/message/copy/1", html)
        self.assertIn("kira-action:/message/edit/1", html)

    def test_edit_action_fills_composer_without_touching_clipboard(self):
        from PySide6.QtCore import QUrl

        state = SimpleNamespace(_chat_action_texts={"1": "متن برای ویرایش"})
        editor_state = {"text": "", "focused": False, "cursor": None}
        editor = SimpleNamespace(
            setText=lambda value: editor_state.__setitem__("text", value),
            setFocus=lambda: editor_state.__setitem__("focused", True),
            moveCursor=lambda value: editor_state.__setitem__("cursor", value),
        )
        controller = object.__new__(SessionController)
        controller.context = SimpleNamespace(
            state=state,
            views=SimpleNamespace(input=editor),
            session=SimpleNamespace(busy=False),
        )
        with mock.patch("kira.ui.main_window_session.QApplication.clipboard") as clipboard:
            controller.handle_chat_link(QUrl("kira-action:/message/edit/1"))
        self.assertEqual(editor_state["text"], "متن برای ویرایش")
        self.assertTrue(editor_state["focused"])
        clipboard.assert_not_called()

    def test_copy_action_still_uses_clipboard(self):
        from PySide6.QtCore import QUrl

        controller = object.__new__(SessionController)
        controller.context = SimpleNamespace(
            state=SimpleNamespace(_chat_action_texts={"1": "متن برای کپی"}),
            views=SimpleNamespace(input=None),
        )
        controller.set_status = lambda _status: None
        with mock.patch("kira.ui.main_window_session.QApplication.clipboard") as clipboard:
            controller.handle_chat_link(QUrl("kira-action:/message/copy/1"))
        clipboard.return_value.setText.assert_called_once_with("متن برای کپی")

    def test_assistant_bubble_has_avatar_text_and_time(self):
        html = dashboard_chat.bubble_html("assistant", "Hey there", "ltr", stamp="8:18 PM", avatar_url=dashboard_chat.AVATAR_URL)
        self.assertIn(dashboard_chat.AVATAR_URL, html)
        self.assertIn("Hey there", html)
        self.assertIn("8:18 PM", html)
        self.assertNotIn("✓✓", html)

    def test_user_bubble_is_right_aligned_with_double_tick(self):
        html = dashboard_chat.bubble_html("user", "Hey Kira", "ltr", stamp="8:18 PM")
        self.assertIn('align="right"', html)
        self.assertIn("✓✓", html)
        self.assertIn("#c4b5fd", html)

    def test_message_without_a_time_shows_no_time_and_no_tick(self):
        html = dashboard_chat.bubble_html("user", "old message", "ltr", stamp="")
        self.assertNotIn("✓✓", html)

    def test_text_is_escaped(self):
        self.assertIn("&lt;b&gt;", dashboard_chat.bubble_html("assistant", "<b>", "ltr"))

    def test_clock_text(self):
        self.assertEqual(dashboard_chat.clock_text(datetime(2026, 11, 27, 20, 18)), "8:18 PM")
        self.assertEqual(dashboard_chat.clock_text("2026-11-27T20:18:00"), "8:18 PM")
        self.assertEqual(dashboard_chat.clock_text(""), "")

    def test_live_stream_and_restored_history_share_the_dashboard_renderer(self):
        from kira.ui import (
            main_window_runtime as runtime_module,
            main_window_runtime_support as runtime_support_module,
            main_window_session as session_module,
        )

        def original(*args, **kwargs):
            return "ORIGINAL"

        controller = SimpleNamespace(
            _suppress_conversation_refresh=True,
            _history_message_created_at="2026-11-27T20:18:00",
        )
        with (
            mock.patch.object(session_module, "message_html", original),
            mock.patch.object(runtime_module, "message_html", original),
            mock.patch.object(runtime_support_module, "message_html", original),
        ):
            dashboard_chat._install_bubbles(controller)
            installed = session_module.message_html

            # History restoration and the live QTextCursor streaming renderer
            # must resolve to one identical function, not independent templates.
            self.assertIs(runtime_module.message_html, installed)
            self.assertIs(runtime_support_module.message_html, installed)
            self.assertEqual(installed("system", "", "hi", "ltr"), "ORIGINAL")
            self.assertIn("8:18 PM", installed("user", "", "old", "ltr"))

            controller._suppress_conversation_refresh = False
            self.assertIn("✓✓", installed("user", "", "new", "ltr"))
            self.assertIn(
                dashboard_chat.AVATAR_URL,
                runtime_module.message_html("assistant", "Kira", "live reply", "ltr"),
            )

    def test_final_provider_text_repairs_an_empty_or_stale_live_buffer(self):
        from kira.ui.main_window_runtime import RuntimeController

        session = SimpleNamespace(
            session_id="kira",
            _stream_text="",
            _stream_dirty=False,
        )
        runtime = object.__new__(RuntimeController)
        runtime.context = SimpleNamespace(session=session)

        # A final response must still render even when no live chunk reached the UI.
        self.assertTrue(runtime._reconcile_final_stream("سلام"))
        self.assertEqual(session._stream_text, "سلام")
        self.assertTrue(session._stream_dirty)

        # A truncated live buffer is replaced by the authoritative final payload.
        session._stream_text = "سلا"
        session._stream_dirty = False
        self.assertTrue(runtime._reconcile_final_stream("سلام دنیا"))
        self.assertEqual(session._stream_text, "سلام دنیا")
        self.assertTrue(session._stream_dirty)

        # An already complete buffer is left untouched.
        session._stream_dirty = False
        self.assertFalse(runtime._reconcile_final_stream("سلام دنیا"))
        self.assertFalse(session._stream_dirty)


def context_with(**views):
    status = QLabel()
    return SimpleNamespace(
        views=SimpleNamespace(status=status, **views),
        state=SimpleNamespace(front=SimpleNamespace(cid="kira"), cur=SimpleNamespace(cid="kira")),
        services=SimpleNamespace(
            settings={"ui_lang": "en"},
            character_service=SimpleNamespace(display_name=lambda settings: "Kira"),
        ),
    ), status


class ComposerTests(unittest.TestCase):
    def build(self):
        surface = QFrame()
        layout = QVBoxLayout(surface)
        expand_host = QWidget(surface)
        expand = QToolButton(expand_host)
        QHBoxLayout(expand_host).addWidget(expand)
        layout.addWidget(expand_host)
        field = QLineEdit(surface)
        layout.addWidget(field, 1)
        bar = QHBoxLayout()
        layout.addLayout(bar)
        buttons = {name: QToolButton(surface) for name in (
            "route_badge", "attach_btn", "search_btn", "game_mode_btn", "mic_btn", "voice_btn", "gen_stop_btn", "send_btn")}
        for button in buttons.values():
            bar.addWidget(button)
        composer = SimpleNamespace(input_surface=surface, expand_btn=expand, attach_btn=buttons["attach_btn"])
        aliases = {k: v for k, v in buttons.items() if k != "attach_btn"}
        context, status = context_with(chat_composer=composer, input=field, **aliases)
        return context, SimpleNamespace(surface=surface, layout=layout, bar=bar, field=field, buttons=buttons,
                                        expand_host=expand_host, expand=expand, status=status)

    def test_composer_becomes_one_pill_and_the_old_toolbar_moves_into_a_tray(self):
        context, p = self.build()
        dashboard_chat._build_composer(context, "en")
        pill = p.layout.itemAt(0).layout()
        pill_widgets = [pill.itemAt(i).widget() for i in range(pill.count())]
        self.assertIn(p.field, pill_widgets)
        self.assertIn(p.buttons["send_btn"], pill_widgets)
        self.assertIn(p.buttons["attach_btn"], pill_widgets)
        tray = p.surface.findChild(QWidget, "composerTray")
        self.assertTrue(tray.isHidden())
        for name in ("route_badge", "search_btn", "game_mode_btn", "mic_btn", "voice_btn"):
            self.assertIs(p.buttons[name].parentWidget(), tray, name)
        self.assertIs(p.expand.parentWidget(), tray)
        self.assertTrue(p.expand_host.isHidden())

    def test_eye_button_toggles_eye_vision_and_right_click_opens_the_tray(self):
        context, p = self.build()
        dashboard_chat._build_composer(context, "en")
        tray = p.surface.findChild(QWidget, "composerTray")
        spark = p.surface.findChild(QToolButton, "sparkBtn")
        game_mode = p.buttons["game_mode_btn"]
        game_mode.setCheckable(True)
        spark.click()                                      # the eye switches Eye Vision on, it does not open the tray
        self.assertTrue(game_mode.isChecked())
        self.assertTrue(spark.isChecked())
        self.assertTrue(tray.isHidden())
        spark.click()
        self.assertFalse(game_mode.isChecked())
        spark.customContextMenuRequested.emit(spark.rect().center())      # right-click shows the tool tray
        self.assertFalse(tray.isHidden())
        spark.customContextMenuRequested.emit(spark.rect().center())
        self.assertTrue(tray.isHidden())
        p.surface.findChild(QToolButton, "emojiBtn").click()
        self.assertEqual(p.status.text(), "Coming soon")

    def test_route_status_badge_has_no_dropdown_menu(self):
        source = (Path(__file__).parents[1] / "kira" / "ui" / "components" / "chat_composer.py").read_text(encoding="utf-8")
        self.assertIn("self.route_badge.setMenu(None)", source)
        self.assertNotIn("self.route_badge.setPopupMode(", source)
        self.assertNotIn("self.route_badge.setMenu(self.route_menu)", source)


class HeaderTests(unittest.TestCase):
    def test_character_switch_cannot_restore_the_route_dropdown_chevron(self):
        source = (Path(__file__).parents[1] / "kira" / "ui" / "main_window_session.py").read_text(encoding="utf-8")
        method = source.split("    def refresh_navigation_icons(self):", 1)[1].split("\n    # ----------", 1)[0]
        self.assertNotIn("chevron_up", method)
        self.assertIn("badge.setMenu(None)", method)


    def test_header_gets_the_today_chip_and_search_filter_icons(self):
        header = QFrame()
        layout = QHBoxLayout(header)
        title = QLabel("Project Kira", header)
        layout.addWidget(title)
        context, status = context_with(title=title)
        dashboard_chat._build_header(context, "en")
        self.assertTrue(title.isHidden())
        self.assertEqual(header.findChild(QLabel, "todayChip").text(), "Today")
        icons = header.findChildren(QToolButton, "headerIcon")
        self.assertEqual(len(icons), 2)
        icons[0].click()
        self.assertEqual(status.text(), "Coming soon")

    def test_model_chip_is_read_only_without_a_route_dropdown(self):
        header = QFrame()
        layout = QHBoxLayout(header)
        title = QLabel("Project Kira", header)
        badge = QLabel("● Connected · example-model")
        badge.setToolTip("example-model")
        layout.addWidget(title)
        context, _status = context_with(title=title, route_badge=badge)
        dashboard_chat._build_header(context, "en")
        chip = header.findChild(QToolButton, "modelChip")
        self.assertIsNotNone(chip)
        self.assertIsNone(chip.menu())


class PortraitTests(unittest.TestCase):
    """chat_shell owns the big picture; the dashboard skin must never add a second one (the portrait appeared twice)."""

    def build(self):
        card = QFrame()
        QVBoxLayout(card)
        avatar = QLabel("animated avatar", card)
        card.layout().addWidget(avatar)
        context, _status = context_with(avatar_card=card, avatar=avatar)
        return context, card, avatar

    def test_the_dashboard_skin_adds_no_portrait_and_leaves_the_avatar_alone(self):
        context, card, avatar = self.build()
        parts = {}
        dashboard_chat._build_portrait(context, parts)
        self.assertNotIn("portrait", parts)
        self.assertEqual(card.findChildren(dashboard_chat._Portrait), [])
        self.assertFalse(avatar.isHidden())

    def test_a_stale_dashboard_portrait_is_removed(self):
        context, card, avatar = self.build()
        stale = dashboard_chat._Portrait(card)
        card.layout().insertWidget(0, stale)
        dashboard_chat._build_portrait(context, {})
        self.assertEqual(card.findChildren(dashboard_chat._Portrait), [])


class TypingAndBubbleRenderTests(unittest.TestCase):
    def test_typing_indicator_is_hidden_until_active_and_stops_cleanly(self):
        host = QFrame()
        host_layout = QVBoxLayout(host)
        composer = QFrame(host)
        host_layout.addWidget(composer)
        context, _status = context_with(chat_composer=composer)
        parts = {}

        dashboard_chat._build_typing(context, "fa", parts)
        typing = parts["typing"]
        self.assertTrue(typing.isHidden())

        typing.set_active(True)
        self.assertFalse(typing.isHidden())
        self.assertTrue(typing._timer.isActive())

        typing.set_active(False)
        self.assertTrue(typing.isHidden())
        self.assertFalse(typing._timer.isActive())

    def test_bubble_underlay_installs_and_paints_rounded_message_tables(self):
        view = QTextBrowser()
        view.resize(640, 480)
        dashboard_chat._install_underlay(view)
        view.setHtml(dashboard_chat.bubble_html(
            "user", "سلام کیرا", "rtl", stamp="8:18 PM"
        ))
        view.show()
        _APP.processEvents()

        tables = list(dashboard_chat._bubble_tables(view.document().rootFrame()))
        self.assertEqual(len(tables), 1)
        self.assertIsNotNone(dashboard_chat._content_rect(
            view.document(), view.document().documentLayout(), tables[0]
        ))
        self.assertIsNotNone(view._kira_underlay)
        view.repaint()
        _APP.processEvents()
        view.close()


class DateChipTests(unittest.TestCase):
    def test_first_message_of_a_conversation_starts_under_today(self):
        view = QTextBrowser()
        added = []
        controller = SimpleNamespace(add_chat=lambda kind, text, name=None, images=None: added.append((kind, text)))
        context = SimpleNamespace(session=SimpleNamespace(view=view))
        dashboard_chat._wrap_date_chip(context, controller, "en")
        controller.add_chat("assistant", "hello")
        self.assertIn("Today", view.toPlainText())
        view.append("hello")
        before = view.toPlainText()
        controller.add_chat("user", "again")
        self.assertEqual(view.toPlainText(), before)             # the chip is added only while the view is empty
        self.assertEqual(added, [("assistant", "hello"), ("user", "again")])


if __name__ == "__main__":
    unittest.main()
