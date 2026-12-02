import base64

from pathlib import Path

from PySide6.QtCore import Qt, Signal, QThread, QBuffer, QIODevice, QTimer, QEasingCurve, QPropertyAnimation, QRectF
from PySide6.QtGui import (QGuiApplication, QPixmap, QFontMetrics, QKeySequence, QShortcut, QPainter,
                           QColor, QPen, QBrush, QPainterPath)
from PySide6.QtWidgets import (QWidget, QVBoxLayout, QHBoxLayout, QTextBrowser, QPushButton, QFrame, QToolButton, QLabel,
                               QFileDialog)
from . import attachments as att
from .face import AvatarView
from .chat_render import message_html
from .ui_widgets import ChatInput
from .pet import PetController
from .ui import dash_theme

RATIO = 1536 / 1024 * 1.02
KIRA_OVERLAY_PORTRAIT = Path(__file__).resolve().parent.parent / "assets" / "characters" / "kira_overlay_portrait.png"


class CompanionPortraitView(AvatarView):
    """Static neon profile portrait for Kira; other characters keep their existing animated artwork."""

    def __init__(self, animator, parent=None, draggable=False):
        super().__init__(animator, parent=parent, draggable=draggable)
        self._portrait = QPixmap(str(KIRA_OVERLAY_PORTRAIT))

    @property
    def portrait_mode(self):
        return bool(self.anim.kira_art_active and not self._portrait.isNull())

    def refresh_art_mode(self):
        """Only animated character artwork needs to keep the full-rate avatar timer active."""
        if self.portrait_mode:
            self.anim._avatar_views.discard(self)
            self.anim.refresh_animation_rate()
        else:
            self.anim.register_view(self)

    def showEvent(self, event):
        super().showEvent(event)
        self.refresh_art_mode()

    def paintEvent(self, event):
        if not self.portrait_mode:
            super().paintEvent(event)
            return

        side = min(self.width(), self.height())
        if side <= 0:
            return
        margin = max(7.0, side * 0.075)                      # room for the bloom inside the transparent window
        photo = QRectF((self.width() - side) / 2 + margin, (self.height() - side) / 2 + margin,
                       side - 2 * margin, side - 2 * margin)
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setRenderHint(QPainter.SmoothPixmapTransform)

        image_path = QPainterPath()
        image_path.addEllipse(photo)
        p.save()
        p.setClipPath(image_path)
        src_side = min(self._portrait.width(), self._portrait.height())
        src = QRectF(
            (self._portrait.width() - src_side) / 2,
            (self._portrait.height() - src_side) / 2,
            src_side,
            src_side,
        )
        p.drawPixmap(photo, self._portrait, src)
        p.restore()

        # Same soft neon tube as the "Kira's Mood" wave: a wide smooth bloom (light adds up), a halo and a thin bright core.
        base = QColor(dash_theme.second("#a78bfa"))
        k = margin / 14.0                                    # the wave's bloom is 28 px wide; shrink it to fit the small ring
        ring = photo.adjusted(1, 1, -1, -1)
        steps = 22
        p.setBrush(Qt.NoBrush)
        p.setCompositionMode(QPainter.CompositionMode_Plus)
        for index in range(steps):
            fall = index / (steps - 1)
            bloom = QColor(base)
            bloom.setAlpha(int(5 + 20 * fall ** 1.8))
            p.setPen(QPen(bloom, (28.0 - 25.0 * fall) * k))
            p.drawEllipse(ring)
        p.setCompositionMode(QPainter.CompositionMode_SourceOver)
        halo = QColor(base).lighter(118)
        halo.setAlpha(170)
        p.setPen(QPen(halo, 2.0))
        p.drawEllipse(ring)
        core = QColor(base).lighter(165)
        p.setPen(QPen(core, 0.9))
        p.drawEllipse(ring)
        p.end()

    def mouseReleaseEvent(self, event):
        if self._press is not None:
            pet = self._pet()
            moved = pet.release() if pet is not None else self._moved
            if not moved:
                self.clicked.emit("face")
        self._press = None




class CompanionWindow(QWidget):
    """Floating Kira. Drag = move, wheel = resize, right-click = hide."""
    visibility = Signal(bool)
    geometry_changed = Signal()
    chat_requested = Signal()

    def __init__(self, animator):
        super().__init__(None, Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
                         | Qt.NoDropShadowWindowHint)
        self.setWindowTitle("Kira Companion")
        self.setAttribute(Qt.WA_TranslucentBackground, True)   # no background at all
        self.ratio = 1.0 if animator.kira_art_active else RATIO
        self._normal_height = 620
        self._portrait_height = 128                          # avatar square; the pencil sits in a row under it
        self.view = CompanionPortraitView(animator, draggable=True)
        animator.art_changed.connect(self.apply_art)
        self.clicked = self.view.clicked
        self._layout = QVBoxLayout(self)
        self._layout.setContentsMargins(0, 0, 0, 0)
        self._layout.addWidget(self.view)
        self.chat_button = QToolButton(self.view)
        self.chat_button.setText("✎")
        self.chat_button.setToolTip("باز کردن گفت‌وگو")
        self.chat_button.setAccessibleName("باز کردن گفت‌وگو")
        self.chat_button.setCursor(Qt.PointingHandCursor)
        self.chat_button.setFixedSize(26, 26)
        self.chat_button.setStyleSheet(
            "QToolButton{background:rgba(18,10,38,190);color:#c4b5fd;"
            "border:1px solid #6d4bc2;border-radius:13px;"
            "font-size:13pt;font-weight:600;padding:0;}"
            "QToolButton:hover{background:rgba(139,92,246,56);color:white;"
            "border:1px solid #c4b5fd;}"
        )
        self.chat_button.clicked.connect(self.chat_requested.emit)
        self.chat_button.raise_()
        self.pet = PetController(self, animator)
        self.set_height(self._portrait_height if self.view.portrait_mode else self._normal_height)

    def wheelEvent(self, event):
        step = 1.08 if event.angleDelta().y() > 0 else 1 / 1.08
        self.set_height((self._portrait_height if self.view.portrait_mode else self.height()) * step)
        event.accept()

    def set_on_top(self, on):
        flags = Qt.Tool | Qt.FramelessWindowHint | Qt.NoDropShadowWindowHint
        if on:
            flags |= Qt.WindowStaysOnTopHint
        was = self.isVisible()
        self.setWindowFlags(flags)
        if was:
            self.show()

    def apply_art(self):
        """Switch only Kira to the static profile portrait; preserve other characters' existing artwork."""
        self.view.refresh_art_mode()
        if self.view.portrait_mode:
            self.ratio = 1.0
            self.set_height(self._portrait_height)
        else:
            ratio = self.view.anim.window_ratio
            self.ratio = ratio if ratio else RATIO
            self.set_height(self._normal_height)

    def set_height(self, h):
        if self.view.portrait_mode:
            self._portrait_height = int(max(96, min(170, h)))
            side = self._portrait_height
            self._layout.setContentsMargins(0, 0, 0, 0)
            self.resize(side, side)
            return
        self._layout.setContentsMargins(0, 0, 0, 0)
        self._normal_height = int(max(300, min(1100, h)))
        height = self._normal_height
        self.resize(int(height / self.ratio), height)

    def showEvent(self, e):
        self.visibility.emit(True)

    def hideEvent(self, e):
        self.visibility.emit(False)

    def moveEvent(self, e):
        super().moveEvent(e)
        self.geometry_changed.emit()

    def resizeEvent(self, e):
        super().resizeEvent(e)
        margin = 6
        if self.view.portrait_mode:                          # pencil sits inside the lower edge of the circular portrait
            x = max(0, (self.view.width() - self.chat_button.width()) // 2)
            y = max(0, self.view.height() - self.chat_button.height() - 17)
        else:
            x = max(margin, self.width() - self.chat_button.width() - margin)
            y = max(margin, self.height() - self.chat_button.height() - margin)
        self.chat_button.move(x, y)
        self.chat_button.raise_()
        self.geometry_changed.emit()


class _BubbleLoader(QThread):
    """Reads the chosen files off the GUI thread: loaded(index, attachment) / failed(index, message)."""
    loaded = Signal(int, dict)
    failed = Signal(int, str)

    def __init__(self, paths):
        super().__init__()
        self.paths = list(paths)

    def run(self):
        for i, path in enumerate(self.paths):
            try:
                self.loaded.emit(i, att.load_attachment(path))
            except (att.AttachmentError, OSError) as exc:
                self.failed.emit(i, str(exc))


class _Chip(QFrame):
    """Small attachment chip above the input of the tray chat: thumbnail (or 📎), shortened name, remove button."""
    removeRequested = Signal(object)
    THUMB = 26

    def __init__(self, name):
        super().__init__()
        self.setObjectName("attChip")
        self.name, self.att, self.deleted = str(name), None, False
        row = QHBoxLayout(self)
        row.setContentsMargins(4, 2, 2, 2)
        row.setSpacing(4)
        self.thumb = QLabel("⏳")
        self.thumb.setFixedSize(self.THUMB, self.THUMB)
        self.thumb.setAlignment(Qt.AlignCenter)
        self.label = QLabel(QFontMetrics(self.font()).elidedText(self.name, Qt.ElideMiddle, 90))
        self.label.setToolTip(self.name)
        self.close_btn = QToolButton()
        self.close_btn.setObjectName("attClose")
        self.close_btn.setText("✕")
        self.close_btn.setCursor(Qt.PointingHandCursor)
        self.close_btn.clicked.connect(lambda: self.removeRequested.emit(self))
        for w in (self.thumb, self.label, self.close_btn):
            row.addWidget(w)

    def set_attachment(self, attachment):
        self.att = attachment
        pm = QPixmap()
        if attachment.get("kind") == "image" and pm.loadFromData(base64.b64decode(attachment["b64"])):
            self.thumb.setText("")
            self.thumb.setPixmap(pm.scaled(self.THUMB, self.THUMB, Qt.KeepAspectRatio, Qt.SmoothTransformation))
        else:
            self.thumb.setText("📎")


# The main window's look (glassy dark violet, neon borders, same bubble colours); dash_theme.css() recolours it per character.
_BUBBLE_CSS = (
    "#bubblePanel{background:rgba(18,10,38,150);border:1px solid #6d4bc2;border-radius:20px;}"
    "QTextBrowser{background:transparent;border:none;color:#f1ecff;}"
    "QPlainTextEdit{background:rgba(18,10,38,190);border:1px solid #6d4bc2;border-radius:14px;"
    "padding:5px 9px;color:#f1ecff;font-size:10pt;}"
    "QPushButton{background:rgba(139,92,246,36);color:#f1ecff;border:2px solid #9b7aff;border-radius:14px;padding:5px 12px;font-size:9pt;}"
    "QPushButton:hover{background:rgba(139,92,246,56);border-color:#c4b5fd;}"
    "QToolButton{background:transparent;color:#cbbcff;border:none;border-radius:12px;padding:5px 8px;}"
    "QToolButton:hover{background:rgba(139,92,246,40);}"
    "QToolButton:checked{background:#3b2380;color:#ffffff;}"
    "#attChip{background:#150c2e;border:1px solid #2a1a52;border-radius:12px;}"
    "#attChip QLabel{color:#cbbcff;}"
    "#attClose{background:transparent;color:#cbbcff;padding:2px 4px;}"
    "#bubbleErr{color:#ffb86b;}"
    "QScrollBar:vertical{background:transparent;width:6px;margin:2px;}"
    "QScrollBar::handle:vertical{background:#3b2380;border-radius:3px;min-height:24px;}"
    "QScrollBar::add-line:vertical,QScrollBar::sub-line:vertical{height:0;}"
)


class CompanionBubble(QWidget):
    """Small chat panel that sits beside the floating Kira while the main window is in the system tray.
    It mirrors the conversation (last few messages, live while she types) and has its own input line.
    Like the main window it takes pictures and files (📎 button, drag & drop, Ctrl+V) and has the 🔎 image-search switch."""
    submitted = Signal(str, list)              # text, [attachment dicts] (empty list when nothing is attached)
    imageSearchToggled = Signal(bool)
    eyeVisionToggled = Signal(bool)
    KEEP = 6

    def __init__(self):
        super().__init__(None, Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.NoDropShadowWindowHint)
        self.setWindowTitle("Kira Chat")
        self.setAttribute(Qt.WA_TranslucentBackground, True)
        self.setAcceptDrops(True)
        self.items = []                    # [(kind, name, text)]
        self.session_id = None              # character conversation currently mirrored
        self.live = None                   # (name, text) while a reply streams
        self.ui_dir = "rtl"
        self._chips = []                   # attachment chips waiting for the next message
        self._seq = 0
        self._loader = None
        self._load_chips = []
        self._composer_open = False
        self._preview_companion = None
        self._preview_timer = QTimer(self)
        self._preview_timer.setSingleShot(True)
        self._preview_timer.timeout.connect(self.hide_preview)
        self._fade_animation = QPropertyAnimation(self, b"windowOpacity", self)
        self._fade_animation.setDuration(450)
        self._fade_animation.setEasingCurve(QEasingCurve.OutCubic)
        self._fade_animation.finished.connect(self._finish_preview_fade)
        self._escape_shortcut = QShortcut(QKeySequence(Qt.Key_Escape), self)
        self._escape_shortcut.setContext(Qt.WidgetWithChildrenShortcut)
        self._escape_shortcut.activated.connect(self.close_composer)
        panel = QFrame(self)
        panel.setObjectName("bubblePanel")
        self._panel = panel
        self.apply_skin()
        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.addWidget(panel)
        lay = QVBoxLayout(panel)
        lay.setContentsMargins(10, 10, 10, 10)
        self.view = QTextBrowser()
        self.view.setOpenExternalLinks(True)
        self.view.setAcceptDrops(False)                      # a file dropped on the history goes to the panel, not into the text
        self.view.viewport().setAcceptDrops(False)
        lay.addWidget(self.view, 1)
        self.strip = QFrame()                                # chips of the files chosen for the next message
        self.strip_row = QHBoxLayout(self.strip)
        self.strip_row.setContentsMargins(0, 0, 0, 0)
        self.strip_row.setSpacing(4)
        self.strip_row.addStretch(1)
        self.strip.hide()
        lay.addWidget(self.strip)
        self.err = QLabel()
        self.err.setObjectName("bubbleErr")
        self.err.setWordWrap(True)
        self.err.hide()
        lay.addWidget(self.err)
        row = QHBoxLayout()
        self.attach_btn = QToolButton()
        self.attach_btn.setText("📎")
        self.attach_btn.setToolTip("پیوست عکس یا فایل (فایل را روی این پنجره بکش یا عکس را Ctrl+V کن)")
        self.attach_btn.setCursor(Qt.PointingHandCursor)
        self.attach_btn.setFocusPolicy(Qt.NoFocus)
        self.attach_btn.clicked.connect(self.pick_files)
        self.eye_btn = QToolButton()
        dash_theme.set_icon(self.eye_btn, "eye", 18, normal="#cbbcff", hover="#ffffff", checked="#ffffff")
        self.eye_btn.setStyleSheet("QToolButton{padding:0;}")
        self.eye_btn.setToolTip("Eye Vision — روشن/خاموش کردن دید محیط")
        self.eye_btn.setCheckable(True)
        self.eye_btn.setCursor(Qt.PointingHandCursor)
        self.eye_btn.setFocusPolicy(Qt.NoFocus)
        self.eye_btn.setFixedSize(24, 24)
        self.eye_btn.toggled.connect(self.eyeVisionToggled.emit)
        self.img_btn = QToolButton()
        self.img_btn.setText("🔎")
        self.img_btn.setCheckable(True)
        self.img_btn.setCursor(Qt.PointingHandCursor)
        self.img_btn.setFocusPolicy(Qt.NoFocus)
        self.img_btn.toggled.connect(self._image_toggled)
        self._update_img_tip()
        self.edit = ChatInput()
        self.edit.setPlaceholderText("با کیرا حرف بزن…")
        self.send = QPushButton("ارسال")
        row.addWidget(self.attach_btn)
        row.addWidget(self.img_btn)
        row.addWidget(self.eye_btn)
        row.addWidget(self.edit, 1)
        row.addWidget(self.send)
        lay.addLayout(row)
        self._composer_widgets = (self.strip, self.err, self.attach_btn, self.img_btn, self.eye_btn, self.edit, self.send)
        self._set_composer_visible(False)
        self.edit.returnPressed.connect(self._submit)
        self.edit.filesDropped.connect(self.add_paths)
        self.edit.imagePasted.connect(self.add_pasted_image)
        self.send.clicked.connect(self._submit)
        self.resize(360, 250)

    def apply_skin(self):
        """Dress the panel like the main window, in the active character's colours."""
        self._panel.setStyleSheet(dash_theme.css(_BUBBLE_CSS))

    def _message(self, kind, name, text):
        colours = {
            "user": {"bubble": "#1f1445", "name": "#cbbcff", "text": "#f1ecff"},
            "assistant": {"bubble": "#171034", "name": "#b9a3f5", "text": "#f1ecff"},
        }.get(kind)
        if colours:
            colours = {key: dash_theme.tone(value) for key, value in colours.items()}
        return message_html(kind, name, text, self.ui_dir, colours=colours)

    # ---- image-search switch (shared with the main window) ----
    def _update_img_tip(self):
        on = self.img_btn.isChecked()
        self.img_btn.setToolTip("جست‌وجوی تصویری: " + ("روشن — عکسی که می‌فرستی در وب (Gemini / Tavily / DuckDuckGo) جست‌وجو می‌شود تا معلوم شود چیست."
                                                       if on else "خاموش — عکس فقط به مدل داده می‌شود (می‌توانی یک پیام را با /img شروع کنی)."))

    def _image_toggled(self, on):
        self._update_img_tip()
        self.imageSearchToggled.emit(bool(on))

    def set_image_search(self, on):
        """Follow the setting changed elsewhere without emitting the signal again."""
        self.img_btn.blockSignals(True)
        self.img_btn.setChecked(bool(on))
        self.img_btn.blockSignals(False)
        self._update_img_tip()

    def set_eye_vision(self, on):
        """Mirror Eye Mode state from the main window without emitting a second toggle."""
        self.eye_btn.blockSignals(True)
        self.eye_btn.setChecked(bool(on))
        self.eye_btn.blockSignals(False)

    # ---- attachments ----
    def show_error(self, message):
        self.err.setText(("✕ " + message) if message else "")
        self.err.setVisible(bool(message))

    def loading(self):
        return self._loader is not None and self._loader.isRunning()

    def pending_attachments(self):
        return [c.att for c in self._chips if c.att]

    def _add_chip(self, chip):
        chip.removeRequested.connect(self.remove_chip)
        self._chips.append(chip)
        self.strip_row.insertWidget(self.strip_row.count() - 1, chip)
        self.strip.show()

    def remove_chip(self, chip):
        chip.deleted = True
        if chip in self._chips:
            self._chips.remove(chip)
        self.strip_row.removeWidget(chip)
        chip.setParent(None)
        chip.deleteLater()
        self.strip.setVisible(bool(self._chips))

    def clear_attachments(self):
        for chip in list(self._chips):
            self.remove_chip(chip)
        self.show_error("")

    def pick_files(self):
        exts = " ".join("*" + e for e in sorted(att.IMAGE_TYPES))
        paths, _ = QFileDialog.getOpenFileNames(
            self, "انتخاب عکس یا فایل", "",
            f"عکس و فایل‌های پشتیبانی‌شده ({exts} *.txt *.md *.json *.csv *.log *.py *.js *.html *.xml *.yaml *.yml *.ini *.docx *.pdf);;همه‌ی فایل‌ها (*)")
        if paths:
            self.add_paths(paths)

    def add_paths(self, paths):
        if self.loading():
            self.show_error("صبر کن؛ ضمیمه‌های قبلی هنوز در حال بارگذاری‌اند.")
            return
        paths = list(paths)
        room = att.MAX_FILES - len(self._chips)
        self.show_error(f"حداکثر {att.MAX_FILES} ضمیمه برای هر پیام." if len(paths) > room else "")
        paths = paths[:max(0, room)]
        if not paths:
            return
        import os
        self._load_chips = []
        for path in paths:
            chip = _Chip(os.path.basename(path) or path)
            self._load_chips.append(chip)
            self._add_chip(chip)
        self._loader = _BubbleLoader(paths)
        self._loader.loaded.connect(self._on_loaded)
        self._loader.failed.connect(self._on_failed)
        self._loader.start()

    def _on_loaded(self, index, attachment):
        chip = self._load_chips[index] if index < len(self._load_chips) else None
        if chip is not None and not chip.deleted:
            chip.set_attachment(attachment)

    def _on_failed(self, index, message):
        chip = self._load_chips[index] if index < len(self._load_chips) else None
        if chip is not None and not chip.deleted:
            self.remove_chip(chip)
        self.show_error(message)

    def add_pasted_image(self, image):
        try:
            if len(self._chips) >= att.MAX_FILES:
                raise att.AttachmentError(f"حداکثر {att.MAX_FILES} ضمیمه برای هر پیام.")
            buf = QBuffer()
            buf.open(QIODevice.WriteOnly)
            image.save(buf, "PNG")
            self._seq += 1
            attachment = att.image_attachment(bytes(buf.data()), f"tray-clipboard-{self._seq}.png")
        except (att.AttachmentError, AttributeError) as exc:
            self.show_error(str(exc))
            return
        chip = _Chip(attachment["name"])
        chip.set_attachment(attachment)
        self._add_chip(chip)
        self.show_error("")

    def dragEnterEvent(self, event):
        if event.mimeData().hasUrls():
            event.acceptProposedAction()

    def dropEvent(self, event):
        paths = [u.toLocalFile() for u in event.mimeData().urls() if u.isLocalFile()]
        if paths:
            self.add_paths(paths)
            event.acceptProposedAction()

    def _set_composer_visible(self, visible):
        visible = bool(visible)
        self.strip.setVisible(visible and bool(self._chips))
        self.err.setVisible(visible and bool(self.err.text()))
        for widget in (self.attach_btn, self.img_btn, self.edit, self.send):
            widget.setVisible(visible)

    def _cancel_preview_fade(self):
        self._fade_animation.stop()
        self.setWindowOpacity(1.0)

    def _finish_preview_fade(self):
        if not self._composer_open:
            self.hide()
            self.setWindowOpacity(1.0)

    def open_composer(self, companion=None):
        """Open the full composer from the small pencil button beside the avatar."""
        if companion is not None:
            self._preview_companion = companion
        self._composer_open = True
        self._preview_timer.stop()
        self._cancel_preview_fade()
        self._set_composer_visible(True)
        self._render()
        self.view.show()
        if companion is not None:
            self.place_beside(companion)
        self.show()
        self.raise_()
        self.edit.setFocus(Qt.OtherFocusReason)

    def close_composer(self):
        """Close the composer with Escape and return to the timed latest-message preview."""
        if not self._composer_open:
            return
        self._composer_open = False
        self._set_composer_visible(False)
        self._render()
        if self._preview_companion is not None and (self.items or (self.live and self.live[1].strip())):
            self.show_preview(self._preview_companion)
        else:
            self.hide()

    def show_preview(self, companion=None):
        """Show only the newest chat item, then return to the avatar after ten seconds."""
        if self._composer_open:
            return
        if not self.items and not (self.live and self.live[1].strip()):
            self._cancel_preview_fade()
            self.hide()
            return
        self._cancel_preview_fade()
        if companion is not None:
            self._preview_companion = companion
        companion = companion or self._preview_companion
        self._set_composer_visible(False)
        self.view.show()
        if companion is not None:
            self.place_beside(companion)
        else:
            self.resize(360, 88)
        self.show()
        self.raise_()
        self._preview_timer.start(10000)

    def hide_preview(self):
        if self._composer_open or not self.isVisible():
            return
        self._fade_animation.stop()
        self._fade_animation.setStartValue(self.windowOpacity())
        self._fade_animation.setEndValue(0.0)
        self._fade_animation.start()

    def disable_preview(self):
        """Stop tray previews while the main chat window is visible."""
        self._preview_timer.stop()
        self._cancel_preview_fade()
        self._preview_companion = None
        self._composer_open = False
        self._set_composer_visible(False)
        self.hide()

    def _submit(self):
        if self.loading():
            self.show_error("ضمیمه‌ها هنوز در حال بارگذاری‌اند؛ چند لحظه صبر کن.")
            return
        text = self.edit.text().strip()
        files = self.pending_attachments()
        if text or files:
            self.edit.clear()
            self.clear_attachments()
            self._composer_open = False
            self._set_composer_visible(False)
            self._render()
            self.submitted.emit(text, files)
            self.show_preview()

    def _render(self):
        visible_items = self.items[-1:] if not self._composer_open else self.items
        html = "".join(self._message(k, n, t) for k, n, t in visible_items)
        if self.live and self.live[1].strip():
            html += self._message("assistant", self.live[0], self.live[1])
        self.view.setHtml(html)
        bar = self.view.verticalScrollBar()
        bar.setValue(bar.maximum())

    def replace_history(self, items, ui_dir="rtl", session_id=None):
        """Replace the mirrored transcript when the active character/session changes."""
        self.ui_dir = ui_dir
        self.items = [
            (kind, name, str(text))
            for kind, name, text in items
            if kind in ("user", "assistant", "error") and str(text).strip()
        ][-self.KEEP:]
        self.session_id = session_id
        self.live = None
        self.apply_skin()                                    # the character may have changed
        self._render()

    def push(self, kind, name, text, ui_dir="rtl"):
        if kind not in ("user", "assistant", "error") or not str(text).strip():
            return
        self.ui_dir = ui_dir
        self.items = (self.items + [(kind, name, str(text))])[-self.KEEP:]
        self.live = None
        self._render()
        if not self._composer_open and self._preview_companion is not None:
            self.show_preview(self._preview_companion)

    def set_live(self, name, text, ui_dir="rtl"):
        self.ui_dir = ui_dir
        self.live = (name, text)
        self._render()

    def commit_live(self):
        if self.live and self.live[1].strip():
            self.items = (self.items + [("assistant", self.live[0], self.live[1])])[-self.KEEP:]
        self.live = None
        self._render()
        if not self._composer_open and self._preview_companion is not None:
            self.show_preview(self._preview_companion)

    def follow_companion(self, companion):
        """Keep the visible preview/composer anchored to the companion as she moves."""
        if self.isVisible() and self._preview_companion is companion:
            self.place_beside(companion)

    def place_beside(self, companion):
        """Prefer the left side, switch right when needed, and keep the bubble inside the same screen."""
        g = companion.frameGeometry()
        screen = (QGuiApplication.screenAt(g.center()) or QGuiApplication.primaryScreen()).availableGeometry()
        height = 250 if self._composer_open else 88
        h = min(height, max(1, screen.height() - 20))
        self.resize(min(360, max(1, screen.width() - 20)), h)
        left_x = g.left() - self.width() - 6
        right_x = g.right() + 6
        if left_x >= screen.left():
            x = left_x
        elif right_x + self.width() - 1 <= screen.right():
            x = right_x
        else:
            x = min(max(screen.left(), left_x), screen.right() - self.width() + 1)
        y = min(max(screen.top(), g.bottom() - h), screen.bottom() - h + 1)
        self.move(x, y)
