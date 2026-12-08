"""Character-authored news cards (three per row, two rows in view) with image previews and vertical mouse-swipe navigation."""
from __future__ import annotations

from collections import OrderedDict
from datetime import datetime, timezone
import logging
import re
from html.parser import HTMLParser
from threading import BoundedSemaphore, Thread
from urllib.parse import urljoin, urlsplit

from PySide6.QtCore import QEvent, QPoint, Qt, QTimer, Signal, QUrl
from PySide6.QtGui import QDesktopServices, QPixmap
from PySide6.QtWidgets import (
    QFrame, QGridLayout, QHBoxLayout, QLabel, QLineEdit, QPushButton,
    QScrollArea, QSizePolicy, QStackedWidget, QVBoxLayout, QWidget,
)
from ...news_feed import CATEGORY_LABELS, CHARACTER_IDS


MAX_CACHED_COVER_IMAGES = 24
MAX_CACHED_COVER_BYTES = 24 * 1024 * 1024
MAX_CONCURRENT_COVER_DOWNLOADS = 4
_LOGGER = logging.getLogger(__name__)

_CHARACTER_LABELS = {
    "kira": "کیرا · اخبار بازی و سخت‌افزار",
    "ren": "رن · اقتصاد، بازار و فناوری",
    "mika": "میکا · پزشکی و سلامت عمومی",
}

# One colour family per character: Kira violet, Ren red, Mika pink.
_THEMES = {
    "kira": {"bg": "17, 11, 39", "edge": "125, 88, 216", "meta": "#bda9f7", "title": "#f5f1ff", "body": "#d8d0ed",
             "cover_a": "#382365", "cover_b": "#140f2e", "cover_edge": "139, 92, 246", "cover_text": "#cbbcff",
             "btn": "87, 53, 160", "btn_edge": "139, 92, 246", "btn_hover": "112, 73, 196",
             "handle": "#7950c7", "handle_hover": "#9c74ec", "chip": "#b9a2ec", "chip_bg": "109, 72, 176", "chip_edge": "139, 92, 246"},
    "ren": {"bg": "30, 10, 16", "edge": "224, 72, 90", "meta": "#ff9aa3", "title": "#fff1f2", "body": "#efd2d6",
            "cover_a": "#5a1d28", "cover_b": "#240c12", "cover_edge": "255, 89, 100", "cover_text": "#ffb3ba",
            "btn": "160, 40, 58", "btn_edge": "255, 89, 100", "btn_hover": "196, 55, 75",
            "handle": "#c7424f", "handle_hover": "#ec6a77", "chip": "#ffa6ad", "chip_bg": "160, 40, 58", "chip_edge": "255, 89, 100"},
    "mika": {"bg": "32, 10, 28", "edge": "214, 93, 177", "meta": "#f5a3d6", "title": "#fff0f9", "body": "#f0d3e6",
             "cover_a": "#5a2250", "cover_b": "#2a0f27", "cover_edge": "244, 114, 182", "cover_text": "#ffbfe3",
             "btn": "160, 53, 128", "btn_edge": "244, 114, 182", "btn_hover": "196, 73, 154",
             "handle": "#c7509f", "handle_hover": "#ec74c0", "chip": "#f7aad8", "chip_bg": "160, 53, 128", "chip_edge": "244, 114, 182"},
}
_THEMES["default"] = _THEMES["kira"]

# Good news: the whole card is green (border, cover frame, button, text tints), not only a thin outline.
_POSITIVE_THEME = {
    "bg": "8, 32, 21", "edge": "53, 208, 127", "meta": "#7ff0b3", "title": "#effff6", "body": "#cdeedc",
    "cover_a": "#14583a", "cover_b": "#08241a", "cover_edge": "53, 208, 127", "cover_text": "#9bf5c4",
    "btn": "30, 140, 88", "btn_edge": "53, 208, 127", "btn_hover": "45, 175, 112",
    "handle": "#2fae6c", "handle_hover": "#4cd48b", "chip": "#8af2b9", "chip_bg": "30, 140, 88", "chip_edge": "53, 208, 127",
}

# Ren's cards carry a mark for the direction of the news: red = bad news, green = good news.
SENTIMENT_MARKS = {
    "negative": ("▼  خبر منفی", "#ff5964", "255, 89, 100"),
    "positive": ("▲  خبر مثبت", "#35d07f", "53, 208, 127"),
}
_SENTIMENT_LINE = re.compile(r"\n?\s*حس خبر:\s*(مثبت|منفی|خنثی)[^\n]*")
_SENTIMENT_FROM_LABEL = {"مثبت": "positive", "منفی": "negative", "خنثی": "neutral"}
_NEGATIVE_WORDS = (
    "سقوط", "ریزش", "افت", "کاهش", "زیان", "ضرر", "بحران", "رکود", "تورم", "جنگ", "تحریم", "شکست", "ناکام", "هک", "نشت",
    "تعطیل", "اخراج", "ورشکست", "تهدید", "حمله", "فروپاش", "crash", "plunge", "drop", "fall", "loss", "ban", "layoff", "hack", "breach",
)
_POSITIVE_WORDS = (
    "رشد", "افزایش", "صعود", "سود", "جهش", "رکورد", "موفق", "بهبود", "پیشرفت", "رونق", "پیروز", "عرضه", "رکورد",
    "growth", "gain", "surge", "rise", "record", "profit", "win", "launch", "improve",
)


def split_sentiment(summary: str) -> tuple[str, str | None]:
    """Return the summary without its "حس خبر:" line and the sentiment stored in it (positive / negative / neutral)."""
    match = _SENTIMENT_LINE.search(str(summary or ""))
    if not match:
        return str(summary or ""), None
    return _SENTIMENT_LINE.sub("", str(summary), count=1), _SENTIMENT_FROM_LABEL.get(match.group(1))


def guess_sentiment(text: str) -> str:
    """Fallback for posts written before the model returned a sentiment: count good and bad words."""
    lowered = str(text or "").lower()
    bad = sum(lowered.count(word) for word in _NEGATIVE_WORDS)
    good = sum(lowered.count(word) for word in _POSITIVE_WORDS)
    return "negative" if bad > good else "positive" if good > bad else "neutral"


def _card_style(cid: str, sentiment: str | None = None) -> str:
    positive = sentiment == "positive"
    t = _POSITIVE_THEME if positive else _THEMES.get(cid, _THEMES["default"])
    border = "2px solid rgb(53, 208, 127)" if positive else f"1px solid rgba({t['edge']}, 150)"
    return f"""
QFrame#newsStoryCard {{
    background: rgba({t['bg']}, 238);
    border: {border};
    border-radius: 18px;
}}
QLabel#newsCardCategory {{ color: {t['meta']}; font-size: 11px; font-weight: 600; }}
QLabel#newsCardTitle {{ color: {t['title']}; font-size: 17px; font-weight: 700; }}
QLabel#newsCardBody {{ color: {t['body']}; font-size: 13px; line-height: 1.5; }}
QLabel#newsCardSource {{ color: {t['meta']}; font-size: 11px; }}
QLabel#newsCardCover {{
    background: qlineargradient(x1:0, y1:0, x2:1, y2:1, stop:0 {t['cover_a']}, stop:1 {t['cover_b']});
    border: 1px solid rgba({t['cover_edge']}, 100);
    border-radius: 12px;
    color: {t['cover_text']};
    font-size: 14px;
}}
QPushButton#newsCardOpen {{
    background: rgba({t['btn']}, 110);
    border: 1px solid rgba({t['btn_edge']}, 150);
    border-radius: 9px;
    color: {t['title']};
    padding: 8px 12px;
    font-size: 12px;
    font-weight: 600;
}}
QPushButton#newsCardOpen:hover {{ background: rgba({t['btn_hover']}, 170); }}
QLabel#newsFeedEmptyTitle {{ color: {t['title']}; font-size: 20px; font-weight: 700; }}
QLabel#newsFeedEmptyBody {{ color: {t['meta']}; font-size: 13px; }}
QScrollBar:vertical {{
    background: rgba(18, 12, 42, 150); width: 9px; border-radius: 4px; margin: 10px 3px;
}}
QScrollBar::handle:vertical {{
    background: {t['handle']}; min-height: 38px; border-radius: 4px;
}}
QScrollBar::handle:vertical:hover {{ background: {t['handle_hover']}; }}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{ height: 0; }}
"""


_CARD_STYLE = _card_style("kira")


class _ImageMetaParser(HTMLParser):
    """Extract publisher image references from HTML metadata without loading page scripts."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.candidates = []
        self._json_ld = False
        self._json_parts = []

    @staticmethod
    def _srcset(value: str) -> list[str]:
        found = []
        for part in str(value or "").split(","):
            candidate = part.strip().split(" ", 1)[0].strip()
            if candidate:
                found.append(candidate)
        return found

    @staticmethod
    def _json_images(value) -> list[str]:
        found = []
        if isinstance(value, dict):
            for key, item in value.items():
                if str(key).lower() in {"image", "thumbnail", "thumbnailurl", "contenturl"}:
                    if isinstance(item, str):
                        found.append(item)
                    elif isinstance(item, list):
                        found.extend(str(entry) for entry in item if isinstance(entry, str))
                    elif isinstance(item, dict):
                        found.extend(
                            str(item.get(name)) for name in ("url", "contentUrl", "@id")
                            if item.get(name)
                        )
                found.extend(_ImageMetaParser._json_images(item))
        elif isinstance(value, list):
            for item in value:
                found.extend(_ImageMetaParser._json_images(item))
        return found

    def handle_starttag(self, tag, attrs):
        values = {str(key).lower(): str(value or "").strip() for key, value in attrs}
        tag = tag.lower()
        if tag == "script" and "ld+json" in values.get("type", "").lower():
            self._json_ld = True
            self._json_parts = []
        elif tag == "meta":
            marker = (
                values.get("property") or values.get("name") or values.get("itemprop") or ""
            ).lower()
            if marker in {
                "og:image", "og:image:url", "og:image:secure_url",
                "twitter:image", "twitter:image:src", "image",
            }:
                value = values.get("content", "")
                if value:
                    self.candidates.append(value)
        elif tag == "link" and "image_src" in values.get("rel", "").lower().split():
            value = values.get("href", "")
            if value:
                self.candidates.append(value)
        elif tag in {"img", "source"}:
            for key in ("data-src", "data-original", "data-lazy-src", "src"):
                value = values.get(key, "")
                if value:
                    self.candidates.append(value)
            for key in ("srcset", "data-srcset"):
                self.candidates.extend(self._srcset(values.get(key, "")))

    def handle_data(self, data):
        if self._json_ld and data:
            self._json_parts.append(data)

    def handle_endtag(self, tag):
        if tag.lower() == "script" and self._json_ld:
            self._json_ld = False
            try:
                import json
                payload = json.loads("".join(self._json_parts))
                self.candidates.extend(self._json_images(payload))
            except (TypeError, ValueError):
                pass
            self._json_parts = []


class _CoverImageLabel(QLabel):
    def __init__(self, parent=None):
        super().__init__("در حال دریافت تصویر…", parent)
        self._original = QPixmap()
        self.setObjectName("newsCardCover")
        self.setAlignment(Qt.AlignCenter)
        self.setMinimumHeight(170)
        self.setFixedHeight(190)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)

    def set_cover(self, data: bytes):
        pixmap = QPixmap()
        if data and pixmap.loadFromData(data):
            self._original = pixmap
            self.setText("")
            self._rescale()
        else:
            self._original = QPixmap()
            self.setPixmap(QPixmap())
            self.setText("تصویر برای این خبر پیدا نشد")

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._rescale()

    def _rescale(self):
        if self._original.isNull() or self.width() <= 0 or self.height() <= 0:
            return
        scaled = self._original.scaled(
            self.size(), Qt.KeepAspectRatioByExpanding, Qt.SmoothTransformation
        )
        self.setPixmap(scaled)


class _SwipeScrollArea(QScrollArea):
    """Vertical feed (top to bottom) that can be dragged with the left mouse button."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self._drag_origin: QPoint | None = None
        self._scroll_origin = 0
        self._dragging = False
        self.setWidgetResizable(True)
        self.setFrameShape(QFrame.NoFrame)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarAsNeeded)
        self.setStyleSheet("QScrollArea { background: transparent; border: none; }")
        self.viewport().setCursor(Qt.OpenHandCursor)

    def install_drag_targets(self, root: QWidget):
        for widget in (root, *root.findChildren(QWidget)):
            widget.installEventFilter(self)
            widget.setMouseTracking(True)

    def eventFilter(self, watched, event):
        event_type = event.type()
        if event_type == QEvent.MouseButtonPress and event.button() == Qt.LeftButton:
            self._drag_origin = event.globalPosition().toPoint()
            self._scroll_origin = self.verticalScrollBar().value()
            self._dragging = False
            return False
        if event_type == QEvent.MouseMove and self._drag_origin is not None:
            if not (event.buttons() & Qt.LeftButton):
                return False
            delta = event.globalPosition().toPoint() - self._drag_origin
            if not self._dragging and abs(delta.y()) >= 7:
                self._dragging = True
                self.viewport().setCursor(Qt.ClosedHandCursor)
            if self._dragging:
                self.verticalScrollBar().setValue(self._scroll_origin - delta.y())
                return True
        if event_type == QEvent.MouseButtonRelease and event.button() == Qt.LeftButton:
            was_dragging = self._dragging
            self._drag_origin = None
            self._dragging = False
            self.viewport().setCursor(Qt.OpenHandCursor)
            return was_dragging
        return super().eventFilter(watched, event)


class _NewsCard(QFrame):
    def __init__(self, item: dict, panel: "NewsFeedPanel", parent=None):
        super().__init__(parent)
        self.setObjectName("newsStoryCard")
        cid = str(getattr(panel, "_character_id", "") or "kira")
        summary, sentiment = split_sentiment(str(item.get("summary") or ""))
        item = {**item, "summary": summary}
        if cid == "ren" and sentiment is None:
            sentiment = guess_sentiment(f"{item.get('title') or ''} {summary}")
        self.sentiment = sentiment if cid == "ren" else None
        self.setProperty("sentiment", self.sentiment or "")
        theme = _POSITIVE_THEME if self.sentiment == "positive" else _THEMES.get(cid, _THEMES["default"])
        self.setStyleSheet(_card_style(cid, self.sentiment))
        self.setMinimumWidth(0)
        self.setMinimumHeight(0)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Expanding)
        self.setLayoutDirection(Qt.RightToLeft)

        self._compact_dashboard = bool(getattr(panel, "_dashboard_compact", False))
        if self._compact_dashboard:
            layout = QHBoxLayout(self)
            layout.setContentsMargins(6, 6, 6, 6)
            layout.setSpacing(6)
        else:
            layout = QVBoxLayout(self)
            layout.setContentsMargins(13, 13, 13, 13)
            layout.setSpacing(9)

        self.cover = _CoverImageLabel(self)
        if self._compact_dashboard:
            self.cover.setFixedSize(68, 68)
            layout.addWidget(self.cover, 0, Qt.AlignVCenter)
            text_layout = QVBoxLayout()
            text_layout.setContentsMargins(0, 0, 0, 0)
            text_layout.setSpacing(3)
        else:
            layout.addWidget(self.cover)
            text_layout = layout

        mark = SENTIMENT_MARKS.get(self.sentiment or "")
        if mark is not None:
            text, colour, rgb = mark
            badge = QLabel(text, self)
            badge.setObjectName("newsCardSentiment")
            badge.setAlignment(Qt.AlignCenter)
            badge.setStyleSheet(
                f"color:{colour};font-size:11px;font-weight:700;background:rgba({rgb},45);"
                f"border:1px solid rgba({rgb},190);border-radius:8px;padding:3px 10px;"
            )
            badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
            text_layout.addWidget(badge, 0, Qt.AlignRight)
        category = CATEGORY_LABELS.get(item.get("category"), item.get("category") or "خبر")
        when = _published_label(item)
        source = str(item.get("source") or "").strip()
        meta_parts = [str(category)]
        if not self._compact_dashboard and when:
            meta_parts.append(when)
        if not self._compact_dashboard and source:
            meta_parts.append(source)
        meta = QLabel("  ·  ".join(meta_parts), self)
        meta.setObjectName("newsCardCategory")
        meta.setWordWrap(True)
        meta.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
        text_layout.addWidget(meta)

        title = QLabel(str(item.get("title") or "خبر"), self)
        title.setObjectName("newsCardTitle")
        title.setWordWrap(True)
        title.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
        title.setTextInteractionFlags(Qt.TextSelectableByMouse)
        if self._compact_dashboard:
            title.setMaximumHeight(30)
        text_layout.addWidget(title)

        editorial_text = str(item.get("summary") or "برای این خبر توضیح بیشتری در دسترس نیست.")
        editorial_text = editorial_text.partition("\nمنابع تکمیلی:")[0].strip()
        confidence = ""
        if "سطح اطمینان:" in editorial_text:
            editorial_text, _marker, confidence = editorial_text.partition("سطح اطمینان:")
            confidence = "سطح اطمینان: " + confidence.strip().splitlines()[0]
            editorial_text = editorial_text.strip()
        body = QLabel(_short_caption(editorial_text), self)
        body.setObjectName("newsCardBody")
        body.setWordWrap(True)
        body.setAlignment(Qt.AlignRight | Qt.AlignTop)
        body.setTextInteractionFlags(Qt.TextSelectableByMouse)
        body.setMaximumHeight(20 if self._compact_dashboard else 84)
        text_layout.addWidget(body)
        if confidence:
            confidence_label = QLabel(confidence, self)
            confidence_label.setObjectName("newsCardConfidence")
            confidence_label.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
            confidence_label.setStyleSheet(
                f"color:{theme['chip']};font-size:11px;background:rgba({theme['chip_bg']},65);"
                f"border:1px solid rgba({theme['chip_edge']},90);border-radius:7px;padding:4px 8px;"
            )
            if not self._compact_dashboard:
                text_layout.addWidget(confidence_label)

        if self._compact_dashboard:
            text_layout.addStretch(1)
            layout.addLayout(text_layout, 1)
        else:
            layout.addStretch(1)
        open_button = QPushButton("↗" if self._compact_dashboard else "مشاهدهٔ گزارش اصلی  ↗", self)
        open_button.setObjectName("newsCardOpen")
        open_button.setCursor(Qt.PointingHandCursor)
        article_url = str(item.get("url") or "").strip()
        open_button.clicked.connect(lambda _checked=False, url=article_url: _open_source(url))
        if self._compact_dashboard:
            open_button.setFixedSize(28, 28)
            open_button.setToolTip("مشاهدهٔ گزارش اصلی")
            layout.addWidget(open_button, 0, Qt.AlignVCenter)
        else:
            layout.addWidget(open_button)

        panel._register_image(article_url, str(item.get("image_url") or ""), self.cover)


CARDS_PER_ROW = 3
SCROLLBAR_ROOM = 16
CAPTION_LIMIT = 150                                         # characters shown under a headline; the full text stays in the store


def _short_caption(text: str, limit: int = CAPTION_LIMIT) -> str:
    """Keep the caption short: whole sentences while they fit, otherwise cut at a word and add an ellipsis."""
    text = " ".join(str(text or "").split())
    if len(text) <= limit:
        return text
    kept = ""
    for part in re.split(r"(?<=[.!؟?!…])\s+", text):
        if len(kept) + len(part) + (1 if kept else 0) > limit:
            break
        kept = (kept + " " + part).strip()
    if kept:
        return kept
    cut = text[:limit].rsplit(" ", 1)[0].rstrip("،,;:-– ")
    return (cut or text[:limit]) + "…"


def _published_label(item: dict) -> str:
    value = str(item.get("published_at") or "").strip()
    if not value:
        try:
            stamp = float(item.get("first_seen_at") or 0)
            return datetime.fromtimestamp(stamp, tz=timezone.utc).astimezone().strftime("%Y/%m/%d")
        except (TypeError, ValueError, OverflowError, OSError):
            return ""
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
        if parsed.tzinfo is None:
            parsed = parsed.replace(tzinfo=timezone.utc)
        return parsed.astimezone().strftime("%Y/%m/%d")
    except (TypeError, ValueError, OverflowError):
        return value[:30]


def _open_source(url: str):
    try:
        parsed = urlsplit(url)
        if parsed.scheme.lower() in {"http", "https"} and parsed.hostname and not parsed.username and not parsed.password:
            QDesktopServices.openUrl(QUrl(url))
    except (TypeError, ValueError):
        return


class NewsFeedPanel(QFrame):
    """Full-size, character-scoped editorial feed with a mouse-draggable card carousel."""

    refresh_requested = Signal(str)
    location_detection_requested = Signal()
    region_confirm_requested = Signal(str)
    location_suggestion_ready = Signal(str, str, str, str)
    image_ready = Signal(str, bytes)

    def __init__(self, service, settings: dict, parent=None):
        super().__init__(parent)
        self._service = service
        self._settings = settings if isinstance(settings, dict) else {}
        self._character_id = "kira"
        self._expanded = True
        self._dashboard_compact = False
        self._render_signature = None
        self._image_cache: OrderedDict[str, bytes] = OrderedDict()
        self._image_cache_bytes = 0
        self._image_loading: set[str] = set()
        self._image_download_slots = BoundedSemaphore(MAX_CONCURRENT_COVER_DOWNLOADS)
        self._image_labels: dict[str, list[_CoverImageLabel]] = {}

        self.setObjectName("newsFeedPanel")
        self.setMinimumSize(0, 0)
        self.setMaximumSize(16777215, 16777215)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Expanding)
        self.setStyleSheet(_card_style("kira"))

        outer = QVBoxLayout(self)
        outer.setContentsMargins(12, 10, 12, 8)
        outer.setSpacing(10)

        header = QHBoxLayout()
        self.title_label = QLabel(_CHARACTER_LABELS["kira"], self)
        self.title_label.setObjectName("newsFeedTitle")
        self.title_label.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
        self.title_label.setStyleSheet("color:#f0eaff;font-size:19px;font-weight:700;")
        header.addWidget(self.title_label, 1)

        self.status_label = QLabel("در حال آماده‌سازی فید خبر…", self)
        self.status_label.setObjectName("newsFeedStatus")
        self.status_label.setWordWrap(True)
        self.status_label.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
        self.status_label.setStyleSheet("color:#ac9acc;font-size:11px;")
        header.addWidget(self.status_label, 2)

        self.refresh_button = QPushButton("↻  به‌روزرسانی", self)
        self.refresh_button.setObjectName("newsFeedRefresh")
        self.refresh_button.setToolTip("دریافت خبر و روایت دوباره با صدای همین شخصیت")
        self.refresh_button.clicked.connect(self._request_refresh)
        header.addWidget(self.refresh_button)

        self.toggle_button = QPushButton("جمع‌کردن", self)
        self.toggle_button.setObjectName("newsFeedToggle")
        self.toggle_button.clicked.connect(self._toggle)
        header.addWidget(self.toggle_button)
        outer.addLayout(header)

        self.region_row = QFrame(self)
        self.region_row.setObjectName("newsFeedRegionRow")
        self.region_row.setStyleSheet(
            "QFrame#newsFeedRegionRow { background:rgba(32,21,66,150); border:1px solid #493575; border-radius:10px; }"
        )
        region_layout = QHBoxLayout(self.region_row)
        region_layout.setContentsMargins(10, 6, 10, 6)
        self.region_status = QLabel(self.region_row)
        self.region_status.setWordWrap(True)
        self.region_status.setStyleSheet("color:#c6b6e8;font-size:11px;")
        region_layout.addWidget(self.region_status, 1)
        self.region_edit = QLineEdit(self.region_row)
        self.region_edit.setPlaceholderText("City, Country")
        self.region_edit.setMinimumWidth(150)
        region_layout.addWidget(self.region_edit)
        self.detect_button = QPushButton("GPS/IP", self.region_row)
        self.detect_button.setToolTip("اول GPS دستگاه و در صورت نبود آن موقعیت تقریبی IP")
        self.detect_button.clicked.connect(self.location_detection_requested.emit)
        region_layout.addWidget(self.detect_button)
        self.confirm_button = QPushButton("تأیید", self.region_row)
        self.confirm_button.clicked.connect(
            lambda: self.region_confirm_requested.emit(self.region_edit.text())
        )
        region_layout.addWidget(self.confirm_button)
        outer.addWidget(self.region_row)

        self.feed_stack = QStackedWidget(self)
        self.cards_scroll = _SwipeScrollArea(self.feed_stack)
        self.cards_container = QWidget()
        self.cards_container.setObjectName("newsCardsContainer")
        self.cards_container.setLayoutDirection(Qt.LeftToRight)
        self.cards_layout = QGridLayout(self.cards_container)       # three cards per row, rows go down the page
        self.cards_layout.setContentsMargins(7, 5, 7, 12)
        self.cards_layout.setSpacing(15)
        self.cards_layout.setAlignment(Qt.AlignTop | Qt.AlignLeft)
        self.cards_scroll.setWidget(self.cards_container)
        self.feed_stack.addWidget(self.cards_scroll)

        self.empty_state = QFrame(self.feed_stack)
        self.empty_state.setObjectName("newsFeedEmpty")
        empty_layout = QVBoxLayout(self.empty_state)
        empty_layout.setContentsMargins(28, 30, 28, 30)
        empty_layout.addStretch(1)
        self.empty_title = QLabel("هنوز روایتی آماده نشده", self.empty_state)
        self.empty_title.setObjectName("newsFeedEmptyTitle")
        self.empty_title.setAlignment(Qt.AlignCenter)
        empty_layout.addWidget(self.empty_title)
        self.empty_body = QLabel(
            "وقتی شخصیت خبرها را بررسی و با زبان خودش تعریف کند، کارت‌های خبری اینجا نمایش داده می‌شوند.",
            self.empty_state,
        )
        self.empty_body.setObjectName("newsFeedEmptyBody")
        self.empty_body.setWordWrap(True)
        self.empty_body.setAlignment(Qt.AlignCenter)
        empty_layout.addWidget(self.empty_body)
        empty_layout.addStretch(1)
        self.feed_stack.addWidget(self.empty_state)
        outer.addWidget(self.feed_stack, 1)

        self.location_suggestion_ready.connect(self.apply_location_suggestion)
        self.image_ready.connect(self._apply_image)
        self._load_region()

        self._timer = QTimer(self)
        self._timer.setInterval(4000)
        self._timer.timeout.connect(self.refresh_view)
        self._timer.start()
        self.set_character("kira")

    def _load_region(self):
        region = self._settings.get("news_health_region") or {}
        if isinstance(region, dict) and region.get("confirmed") is True:
            city = str(region.get("city") or "").strip()
            country = str(region.get("country") or "").strip()
            self.region_edit.setText(f"{city}, {country}" if city and country else "")
            self.region_status.setText(f"موقعیت تأییدشده: {city}, {country}")
        else:
            self.region_status.setText("موقعیت میکا هنوز تأیید نشده؛ پیشنهاد GPS/IP را بررسی و تأیید کن.")

    def set_dashboard_compact(self, enabled: bool = True, language: str = "fa"):
        """Show the latest three cards on the home screen or the complete vertical feed."""
        enabled = bool(enabled)
        selected_language = "en" if str(language).lower() == "en" else "fa"
        if self._dashboard_compact == enabled and self._dashboard_language == selected_language:
            return
        self._dashboard_compact = enabled
        self._dashboard_language = selected_language
        self._expanded = True
        self.feed_stack.show()
        if enabled:
            self.region_row.hide()
            self.status_label.hide()
            self.toggle_button.show()
            self.toggle_button.setText("›")
            self.toggle_button.setToolTip(
                "مشاهدهٔ همهٔ خبرها" if selected_language == "fa" else "Open the full news feed"
            )
            self.refresh_button.setText("↻")
            self.refresh_button.setFixedWidth(34)
            self.refresh_button.setToolTip("به‌روزرسانی خبرهای شخصیت فعال")
            self.title_label.setText("✦ Latest News" if selected_language == "en" else "✦ آخرین خبرها")
            self.setMinimumHeight(170)
            self.setMaximumHeight(170)
            self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
        else:
            self.status_label.show()
            self.toggle_button.show()
            self.toggle_button.setText("جمع‌کردن" if selected_language == "fa" else "Collapse")
            self.toggle_button.setToolTip(
                "بازگشت به داشبورد" if selected_language == "fa" else "Return to dashboard"
            )
            self.refresh_button.setText("↻  به‌روزرسانی")
            self.refresh_button.setMinimumWidth(0)
            self.refresh_button.setMaximumWidth(16777215)
            self.setMinimumHeight(0)
            self.setMaximumHeight(16777215)
            self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Expanding)
            self.title_label.setText(
                _CHARACTER_LABELS.get(
                    self._character_id,
                    f"{self._character_id or 'شخصیت'} · فید خبری اختصاصی تعریف نشده",
                )
            )
            self.region_row.setVisible(self._character_id == "mika")
        self._render_signature = None
        self.refresh_view()
        self._refresh_card_widths()

    def set_character(self, character_id: str):
        cid = str(character_id or "").strip().lower()
        self._character_id = cid
        self.setStyleSheet(_card_style(cid))                          # scrollbar and empty-state colours follow the character
        self.title_label.setText(
            ("✦ Latest News" if getattr(self, "_dashboard_language", "fa") == "en" else "✦ آخرین خبرها") if self._dashboard_compact
            else _CHARACTER_LABELS.get(cid, f"{cid or 'شخصیت'} · فید خبری اختصاصی تعریف نشده")
        )
        self.region_row.setVisible(not self._dashboard_compact and cid == "mika")
        self.refresh_button.setEnabled(cid in CHARACTER_IDS)
        self._render_signature = None
        self.refresh_view()

    def open_for_character(self, character_id: str):
        """Show this character's authored feed and start its first collection pass."""
        self.set_character(character_id)
        cid = self._character_id
        if cid not in CHARACTER_IDS:
            return
        state = self._service.store.status(cid)
        refreshing = self._service.is_refreshing(cid)
        if not state.get("refreshed_at") and not refreshing:
            started = self._service.refresh_character_async(cid)
            if started:
                self.show_refreshing(cid)
        else:
            self.refresh_view()

    def _request_refresh(self):
        if self._character_id not in CHARACTER_IDS:
            return
        self.refresh_button.setEnabled(False)
        self.status_label.setText("در حال دریافت خبرها و روایت با صدای شخصیت…")
        self.refresh_requested.emit(self._character_id)

    def show_refreshing(self, character_id: str):
        if str(character_id) == self._character_id:
            self.status_label.setText("در حال بررسی منبع‌ها و نوشتن روایت اختصاصی…")
            self.refresh_button.setEnabled(False)

    def apply_location_suggestion(self, city: str, country: str, source: str, error: str):
        self.detect_button.setEnabled(True)
        region = self._settings.get("news_health_region") or {}
        if isinstance(region, dict) and region.get("confirmed") is True:
            return
        if city and country:
            self.region_edit.setText(f"{city}, {country}")
            source_label = "GPS دستگاه" if source == "device_gps" else "IP"
            self.region_status.setText(
                f"پیشنهاد {source_label}: {city}, {country} — برای فعال‌شدن هشدار محلی تأییدش کن."
            )
        elif error:
            self.region_status.setText("موقعیت خودکار پیدا نشد؛ شهر و کشور را دستی وارد کن.")

    def set_region_confirmed(self, city: str, country: str):
        region = self._settings.get("news_health_region")
        if not isinstance(region, dict):
            region = {}
        region.update({
            "city": city, "country": country, "confirmed": True,
            "source": "user_confirmed",
        })
        self._settings["news_health_region"] = region
        self.region_edit.setText(f"{city}, {country}")
        self.region_status.setText(f"موقعیت تأییدشده: {city}, {country}")

    def _toggle(self):
        """Switch between the three-card home strip and the complete vertical feed."""
        self.set_dashboard_compact(
            not self._dashboard_compact,
            language=getattr(self, "_dashboard_language", "fa"),
        )

    def _model_error(self, state: dict) -> str:
        error = str(state.get("last_error") or "").strip()
        if not error:
            return ""
        for part in error.split(";"):
            part = part.strip()
            if part.startswith("Post generation:"):
                return part.partition(":")[2].strip() or part
        return ""

    def refresh_view(self):
        cid = self._character_id
        if cid not in CHARACTER_IDS:
            self._set_cards([])
            self.status_label.setText("برای این شخصیت هنوز فید خبری تعریف نشده است.")
            return

        items = self._service.store.list_posts(cid, limit=12)
        state = self._service.store.status(cid)
        refreshing = self._service.is_refreshing(cid)
        # The last generation error belongs to the previous run. Do not keep
        # presenting it as the result while a fresh attempt is actively running.
        error = "" if refreshing else self._model_error(state)
        if refreshing:
            self.status_label.setText("در حال بررسی خبرها و نوشتن روایت…")
        else:
            count_text = f"{len(items)} روایت آماده"
            if state.get("refreshed_at"):
                try:
                    stamp = datetime.fromtimestamp(
                        float(state["refreshed_at"]), tz=timezone.utc
                    ).astimezone().strftime("%Y/%m/%d %H:%M")
                    count_text += f"  ·  آخرین بررسی: {stamp}"
                except (TypeError, ValueError, OverflowError, OSError):
                    pass
            if error:
                count_text += f"  ·  خطای روایت: {error}"
            elif state.get("last_error"):
                count_text += "  ·  بعضی منابع در دسترس نبودند"
            self.status_label.setText(count_text)

        self.refresh_button.setEnabled(not refreshing)
        signature = (
            cid,
            error,
            bool(refreshing),
            tuple(
                (
                    str(item.get("url") or ""),
                    str(item.get("title") or ""),
                    str(item.get("summary") or ""),
                    str(item.get("image_url") or ""),
                )
                for item in items
            ),
        )
        if signature == self._render_signature:
            return
        self._render_signature = signature
        self._set_cards(items)

        if not items:
            if error:
                self.empty_title.setText("شخصیت نتوانست خبرها را روایت کند")
                self.empty_body.setText(
                    f"خطای تولید روایت: {error}\nخبرهای دریافت‌شده محفوظ مانده‌اند؛ برای تلاش دوباره «به‌روزرسانی» را بزن."
                )
            elif refreshing:
                self.empty_title.setText("در حال آماده‌کردن روایت‌ها…")
                self.empty_body.setText("خبر خام نمایش داده نمی‌شود؛ به‌محض آماده‌شدن، روایت‌های خود شخصیت اینجا می‌آیند.")
            elif state.get("last_error"):
                self.empty_title.setText("دریافت خبر به مشکل خورد")
                self.empty_body.setText(
                    f"خطای دریافت: {str(state.get('last_error'))[:260]}\nبرای تلاش دوباره «به‌روزرسانی» را بزن."
                )
            else:
                self.empty_title.setText("هنوز روایتی آماده نشده")
                self.empty_body.setText(
                    "خبر خام به‌جای شخصیت نمایش داده نمی‌شود. برای دریافت و روایت خبرها، «به‌روزرسانی» را بزن."
                )

    def _refresh_card_widths(self):
        """Three cards per row, and exactly two rows (six stories) fill the visible feed; more stories scroll down."""
        if not hasattr(self, "cards_scroll") or not hasattr(self, "cards_layout"):
            return
        margins = self.cards_layout.contentsMargins()
        spacing = self.cards_layout.spacing()
        viewport = self.cards_scroll.viewport()
        count = len(self.cards_container.findChildren(_NewsCard))
        bar_width = SCROLLBAR_ROOM if count > 2 * CARDS_PER_ROW else 0         # room for the vertical bar only when it will show
        available_w = viewport.width() - margins.left() - margins.right() - 2 * spacing - bar_width
        available_h = viewport.height() - margins.top() - margins.bottom() - spacing
        if available_w <= 0:
            return
        if self._dashboard_compact:
            width = max(150, available_w // 3)
            height = max(84, available_h)
            cover = max(52, min(60, height - 16))
            for card in self.cards_container.findChildren(_NewsCard):
                card.setFixedSize(width, height)
                card.cover.setFixedSize(cover, cover)
        else:
            width = max(190, available_w // 3)
            height = max(250, available_h // 2)
            cover = max(70, min(190, int(height * 0.34)))
            for card in self.cards_container.findChildren(_NewsCard):
                card.setFixedSize(width, height)
                card.cover.setMinimumHeight(0)
                card.cover.setFixedHeight(cover)

    def resizeEvent(self, event):
        super().resizeEvent(event)
        QTimer.singleShot(0, self._refresh_card_widths)

    def _set_cards(self, items: list[dict]):
        while self.cards_layout.count():
            child = self.cards_layout.takeAt(0)
            widget = child.widget()
            if widget is not None:
                widget.setParent(None)
                widget.deleteLater()
        self._image_labels = {}
        if not items:
            self.feed_stack.setCurrentWidget(self.empty_state)
            return
        visible_items = items[:CARDS_PER_ROW] if self._dashboard_compact else items
        for index, item in enumerate(visible_items):
            card = _NewsCard(item, self, self.cards_container)
            self.cards_layout.addWidget(card, index // CARDS_PER_ROW, index % CARDS_PER_ROW)
        self.cards_scroll.install_drag_targets(self.cards_container)
        self.feed_stack.setCurrentWidget(self.cards_scroll)
        self.cards_container.updateGeometry()
        QTimer.singleShot(0, self._refresh_card_widths)

    def _register_image(self, article_url: str, image_url: str, label: _CoverImageLabel):
        if not article_url:
            label.set_cover(b"")
            return
        self._image_labels.setdefault(article_url, []).append(label)
        cached = self._image_cache.get(article_url)
        if cached is not None:
            self._image_cache.move_to_end(article_url)
            label.set_cover(cached)
            return
        if article_url in self._image_loading:
            label.setText("در حال دریافت تصویر…")
            return
        if not self._image_download_slots.acquire(blocking=False):
            label.setText("دریافت تصویر موقتاً شلوغ است؛ در نوبت بعدی دوباره تلاش می‌شود")
            return
        self._image_loading.add(article_url)
        try:
            Thread(
                target=self._download_cover,
                args=(article_url, image_url),
                name="kira-news-image",
                daemon=True,
            ).start()
        except Exception:
            self._image_loading.discard(article_url)
            self._image_download_slots.release()
            _LOGGER.exception("Could not start news cover download for %s", article_url)

    @staticmethod
    def _supported_image(data: bytes, content_type: str) -> bool:
        allowed_types = {
            "image/jpeg", "image/jpg", "image/png", "image/webp", "image/gif",
            "application/octet-stream", "binary/octet-stream",
        }
        if content_type not in allowed_types:
            return False
        # Trust the raster signature, not a publisher/CDN's MIME label. SVG and
        # other active formats are deliberately excluded.
        return (
            data.startswith(bytes.fromhex("ffd8ff"))
            or data.startswith(bytes.fromhex("89504e470d0a1a0a"))
            or data.startswith((b"GIF87a", b"GIF89a"))
            or (len(data) >= 12 and data[:4] == b"RIFF" and data[8:12] == b"WEBP")
        )

    def _download_cover(self, article_url: str, image_url: str):
        data = b""
        try:
            from ...webintel.netguard import fetch, safe_url

            target = image_url.strip()
            if not target:
                article = fetch(
                    safe_url(article_url), timeout=7, max_bytes=350_000,
                    max_redirects=2, total_timeout=10,
                )
                parser = _ImageMetaParser()
                parser.feed(article.body.decode("utf-8", errors="replace"))
                parser.close()
                candidate = next(
                    (
                        value for value in parser.candidates
                        if value and len(value) <= 1500
                    ),
                    "",
                )
                if candidate:
                    target = urljoin(article.final_url or article_url, candidate)
            if target:
                response = fetch(
                    safe_url(urljoin(article_url, target)),
                    timeout=8, max_bytes=1_500_000, max_redirects=2,
                    total_timeout=12, allow_images=True,
                )
                if self._supported_image(response.body, response.ctype):
                    data = response.body
        except Exception:
            data = b""
        try:
            self.image_ready.emit(article_url, data)
        except RuntimeError:
            pass
        finally:
            self._image_download_slots.release()

    def _apply_image(self, article_url: str, data: bytes):
        self._image_loading.discard(article_url)
        previous = self._image_cache.pop(article_url, None)
        if previous is not None:
            self._image_cache_bytes -= len(previous)
        if data:
            cached = bytes(data)
            self._image_cache[article_url] = cached
            self._image_cache_bytes += len(cached)
            while (
                len(self._image_cache) > MAX_CACHED_COVER_IMAGES
                or self._image_cache_bytes > MAX_CACHED_COVER_BYTES
            ):
                _old_url, evicted = self._image_cache.popitem(last=False)
                self._image_cache_bytes -= len(evicted)
        # Do not permanently cache a missing preview; a later refresh may
        # provide an RSS thumbnail or the publisher may become reachable.
        for label in self._image_labels.get(article_url, []):
            if label is not None:
                try:
                    label.set_cover(bytes(data or b""))
                except RuntimeError:
                    continue

    def rendered_text(self) -> str:
        """Plain-text view for accessibility and tests; contains only authored posts."""
        values = []
        for card in self.cards_container.findChildren(_NewsCard):
            values.extend(label.text() for label in card.findChildren(QLabel) if label.text())
        if self.feed_stack.currentWidget() == self.empty_state:
            values.extend((self.empty_title.text(), self.empty_body.text()))
        return "\n".join(values)

    def showEvent(self, event):
        super().showEvent(event)
        self.refresh_view()
        QTimer.singleShot(0, self._refresh_card_widths)

    def closeEvent(self, event):
        self._timer.stop()
        super().closeEvent(event)
