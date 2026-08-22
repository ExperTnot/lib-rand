import uuid

from PySide6.QtCore import QMimeData, QPoint, QSize, Qt, QUrl, Signal
from PySide6.QtGui import QDrag, QPixmap
from PySide6.QtWidgets import QApplication, QFrame, QLabel, QVBoxLayout

from ..thumbs import placeholder_image
from .elided_label import ElidedLabel

DRAG_PIXMAP_WIDTH = 160


def file_mime_data(path):
    """Standard file payload for drag & drop and clipboard copies."""
    mime = QMimeData()
    mime.setUrls([QUrl.fromLocalFile(path)])
    mime.setText(path)
    return mime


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
        self.title.setFixedHeight(self.title.line_height())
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
        drag.setMimeData(file_mime_data(self.item.path))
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
