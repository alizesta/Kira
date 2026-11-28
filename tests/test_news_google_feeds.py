"""Google News RSS feeds: one topic set per character, clean parsing, and Ren's no-gaming rule."""
import tempfile
import unittest
from unittest.mock import patch

from kira.news_feed import NewsFeedService
from kira.news_sources import FEED_SOURCES, GOOGLE_NEWS_PREFIX, FeedSource, parse_feed
from kira.webintel import engine as webintel_engine


class GoogleNewsFeedTests(unittest.TestCase):
    def test_every_character_has_its_own_google_news_feeds(self):
        by_character = {}
        for item in FEED_SOURCES:
            if item.url.startswith(GOOGLE_NEWS_PREFIX):
                by_character.setdefault(item.character, []).append(item)
        self.assertEqual(set(by_character), {"kira", "ren", "mika"})
        categories = {name: {item.category for item in items} for name, items in by_character.items()}
        self.assertTrue({"gaming_news", "game_releases", "gaming_hardware"} <= categories["kira"])
        self.assertTrue({"economy_markets", "crypto", "digital_technology"} <= categories["ren"])
        self.assertTrue({"weather", "nutrition", "medical_science"} <= categories["mika"])
        for items in by_character.values():
            self.assertTrue(any("hl=fa" in item.url for item in items))           # a Persian query per character
            self.assertTrue(all("when%3A7d" in item.url for item in items))
        # Topics must not leak between characters.
        self.assertFalse(categories["ren"] & {"gaming_news", "weather", "nutrition"})
        self.assertFalse(categories["mika"] & {"crypto", "economy_markets", "gaming_news"})

    def test_google_news_items_use_publisher_and_clean_title(self):
        source = FeedSource("ren", "crypto", "Google News · crypto", GOOGLE_NEWS_PREFIX + "q=bitcoin")
        xml = """<?xml version="1.0"?>
        <rss version="2.0"><channel>
          <item><title>Bitcoin hits new record - Reuters</title>
            <link>https://news.google.com/rss/articles/CBMi123</link>
            <description>&lt;a href="https://news.google.com/rss/articles/CBMi123"&gt;Bitcoin hits new record&lt;/a&gt;&amp;nbsp;&lt;font&gt;Reuters&lt;/font&gt;</description>
            <pubDate>Sat, 28 Nov 2026 08:00:00 GMT</pubDate>
            <source url="https://www.reuters.com">Reuters</source>
          </item>
        </channel></rss>""".encode("utf-8")
        items = parse_feed(xml, source)
        self.assertEqual(len(items), 1)
        self.assertEqual(items[0]["title"], "Bitcoin hits new record")
        self.assertEqual(items[0]["source_label"], "Reuters (Google News)")
        self.assertEqual(items[0]["summary"], "")
        self.assertEqual(items[0]["category"], "crypto")

    def test_ren_reads_rss_but_drops_gaming_stories(self):
        sources = [
            {"title": "Central bank holds rates", "summary": "", "url": "https://example.com/rates",
             "category": "economy_markets", "source_label": "Reuters (Google News)"},
            {"title": "Steam sale starts today", "summary": "PlayStation and Xbox deals", "url": "https://example.com/steam",
             "category": "economy_markets", "source_label": "Example (Google News)"},
        ]
        with tempfile.TemporaryDirectory() as temp:
            service = NewsFeedService(lambda: {}, temp)
            with patch("kira.news_sources.collect_character_feeds", return_value=(sources, [])), \
                 patch.object(webintel_engine, "search", return_value={"results": []}), \
                 patch("kira.news_feed._commons_thumbnail", return_value=""):
                service._refresh_character("ren")
            titles = [item["title"] for item in service.store.list_items("ren")]
            self.assertEqual(titles, ["Central bank holds rates"])


if __name__ == "__main__":
    unittest.main()
