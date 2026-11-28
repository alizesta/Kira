"""Curated RSS/Atom sources for character news; all downloads use the SSRF-safe web fetcher."""
from __future__ import annotations

import concurrent.futures
import re
import xml.etree.ElementTree as ET
from html.parser import HTMLParser
from typing import NamedTuple
from urllib.parse import urlencode


class FeedSource(NamedTuple):
    character: str
    category: str
    label: str
    url: str
    health_filter: bool = False


GOOGLE_NEWS_PREFIX = "https://news.google.com/rss/search?"
_GOOGLE_LANGS = {
    "en": {"hl": "en-US", "gl": "US", "ceid": "US:en"},
    "fa": {"hl": "fa", "gl": "IR", "ceid": "IR:fa"},
}


def google_news_source(character: str, category: str, label: str, query: str, lang: str = "en") -> FeedSource:
    """One Google News RSS search feed (last 7 days) tuned to a character's topics."""
    params = {"q": f"{query} when:7d", **_GOOGLE_LANGS[lang]}
    return FeedSource(character, category, f"Google News · {label}", GOOGLE_NEWS_PREFIX + urlencode(params))


def _is_google_news(source: FeedSource) -> bool:
    return source.url.startswith(GOOGLE_NEWS_PREFIX)


# Google News searches: each character only asks for the topics that fit its personality.
GOOGLE_NEWS_SOURCES = (
    # Kira: games, releases, hardware, leaks.
    google_news_source("kira", "gaming_news", "game industry", "video game industry news studios publishers"),
    google_news_source("kira", "game_releases", "releases and deals", "new video game releases OR free games OR game update OR game sale"),
    google_news_source("kira", "gaming_hardware", "gaming hardware", "gaming PC OR graphics card OR GPU OR PlayStation OR Xbox OR Nintendo Switch"),
    google_news_source("kira", "gaming_rumor", "leaks", "video game leak OR rumor OR reportedly"),
    google_news_source("kira", "gaming_news", "اخبار بازی", "اخبار بازی ویدیویی", "fa"),
    # Ren: economy, markets, crypto, business technology (no gaming).
    google_news_source("ren", "economy_markets", "economy", "economy OR inflation OR central bank OR interest rates OR stock market"),
    google_news_source("ren", "economy_markets", "forex and commodities", "forex OR exchange rate OR gold price OR oil price"),
    google_news_source("ren", "crypto", "crypto", "Bitcoin OR Ethereum OR cryptocurrency OR crypto ETF"),
    google_news_source("ren", "digital_technology", "technology", 'AI OR semiconductor OR cybersecurity OR fintech OR telecom -gaming -"video games"'),
    google_news_source("ren", "economy_markets", "اقتصاد و بازار", "اقتصاد بازار بورس دلار طلا", "fa"),
    google_news_source("ren", "crypto", "ارز دیجیتال", "ارز دیجیتال بیت کوین", "fa"),
    # Mika: weather, nutrition, medicine, public health, seasonal wellness.
    google_news_source("mika", "weather", "weather", "weather forecast OR cold wave OR heat wave OR storm warning"),
    google_news_source("mika", "nutrition", "nutrition", "nutrition OR healthy eating OR vitamins OR diet research"),
    google_news_source("mika", "medical_science", "medical science", "medical research OR clinical trial OR vaccine OR public health OR WHO"),
    google_news_source("mika", "seasonal_wellness", "wellness", "sleep OR hydration OR immune health OR flu season prevention"),
    google_news_source("mika", "medical_science", "سلامت و پزشکی", "سلامت پزشکی تغذیه بیماری", "fa"),
    google_news_source("mika", "weather", "هواشناسی", "هواشناسی پیش بینی هوا", "fa"),
)

# Kira deliberately mixes publishers, community discussion, and X accounts.
# FxEmbed exposes RSS for public X profiles; it is a best-effort bridge, not an X API.
FEED_SOURCES = (
    FeedSource("kira", "gaming_news", "IGN", "https://www.ign.com/rss/v2/articles/feed"),
    FeedSource("kira", "gaming_news", "PC Gamer", "https://www.pcgamer.com/rss/"),
    FeedSource("kira", "gaming_news", "GameSpot", "https://www.gamespot.com/feeds/news/"),
    FeedSource("kira", "gaming_news", "Eurogamer", "https://www.eurogamer.net/feed"),
    FeedSource("kira", "gaming_news", "Kotaku", "https://kotaku.com/feed"),
    FeedSource("kira", "gaming_news", "Polygon", "https://www.polygon.com/rss/index.xml"),
    FeedSource("kira", "gaming_news", "Rock Paper Shotgun", "https://www.rockpapershotgun.com/feed"),
    FeedSource("kira", "gaming_rumor", "Reddit GamingLeaksAndRumours", "https://www.reddit.com/r/GamingLeaksAndRumours/.rss"),
    FeedSource("kira", "gaming_community", "Reddit Games", "https://www.reddit.com/r/Games/.rss"),
    FeedSource("kira", "gaming_community", "Reddit PCGaming", "https://www.reddit.com/r/pcgaming/.rss"),
    FeedSource("kira", "gaming_social", "X @Wario64", "https://fxtwitter.com/Wario64/feed.xml?count=6"),
    FeedSource("kira", "gaming_rumor", "X @billbil_kun", "https://fxtwitter.com/billbil_kun/feed.xml?count=6"),
    FeedSource("kira", "gaming_report", "X @PlaystationSize", "https://fxtwitter.com/PlaystationSize/feed.xml?count=6"),
    FeedSource("kira", "gaming_report", "X @tomwarren", "https://fxtwitter.com/tomwarren/feed.xml?count=6"),
    FeedSource("kira", "gaming_report", "X @jasonschreier", "https://fxtwitter.com/jasonschreier/feed.xml?count=6"),
    FeedSource("kira", "gaming_rumor", "X @Shpeshal_Nick", "https://fxtwitter.com/Shpeshal_Nick/feed.xml?count=6"),
    FeedSource("kira", "gaming_rumor", "X @AestheticGamer1", "https://fxtwitter.com/AestheticGamer1/feed.xml?count=6"),

    # Iranian publishers. Their general feeds are filtered locally so Mika only
    # receives health, medicine, nutrition, public-health and wellness stories.
    FeedSource("mika", "iran_health", "سلامت نیوز", "https://www.salamatnews.com/rss.xml", True),
    FeedSource("mika", "iran_health", "بهداشت نیوز", "https://behdasht.news/rss-fa.xml", True),
    FeedSource("mika", "iran_health", "ایسنا", "https://www.isna.ir/rss", True),
    FeedSource("mika", "iran_health", "مهر", "https://www.mehrnews.com/rss", True),
    FeedSource("mika", "iran_health", "تسنیم", "https://www.tasnimnews.com/fa/rss/feed/0/0/8/1/TopStories", True),
    FeedSource("mika", "iran_health", "باشگاه خبرنگاران جوان", "https://www.yjc.ir/fa/rss/allnews", True),
    FeedSource("mika", "iran_health", "خبرآنلاین", "https://www.khabaronline.ir/rss", True),
    FeedSource("mika", "iran_health", "ایرنا", "https://www.irna.ir/rss", True),
    FeedSource("mika", "iran_health", "تابناک", "https://www.tabnak.ir/fa/rss/allnews", True),
    FeedSource("mika", "iran_health", "عصر ایران", "https://www.asriran.com/fa/rss/allnews", True),
) + GOOGLE_NEWS_SOURCES

_HEALTH_TERMS = re.compile(
    r"سلامت|بهداشت|پزشک|پزشکی|درمان|بیمار|بیماری|دارو|دارویی|"
    r"تغذیه|غذا|ویتامین|مکمل|واکسن|واکسیناسیون|آنفلوآنزا|کرونا|"
    r"سرطان|قلب|دیابت|فشار خون|روان.?شناسی|سلامت روان|"
    r"وزارت بهداشت|دانشگاه علوم پزشکی|سازمان غذا و دارو|"
    r"health|medical|medicine|nutrition|vitamin|vaccine|disease|hospital",
    re.IGNORECASE,
)


class _TextExtractor(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts = []

    def handle_data(self, data):
        if data and data.strip():
            self.parts.append(data.strip())


def _plain_text(value: str, limit: int) -> str:
    parser = _TextExtractor()
    try:
        parser.feed(value or "")
        parser.close()
        text = " ".join(parser.parts)
    except Exception:
        text = re.sub(r"<[^>]*>", " ", value or "")
    return " ".join(text.split())[:limit].strip()


def _local(tag: str) -> str:
    return tag.rsplit("}", 1)[-1].split(":")[-1].lower()


def _child_text(element, names) -> str:
    wanted = set(names)
    for child in element.iter():
        if child is element or _local(child.tag) not in wanted:
            continue
        value = "".join(child.itertext()).strip()
        if value:
            return value
    return ""


def _entry_link(entry) -> str:
    for child in entry:
        if _local(child.tag) != "link":
            continue
        href = child.attrib.get("href", "").strip()
        rel = child.attrib.get("rel", "alternate").lower()
        if href and rel in ("alternate", ""):
            return href
        if child.text and child.text.strip():
            return child.text.strip()
    return ""


class _ImageSrcExtractor(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.urls = []

    def handle_starttag(self, tag, attrs):
        if tag.lower() != "img":
            return
        values = dict(attrs)
        value = str(values.get("src") or values.get("data-src") or "").strip()
        if value:
            self.urls.append(value)


def _entry_image(entry, summary_html: str = "") -> str:
    """Read a publisher-provided image URL from standard RSS/Atom media fields."""
    candidates = []
    for node in entry.iter():
        tag = _local(node.tag)
        attrs = {str(key).lower(): str(value).strip() for key, value in node.attrib.items()}
        value = ""
        if tag == "thumbnail":
            value = attrs.get("url") or attrs.get("href") or ""
        elif tag == "content" and (
            attrs.get("medium", "").lower() == "image"
            or attrs.get("type", "").lower().startswith("image/")
        ):
            value = attrs.get("url") or attrs.get("src") or attrs.get("href") or ""
        elif tag == "enclosure" and attrs.get("type", "").lower().startswith("image/"):
            value = attrs.get("url") or attrs.get("href") or ""
        elif tag == "link" and (
            attrs.get("rel", "").lower() == "enclosure"
            and attrs.get("type", "").lower().startswith("image/")
        ):
            value = attrs.get("href") or attrs.get("url") or ""
        if value:
            candidates.append(value)

    if not candidates and summary_html:
        parser = _ImageSrcExtractor()
        try:
            parser.feed(summary_html)
            parser.close()
            candidates.extend(parser.urls)
        except Exception:
            pass

    for candidate in candidates:
        value = str(candidate or "").strip()
        if value.startswith(("https://", "http://")) and len(value) <= 1500:
            return value
    return ""


def parse_feed(xml_data: bytes | str, source: FeedSource, *, limit: int = 20) -> list[dict]:
    """Parse RSS 2.0 or Atom safely; reject DTD/entity declarations and malformed XML."""
    raw = xml_data.encode("utf-8") if isinstance(xml_data, str) else bytes(xml_data or b"")
    if not raw or len(raw) > 1_000_000:
        return []
    # Scan the entire bounded document and ignore UTF-16/32 NUL bytes so a
    # padded prolog or alternate XML encoding cannot hide a DTD declaration.
    upper = raw.replace(b"\\x00", b"").upper()
    if b"<!DOCTYPE" in upper or b"<!ENTITY" in upper:
        return []
    try:
        root = ET.fromstring(raw)
    except (ET.ParseError, ValueError, TypeError):
        return []
    entries = [node for node in root.iter() if _local(node.tag) in ("item", "entry")]
    results = []
    for entry in entries[:max(1, min(int(limit), 30))]:
        title = _plain_text(_child_text(entry, ("title",)), 240)
        link = _entry_link(entry) or _child_text(entry, ("link", "guid", "id"))
        summary_raw = _child_text(entry, ("encoded", "description", "summary", "content", "subtitle"))
        summary = _plain_text(summary_raw, 900)
        image_url = _entry_image(entry, summary_raw)
        published = _child_text(entry, ("pubdate", "published", "updated", "date", "created"))
        source_label = source.label
        if _is_google_news(source):
            # Google titles end with " - Publisher" and the description only repeats the headline as links.
            publisher = _plain_text(_child_text(entry, ("source",)), 80)
            if publisher:
                source_label = f"{publisher} (Google News)"
                if title.endswith(" - " + publisher):
                    title = title[: -len(publisher) - 3].rstrip()
            summary = ""
            image_url = ""
        if not title or not link.startswith(("http://", "https://")):
            continue
        if source.health_filter and not _HEALTH_TERMS.search(title + " " + summary):
            continue
        results.append({
            "title": title,
            "summary": summary,
            "image_url": image_url,
            "url": link,
            "published_at": published,
            "category": source.category,
            "source_label": source_label,
        })
    return results


def collect_character_feeds(character: str) -> tuple[list[dict], list[str]]:
    """Fetch a character's curated feeds concurrently, without allowing one dead feed to block others."""
    sources = [item for item in FEED_SOURCES if item.character == character]
    if not sources:
        return [], []
    from .webintel.netguard import fetch

    def load(source: FeedSource):
        response = fetch(
            source.url, timeout=7, max_bytes=1_000_000, max_redirects=2, total_timeout=12
        )
        if response.status < 200 or response.status >= 300:
            raise ValueError(f"HTTP {response.status}")
        return source, parse_feed(response.body, source, limit=6)

    items, errors = [], []
    with concurrent.futures.ThreadPoolExecutor(max_workers=6, thread_name_prefix="kira-rss") as pool:
        futures = {pool.submit(load, source): source for source in sources}
        for future in concurrent.futures.as_completed(futures):
            source = futures[future]
            try:
                _source, found = future.result()
                items.extend(found)
            except Exception as exc:  # noqa: BLE001 - individual feeds are optional
                errors.append(f"{source.label}: {type(exc).__name__}")
    return items, errors
