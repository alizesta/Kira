"""Qt regression tests for the character-authored news-card carousel."""
import os
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import unittest
from unittest.mock import patch

from PySide6.QtCore import QEvent, QPointF, Qt
from PySide6.QtGui import QMouseEvent
from PySide6.QtWidgets import QApplication, QFrame, QHBoxLayout, QLabel

from kira.ui.pages.news_feed_panel import (
    MAX_CACHED_COVER_BYTES,
    MAX_CACHED_COVER_IMAGES,
    NewsFeedPanel,
    _ImageMetaParser,
    _SwipeScrollArea,
)


_APP = QApplication.instance() or QApplication([])


class _Store:
    def list_posts(self, character_id, limit=12):
        if character_id == "kira":
            return [{
                "category": "gaming_industry",
                "title": "Visible character-written headline for Kira",
                "summary": "این روایت خود کیراست؛ خبر را از چند زاویه بررسی کرده و توضیح داده چرا برای بازیکن‌ها اهمیت دارد.\n\nسطح اطمینان: گزارش‌شده\nمنابع تکمیلی: Example source: https://source.example/report",
                "source": "example.com",
                "url": "https://example.com/kira",
                "image_url": "https://cdn.example.com/kira.jpg",
                "published_at": "2026-11-27T00:00:00Z",
                "first_seen_at": 1_000,
            }]
        if character_id == "ren":
            return [{
                "category": "economy_markets",
                "title": "Visible market analysis written by Ren",
                "summary": "رن توضیح می‌دهد که داده‌های منتشرشده چه معنایی دارند و کدام بخش هنوز قطعی نیست.",
                "source": "example.com",
                "url": "https://example.com/ren",
                "image_url": "https://cdn.example.com/ren.webp",
                "published_at": "2026-11-27T00:00:00Z",
                "first_seen_at": 1_000,
            }]
        return []

    def status(self, _character_id):
        return {"refreshed_at": 1_000, "last_error": ""}


class _Service:
    store = _Store()
    refreshes = []

    @staticmethod
    def is_refreshing(_character_id):
        return False

    @classmethod
    def refresh_character_async(cls, character_id):
        cls.refreshes.append(character_id)
        return True


class NewsFeedPanelTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._image_loader_patch = patch.object(NewsFeedPanel, "_download_cover", autospec=True)
        cls._image_loader_patch.start()

    @classmethod
    def tearDownClass(cls):
        cls._image_loader_patch.stop()

    def setUp(self):
        self.panel = NewsFeedPanel(_Service(), {})

    def tearDown(self):
        self.panel.close()
        self.panel.deleteLater()
        _APP.processEvents()

    def test_cover_cache_is_bounded_by_entry_count_and_total_bytes(self):
        for index in range(MAX_CACHED_COVER_IMAGES + 1):
            self.panel._apply_image(f"https://example.com/{index}", b"x" * 1024)
        self.assertEqual(len(self.panel._image_cache), MAX_CACHED_COVER_IMAGES)
        self.assertNotIn("https://example.com/0", self.panel._image_cache)
        self.assertIn(
            f"https://example.com/{MAX_CACHED_COVER_IMAGES}",
            self.panel._image_cache,
        )
        self.assertEqual(
            self.panel._image_cache_bytes,
            sum(len(value) for value in self.panel._image_cache.values()),
        )

        self.panel._image_cache.clear()
        self.panel._image_cache_bytes = 0
        image = b"y" * (2 * 1024 * 1024)
        image_count = MAX_CACHED_COVER_BYTES // len(image) + 1
        for index in range(image_count):
            self.panel._apply_image(f"https://example.com/large/{index}", image)
        self.assertLessEqual(self.panel._image_cache_bytes, MAX_CACHED_COVER_BYTES)
        self.assertNotIn("https://example.com/large/0", self.panel._image_cache)

    def test_kira_character_authored_post_is_visible_as_a_large_card(self):
        self.panel.set_character("kira")
        _APP.processEvents()
        text = self.panel.rendered_text()
        self.assertIn("Visible character-written headline for Kira", text)
        self.assertIn("این روایت خود کیراست", text)
        self.assertIn("سطح اطمینان: گزارش‌شده", text)
        self.assertNotIn("https://source.example/report", text)
        cards = self.panel.cards_container.findChildren(QFrame, "newsStoryCard")
        self.assertEqual(len(cards), 1)
        self.assertGreaterEqual(cards[0].width(), 190)
        cover = cards[0].findChild(QLabel, "newsCardCover")
        self.assertIsNotNone(cover)
        self.assertGreaterEqual(cover.height(), 70)

    def test_dashboard_compact_mode_builds_horizontal_news_cards(self):
        self.panel.resize(850, 190)
        self.panel.show()
        self.panel.set_dashboard_compact(True, language="en")
        self.panel.set_character("kira")
        _APP.processEvents()

        self.assertIn("Latest News", self.panel.title_label.text())
        self.assertTrue(self.panel.status_label.isHidden())
        self.assertTrue(self.panel.region_row.isHidden())
        self.assertFalse(self.panel.toggle_button.isHidden())
        self.assertEqual(self.panel.toggle_button.text(), "›")
        self.assertEqual(self.panel.refresh_button.text(), "↻")

        cards = self.panel.cards_container.findChildren(QFrame, "newsStoryCard")
        self.assertEqual(len(cards), 1)
        self.assertIsInstance(cards[0].layout(), QHBoxLayout)
        cover = cards[0].findChild(QLabel, "newsCardCover")
        self.assertIsNotNone(cover)
        self.assertGreaterEqual(cover.width(), 54)
        self.assertLessEqual(cover.width(), 72)

    def test_compact_dashboard_previews_three_cards_and_toggle_opens_the_full_feed(self):
        class SixPostsStore(_Store):
            def list_posts(self, character_id, limit=12):
                if character_id != "kira":
                    return []
                return [{
                    "category": "gaming_industry",
                    "title": f"خبر شماره {index}",
                    "summary": "روایت کوتاه و قابل مشاهده برای داشبورد.",
                    "source": "Example",
                    "url": f"https://example.com/{index}",
                    "image_url": "",
                    "published_at": "2026-11-27T00:00:00Z",
                    "first_seen_at": 1_000 + index,
                } for index in range(6)]

        self.panel._service.store = SixPostsStore()
        self.panel.resize(640, 170)
        self.panel.show()
        self.panel.set_dashboard_compact(True, language="fa")
        self.panel.set_character("kira")
        _APP.processEvents()
        self.panel._refresh_card_widths()
        _APP.processEvents()

        preview_cards = self.panel.cards_container.findChildren(QFrame, "newsStoryCard")
        self.assertEqual(len(preview_cards), 3)
        self.assertEqual(
            self.panel.cards_scroll.verticalScrollBar().maximum(),
            0,
            "the three dashboard preview cards should fit in one row",
        )

        self.panel.toggle_button.click()
        self.panel.resize(640, 270)
        _APP.processEvents()
        self.panel._refresh_card_widths()
        _APP.processEvents()

        full_cards = self.panel.cards_container.findChildren(QFrame, "newsStoryCard")
        self.assertFalse(self.panel._dashboard_compact)
        self.assertEqual(len(full_cards), 6)
        self.assertGreater(
            self.panel.cards_scroll.verticalScrollBar().maximum(),
            0,
            "the full six-card feed should remain vertically scrollable",
        )

    def test_switching_character_changes_authored_cards_and_keeps_them_isolated(self):
        self.panel.set_character("ren")
        text = self.panel.rendered_text()
        self.assertIn("Visible market analysis written by Ren", text)
        self.assertNotIn("Visible character-written headline for Kira", text)

    def test_feed_is_three_by_two_and_swipes_vertically(self):
        class ManyPostsStore(_Store):
            def list_posts(self, character_id, limit=12):
                if character_id != "kira":
                    return []
                return [{
                    "category": "gaming_industry",
                    "title": f"روایت شماره {index}",
                    "summary": "متن روایت‌شده توسط کیرا. " * 30,
                    "source": "Example",
                    "url": f"https://example.com/{index}",
                    "published_at": "2026-11-27T00:00:00Z",
                } for index in range(9)]

        service = type("Service", (), {
            "store": ManyPostsStore(),
            "is_refreshing": staticmethod(lambda _character_id: False),
        })()
        panel = NewsFeedPanel(service, {})
        self.addCleanup(panel.close)
        panel.resize(1100, 760)
        panel.show()
        panel.set_character("kira")
        _APP.processEvents()

        self.assertIsInstance(panel.cards_scroll, _SwipeScrollArea)
        panel._refresh_card_widths()
        _APP.processEvents()
        cards = panel.cards_container.findChildren(QFrame, "newsStoryCard")
        self.assertEqual(len(cards), 9)
        cards.sort(key=lambda card: (card.y(), card.x()))
        self.assertEqual(len({card.y() for card in cards[:3]}), 1)           # three in the first row
        self.assertEqual(len({card.y() for card in cards[3:6]}), 1)          # three in the second row
        self.assertLess(cards[0].y(), cards[3].y())
        self.assertLess(cards[3].y(), cards[6].y())
        viewport = panel.cards_scroll.viewport()
        self.assertLessEqual(cards[5].geometry().bottom(), viewport.height())  # six stories fit without scrolling
        self.assertEqual(panel.cards_scroll.horizontalScrollBar().maximum(), 0)
        bar = panel.cards_scroll.verticalScrollBar()
        self.assertGreater(bar.maximum(), 0)                                   # the 7th-9th are reached by scrolling down

        body = cards[0].findChild(QLabel, "newsCardBody")
        self.assertLessEqual(len(body.text()), 151)                            # the caption is short

        target = panel.cards_container
        press = QMouseEvent(
            QEvent.MouseButtonPress, QPointF(100, 220), QPointF(100, 220),
            Qt.LeftButton, Qt.LeftButton, Qt.NoModifier,
        )
        move = QMouseEvent(
            QEvent.MouseMove, QPointF(100, 110), QPointF(100, 110),
            Qt.NoButton, Qt.LeftButton, Qt.NoModifier,
        )
        release = QMouseEvent(
            QEvent.MouseButtonRelease, QPointF(100, 110), QPointF(100, 110),
            Qt.LeftButton, Qt.NoButton, Qt.NoModifier,
        )
        _APP.sendEvent(target, press)
        _APP.sendEvent(target, move)
        self.assertGreater(bar.value(), 0)
        _APP.sendEvent(target, release)

    def test_short_caption_keeps_whole_sentences_or_cuts_with_an_ellipsis(self):
        from kira.ui.pages.news_feed_panel import _short_caption
        self.assertEqual(_short_caption("کوتاه است."), "کوتاه است.")
        two = "جملهٔ اول. " + "کلمه " * 60
        self.assertEqual(_short_caption(two), "جملهٔ اول.")
        cut = _short_caption("کلمه " * 80)
        self.assertTrue(cut.endswith("…"))
        self.assertLessEqual(len(cut), 151)

    def _panel_with(self, cid, rows):
        class Store(_Store):
            def list_posts(self, character_id, limit=12):
                return [{"category": "gaming_industry", "title": title, "summary": summary, "source": "Example",
                         "url": f"https://example.com/{i}", "published_at": "2026-11-27T00:00:00Z"}
                        for i, (title, summary) in enumerate(rows)]

        service = type("Service", (), {"store": Store(), "is_refreshing": staticmethod(lambda _c: False)})()
        panel = NewsFeedPanel(service, {})
        self.addCleanup(panel.close)
        panel.resize(1100, 760)
        panel.show()
        panel.set_character(cid)
        _APP.processEvents()
        return panel

    def test_ren_cards_are_marked_red_for_bad_news_and_green_for_good_news(self):
        rows = [
            ("خبر یک", "متن.\n\nسطح اطمینان: گزارش‌شده\nحس خبر: منفی"),
            ("خبر دو", "متن.\n\nسطح اطمینان: گزارش‌شده\nحس خبر: مثبت"),
            ("خبر سه", "متن.\n\nسطح اطمینان: گزارش‌شده\nحس خبر: خنثی"),
            ("سقوط شدید و ریزش بازار", "متن بدون برچسب."),
        ]
        panel = self._panel_with("ren", rows)
        cards = {card.findChild(QLabel, "newsCardTitle").text(): card
                 for card in panel.cards_container.findChildren(QFrame, "newsStoryCard")}
        self.assertEqual(cards["خبر یک"].sentiment, "negative")
        self.assertEqual(cards["خبر دو"].sentiment, "positive")
        self.assertIsNone(cards["خبر سه"].findChild(QLabel, "newsCardSentiment"))        # neutral news: no mark
        self.assertEqual(cards["سقوط شدید و ریزش بازار"].sentiment, "negative")          # older post: guessed from the words
        bad = cards["خبر یک"].findChild(QLabel, "newsCardSentiment")
        good = cards["خبر دو"].findChild(QLabel, "newsCardSentiment")
        self.assertIn("#ff5964", bad.styleSheet())
        self.assertIn("#35d07f", good.styleSheet())
        self.assertNotIn("حس خبر", panel.rendered_text())                                 # the stored marker line is never shown

    def test_each_character_has_its_own_card_colour_and_only_ren_has_marks(self):
        rows = [("خبر", "متن.\n\nسطح اطمینان: گزارش‌شده\nحس خبر: منفی")]
        styles = {}
        for cid in ("kira", "ren", "mika"):
            panel = self._panel_with(cid, rows)
            card = panel.cards_container.findChildren(QFrame, "newsStoryCard")[0]
            styles[cid] = card.styleSheet()
            self.assertEqual(card.findChild(QLabel, "newsCardSentiment") is not None, cid == "ren")
        self.assertEqual(len(set(styles.values())), 3)
        self.assertIn("224, 72, 90", styles["ren"])
        self.assertIn("214, 93, 177", styles["mika"])
        self.assertIn("125, 88, 216", styles["kira"])

    def test_sentiment_helpers(self):
        from kira.ui.pages.news_feed_panel import guess_sentiment, split_sentiment
        text, sentiment = split_sentiment("بدنه\n\nسطح اطمینان: گزارش‌شده\nحس خبر: مثبت\nمنابع تکمیلی: A: https://a.example")
        self.assertEqual(sentiment, "positive")
        self.assertNotIn("حس خبر", text)
        self.assertIn("منابع تکمیلی", text)
        self.assertEqual(split_sentiment("بدون برچسب"), ("بدون برچسب", None))
        self.assertEqual(guess_sentiment("market crash and heavy loss"), "negative")
        self.assertEqual(guess_sentiment("رشد و رکورد جدید"), "positive")
        self.assertEqual(guess_sentiment("نشست برگزار شد"), "neutral")

    def test_publisher_image_metadata_parser_reads_open_graph_lazy_images_and_json_ld(self):
        parser = _ImageMetaParser()
        parser.feed("""
            <html><head>
              <meta property="og:image:secure_url" content="https://cdn.example.com/cover.jpg">
              <script type="application/ld+json">
                {"@type":"NewsArticle","image":{"url":"https://cdn.example.com/story.webp"}}
              </script>
            </head><body>
              <img data-srcset="https://cdn.example.com/lazy.webp 640w, https://cdn.example.com/lazy-large.webp 1280w">
            </body></html>
        """)
        parser.close()
        self.assertEqual(parser.candidates[0], "https://cdn.example.com/cover.jpg")
        self.assertIn("https://cdn.example.com/story.webp", parser.candidates)
        self.assertIn("https://cdn.example.com/lazy.webp", parser.candidates)

    def test_image_decoder_accepts_octet_stream_only_with_a_raster_signature(self):
        jpeg = bytes.fromhex("ffd8ff") + b"jpeg"
        self.assertTrue(NewsFeedPanel._supported_image(jpeg, "application/octet-stream"))
        self.assertTrue(NewsFeedPanel._supported_image(jpeg, "image/jpeg"))
        self.assertFalse(NewsFeedPanel._supported_image(b"<svg/>", "application/octet-stream"))
        self.assertFalse(NewsFeedPanel._supported_image(b"<svg/>", "image/svg+xml"))

    def test_missing_image_preview_is_not_permanently_cached(self):
        self.panel._apply_image("https://example.com/story", b"")
        self.assertNotIn("https://example.com/story", self.panel._image_cache)

    def test_mika_region_controls_are_only_shown_for_mika(self):
        self.panel.set_character("kira")
        self.assertTrue(self.panel.region_row.isHidden())
        self.panel.set_character("mika")
        self.assertFalse(self.panel.region_row.isHidden())

    def test_opening_journal_starts_the_first_refresh_for_the_selected_character(self):
        class EmptyStore:
            @staticmethod
            def list_posts(_character_id, limit=12):
                return []

            @staticmethod
            def status(_character_id):
                return {"refreshed_at": 0, "last_error": ""}

        class EmptyService:
            store = EmptyStore()
            started = []

            @staticmethod
            def is_refreshing(_character_id):
                return False

            @classmethod
            def refresh_character_async(cls, character_id):
                cls.started.append(character_id)
                return True

        panel = NewsFeedPanel(EmptyService(), {})
        self.addCleanup(panel.close)
        panel.open_for_character("ren")
        self.assertEqual(panel._character_id, "ren")
        self.assertEqual(EmptyService.started, ["ren"])
        self.assertIn("در حال بررسی", panel.status_label.text())

    def test_failed_generation_never_displays_raw_source_headlines(self):
        class PendingStore(_Store):
            def list_posts(self, _character_id, limit=12):
                return []

            def status(self, _character_id):
                return {
                    "refreshed_at": 1_000,
                    "last_error": "Post generation: RuntimeError: model offline",
                }

        service = type("Service", (), {
            "store": PendingStore(),
            "is_refreshing": staticmethod(lambda _character_id: False),
        })()
        panel = NewsFeedPanel(service, {})
        self.addCleanup(panel.close)
        panel.set_character("kira")
        content = panel.rendered_text()
        self.assertIn("شخصیت نتوانست خبرها را روایت کند", content)
        self.assertIn("model offline", content)
        self.assertNotIn("Pending GPU launch report", content)
        self.assertNotIn("Example Hardware", content)
        self.assertNotIn("هنوز توسط شخصیت روایت نشده‌اند", content)

    def test_empty_feed_explains_that_raw_news_is_not_published_as_character_posts(self):
        self.panel.set_character("mika")
        content = self.panel.rendered_text()
        self.assertIn("هنوز روایتی آماده نشده", content)
        self.assertIn("خبر خام به‌جای شخصیت نمایش داده نمی‌شود", content)


if __name__ == "__main__":
    unittest.main()
