import uuid

from PySide6.QtCore import QMimeData, QPoint, QSize, Qt, QUrl, Signal
from PySide6.QtGui import QDrag, QFontMetrics, QPixmap
from PySide6.QtWidgets import QApplication, QFrame, QLabel, QVBoxLayout

from ..thumbs import placeholder_image

DRAG_PIXMAP_WIDTH = 160


class ThumbLabel(QLabel):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.setMinimumHeight(48)
        self._img = None

    def has_image(self):
        return self._img is not None

    def set_image(self, image):
        self._img = image
        self._rescale()

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._rescale()

    def _rescale(self):
        if self._img is None:
            return
        target = self.size()
        if target.width() < 8 or target.height() < 8:
            return
        scaled = self._img.scaled(
            target.width(), target.height(),
            Qt.AspectRatioMode.KeepAspectRatio,
            Qt.TransformationMode.SmoothTransformation,
        )
        self.setPixmap(QPixmap.fromImage(scaled))


def _split_word(word, fm, width):
    pieces = []
    cur = ""
    for ch in word:
        if cur and fm.horizontalAdvance(cur + ch) > width:
            pieces.append(cur)
            cur = ch
        else:
            cur += ch
    if cur:
        pieces.append(cur)
    return pieces


def _fit_prefix(text, fm, width):
    lo, hi = 0, len(text)
    best = ""
    while lo <= hi:
        mid = (lo + hi) // 2
        candidate = text[:mid].rstrip()
        if fm.horizontalAdvance(candidate) <= width:
            best = candidate
            lo = mid + 1
        else:
            hi = mid - 1
    return best


def _wrap_elided(text, fm, width, max_lines):
    if width < 24 or not text:
        return text
    space_w = fm.horizontalAdvance(" ")
    min_char_w = max(1, fm.horizontalAdvance("n"))
    tokens = []
    for word in text.split():
        if fm.horizontalAdvance(word) > width:
            tokens.extend(_split_word(word, fm, width))
        else:
            tokens.append(word)

    lines = []
    i = 0
    n = len(tokens)
    while i < n and len(lines) < max_lines:
        line = tokens[i]
        i += 1
        while i < n:
            candidate = line + " " + tokens[i]
            if fm.horizontalAdvance(candidate) <= width:
                line = candidate
                i += 1
                continue
            remaining = width - fm.horizontalAdvance(line) - space_w
            piece = _fit_prefix(tokens[i], fm, remaining) if remaining >= min_char_w else ""
            if piece and len(piece) < len(tokens[i]):
                line = line + " " + piece
                tokens[i] = tokens[i][len(piece):]
                i += 1
            break
        lines.append(line)
    if i < n and lines:
        rest = " ".join(tokens[i:])
        lines[-1] = fm.elidedText(
            lines[-1] + " " + rest, Qt.TextElideMode.ElideRight, width
        )
    return "\n".join(lines)


class ElidedLabel(QLabel):
    def __init__(self, text="", max_lines=1, parent=None):
        super().__init__(parent)
        self._full = text
        self._max_lines = max(1, int(max_lines))
        self.setAlignment(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignTop)
        self.setText(text)

    def set_full_text(self, text):
        self._full = text
        self.setToolTip(text)
        self._reflow()

    def full_text(self):
        return self._full

    def two_line_height(self):
        fm = QFontMetrics(self.font())
        return fm.height() * self._max_lines + 2

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self._reflow()

    def _reflow(self):
        fm = QFontMetrics(self.font())
        width = max(10, self.width())
        if self._max_lines == 1:
            shown = fm.elidedText(self._full, Qt.TextElideMode.ElideMiddle, width)
        else:
            shown = _wrap_elided(self._full, fm, width, self._max_lines)
        self.setText(shown)


class MediaCard(QFrame):
    activated = Signal(object)
    menu_requested = Signal(object, object)
    picked = Signal(object)

    PLACEHOLDER_SIZE = (384, 216)

    def __init__(self, item, parent=None):
        super().__init__(parent)
        self.setObjectName("MediaCard")
        self.item = item
        self.token = uuid.uuid4().hex
        self._press_pos = None
        self.setProperty("selected", False)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setToolTip(f"{item.title}\n{item.path}")
        self.setMinimumSize(120, 90)

        layout = QVBoxLayout(self)
        layout.setContentsMargins(8, 8, 8, 8)
        layout.setSpacing(4)
        self.thumb = ThumbLabel()
        ph_w, ph_h = self.PLACEHOLDER_SIZE
        self.thumb.set_image(placeholder_image(item.kind, item.path, QSize(ph_w, ph_h)))
        self.title = ElidedLabel(item.title, max_lines=2)
        self.title.setObjectName("CardTitle")
        self.title.setFixedHeight(self.title.two_line_height())
        layout.addWidget(self.thumb, 50)
        layout.addWidget(self.title, 0)

    def set_image(self, image):
        self.thumb.set_image(image)

    def set_marked(self, marked):
        self.setProperty("selected", bool(marked))
        style = self.style()
        style.unpolish(self)
        style.polish(self)

    def mousePressEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            self._press_pos = event.position().toPoint()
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

    def _make_mime_data(self):
        mime = QMimeData()
        mime.setUrls([QUrl.fromLocalFile(self.item.path)])
        mime.setText(self.item.path)
        return mime

    def _drag_pixmap(self):
        thumb = self.thumb.pixmap()
        if thumb is None or thumb.isNull():
            return None
        height = int(thumb.height() * DRAG_PIXMAP_WIDTH / max(1, thumb.width()))
        return thumb.scaled(
            DRAG_PIXMAP_WIDTH, height,
            Qt.AspectRatioMode.KeepAspectRatio,
            Qt.TransformationMode.SmoothTransformation,
        )

    def _start_drag(self):
        drag = QDrag(self)
        drag.setMimeData(self._make_mime_data())
        preview = self._drag_pixmap()
        if preview is not None:
            drag.setPixmap(preview)
            drag.setHotSpot(QPoint(preview.width() // 2, preview.height() // 2))
        self._press_pos = None
        drag.exec(Qt.DropAction.CopyAction)

    def mouseDoubleClickEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton:
            self.activated.emit(self.item)
        super().mouseDoubleClickEvent(event)

    def contextMenuEvent(self, event):
        event.accept()
        self.menu_requested.emit(self.item, event.globalPos())
