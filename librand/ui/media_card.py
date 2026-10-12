import logging
import math
import sys
import uuid
import weakref
from pathlib import Path

from PySide6.QtCore import (
    QMimeData,
    QPoint,
    QPointF,
    QRect,
    QRectF,
    QSize,
    Qt,
    QTimer,
    QUrl,
    Signal,
)
from PySide6.QtGui import QColor, QDrag, QFont, QFontMetricsF, QPainter, QPainterPath, QPixmap
from PySide6.QtWidgets import QApplication, QFrame, QSizePolicy, QVBoxLayout, QWidget

from .. import icons
from ..thumbs import placeholder_image
from ..winshell import start_file_drag
from .elided_label import ElidedLabel

logger = logging.getLogger(__name__)

DRAG_PIXMAP_WIDTH = 160
THUMB_RADIUS = 8
BADGE_SIZE = 22
BADGE_MARGIN = 6
CHIP_MARGIN = 8
CHIP_PAD_X = 6
CHIP_PAD_Y = 2
CHIP_FONT_PX = 11
CHIP_RADIUS = 6
PLACEHOLDER_SIZE = (384, 216)
SMOOTH_DELAY_MS = 120
SIZE_UNIT = 1000.0
SIZE_DECIMALS_LIMIT = 100
MIN_PAINT = 2
BADGE_MIN_W = 60
BADGE_MIN_H = 44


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
    return f"{ext} \u00b7 {size}" if ext else size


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


class ThumbView(QWidget):
    """Paints an image cover-cropped into the card's rounded top, with a kind badge."""

    def __init__(self, kind="video", parent=None):
        super().__init__(parent)
        self.setMinimumHeight(40)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding)
        self._kind = kind
        self._image = None
        self._has_real = False
        self._pm = None
        self._pm_key = None
        self._pm_fast = False
        self._badge_kind = None
        self._badge_pm = None
        self._chip_text = ""
        self._chip_visible = False

    def has_image(self):
        return self._has_real

    def set_kind(self, kind):
        if kind != self._kind:
            self._kind = kind
            self._badge_pm = None
            self.update()

    def set_chip(self, text):
        if text != self._chip_text:
            self._chip_text = text
            self.update()

    def set_chip_visible(self, visible):
        visible = bool(visible)
        if visible != self._chip_visible:
            self._chip_visible = visible
            self.update()

    def set_image(self, image, real=True):
        self._image = image
        self._has_real = bool(real and image is not None)
        self._pm_key = None
        self.update()

    def current_pixmap(self):
        return self._pm

    def resizeEvent(self, event):
        super().resizeEvent(event)
        resize_gate().touch()

    def _build_pixmap(self, dpr, fast):
        img = self._image
        tw = max(1, math.ceil(self.width() * dpr))
        th = max(1, math.ceil(self.height() * dpr))
        iw, ih = img.width(), img.height()
        if iw <= 0 or ih <= 0:
            return None
        if iw * th > ih * tw:
            cw, ch = max(1, round(ih * tw / th)), ih
        else:
            cw, ch = iw, max(1, round(iw * th / tw))
        src = img.copy(QRect((iw - cw) // 2, (ih - ch) // 2, cw, ch))
        mode = (Qt.TransformationMode.FastTransformation if fast
                else Qt.TransformationMode.SmoothTransformation)
        pm = QPixmap.fromImage(src.scaled(tw, th, Qt.AspectRatioMode.IgnoreAspectRatio, mode))
        pm.setDevicePixelRatio(dpr)
        return pm

    def paintEvent(self, _event):
        if self._image is None or self.width() < MIN_PAINT or self.height() < MIN_PAINT:
            return
        dpr = self.devicePixelRatioF()
        gate = resize_gate()
        key = (self.width(), self.height(), dpr, self._image.cacheKey())
        if self._pm is None or key != self._pm_key or (self._pm_fast and not gate.active):
            self._pm_fast = gate.active
            self._pm = self._build_pixmap(dpr, self._pm_fast)
            self._pm_key = key
            if self._pm_fast:
                gate.defer(self)
        if self._pm is None:
            return
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        clip = QPainterPath()
        r = THUMB_RADIUS
        clip.addRoundedRect(QRectF(0, 0, self.width(), self.height() + r), r, r)
        p.setClipPath(clip)
        p.drawPixmap(0, 0, self._pm)
        self._paint_badge(p, dpr)
        self._paint_chip(p)

    def _paint_badge(self, p, dpr):
        if self.width() < BADGE_MIN_W or self.height() < BADGE_MIN_H:
            return
        rect = QRectF(BADGE_MARGIN, BADGE_MARGIN, BADGE_SIZE, BADGE_SIZE)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(0, 0, 0, 140))
        p.drawRoundedRect(rect, 6, 6)
        if self._badge_pm is None or self._badge_kind != self._kind:
            ic = icons.icon("video" if self._kind == "video" else "audio", "#ffffff", 14)
            self._badge_pm = ic.pixmap(QSize(14, 14), dpr)
            self._badge_kind = self._kind
        pm = self._badge_pm
        pos = rect.center() - QPointF(pm.width() / pm.devicePixelRatio() / 2,
                                      pm.height() / pm.devicePixelRatio() / 2)
        p.drawPixmap(pos, pm)

    def _paint_chip(self, p):
        if not (self._chip_visible and self._chip_text):
            return
        font = QFont(self.font())
        font.setPixelSize(CHIP_FONT_PX)
        fm = QFontMetricsF(font)
        w = fm.horizontalAdvance(self._chip_text) + 2 * CHIP_PAD_X
        h = fm.height() + 2 * CHIP_PAD_Y
        max_w = self.width() - 2 * CHIP_MARGIN
        if max_w < BADGE_MIN_W or self.height() < BADGE_MIN_H:
            return
        w = min(w, max_w)
        rect = QRectF(self.width() - CHIP_MARGIN - w, self.height() - CHIP_MARGIN - h, w, h)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(0, 0, 0, 140))
        p.drawRoundedRect(rect, CHIP_RADIUS, CHIP_RADIUS)
        p.setFont(font)
        p.setPen(QColor(255, 255, 255))
        text = fm.elidedText(self._chip_text, Qt.TextElideMode.ElideRight, w - 2 * CHIP_PAD_X)
        p.drawText(rect, Qt.AlignmentFlag.AlignCenter, text)


class MediaCard(QFrame):
    activated = Signal(object)
    menu_requested = Signal(object, object)
    picked = Signal(object)

    def __init__(self, item=None, parent=None):
        super().__init__(parent)
        self.setObjectName("MediaCard")
        self.item = None
        self.token = uuid.uuid4().hex
        self._press_pos = None
        self._marked = False
        self.setProperty("selected", False)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setMinimumSize(120, 90)

        layout = QVBoxLayout(self)
        layout.setContentsMargins(2, 2, 2, 2)
        layout.setSpacing(0)
        self.thumb = ThumbView()
        self.title = ElidedLabel("")
        self.title.setObjectName("CardTitle")
        self._details = "hover"
        self._hover = False
        self._text = text = QWidget()
        text_lay = QVBoxLayout(text)
        text_lay.setContentsMargins(10, 8, 10, 8)
        text_lay.setSpacing(0)
        text_lay.addWidget(self.title)
        layout.addWidget(self.thumb, 1)
        layout.addWidget(text, 0)
        if item is not None:
            self.set_item(item)

    def set_item(self, item):
        """Re-target this (pooled) card at a new item; always issues a fresh thumbnail token."""
        self.item = item
        self.token = uuid.uuid4().hex
        self._press_pos = None
        self.thumb.set_kind(item.kind)
        self.thumb.set_image(
            placeholder_image(item.kind, item.path, QSize(*PLACEHOLDER_SIZE)), real=False
        )
        self.title.set_full_text(item.title)
        meta = card_meta(item)
        self.thumb.set_chip(meta)
        self._hover = self.underMouse()
        self._sync_chip()
        self.setToolTip(
            f"{item.title}\n{item.path}\n{meta}\nDouble-click to play \u00b7 drag into a player"
        )
        self.set_marked(False)

    def set_image(self, image):
        self.thumb.set_image(image)

    def set_details_mode(self, mode):
        self._details = mode if mode in ("hover", "always", "never") else "hover"
        self._sync_chip()

    def _sync_chip(self):
        if self._details == "always":
            show = True
        elif self._details == "hover":
            show = self._hover or self._marked
        else:
            show = False
        self.thumb.set_chip_visible(show)

    def enterEvent(self, event):
        self._hover = True
        self._sync_chip()
        super().enterEvent(event)

    def leaveEvent(self, event):
        self._hover = False
        self._sync_chip()
        super().leaveEvent(event)

    def set_marked(self, marked):
        marked = bool(marked)
        if marked == self._marked and self.property("selected") == marked:
            return
        self._marked = marked
        self._sync_chip()
        self.setProperty("selected", marked)
        style = self.style()
        style.unpolish(self)
        style.polish(self)

    def mousePressEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            self._press_pos = event.position().toPoint()
            logger.info("Card pressed: %s", self.item.path)
            self.picked.emit(self.item)
        else:
            self._press_pos = None
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event):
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
        thumb = self.thumb.current_pixmap()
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
        self._press_pos = None
        result = drag.exec(Qt.DropAction.CopyAction)
        logger.info("Drag finished: %s -> %s", self.item.path, result)

    def mouseDoubleClickEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            logger.info("Card double-clicked: %s", self.item.path)
            self.activated.emit(self.item)
        super().mouseDoubleClickEvent(event)

    def contextMenuEvent(self, event):
        event.accept()
        logger.info("Card context menu: %s", self.item.path)
        self.menu_requested.emit(self.item, event.globalPos())
