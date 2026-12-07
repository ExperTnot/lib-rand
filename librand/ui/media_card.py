"""A media card: thumbnail with the title overlaid, a type/size badge and a ⋯ button.

The card paints everything itself (one widget per card, no child widgets), the same
design as the web app's cards. Selection is a ring drawn in the RING px margin around
the thumbnail, so views place cards RING px larger on each side than the thumbnail.
"""

import logging
import math
import sys
import uuid
import weakref
from pathlib import Path

from PySide6.QtCore import QMimeData, QPoint, QPointF, QRectF, QSize, Qt, QTimer, QUrl, Signal
from PySide6.QtGui import (
    QColor,
    QDrag,
    QFont,
    QFontMetrics,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPixmap,
)
from PySide6.QtWidgets import QApplication, QWidget

from .. import icons, theme
from ..thumbs import placeholder_image
from ..winshell import start_file_drag
from .elided_label import wrap_elided

logger = logging.getLogger(__name__)

RING = 3                 # selection ring margin around the thumbnail
RADIUS = 8
DRAG_PIXMAP_WIDTH = 160
PLACEHOLDER_SIZE = (384, 216)
SMOOTH_DELAY_MS = 120
SIZE_UNIT = 1000.0
SIZE_DECIMALS_LIMIT = 100
MIN_PAINT = 2
SMALL_CARD = 200         # below: one title line, no folder, no size in the badge
TINY_CARD = 130          # below: no badge, smaller ⋯
COVER_TOLERANCE = 0.02   # image and box ratios this close: fill (cover) instead of letterbox


def file_mime_data(path):
    """Standard file payload for drag & drop and clipboard copies."""
    mime = QMimeData()
    mime.setUrls([QUrl.fromLocalFile(path)])
    mime.setText(path)
    return mime


def human_size(num):
    value = float(max(0, num))
    for unit in ("B", "KB", "MB", "GB"):
        if value < SIZE_UNIT or unit == "GB":
            if unit == "B":
                return f"{int(value)} B"
            decimals = 1 if value < SIZE_DECIMALS_LIMIT else 0
            return f"{value:.{decimals}f} {unit}"
        value /= SIZE_UNIT
    return f"{value:.0f} GB"


def card_meta(item):
    ext = Path(item.path).suffix.lstrip(".").upper()
    size = human_size(item.size)
    return f"{ext} · {size}" if ext else size


class _ResizeGate:
    """Shared "window is being resized" flag: fast scaling now, one smooth pass afterwards."""

    def __init__(self):
        self.active = False
        self._pending = weakref.WeakSet()
        self._timer = QTimer()
        self._timer.setSingleShot(True)
        self._timer.setInterval(SMOOTH_DELAY_MS)
        self._timer.timeout.connect(self._settle)

    def touch(self):
        self.active = True
        self._timer.start()

    def defer(self, view):
        self._pending.add(view)

    def _settle(self):
        self.active = False
        views = list(self._pending)
        self._pending.clear()
        for view in views:
            view.update()


_gate = []


def resize_gate():
    if not _gate:
        _gate.append(_ResizeGate())
    return _gate[0]


def _font(base, px, weight=QFont.Weight.Normal):
    f = QFont(base)
    f.setPixelSize(px)
    f.setWeight(weight)
    return f


class MediaCard(QWidget):
    activated = Signal(object)
    menu_requested = Signal(object, object)
    picked = Signal(object)

    def __init__(self, parent=None):
        super().__init__(parent)
        self.item = None
        self.token = uuid.uuid4().hex
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setMouseTracking(True)
        self.setAttribute(Qt.WidgetAttribute.WA_OpaquePaintEvent, False)
        self._folder = ""
        self._fit = "cover"
        self._image = None
        self._has_real = False
        self._pm = None
        self._pm_key = None
        self._pm_fast = False
        self._details = "hover"
        self._hover = False
        self._more_hover = False
        self._marked = False
        self._press_pos = None
        self._ext = ""
        self._size = ""
        self._text_key = None
        self._text = ("", "")

    # ------------------------------------------------------------------ content

    def set_item(self, item, folder=""):
        """Re-target this (pooled) card at a new item; always issues a fresh thumbnail token."""
        self.item = item
        self.token = uuid.uuid4().hex
        self._press_pos = None
        self._folder = folder
        self._ext = Path(item.path).suffix.lstrip(".").upper()
        self._size = human_size(item.size)
        self._text_key = None
        placeholder = placeholder_image(item.kind, item.path, QSize(*PLACEHOLDER_SIZE))
        self.set_image(placeholder, real=False)
        self.setToolTip(
            f"{item.title}\n{item.path}\n{card_meta(item)}\n"
            "Double-click to play · drag into a player"
        )
        self.set_marked(False)

    def set_image(self, image, real=True):
        self._image = image
        self._has_real = bool(real and image is not None)
        self._pm_key = None
        self.update()

    def has_image(self):
        return self._has_real

    def set_fit(self, fit):
        """"cover" fills the box (grid); "auto" letterboxes when the ratios differ (feed)."""
        if fit != self._fit:
            self._fit = fit
            self._pm_key = None
            self.update()

    def set_details_mode(self, mode):
        self._details = mode if mode in ("hover", "always", "never") else "hover"
        self.update()

    def set_marked(self, marked):
        marked = bool(marked)
        if marked != self._marked:
            self._marked = marked
            self.update()

    def is_marked(self):
        return self._marked

    def current_pixmap(self):
        return self._pm

    # ----------------------------------------------------------------- geometry

    def _box(self):
        return QRectF(self.rect()).adjusted(RING, RING, -RING, -RING)

    def _more_rect(self):
        box = self._box()
        size = 24 if box.width() < TINY_CARD else 28
        return QRectF(box.right() - 4 - size, box.top() + 4, size, size)

    def _show_more(self):
        return self._hover or self._marked

    def _show_badge(self):
        if self._box().width() < TINY_CARD or self._details == "never":
            return False
        return self._details == "always" or self._hover or self._marked

    # ------------------------------------------------------------------- paint

    def resizeEvent(self, event):
        super().resizeEvent(event)
        resize_gate().touch()

    def _build_pixmap(self, dpr, fast, box):
        img = self._image
        tw = max(1, math.ceil(box.width() * dpr))
        th = max(1, math.ceil(box.height() * dpr))
        iw, ih = img.width(), img.height()
        if iw <= 0 or ih <= 0:
            return None
        mode = (Qt.TransformationMode.FastTransformation if fast
                else Qt.TransformationMode.SmoothTransformation)
        letterbox = (self._fit == "auto" and self._has_real
                     and abs((iw / ih) / (tw / th) - 1) > COVER_TOLERANCE)
        if letterbox:
            scaled = img.scaled(tw, th, Qt.AspectRatioMode.KeepAspectRatio, mode)
        else:
            scaled = img.scaled(tw, th, Qt.AspectRatioMode.KeepAspectRatioByExpanding, mode)
            x = max(0, (scaled.width() - tw) // 2)
            y = max(0, (scaled.height() - th) // 2)
            scaled = scaled.copy(x, y, tw, th)
        pm = QPixmap.fromImage(scaled)
        pm.setDevicePixelRatio(dpr)
        return pm

    def paintEvent(self, _event):
        box = self._box()
        if self.item is None or box.width() < MIN_PAINT or box.height() < MIN_PAINT:
            return
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform)
        if self._marked:
            soft = theme.color("accentSoft")
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(soft)
            p.drawRoundedRect(QRectF(self.rect()), RADIUS + RING, RADIUS + RING)
            p.setBrush(theme.color("accent"))
            p.drawRoundedRect(box.adjusted(-2, -2, 2, 2), RADIUS + 2, RADIUS + 2)
        clip = QPainterPath()
        clip.addRoundedRect(box, RADIUS, RADIUS)
        p.setClipPath(clip)
        p.fillRect(box, theme.color("card"))
        self._paint_image(p, box)
        self._paint_text(p, box)
        if self._show_badge():
            self._paint_badge(p, box)
        if self._show_more():
            self._paint_more(p)

    def _paint_image(self, p, box):
        if self._image is None:
            return
        dpr = self.devicePixelRatioF()
        gate = resize_gate()
        key = (round(box.width()), round(box.height()), dpr, self._image.cacheKey(), self._fit)
        if self._pm is None or key != self._pm_key or (self._pm_fast and not gate.active):
            self._pm_fast = gate.active
            self._pm = self._build_pixmap(dpr, self._pm_fast, box)
            self._pm_key = key
            if self._pm_fast:
                gate.defer(self)
        if self._pm is None:
            return
        pw = self._pm.width() / dpr
        ph = self._pm.height() / dpr
        if pw < box.width() - 0.5 or ph < box.height() - 0.5:
            p.fillRect(box, QColor(0, 0, 0))  # letterbox
        p.drawPixmap(QPointF(box.x() + (box.width() - pw) / 2, box.y() + (box.height() - ph) / 2),
                     self._pm)

    def _layout_text(self, width):
        small = width < SMALL_CARD
        key = (round(width), small, self.item.title, self._folder, self.font().family())
        if key != self._text_key:
            title_font = _font(self.font(), 12 if small else 13, QFont.Weight.DemiBold)
            title = wrap_elided(self.item.title, QFontMetrics(title_font), int(width),
                                1 if small else 2)
            sub = ""
            if not small and self._folder:
                sub_fm = QFontMetrics(_font(self.font(), 11))
                sub = sub_fm.elidedText(self._folder, Qt.TextElideMode.ElideRight, int(width))
            self._text = (title, sub)
            self._text_key = key
        return self._text, small

    def _paint_text(self, p, box):
        pad_x = 6 if box.width() < SMALL_CARD else 8
        (title, sub), small = self._layout_text(box.width() - 2 * pad_x)
        title_font = _font(self.font(), 12 if small else 13, QFont.Weight.DemiBold)
        sub_font = _font(self.font(), 11)
        tfm, sfm = QFontMetrics(title_font), QFontMetrics(sub_font)
        lines = title.split("\n") if title else []
        text_h = len(lines) * tfm.lineSpacing() + (sfm.height() + 1 if sub else 0)
        bottom_pad = 4 if small else 6
        shade_h = text_h + bottom_pad + (16 if small else 22)
        shade = QRectF(box.left(), box.bottom() - shade_h, box.width(), shade_h)
        grad = QLinearGradient(shade.topLeft(), shade.bottomLeft())
        grad.setColorAt(0.0, QColor(0, 0, 0, 0))
        grad.setColorAt(0.45, QColor(0, 0, 0, 115))
        grad.setColorAt(1.0, QColor(0, 0, 0, 209))
        p.fillRect(shade, grad)
        y = box.bottom() - bottom_pad - text_h
        p.setFont(title_font)
        for line in lines:
            base = y + tfm.ascent()
            p.setPen(QColor(0, 0, 0, 128))
            p.drawText(QPointF(box.left() + pad_x, base + 1), line)
            p.setPen(QColor(255, 255, 255))
            p.drawText(QPointF(box.left() + pad_x, base), line)
            y += tfm.lineSpacing()
        if sub:
            p.setFont(sub_font)
            p.setPen(QColor(255, 255, 255, 199))
            p.drawText(QPointF(box.left() + pad_x, y + 1 + sfm.ascent()), sub)

    def _paint_badge(self, p, box):
        ext_font = _font(self.font(), 11, QFont.Weight.Bold)
        size_font = _font(self.font(), 11, QFont.Weight.Medium)
        efm, sfm = QFontMetrics(ext_font), QFontMetrics(size_font)
        show_size = box.width() >= SMALL_CARD
        ext = self._ext or ("VIDEO" if self.item.kind == "video" else "AUDIO")
        w = efm.horizontalAdvance(ext) + 12
        if show_size:
            w += 5 + sfm.horizontalAdvance(self._size)
        h = efm.height() + 2
        rect = QRectF(box.left() + 6, box.top() + 6, w, h)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(10, 11, 14, 158))
        p.drawRoundedRect(rect, 5, 5)
        p.setFont(ext_font)
        p.setPen(QColor(255, 255, 255))
        base = rect.top() + 1 + efm.ascent()
        p.drawText(QPointF(rect.left() + 6, base), ext)
        if show_size:
            p.setFont(size_font)
            p.setPen(QColor(255, 255, 255, 217))
            p.drawText(QPointF(rect.left() + 6 + efm.horizontalAdvance(ext) + 5, base), self._size)

    def _paint_more(self, p):
        rect = self._more_rect()
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(10, 11, 14, 200 if self._more_hover else 140))
        p.drawRoundedRect(rect, 7, 7)
        pm = icons.pixmap("more", "#ffffff", 16, self.devicePixelRatioF())
        p.drawPixmap(QPointF(rect.center().x() - 8, rect.center().y() - 8), pm)

    # ------------------------------------------------------------------- mouse

    def enterEvent(self, event):
        self._hover = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event):
        self._hover = False
        self._more_hover = False
        self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event):
        if self.item is None:
            return
        if event.button() == Qt.MouseButton.LeftButton:
            pos = event.position()
            if self._more_rect().contains(pos):
                self._press_pos = None
                self.picked.emit(self.item)
                anchor = self._more_rect().bottomLeft().toPoint() + QPoint(0, 4)
                self.menu_requested.emit(self.item, self.mapToGlobal(anchor))
                return
            self._press_pos = pos.toPoint()
            logger.info("Card pressed: %s", self.item.path)
            self.picked.emit(self.item)
        else:
            self._press_pos = None
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event):
        over = self._more_rect().contains(event.position())
        if over != self._more_hover:
            self._more_hover = over
            self.update()
        if (self._press_pos is not None
                and event.buttons() & Qt.MouseButton.LeftButton
                and (event.position().toPoint() - self._press_pos).manhattanLength()
                >= QApplication.startDragDistance()):
            self._start_drag()
        else:
            super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event):
        self._press_pos = None
        super().mouseReleaseEvent(event)

    def _drag_pixmap(self):
        thumb = self._pm
        if thumb is None or thumb.isNull():
            return None
        img = thumb.toImage()
        img.setDevicePixelRatio(1.0)
        scaled = img.scaledToWidth(DRAG_PIXMAP_WIDTH, Qt.TransformationMode.SmoothTransformation)
        return QPixmap.fromImage(scaled)

    def _start_shell_drag(self):
        if sys.platform != "win32":
            return False
        try:
            effect = start_file_drag(int(self.window().winId()), self.item.path)
        except Exception:
            logger.warning("Shell drag crashed, falling back to Qt", exc_info=True)
            return False
        if effect is None:
            return False
        logger.info("Drag finished (shell): %s -> effect %s", self.item.path, effect)
        return True

    def _start_drag(self):
        self._press_pos = None
        if self._start_shell_drag():
            return
        drag = QDrag(self)
        mime = file_mime_data(self.item.path)
        logger.info("Drag start: %s formats=%s", self.item.path, mime.formats())
        drag.setMimeData(mime)
        preview = self._drag_pixmap()
        if preview is not None:
            drag.setPixmap(preview)
            drag.setHotSpot(QPoint(preview.width() // 2, preview.height() // 2))
        result = drag.exec(Qt.DropAction.CopyAction)
        logger.info("Drag finished: %s -> %s", self.item.path, result)

    def mouseDoubleClickEvent(self, event):
        if self.item is not None and event.button() == Qt.MouseButton.LeftButton:
            if self._more_rect().contains(event.position()):
                return
            logger.info("Card double-clicked: %s", self.item.path)
            self.activated.emit(self.item)
        super().mouseDoubleClickEvent(event)

    def contextMenuEvent(self, event):
        event.accept()
        if self.item is None:
            return
        logger.info("Card context menu: %s", self.item.path)
        self.menu_requested.emit(self.item, event.globalPos())
