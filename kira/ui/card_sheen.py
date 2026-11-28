"""Depth for the chat skin cards, like the reference picture: a bright rim light along the top edge (the "bar" that makes a card look
raised), a soft dark-to-light violet wash, a dark lower edge, and for the chat card an acrylic look (tinted glass with a faint grain).

Each card gets one transparent child widget that is lowered behind the card's own content, so labels and buttons stay crisp and the
stylesheet keeps owning the card's background and border. Colours go through dash_theme so Ren and Mika keep their own hues.
"""
from __future__ import annotations

import random

from PySide6.QtCore import QEvent, QObject, QPointF, QRectF, Qt
from PySide6.QtGui import QBrush, QColor, QImage, QLinearGradient, QPainter, QPainterPath, QPixmap
from PySide6.QtWidgets import QWidget

from . import dash_theme

PANEL_NAMES = ("dashProfile", "dashPlaylist", "dashQuote", "statCard", "dashActions", "avatarCard")
ACRYLIC_NAMES = ("chatCard",)
SIDEBAR_NAME = "dashLeft"
_GRAIN: dict = {}


def _grain() -> QPixmap:
    """A small fixed noise tile (same every run): the fine grain of acrylic."""
    if "tile" not in _GRAIN:
        rng = random.Random(7)
        img = QImage(96, 96, QImage.Format_ARGB32)
        for y in range(96):
            for x in range(96):
                v = rng.randint(150, 255)
                img.setPixelColor(x, y, QColor(v, v, v, rng.randint(0, 14)))
        _GRAIN["tile"] = QPixmap.fromImage(img)
    return _GRAIN["tile"]


class CardSheen(QWidget):
    def __init__(self, card: QWidget, mode: str, radius: float):
        super().__init__(card)
        self.mode, self.radius = mode, radius
        self.setAttribute(Qt.WA_TransparentForMouseEvents)
        self.setAttribute(Qt.WA_NoSystemBackground)
        self.setProperty("dashSheen", True)
        card.installEventFilter(_Follow(self))
        self.setGeometry(card.rect())
        self.lower()

    def paintEvent(self, _event):
        w, h = float(self.width()), float(self.height())
        if w < 20 or h < 20:
            return
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        rect = QRectF(0.5, 0.5, w - 1, h - 1)
        clip = QPainterPath()
        clip.addRoundedRect(rect, self.radius, self.radius)
        p.setClipPath(clip)
        c = dash_theme.rgba
        wash = QLinearGradient(0, 0, 0, h)                     # dark violet on top, lighter violet toward the bottom
        if self.mode == "acrylic":
            wash.setColorAt(0.0, c(30, 18, 70, 56))
            wash.setColorAt(1.0, c(54, 32, 110, 44))
        else:
            wash.setColorAt(0.0, c(22, 12, 48, 120))
            wash.setColorAt(1.0, c(92, 58, 190, 70))
        p.fillRect(rect, QBrush(wash))
        if self.mode == "acrylic":
            sheen = QLinearGradient(0, 0, w, h * 0.7)          # glass reflection, top-left to the middle
            sheen.setColorAt(0.0, QColor(255, 255, 255, 20))
            sheen.setColorAt(0.5, QColor(255, 255, 255, 0))
            p.fillRect(rect, QBrush(sheen))
            p.setOpacity(0.9)
            p.fillRect(rect, QBrush(_grain()))
            p.setOpacity(1.0)
        glow = QLinearGradient(0, 0, 0, min(h, 46.0))          # soft light just under the rim
        glow.setColorAt(0.0, c(170, 130, 255, 52))
        glow.setColorAt(1.0, c(170, 130, 255, 0))
        p.fillRect(QRectF(0, 0, w, min(h, 46.0)), QBrush(glow))
        p.setClipping(False)
        rim = QLinearGradient(QPointF(self.radius, 0), QPointF(w - self.radius, 0))   # the raised "bar" along the top edge
        rim.setColorAt(0.0, c(196, 166, 255, 0))
        rim.setColorAt(0.2, c(196, 166, 255, 175))
        rim.setColorAt(0.8, c(196, 166, 255, 175))
        rim.setColorAt(1.0, c(196, 166, 255, 0))
        p.setPen(Qt.NoPen)
        p.setBrush(QBrush(rim))
        p.drawRoundedRect(QRectF(self.radius * 0.6, 1.0, w - self.radius * 1.2, 2.2), 1.1, 1.1)
        base = QLinearGradient(QPointF(self.radius, 0), QPointF(w - self.radius, 0))  # dark lower edge: the card sits on the page
        base.setColorAt(0.0, c(0, 0, 0, 0))
        base.setColorAt(0.5, c(0, 0, 0, 110))
        base.setColorAt(1.0, c(0, 0, 0, 0))
        p.setBrush(QBrush(base))
        p.drawRoundedRect(QRectF(self.radius * 0.6, h - 3.0, w - self.radius * 1.2, 2.0), 1.0, 1.0)
        p.end()


class _Follow(QObject):
    """Keeps the sheen the size of its card and behind the card's content."""
    def __init__(self, sheen: CardSheen):
        super().__init__(sheen)
        self.sheen = sheen

    def eventFilter(self, obj, event):
        if event.type() in (QEvent.Resize, QEvent.Show):
            self.sheen.setGeometry(obj.rect())
            self.sheen.lower()
        return False


def install(page: QWidget) -> int:
    """Add the sheen to every known card of the page (once). Returns how many cards were handled."""
    count = 0
    for name, mode, radius in [(n, "panel", 16.0) for n in PANEL_NAMES] + [(n, "acrylic", 20.0) for n in ACRYLIC_NAMES] + [(SIDEBAR_NAME, "panel", 20.0)]:
        for card in page.findChildren(QWidget, name):
            if card.property("dashSheenOn"):
                continue
            card.setProperty("dashSheenOn", True)
            if name == SIDEBAR_NAME:
                card.setAttribute(Qt.WA_StyledBackground, True)
            radius_now = 20.0 if name in ("avatarCard", SIDEBAR_NAME) else radius
            CardSheen(card, mode, radius_now)
            count += 1
    return count
